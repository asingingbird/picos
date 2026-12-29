//! macOS system Photos picker (`PHPickerViewController`), loaded dynamically
//! at run time on macOS 13+ so binaries keep launching on macOS 11 and 12.

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::{Path, PathBuf};

type Callback = extern "C" fn(
    context: *mut c_void,
    paths: *const *const c_char,
    count: usize,
    error_utf8: *const c_char,
);

unsafe extern "C" {
    fn picos_photos_picker_available() -> bool;
    fn picos_photos_picker_show(
        parent_window_addr: usize,
        dest_dir_utf8: *const c_char,
        callback: Callback,
        context: *mut c_void,
    ) -> bool;
}

type Done = Box<dyn FnOnce(Result<Vec<PathBuf>, String>) + Send>;

extern "C" fn trampoline(
    context: *mut c_void,
    paths: *const *const c_char,
    count: usize,
    error_utf8: *const c_char,
) {
    // SAFETY: `context` was created by `Box::into_raw(Box::new(done))` in `show`,
    // and the Objective-C side invokes `trampoline` at most once (and only when
    // `picos_photos_picker_show` returned `true`).
    let done = unsafe { *Box::from_raw(context.cast::<Done>()) };
    let result = if !error_utf8.is_null() {
        // SAFETY: The Objective-C side passes a valid NUL-terminated UTF-8 string
        // for the duration of this callback.
        let message = unsafe { CStr::from_ptr(error_utf8) }
            .to_string_lossy()
            .into_owned();
        Err(message)
    } else if paths.is_null() || count == 0 {
        Ok(Vec::new())
    } else {
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            // SAFETY: `paths` points to `count` valid pointers for the duration
            // of this callback, each a NUL-terminated UTF-8 string.
            let ptr = unsafe { *paths.add(i) };
            if !ptr.is_null() {
                // SAFETY: Non-null entry points to a NUL-terminated UTF-8 path string.
                let path = unsafe { CStr::from_ptr(ptr) }.to_string_lossy();
                out.push(PathBuf::from(path.as_ref()));
            }
        }
        Ok(out)
    };
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| done(result)));
}

/// Whether the system Photos picker is available on this macOS version.
pub fn available() -> bool {
    // SAFETY: Pure query with no pointer arguments; uses `dispatch_once` internally.
    unsafe { picos_photos_picker_available() }
}

/// Presents the system Photos picker as a sheet on the `NSWindow` at
/// `parent_window_addr`, copying selected items into `dest_dir`.
///
/// Must be called on the AppKit main thread. Returns `true` if the sheet was
/// presented (in which case `on_done` will be called once), or `false` if it
/// could not be shown (`on_done` is dropped without being called).
pub fn show(
    parent_window_addr: usize,
    dest_dir: &Path,
    on_done: impl FnOnce(Result<Vec<PathBuf>, String>) + Send + 'static,
) -> bool {
    let Some(dest_str) = dest_dir.to_str() else {
        return false;
    };
    let Ok(c_dest) = CString::new(dest_str) else {
        return false;
    };
    let boxed: Done = Box::new(on_done);
    let context = Box::into_raw(Box::new(boxed)).cast::<c_void>();
    // SAFETY: Caller guarantees main-thread execution; `c_dest` is a valid
    // NUL-terminated UTF-8 string for the duration of the call (ObjC copies it
    // before returning); `context` ownership transfers to `trampoline` only
    // when this function returns `true`.
    let started = unsafe {
        picos_photos_picker_show(parent_window_addr, c_dest.as_ptr(), trampoline, context)
    };
    if !started {
        // SAFETY: `picos_photos_picker_show` returned `false`, so it did not
        // store or invoke `context`; reclaim and drop it here.
        unsafe { drop(Box::from_raw(context.cast::<Done>())) };
    }
    started
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn available_does_not_panic() {
        let _ = available();
    }
}
