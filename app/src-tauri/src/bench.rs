//! Measurement mode for the P0 stack test (docs/perf/p0.md).
//!
//! Set `PICOS_BENCH_DIR` to a folder of images (see the `bench_fixtures`
//! example in `picos-core`). picos then opens the folder, the UI runs the
//! measurements, the report is written to `PICOS_BENCH_OUT` (default
//! `bench-results/p0-{os}.json`), and the app exits. Without the variable,
//! nothing here runs.

use std::path::PathBuf;
use std::time::Instant;

use serde::Serialize;
use tauri::{AppHandle, Runtime, State};

pub struct Bench {
    started: Instant,
    config: Option<Config>,
}

struct Config {
    dir: String,
    out: PathBuf,
    hold_ms: u64,
    idle: bool,
}

impl Bench {
    pub fn from_env(started: Instant) -> Self {
        let config = std::env::var("PICOS_BENCH_DIR").ok().map(|dir| Config {
            dir,
            out: std::env::var_os("PICOS_BENCH_OUT").map_or_else(
                || PathBuf::from(format!("bench-results/p0-{}.json", std::env::consts::OS)),
                PathBuf::from,
            ),
            hold_ms: std::env::var("PICOS_BENCH_HOLD_MS")
                .ok()
                .and_then(|value| value.parse().ok())
                .unwrap_or(0),
            idle: std::env::var_os("PICOS_BENCH_IDLE").is_some(),
        });
        Self { started, config }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchStart {
    dir: String,
    /// Time from process start until the UI asked for this, in milliseconds.
    uptime_ms: f64,
    /// How long to keep the last image on screen before exiting, so an
    /// external tool can sample memory.
    hold_ms: u64,
    /// Only open the first image and hold, for an idle memory reading
    /// (`PICOS_BENCH_IDLE`).
    idle: bool,
}

/// Returns the measurement settings, or `None` in normal use.
#[tauri::command]
pub fn bench_config(bench: State<'_, Bench>) -> Option<BenchStart> {
    bench.config.as_ref().map(|config| BenchStart {
        dir: config.dir.clone(),
        uptime_ms: bench.started.elapsed().as_secs_f64() * 1000.0,
        hold_ms: config.hold_ms,
        idle: config.idle,
    })
}

/// Writes the UI's measurements with build details, then exits.
#[tauri::command]
pub fn bench_report<R: Runtime>(
    report: serde_json::Value,
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<(), String> {
    let Some(config) = &bench.config else {
        return Err("measurement mode is off".into());
    };
    let document = serde_json::json!({
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "version": env!("CARGO_PKG_VERSION"),
        "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        "report": report,
    });
    if let Some(parent) = config.out.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let text = serde_json::to_string_pretty(&document).map_err(|error| error.to_string())?;
    std::fs::write(&config.out, text).map_err(|error| error.to_string())?;
    app.exit(0);
    Ok(())
}
