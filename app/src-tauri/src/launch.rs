//! Startup environment variables picos needs before any library reads them
//! (DESIGN.md §8.1, §8.3). On Unix, setting an env var in the running process
//! (`std::env::set_var`) is `unsafe` in Rust 2024 and the workspace forbids
//! `unsafe`, so when one is missing picos replaces itself (`exec`, the same
//! process) with a copy started with it set. On Windows, `picos-oscodec` sets
//! `ORT_DISABLE_TELEMETRY=1` at the start of `main` before spawning threads.
//! A variable already set, by the user or `Info.plist`, is left as it is.

#[cfg(unix)]
use std::os::unix::process::CommandExt;
#[cfg(target_os = "linux")]
use std::path::Path;
#[cfg(unix)]
use std::process::Command;

/// What picos sets on Linux, and to what. `nvidia`: whether NVIDIA's driver is
/// loaded.
#[cfg(any(target_os = "linux", test))]
fn wanted_linux(nvidia: bool) -> Vec<(&'static str, &'static str)> {
    let mut wanted = vec![
        // Microsoft's ONNX Runtime builds send telemetry even with
        // `with_telemetry(false)`; only this stops them (§8.3).
        ("ORT_DISABLE_TELEMETRY", "1"),
        // glibc gives each thread that allocates an arena of its own and
        // keeps what decoding freed in them: picos held about 1 GB after
        // browsing a folder, 250 MB with two arenas (§8.1).
        ("MALLOC_ARENA_MAX", "2"),
        // glibc also raises the size from which a block gets memory of its
        // own each time such a block is freed, so after the first decodes
        // their buffers stay in the heap when freed. At glibc's starting
        // size, held fixed, each goes back to the system: half of what
        // picos kept with one image open.
        ("MALLOC_MMAP_THRESHOLD_", "131072"),
    ];
    if nvidia {
        // With NVIDIA's driver WebKitGTK's DMABUF renderer drew zoom and
        // pan at about 31 fps and took three times as long to start;
        // without it they ran at 62 fps (§8.1, R1 in §12).
        wanted.push(("WEBKIT_DISABLE_DMABUF_RENDERER", "1"));
    }
    wanted
}

/// What picos sets on macOS when started from a shell rather than Finder/Dock
/// (`Info.plist`'s `LSEnvironment` already sets both for GUI launches).
#[cfg(any(target_os = "macos", test))]
fn wanted_macos() -> Vec<(&'static str, &'static str)> {
    vec![("ORT_DISABLE_TELEMETRY", "1"), ("MallocLargeCache", "0")]
}

/// The variables of `wanted` that `is_set` says the environment lacks.
#[cfg(any(unix, test))]
fn missing(
    wanted: Vec<(&'static str, &'static str)>,
    is_set: impl Fn(&str) -> bool,
) -> Vec<(&'static str, &'static str)> {
    wanted
        .into_iter()
        .filter(|(name, _)| !is_set(name))
        .collect()
}

/// Ensures required startup environment variables are set before any library
/// reads them or any worker thread starts.
pub fn ensure() {
    #[cfg(target_os = "linux")]
    {
        let nvidia = Path::new("/proc/driver/nvidia/version").exists();
        reexec_with_missing(wanted_linux(nvidia));
    }
    #[cfg(target_os = "macos")]
    {
        reexec_with_missing(wanted_macos());
    }
    #[cfg(windows)]
    {
        picos_oscodec::ensure_ort_telemetry_disabled();
    }
}

#[cfg(unix)]
fn reexec_with_missing(wanted: Vec<(&'static str, &'static str)>) {
    let missing = missing(wanted, |name| std::env::var_os(name).is_some());
    if missing.is_empty() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut args = std::env::args_os();
    let mut command = Command::new(exe);
    if let Some(name) = args.next() {
        command.arg0(name);
    }
    // Returns only when the new start failed.
    let _ = command.args(args).envs(missing).exec();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_variables_not_set_are_added() {
        let set = ["MALLOC_ARENA_MAX", "MALLOC_MMAP_THRESHOLD_"];
        assert_eq!(
            missing(wanted_linux(true), |name| set.contains(&name)),
            [
                ("ORT_DISABLE_TELEMETRY", "1"),
                ("WEBKIT_DISABLE_DMABUF_RENDERER", "1"),
            ]
        );
        // A second start finds them all and goes on.
        assert!(missing(wanted_linux(true), |_| true).is_empty());
    }

    #[test]
    fn macos_sets_telemetry_and_malloc_guard() {
        assert_eq!(
            missing(wanted_macos(), |_| false),
            [("ORT_DISABLE_TELEMETRY", "1"), ("MallocLargeCache", "0")]
        );
        assert!(missing(wanted_macos(), |_| true).is_empty());
    }

    #[test]
    fn webkit_keeps_its_dmabuf_renderer_without_nvidia() {
        assert!(
            !wanted_linux(false)
                .iter()
                .any(|(name, _)| *name == "WEBKIT_DISABLE_DMABUF_RENDERER")
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_ensure_sets_ort_disable_telemetry() {
        ensure();
        assert!(std::env::var_os("ORT_DISABLE_TELEMETRY").is_some());
    }
}
