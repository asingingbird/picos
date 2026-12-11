//! Screen capture for picos (DESIGN.md §6.5): every monitor at the same
//! moment, before any capture overlay is on screen, and the windows on
//! each, so the capture overlay can offer them for a click.
//!
//! xcap reports places in the units the OS places windows in: physical
//! pixels on Windows and X11, points on macOS. picos never assumes which:
//! comparing a monitor's reported width with its captured image says, and
//! every window is mapped into the pixels of the image it shows on. One
//! exception: on Linux xcap divides a monitor's place by the display's
//! scale (`Xft.dpi` / 96 on X11) but leaves windows in physical pixels
//! ([`window_units`]).
//!
//! On macOS a capture holds the display's own values, which on a
//! wide-gamut display are not sRGB, so each screen comes with its display's
//! color profile.

use image::RgbaImage;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not capture the screen: {0}")]
    Capture(String),
    #[error("there is no monitor to capture")]
    NoMonitor,
    /// macOS gives an app without the Screen Recording permission the desktop
    /// picture without any window on it, not an error, so picos asks first.
    #[error("picos may not record the screen")]
    NotPermitted,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl From<xcap::XCapError> for Error {
    fn from(error: xcap::XCapError) -> Self {
        Self::Capture(error.to_string())
    }
}

/// What a monitor's place is measured in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Units {
    /// Physical pixels, as in its image.
    Physical,
    /// Logical points, each `scale_factor` physical pixels across.
    Logical,
}

/// One monitor as it was at the moment of capture.
#[derive(Debug)]
pub struct Screen {
    pub name: String,
    pub primary: bool,
    /// Where the monitor is and how large, in `units`.
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub units: Units,
    pub scale_factor: f32,
    /// The monitor's pixels.
    pub image: RgbaImage,
    /// The ICC profile of the color space `image`'s values are in: on macOS
    /// the display's. `None` elsewhere, where the values are taken as sRGB.
    pub icc_profile: Option<Vec<u8>>,
    /// The windows showing on it, frontmost first, in pixels of `image`.
    pub windows: Vec<Area>,
}

/// A window's part of a monitor, in pixels of that monitor's image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Area {
    pub title: String,
    pub app: String,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// A window as xcap lists it, in the monitors' units.
#[derive(Debug, Clone)]
struct Listed {
    title: String,
    app: String,
    z: i32,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

/// picos's own windows: of the windows of process `pid`, the list offers
/// only those titled one of `titles` (its main window and pins), never a
/// capture overlay or a helper window the user never sees, such as the one
/// the single-instance plugin keeps on Windows.
#[derive(Debug, Clone, Copy)]
pub struct Own<'a> {
    pub pid: u32,
    pub titles: &'a [String],
}

impl Own<'_> {
    /// Whether a window of process `pid` titled `title` may be offered:
    /// any other app's, and those of picos's own that it names.
    fn offers(&self, pid: u32, title: &str) -> bool {
        pid != self.pid || self.titles.iter().any(|named| named == title)
    }
}

/// Captures every monitor, with the visible windows on each, of picos's
/// own only those `own` names. Without the permission `permitted` checks,
/// it asks for it (`request_permission`) and captures nothing.
pub fn capture(own: Own<'_>) -> Result<Vec<Screen>> {
    if !permitted() {
        request_permission();
        return Err(Error::NotPermitted);
    }
    let monitors = xcap::Monitor::all()?;
    if monitors.is_empty() {
        return Err(Error::NoMonitor);
    }
    // Pixels first, while the screen is as the user left it.
    let images = monitors
        .iter()
        .map(xcap::Monitor::capture_image)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let windows = listed_windows(own);

    monitors
        .iter()
        .zip(images)
        .map(|(monitor, image)| {
            let (x, y, width, height) = (
                monitor.x()?,
                monitor.y()?,
                monitor.width()?,
                monitor.height()?,
            );
            let scale = if width == 0 {
                1.0
            } else {
                f64::from(image.width()) / f64::from(width)
            };
            let units = if (scale - 1.0).abs() < 0.01 {
                Units::Physical
            } else {
                Units::Logical
            };
            let size = (image.width(), image.height());
            let (origin, window_scale) = window_units((x, y), scale);
            let windows = windows
                .iter()
                .filter_map(|window| {
                    let (wx, wy, ww, wh) = place(
                        (window.x, window.y, window.width, window.height),
                        origin,
                        window_scale,
                        size,
                    )?;
                    Some(Area {
                        title: window.title.clone(),
                        app: window.app.clone(),
                        x: wx,
                        y: wy,
                        width: ww,
                        height: wh,
                    })
                })
                .collect();
            Ok(Screen {
                name: monitor.friendly_name().or_else(|_| monitor.name())?,
                primary: monitor.is_primary().unwrap_or(false),
                x,
                y,
                width,
                height,
                units,
                scale_factor: monitor.scale_factor().unwrap_or(1.0),
                image,
                icc_profile: display_profile(monitor),
                windows,
            })
        })
        .collect()
}

/// The windows worth offering, frontmost first: windows that are shown,
/// not minimized, and not empty, of picos's own only those `own` names. A
/// window xcap cannot fully describe is left out.
fn listed_windows(own: Own<'_>) -> Vec<Listed> {
    let Ok(all) = xcap::Window::all() else {
        // The overlay still captures regions and whole monitors without them.
        return Vec::new();
    };
    let mut listed: Vec<Listed> = all
        .iter()
        .filter_map(|window| {
            let pid = window.pid().ok()?;
            let title = window.title().unwrap_or_default();
            if !own.offers(pid, &title) {
                return None;
            }
            // macOS lists the menu bar, the Dock, and the system's other
            // windows above the apps' (layer 0). The Dock's covers the whole
            // screen, so offering it made every click take the whole screen.
            // Like Chromium's window picker, only layer 0 is offered, but
            // for picos's pins, which float above it.
            #[cfg(target_os = "macos")]
            if pid != own.pid && window.layer().ok()? != 0 {
                return None;
            }
            if window.is_minimized().ok()? {
                return None;
            }
            let (width, height) = (window.width().ok()?, window.height().ok()?);
            (width > 0 && height > 0).then_some(())?;
            Some(Listed {
                title,
                app: window.app_name().unwrap_or_default(),
                z: window.z().ok()?,
                x: window.x().ok()?,
                y: window.y().ok()?,
                width,
                height,
            })
        })
        .collect();
    listed.sort_by_key(|window| std::cmp::Reverse(window.z));
    listed
}

/// The ICC profile of the color space `monitor`'s capture is in. On macOS
/// `CGWindowListCreateImage`, which xcap captures with, tags its image with
/// the display's color space, the one `CGDisplayCopyColorSpace` gives.
#[cfg(target_os = "macos")]
fn display_profile(monitor: &xcap::Monitor) -> Option<Vec<u8>> {
    use objc2_core_graphics::{CGColorSpace, CGDisplayCopyColorSpace};

    let space = CGDisplayCopyColorSpace(monitor.id().ok()?);
    CGColorSpace::icc_data(Some(&space)).map(|data| data.to_vec())
}

/// Elsewhere picos takes a capture's values as sRGB.
#[cfg(not(target_os = "macos"))]
fn display_profile(_monitor: &xcap::Monitor) -> Option<Vec<u8>> {
    None
}

/// The origin of a monitor at `origin` (in its units, `scale` image pixels
/// to a unit) and the image pixels per unit, in the units xcap gives
/// windows in. On Linux, monitors come divided by the display's scale while
/// windows stay in the physical pixels X11 places them in, so at 200 % a
/// window's place taken as the monitor's units outlined it at twice its
/// size and offset; elsewhere both share one unit.
fn window_units((x, y): (i32, i32), scale: f64) -> ((i32, i32), f64) {
    if cfg!(target_os = "linux") {
        let physical = |unit: i32| (f64::from(unit) * scale).round() as i32;
        ((physical(x), physical(y)), 1.0)
    } else {
        ((x, y), scale)
    }
}

/// Where a window at `rect` (x, y, width, height, in a monitor's units)
/// shows on that monitor, whose origin is `origin` in the same units and
/// whose image is `size` pixels, `scale` pixels to a unit: clipped to the
/// image, or `None` when none of it shows there.
fn place(
    (x, y, width, height): (i32, i32, u32, u32),
    (origin_x, origin_y): (i32, i32),
    scale: f64,
    (image_width, image_height): (u32, u32),
) -> Option<(u32, u32, u32, u32)> {
    let span = |start: i32, length: u32, origin: i32, limit: u32| {
        let from = (f64::from(start) - f64::from(origin)) * scale;
        let to = from + f64::from(length) * scale;
        let first = from.round().clamp(0.0, f64::from(limit));
        let last = to.round().clamp(0.0, f64::from(limit));
        (last > first).then_some((first as u32, (last - first) as u32))
    };
    let (px, pw) = span(x, width, origin_x, image_width)?;
    let (py, ph) = span(y, height, origin_y, image_height)?;
    Some((px, py, pw, ph))
}

/// Whether picos may capture the screen: on macOS, whether the Screen
/// Recording permission is granted; elsewhere always.
pub fn permitted() -> bool {
    #[cfg(target_os = "macos")]
    {
        objc2_core_graphics::CGPreflightScreenCaptureAccess()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// Asks for the permission `permitted` checks: on macOS this shows the
/// system's prompt the first time and lists picos in System Settings, and
/// the answer takes effect after picos restarts. Elsewhere it is granted.
pub fn request_permission() -> bool {
    #[cfg(target_os = "macos")]
    {
        objc2_core_graphics::CGRequestScreenCaptureAccess()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_maps_into_its_monitors_pixels() {
        // Physical units: a window at (100, 50) on a monitor at (1920, 0).
        assert_eq!(
            place((2020, 50, 300, 200), (1920, 0), 1.0, (2560, 1440)),
            Some((100, 50, 300, 200))
        );
        // Points at twice the pixels, as on a Retina Mac.
        assert_eq!(
            place((10, 20, 300, 200), (0, 0), 2.0, (2880, 1800)),
            Some((20, 40, 600, 400))
        );
    }

    #[test]
    fn a_window_partly_off_its_monitor_is_cut_to_it() {
        // Hanging off the left and the bottom, as a maximized window's frame does.
        assert_eq!(
            place((-8, 1000, 1936, 100), (0, 0), 1.0, (1920, 1080)),
            Some((0, 1000, 1920, 80))
        );
        // On the monitor to the left: nothing of it here.
        assert_eq!(
            place((-1920, 0, 1920, 1080), (0, 0), 1.0, (1920, 1080)),
            None
        );
        // Touching the edge is not showing.
        assert_eq!(place((1920, 0, 100, 100), (0, 0), 1.0, (1920, 1080)), None);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn x11_windows_keep_their_physical_pixels_on_a_scaled_display() {
        // GNOME at 200 %: xcap gives the second 5120 px monitor as 2560
        // units wide at x = 2560, its image 5120 pixels wide, and a window
        // at its physical place.
        let (origin, scale) = window_units((2560, 0), 2.0);
        assert_eq!(
            place((5302, 114, 2240, 1520), origin, scale, (5120, 2880)),
            Some((182, 114, 2240, 1520))
        );
    }

    #[test]
    fn of_picos_only_the_windows_it_names_are_offered() {
        let titles = ["picos".to_owned(), "beach.jpg".to_owned()];
        let own = Own {
            pid: 42,
            titles: &titles,
        };
        // The main window and a pin.
        assert!(own.offers(42, "picos"));
        assert!(own.offers(42, "beach.jpg"));
        // A capture overlay and the single-instance plugin's helper window.
        assert!(!own.offers(42, "picos capture"));
        assert!(!own.offers(42, "io.github.asingingbird.picos-siw"));
        // Every other app's window, whatever its title.
        assert!(own.offers(7, "picos capture"));
        assert!(own.offers(7, ""));
    }
}
