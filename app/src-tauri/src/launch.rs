//! Linux: environment variables picos needs before any library reads them
//! (DESIGN.md §8.1, §8.3). Only a new start can give them: setting one in
//! the running process (`std::env::set_var`) is `unsafe` in Rust 2024,
//! since another thread may read the environment at the same time, and the
//! workspace forbids `unsafe`. So when one is missing, picos replaces
//! itself (`exec`, the same process) with a copy started with it set. A
//! variable already set, by the user too, is left as it is.

use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

/// What picos sets, and to what. `nvidia`: whether NVIDIA's driver is
/// loaded.
fn wanted(nvidia: bool) -> Vec<(&'static str, &'static str)> {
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

/// The variables of `wanted` that `is_set` says the environment lacks.
fn missing(
    wanted: Vec<(&'static str, &'static str)>,
    is_set: impl Fn(&str) -> bool,
) -> Vec<(&'static str, &'static str)> {
    wanted
        .into_iter()
        .filter(|(name, _)| !is_set(name))
        .collect()
}

/// Starts picos again in this process with the variables it lacks, or
/// returns when none is missing or the new start fails, in which case
/// picos runs without them.
pub fn ensure() {
    let nvidia = Path::new("/proc/driver/nvidia/version").exists();
    let missing = missing(wanted(nvidia), |name| std::env::var_os(name).is_some());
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
            missing(wanted(true), |name| set.contains(&name)),
            [
                ("ORT_DISABLE_TELEMETRY", "1"),
                ("WEBKIT_DISABLE_DMABUF_RENDERER", "1"),
            ]
        );
        // A second start finds them all and goes on.
        assert!(missing(wanted(true), |_| true).is_empty());
    }

    #[test]
    fn webkit_keeps_its_dmabuf_renderer_without_nvidia() {
        assert!(
            !wanted(false)
                .iter()
                .any(|(name, _)| *name == "WEBKIT_DISABLE_DMABUF_RENDERER")
        );
    }
}
