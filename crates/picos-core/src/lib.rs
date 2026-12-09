//! Platform-neutral image operations for picos.
//!
//! This crate knows nothing about windows, IPC, or the user interface. It
//! reads files and returns pixels, metadata, and encoded bytes, so it can be
//! tested on its own and reused by any front end.

pub mod adjust;
mod animation;
pub mod annotate;
mod avif;
pub mod batch;
pub mod color;
pub mod edit;
mod error;
pub mod export;
pub mod folder;
pub mod format;
mod heif;
mod hevc;
mod icc;
mod jxl;
pub mod metadata;
pub mod pdf;
pub mod probe;
pub mod qr;
mod raw;
pub mod render;
pub mod scrub;
pub mod stitch;
pub mod tiles;
pub mod watermark;

pub use error::{Error, Result};
pub use format::{ImageFormat, RawFormat};
/// What the user can install to open HEIC files (DESIGN.md §6.1).
pub use picos_oscodec::Hint as CodecHint;
pub use probe::{ImageInfo, probe_file};
