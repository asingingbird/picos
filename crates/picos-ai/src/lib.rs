//! Models for picos (DESIGN.md §6.8, §6.9): downloading them from the model
//! mirror, loading ONNX Runtime, running OCR, and AI upscale. Nothing here
//! depends on Tauri; the app wires it to commands.
//!
//! - [`models`]: the mirror's catalog, downloads with resume and SHA-256
//!   checks, and the installed files on disk.
//! - [`runtime`]: ONNX Runtime, loaded once from the downloaded library.
//! - [`ocr`]: PP-OCRv6 text recognition, with buddy's pipeline as the
//!   reference.
//! - [`upscale`]: Real-ESRGAN 4× (and 2×) upscaling in overlapping tiles.

pub mod models;
pub mod ocr;
pub mod runtime;
pub mod upscale;
