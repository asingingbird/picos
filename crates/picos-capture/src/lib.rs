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

/// One monitor's live geometry and windows, without capturing its pixels yet.
#[derive(Debug)]
pub struct MonitorInfo {
    pub id: u32,
    pub name: String,
    pub primary: bool,
    /// Where the monitor is and how large, in `units`.
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Capture image dimensions in physical pixels.
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub units: Units,
    pub scale_factor: f32,
    /// The ICC profile of the display's color space on macOS (`None` elsewhere).
    pub icc_profile: Option<Vec<u8>>,
    /// The windows showing on it, frontmost first, in capture pixels.
    pub windows: Vec<Area>,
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
    pid: u32,
    title: String,
    app: String,
    z: i32,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

/// A window placed onto a monitor before full-screen chrome pieces are merged.
#[derive(Debug, Clone)]
struct Placed {
    pid: u32,
    area: Area,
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

/// Describes every monitor and the visible windows on each without freezing
/// the screen pixels yet, so transparent live overlays open immediately and
/// pixels are only captured when the user confirms.
pub fn describe(own: Own<'_>) -> Result<Vec<MonitorInfo>> {
    if !permitted() {
        request_permission();
        return Err(Error::NotPermitted);
    }
    let monitors = xcap::Monitor::all()?;
    if monitors.is_empty() {
        return Err(Error::NoMonitor);
    }
    let windows = listed_windows(own);
    monitors
        .iter()
        .map(|monitor| {
            let (x, y, width, height) = (
                monitor.x()?,
                monitor.y()?,
                monitor.width()?,
                monitor.height()?,
            );
            let scale_factor = monitor.scale_factor().unwrap_or(1.0);
            // On macOS xcap reports monitor geometry in logical points and
            // captures in physical pixels (`width * scale_factor`). Elsewhere
            // monitor geometry is already in physical pixels (Linux scales
            // monitor origin/size separately via `window_units`).
            let (pixel_width, pixel_height, scale, units) =
                if cfg!(target_os = "macos") || cfg!(target_os = "linux") {
                    let s = f64::from(scale_factor.max(1.0));
                    let pw = (f64::from(width) * s).round().max(1.0) as u32;
                    let ph = (f64::from(height) * s).round().max(1.0) as u32;
                    let units = if (s - 1.0).abs() < 0.01 {
                        Units::Physical
                    } else {
                        Units::Logical
                    };
                    (pw, ph, s, units)
                } else {
                    (width, height, 1.0, Units::Physical)
                };
            let size = (pixel_width, pixel_height);
            let (origin, window_scale) = window_units((x, y), scale);
            let placed: Vec<Placed> = windows
                .iter()
                .filter_map(|window| {
                    let (wx, wy, ww, wh) = place(
                        (window.x, window.y, window.width, window.height),
                        origin,
                        window_scale,
                        size,
                    )?;
                    Some(Placed {
                        pid: window.pid,
                        area: Area {
                            title: window.title.clone(),
                            app: window.app.clone(),
                            x: wx,
                            y: wy,
                            width: ww,
                            height: wh,
                        },
                    })
                })
                .collect();
            let windows = coalesce_fullscreen_windows(placed, size);
            Ok(MonitorInfo {
                id: monitor.id()?,
                name: monitor.friendly_name().or_else(|_| monitor.name())?,
                primary: monitor.is_primary().unwrap_or(false),
                x,
                y,
                width,
                height,
                pixel_width,
                pixel_height,
                units,
                scale_factor,
                icc_profile: display_profile(monitor),
                windows,
            })
        })
        .collect()
}

/// The process whose window is frontmost on the desktop, workspace, or Space
/// the user is on, of the windows a capture offers; `None` when that window
/// is one of `own`'s or there is none. On macOS the app a cancelled capture
/// gives the keyboard back to: the one recorded as the capture opened may
/// be on another Space by then, and macOS would switch there.
pub fn front_app(own: Own<'_>) -> Option<u32> {
    listed_windows(own)
        .first()
        .map(|window| window.pid)
        .filter(|&pid| pid != own.pid)
}

/// Captures the live pixels of the monitor with `monitor_id` right now.
pub fn capture_monitor(monitor_id: u32) -> Result<RgbaImage> {
    if !permitted() {
        request_permission();
        return Err(Error::NotPermitted);
    }
    let monitors = xcap::Monitor::all()?;
    let monitor = monitors
        .into_iter()
        .find(|m| m.id().ok() == Some(monitor_id))
        .ok_or(Error::NoMonitor)?;
    Ok(monitor.capture_image()?)
}

/// Samples a small `grid × grid` patch of live pixels centered on physical
/// pixel `(px, py)` of monitor `monitor_id`, padding out-of-bounds pixels with
/// opaque black. Fast enough (~1–2 ms on macOS/Windows/X11) for a live
/// color-picker loupe; skips live hover sampling on Linux Wayland where each
/// capture triggers the XDG Screenshot portal dialog.
pub fn sample_patch(monitor_id: u32, px: u32, py: u32, grid: u32) -> Result<RgbaImage> {
    if !permitted() {
        return Err(Error::NotPermitted);
    }
    // On Linux Wayland, every capture invokes the portal dialog; never spam it
    // on hover (`grid > 1`). Confirm-time picks (`grid == 1`) still capture.
    #[cfg(target_os = "linux")]
    if grid > 1 && std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return Err(Error::Capture(
            "live hover sampling skipped on Wayland".into(),
        ));
    }
    let monitors = xcap::Monitor::all()?;
    let monitor = monitors
        .into_iter()
        .find(|m| m.id().ok() == Some(monitor_id))
        .ok_or(Error::NoMonitor)?;
    let mw = monitor.width()?;
    let mh = monitor.height()?;
    if grid == 0 || mw == 0 || mh == 0 {
        return Ok(RgbaImage::from_pixel(
            grid,
            grid,
            image::Rgba([0, 0, 0, 255]),
        ));
    }
    let scale_f = f64::from(monitor.scale_factor().unwrap_or(1.0).max(1.0));
    let half = (grid / 2) as i64;
    let req_left = i64::from(px) - half;
    let req_top = i64::from(py) - half;

    // On HiDPI Linux X11, xcap validates `capture_region` against logical width
    // but passes the unscaled coordinates to X11 physical capture, so capture
    // the monitor image and slice the physical patch directly there.
    let (region, origin_px, origin_py) =
        if cfg!(target_os = "linux") && (scale_f - 1.0).abs() >= 0.01 {
            (monitor.capture_image()?, 0i64, 0i64)
        } else {
            let scale = if cfg!(target_os = "macos") {
                scale_f
            } else {
                1.0
            };
            let req_right = req_left + i64::from(grid);
            let req_bottom = req_top + i64::from(grid);
            let reg_x = ((req_left as f64) / scale).floor().max(0.0) as u32;
            let reg_y = ((req_top as f64) / scale).floor().max(0.0) as u32;
            if reg_x >= mw || reg_y >= mh {
                return Ok(RgbaImage::from_pixel(
                    grid,
                    grid,
                    image::Rgba([0, 0, 0, 255]),
                ));
            }
            let reg_x2 = ((req_right as f64) / scale)
                .ceil()
                .clamp(f64::from(reg_x) + 1.0, f64::from(mw)) as u32;
            let reg_y2 = ((req_bottom as f64) / scale)
                .ceil()
                .clamp(f64::from(reg_y) + 1.0, f64::from(mh)) as u32;
            let reg_w = reg_x2
                .saturating_sub(reg_x)
                .max(1)
                .min(mw.saturating_sub(reg_x));
            let reg_h = reg_y2
                .saturating_sub(reg_y)
                .max(1)
                .min(mh.saturating_sub(reg_y));
            let img = monitor.capture_region(reg_x, reg_y, reg_w, reg_h)?;
            (
                img,
                (f64::from(reg_x) * scale).round() as i64,
                (f64::from(reg_y) * scale).round() as i64,
            )
        };

    let mut out = RgbaImage::from_pixel(grid, grid, image::Rgba([0, 0, 0, 255]));
    for gy in 0..grid {
        let sy = req_top + i64::from(gy) - origin_py;
        if sy < 0 || sy >= i64::from(region.height()) {
            continue;
        }
        for gx in 0..grid {
            let sx = req_left + i64::from(gx) - origin_px;
            if sx < 0 || sx >= i64::from(region.width()) {
                continue;
            }
            let p = *region.get_pixel(sx as u32, sy as u32);
            out.put_pixel(gx, gy, image::Rgba([p[0], p[1], p[2], 255]));
        }
    }
    Ok(out)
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
            let placed: Vec<Placed> = windows
                .iter()
                .filter_map(|window| {
                    let (wx, wy, ww, wh) = place(
                        (window.x, window.y, window.width, window.height),
                        origin,
                        window_scale,
                        size,
                    )?;
                    Some(Placed {
                        pid: window.pid,
                        area: Area {
                            title: window.title.clone(),
                            app: window.app.clone(),
                            x: wx,
                            y: wy,
                            width: ww,
                            height: wh,
                        },
                    })
                })
                .collect();
            let windows = coalesce_fullscreen_windows(placed, size);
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
                pid,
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

/// Merges split full-screen chrome pieces (such as macOS full-screen Chrome's
/// separate title bar, bookmark bar, and web content windows) belonging to the
/// same process into a single window covering their union on `monitor`.
///
/// Two normal side-by-side windows of the same app do not span the monitor's
/// full width, and two stacked half-screen windows do not include a toolbar
/// strip or vertical overlap, so both stay separate.
fn coalesce_fullscreen_windows(placed: Vec<Placed>, (mw, mh): (u32, u32)) -> Vec<Area> {
    use std::collections::HashMap;

    if mw == 0 || mh == 0 || placed.len() < 2 {
        return placed.into_iter().map(|item| item.area).collect();
    }
    let full_w = mw.saturating_mul(95) / 100;
    let full_h = mh.saturating_mul(90) / 100;
    let strip_h = mh / 3;

    let mut by_pid: HashMap<u32, Vec<usize>> = HashMap::new();
    for (index, item) in placed.iter().enumerate() {
        by_pid.entry(item.pid).or_default().push(index);
    }

    // For each PID whose full-width windows together cover the monitor in full
    // screen (and include a toolbar strip or overlap), record the merged area
    // at its frontmost index and drop the remaining pieces.
    let mut merged: HashMap<usize, Area> = HashMap::new();
    let mut dropped = vec![false; placed.len()];

    for indices in by_pid.values() {
        if indices.len() < 2 {
            continue;
        }
        let full_width: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&i| placed[i].area.width >= full_w)
            .collect();
        if full_width.len() < 2 {
            continue;
        }
        let mut min_x = u32::MAX;
        let mut min_y = u32::MAX;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        let mut sum_h = 0u64;
        let mut has_strip = false;
        for &i in &full_width {
            let a = &placed[i].area;
            min_x = min_x.min(a.x);
            min_y = min_y.min(a.y);
            max_x = max_x.max(a.x.saturating_add(a.width));
            max_y = max_y.max(a.y.saturating_add(a.height));
            sum_h += u64::from(a.height);
            if a.height <= strip_h {
                has_strip = true;
            }
        }
        let uw = max_x.saturating_sub(min_x);
        let uh = max_y.saturating_sub(min_y);
        let overlaps = sum_h > u64::from(uh);
        if uw < full_w || uh < full_h || (!has_strip && !overlaps) {
            continue;
        }

        // Also absorb any smaller same-PID overlay/toolbar window completely
        // inside the full-screen union (e.g. a floating titlebar or find bar).
        let group: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&i| {
                let a = &placed[i].area;
                a.width >= full_w
                    || (a.x >= min_x
                        && a.y >= min_y
                        && a.x.saturating_add(a.width) <= max_x
                        && a.y.saturating_add(a.height) <= max_y)
            })
            .collect();
        let Some(&lead) = group.iter().min() else {
            continue;
        };
        // Prefer the longest non-empty title (content window over blank bar).
        let title = group
            .iter()
            .map(|&i| placed[i].area.title.as_str())
            .max_by_key(|t| t.len())
            .unwrap_or_default()
            .to_owned();
        let app = group
            .iter()
            .map(|&i| placed[i].area.app.as_str())
            .find(|a| !a.is_empty())
            .unwrap_or_default()
            .to_owned();
        merged.insert(
            lead,
            Area {
                title,
                app,
                x: min_x,
                y: min_y,
                width: uw,
                height: uh,
            },
        );
        for &i in &group {
            if i != lead {
                dropped[i] = true;
            }
        }
    }

    placed
        .into_iter()
        .enumerate()
        .filter_map(|(i, item)| {
            if dropped[i] {
                None
            } else {
                Some(merged.remove(&i).unwrap_or(item.area))
            }
        })
        .collect()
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

    fn placed(
        pid: u32,
        app: &str,
        title: &str,
        (x, y, width, height): (u32, u32, u32, u32),
    ) -> Placed {
        Placed {
            pid,
            area: Area {
                title: title.to_owned(),
                app: app.to_owned(),
                x,
                y,
                width,
                height,
            },
        }
    }

    #[test]
    fn fullscreen_chrome_split_into_three_merges_into_one() {
        let windows = vec![
            placed(100, "Google Chrome", "", (0, 0, 2880, 76)),
            placed(100, "Google Chrome", "", (0, 76, 2880, 84)),
            placed(
                100,
                "Google Chrome",
                "Example - Google Chrome",
                (0, 160, 2880, 1640),
            ),
        ];
        assert_eq!(
            coalesce_fullscreen_windows(windows, (2880, 1800)),
            vec![Area {
                title: "Example - Google Chrome".to_owned(),
                app: "Google Chrome".to_owned(),
                x: 0,
                y: 0,
                width: 2880,
                height: 1800,
            }]
        );
    }

    #[test]
    fn side_by_side_windows_of_the_same_app_stay_separate() {
        let windows = vec![
            placed(100, "Google Chrome", "Left", (0, 0, 1440, 1800)),
            placed(100, "Google Chrome", "Right", (1440, 0, 1440, 1800)),
        ];
        let merged = coalesce_fullscreen_windows(windows, (2880, 1800));
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].title, "Left");
        assert_eq!(merged[1].title, "Right");
    }

    #[test]
    fn floating_pin_stays_above_merged_fullscreen_chrome() {
        let windows = vec![
            placed(42, "picos", "pin.png", (100, 100, 400, 300)),
            placed(100, "Google Chrome", "", (0, 0, 2880, 120)),
            placed(
                100,
                "Google Chrome",
                "Docs - Google Chrome",
                (0, 0, 2880, 1800),
            ),
        ];
        let merged = coalesce_fullscreen_windows(windows, (2880, 1800));
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].app, "picos");
        assert_eq!(merged[1].title, "Docs - Google Chrome");
        assert_eq!(
            (merged[1].x, merged[1].y, merged[1].width, merged[1].height),
            (0, 0, 2880, 1800)
        );
    }
}
