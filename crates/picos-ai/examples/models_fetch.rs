//! Downloads artifacts from the real model mirror into a folder and reports
//! how long it took and which site served it. Outside `cargo test`, as it
//! needs the network:
//!
//! ```text
//! cargo run -p picos-ai --example models_fetch -- <folder> [artifact id ...]
//! ```
//!
//! The ids default to `ocr/pp-ocrv6-small`.

use std::sync::atomic::AtomicBool;
use std::time::Instant;

use picos_ai::models::{PP_OCRV6_SMALL, Store};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let root = args
        .next()
        .ok_or("usage: models_fetch <folder> [artifact id ...]")?;
    let mut ids: Vec<String> = args.collect();
    if ids.is_empty() {
        ids.push(PP_OCRV6_SMALL.to_owned());
    }
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let store = Store::new(&root);
    for id in &ids {
        println!("{id}: {:?}", store.status(id)?);
    }

    let started = Instant::now();
    let tenth = std::sync::Mutex::new(0);
    let report = store.download(
        &ids,
        |progress| {
            let step = (progress.done * 10)
                .checked_div(progress.total)
                .unwrap_or(10);
            let mut shown = tenth.lock().unwrap();
            if step > *shown {
                *shown = step;
                println!("{} of {} bytes", progress.done, progress.total);
            }
        },
        &AtomicBool::new(false),
    )?;
    let seconds = started.elapsed().as_secs_f64();

    for probe in &report.probes {
        match probe.bytes_per_second {
            Some(rate) => println!("probe {}: {:.0} KB/s", probe.site, rate / 1000.0),
            None => println!("probe {}: unusable", probe.site),
        }
    }
    let sites: Vec<String> = report.sites.iter().map(ToString::to_string).collect();
    println!(
        "fetched {} bytes in {seconds:.1} s ({:.1} MB/s) from {}",
        report.fetched,
        report.fetched as f64 / seconds / 1e6,
        sites.join(", then ")
    );
    for id in &ids {
        println!("{id}: {:?}", store.status(id)?);
        for path in store.installed_files(id)? {
            println!("  {}", path.display());
        }
    }
    Ok(())
}
