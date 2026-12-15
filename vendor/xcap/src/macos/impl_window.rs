use std::ffi::c_void;

use image::RgbaImage;
use objc2_app_kit::NSWorkspace;
use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFNumber, CFNumberType, CFRetained, CFString, CFType, CGPoint, CGRect,
};
use objc2_core_graphics::{
    CGDisplayBounds, CGMainDisplayID, CGPreflightScreenCaptureAccess, CGRectContainsPoint,
    CGRectIntersectsRect, CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo,
    CGWindowListOption,
};
use objc2_foundation::{NSNumber, NSString};

use crate::{XCapError, error::XCapResult};

use super::{capture::capture, impl_monitor::ImplMonitor};

#[derive(Debug, Clone)]
struct WindowSnapshot {
    pid: Option<u32>,
    app_name: Option<String>,
    title: Option<String>,
    rect: Option<CGRect>,
    z: i32,
    layer: Option<i32>,
    is_on_screen: Option<bool>,
}

#[derive(Debug, Clone)]
pub(crate) struct ImplWindow {
    pub window_id: u32,
    snapshot: Option<WindowSnapshot>,
}

unsafe impl Send for ImplWindow {}

fn get_cf_dictionary_get_value<'a>(
    cf_dictionary: &'a CFDictionary,
    key: &str,
) -> XCapResult<&'a CFType> {
    unsafe {
        let cf_dictionary_key = CFString::from_str(key);
        let cf_dictionary_key_ref = cf_dictionary_key.as_ref() as *const CFString;

        let value = cf_dictionary.value(cf_dictionary_key_ref.cast());

        if value.is_null() {
            return Err(XCapError::new(format!(
                "Get CFDictionary {} value failed",
                key
            )));
        }

        Ok(&*(value as *const CFType))
    }
}

fn get_cf_number_i32_value(cf_dictionary: &CFDictionary, key: &str) -> XCapResult<i32> {
    let cf_number = get_cf_dictionary_get_value(cf_dictionary, key)?
        .downcast_ref::<CFNumber>()
        .ok_or_else(|| XCapError::new(format!("{} is not a CFNumber", key)))?;

    let mut value: i32 = 0;
    let is_success =
        unsafe { cf_number.value(CFNumberType::IntType, &mut value as *mut _ as *mut c_void) };

    if !is_success {
        return Err(XCapError::new(format!(
            "Get {} CFNumberGetValue failed",
            key
        )));
    }

    Ok(value)
}

fn get_cf_string_value(cf_dictionary: &CFDictionary, key: &str) -> XCapResult<String> {
    let cf_string = get_cf_dictionary_get_value(cf_dictionary, key)?
        .downcast_ref::<CFString>()
        .ok_or_else(|| XCapError::new(format!("{} is not a CFString", key)))?;
    Ok(cf_string.to_string())
}

fn get_cf_bool_value(cf_dictionary: &CFDictionary, key: &str) -> XCapResult<bool> {
    let cf_bool = get_cf_dictionary_get_value(cf_dictionary, key)?
        .downcast_ref::<CFBoolean>()
        .ok_or_else(|| XCapError::new(format!("{} is not a CFBoolean", key)))?;
    Ok(cf_bool.value())
}

fn get_window_cg_rect(window_cf_dictionary: &CFDictionary) -> XCapResult<CGRect> {
    let window_bounds = get_cf_dictionary_get_value(window_cf_dictionary, "kCGWindowBounds")?
        .downcast_ref::<CFDictionary>()
        .ok_or_else(|| XCapError::new("kCGWindowBounds is not a CFDictionary"))?;

    let mut cg_rect = CGRect::default();
    let is_success =
        unsafe { CGRectMakeWithDictionaryRepresentation(Some(window_bounds), &mut cg_rect) };

    if !is_success {
        return Err(XCapError::new(
            "CGRectMakeWithDictionaryRepresentation failed",
        ));
    }

    Ok(cg_rect)
}

fn cf_array_dict_at<'a>(cf_array: &'a objc2_core_foundation::CFArray, index: isize) -> Option<&'a CFDictionary> {
    let ptr = unsafe { cf_array.value_at_index(index) };
    if ptr.is_null() {
        return None;
    }
    unsafe { &*(ptr as *const CFType) }.downcast_ref::<CFDictionary>()
}

fn get_window_id(window_cf_dictionary: &CFDictionary) -> XCapResult<u32> {
    let window_name = get_cf_string_value(window_cf_dictionary, "kCGWindowName")?;

    let window_owner_name = get_cf_string_value(window_cf_dictionary, "kCGWindowOwnerName")?;

    if window_name.eq("StatusIndicator") && window_owner_name.eq("Window Server") {
        return Err(XCapError::new("Window is StatusIndicator"));
    }

    let window_sharing_state =
        get_cf_number_i32_value(window_cf_dictionary, "kCGWindowSharingState")?;

    if window_sharing_state == 0 {
        return Err(XCapError::new("Window sharing state is 0"));
    }

    let window_id = get_cf_number_i32_value(window_cf_dictionary, "kCGWindowNumber")?;

    Ok(window_id as u32)
}

pub fn get_window_cf_dictionary(window_id: u32) -> XCapResult<CFRetained<CFDictionary>> {
    // CGWindowListCopyWindowInfo 返回窗口顺序为从顶层到最底层
    // 即在前面的窗口在数组前面
    let cf_array = match CGWindowListCopyWindowInfo(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
        0,
    ) {
        Some(cf_array) => cf_array,
        None => return Err(XCapError::new("Get window info failed")),
    };

    let windows_count = cf_array.count();

    for i in 0..windows_count {
        let Some(window_cf_dictionary) = cf_array_dict_at(&cf_array, i) else {
            continue;
        };

        let current_window_id = match get_window_id(window_cf_dictionary) {
            Ok(val) => val,
            Err(_) => continue,
        };

        if current_window_id == window_id {
            let copied = CFDictionary::new_copy(None, Some(window_cf_dictionary))
                .ok_or_else(|| XCapError::new("CFDictionary::new_copy failed"))?;
            return Ok(copied);
        }
    }

    Err(XCapError::new("Window not found"))
}

impl ImplWindow {
    pub fn new(window_id: u32) -> ImplWindow {
        ImplWindow {
            window_id,
            snapshot: None,
        }
    }

    pub fn all() -> XCapResult<Vec<ImplWindow>> {
        if !CGPreflightScreenCaptureAccess() {
            log::warn!(
                "Screen Recording permission not granted. \
                 Grant access in System Settings > Privacy & Security > Screen Recording"
            );
        }

        let mut impl_window = Vec::new();

        // CGWindowListCopyWindowInfo 返回窗口顺序为从顶层到最底层
        // 即在前面的窗口在数组前面
        let cf_array = match CGWindowListCopyWindowInfo(
            CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
            0,
        ) {
            Some(cf_array) => cf_array,
            None => return Ok(impl_window),
        };

        let windows_count = cf_array.count();

        for i in 0..windows_count {
            let Some(window_cf_dictionary) = cf_array_dict_at(&cf_array, i) else {
                continue;
            };

            let window_id = match get_window_id(window_cf_dictionary) {
                Ok(window_id) => window_id,
                Err(_) => continue,
            };

            let snapshot = WindowSnapshot {
                pid: get_cf_number_i32_value(window_cf_dictionary, "kCGWindowOwnerPID")
                    .ok()
                    .map(|v| v as u32),
                app_name: get_cf_string_value(window_cf_dictionary, "kCGWindowOwnerName").ok(),
                title: get_cf_string_value(window_cf_dictionary, "kCGWindowName").ok(),
                rect: get_window_cg_rect(window_cf_dictionary).ok(),
                z: (windows_count - 1 - i) as i32,
                layer: get_cf_number_i32_value(window_cf_dictionary, "kCGWindowLayer").ok(),
                is_on_screen: get_cf_bool_value(window_cf_dictionary, "kCGWindowIsOnscreen").ok(),
            };

            impl_window.push(ImplWindow {
                window_id,
                snapshot: Some(snapshot),
            });
        }

        Ok(impl_window)
    }
}

impl ImplWindow {
    pub fn id(&self) -> XCapResult<u32> {
        Ok(self.window_id)
    }

    pub fn pid(&self) -> XCapResult<u32> {
        if let Some(pid) = self.snapshot.as_ref().and_then(|s| s.pid) {
            return Ok(pid);
        }
        let window_cf_dictionary = get_window_cf_dictionary(self.window_id)?;

        let pid = get_cf_number_i32_value(window_cf_dictionary.as_ref(), "kCGWindowOwnerPID")?;

        Ok(pid as u32)
    }

    pub fn app_name(&self) -> XCapResult<String> {
        if let Some(app_name) = self.snapshot.as_ref().and_then(|s| s.app_name.as_ref()) {
            return Ok(app_name.clone());
        }
        let window_cf_dictionary = get_window_cf_dictionary(self.window_id)?;

        get_cf_string_value(window_cf_dictionary.as_ref(), "kCGWindowOwnerName")
    }

    pub fn title(&self) -> XCapResult<String> {
        if let Some(title) = self.snapshot.as_ref().and_then(|s| s.title.as_ref()) {
            return Ok(title.clone());
        }
        let window_cf_dictionary = get_window_cf_dictionary(self.window_id)?;

        get_cf_string_value(window_cf_dictionary.as_ref(), "kCGWindowName")
    }

    fn rect(&self) -> XCapResult<CGRect> {
        if let Some(rect) = self.snapshot.as_ref().and_then(|s| s.rect) {
            return Ok(rect);
        }
        let window_cf_dictionary = get_window_cf_dictionary(self.window_id)?;
        get_window_cg_rect(window_cf_dictionary.as_ref())
    }

    pub fn current_monitor(&self) -> XCapResult<ImplMonitor> {
        let cg_rect = self.rect()?;

        // 获取窗口中心点的坐标
        let window_center_x = cg_rect.origin.x + cg_rect.size.width / 2.0;
        let window_center_y = cg_rect.origin.y + cg_rect.size.height / 2.0;
        let cg_point = CGPoint {
            x: window_center_x,
            y: window_center_y,
        };

        let impl_monitors = ImplMonitor::all()?;
        let primary_monitor = ImplMonitor::new(CGMainDisplayID());

        let impl_monitor = impl_monitors
            .iter()
            .find(|impl_monitor| {
                let display_bounds = CGDisplayBounds(impl_monitor.cg_direct_display_id);
                CGRectContainsPoint(display_bounds, cg_point)
                    || CGRectIntersectsRect(display_bounds, cg_rect)
            })
            .unwrap_or(&primary_monitor);

        Ok(impl_monitor.to_owned())
    }

    pub fn x(&self) -> XCapResult<i32> {
        Ok(self.rect()?.origin.x as i32)
    }

    pub fn y(&self) -> XCapResult<i32> {
        Ok(self.rect()?.origin.y as i32)
    }

    pub fn z(&self) -> XCapResult<i32> {
        if let Some(snapshot) = &self.snapshot {
            return Ok(snapshot.z);
        }
        // CGWindowListCopyWindowInfo 返回窗口顺序为从顶层到最底层
        // 即在前面的窗口在数组前面
        let cf_array = match CGWindowListCopyWindowInfo(
            CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
            0,
        ) {
            Some(cf_array) => cf_array,
            None => return Err(XCapError::new("Get window list failed")),
        };

        let windows_count = cf_array.count();
        let mut z = windows_count as i32;

        for i in 0..windows_count {
            z -= 1;
            let Some(window_cf_dictionary) = cf_array_dict_at(&cf_array, i) else {
                continue;
            };

            let window_id = match get_window_id(window_cf_dictionary) {
                Ok(window_id) => window_id,
                Err(_) => continue,
            };

            if window_id == self.window_id {
                break;
            }
        }

        Ok(z)
    }

    // picos: the window's level, which tells apps' windows (0) from the menu
    // bar, the Dock, and the system's other windows (PICOS.md).
    pub fn layer(&self) -> XCapResult<i32> {
        if let Some(layer) = self.snapshot.as_ref().and_then(|s| s.layer) {
            return Ok(layer);
        }
        let window_cf_dictionary = get_window_cf_dictionary(self.window_id)?;

        get_cf_number_i32_value(window_cf_dictionary.as_ref(), "kCGWindowLayer")
    }

    pub fn width(&self) -> XCapResult<u32> {
        Ok(self.rect()?.size.width as u32)
    }

    pub fn height(&self) -> XCapResult<u32> {
        Ok(self.rect()?.size.height as u32)
    }

    pub fn is_minimized(&self) -> XCapResult<bool> {
        let is_on_screen = match self.snapshot.as_ref().and_then(|s| s.is_on_screen) {
            Some(value) => value,
            None => {
                let window_cf_dictionary = get_window_cf_dictionary(self.window_id)?;
                get_cf_bool_value(window_cf_dictionary.as_ref(), "kCGWindowIsOnscreen")?
            }
        };
        let is_maximized = self.is_maximized()?;

        Ok(!is_on_screen && !is_maximized)
    }

    pub fn is_maximized(&self) -> XCapResult<bool> {
        let cg_rect = self.rect()?;
        let impl_monitor = self.current_monitor()?;
        let impl_monitor_width = impl_monitor.width()?;
        let impl_monitor_height = impl_monitor.height()?;

        let is_maximized = {
            cg_rect.size.width as u32 >= impl_monitor_width
                && cg_rect.size.height as u32 >= impl_monitor_height
        };

        Ok(is_maximized)
    }

    // picos: see PICOS.md; activeApplication is deprecated from macOS 14.
    #[allow(deprecated)]
    pub fn is_focused(&self) -> XCapResult<bool> {
        let pid_key = NSString::from_str("NSApplicationProcessIdentifier");

        let workspace = NSWorkspace::sharedWorkspace();

        // activeApplication is deprecated, but the alternative, frontmostApplication,
        // returns the application in focus when the process started while activeApplication
        // returns a `NSDictionary` of application currently in focus, in real-time
        let active_app_dictionary = workspace.activeApplication();

        let active_app_pid = active_app_dictionary
            .and_then(|dict| dict.valueForKey(&pid_key))
            .and_then(|pid| pid.downcast::<NSNumber>().ok())
            .map(|pid| pid.intValue() as u32);

        if active_app_pid == self.pid().ok() {
            return Ok(true);
        }

        Ok(false)
    }

    pub fn capture_image(&self) -> XCapResult<RgbaImage> {
        let window_cf_dictionary = get_window_cf_dictionary(self.window_id)?;

        let cg_rect = get_window_cg_rect(window_cf_dictionary.as_ref())?;

        capture(
            cg_rect,
            CGWindowListOption::OptionIncludingWindow,
            self.window_id,
        )
    }
}
