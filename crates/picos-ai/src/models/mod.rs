//! The model mirror (DESIGN.md §6.8): what can be downloaded, from where,
//! and what is installed.
//!
//! - [`Catalog`]: every artifact on the mirror, each file with its size,
//!   SHA-256, and a URL pinned to a commit on each ModelScope site.
//! - [`Store`]: the installed artifacts under a root folder (the app passes
//!   `<data dir>/models`), downloads with resume and fallback between the
//!   sites, and deletion.
//!
//! An artifact installs to `<root>/<id>/<version>/<file name>`. A file
//! downloads to `<file name>.part` beside it and is renamed into place only
//! once its size and SHA-256 match the catalog; a `.verified` file written
//! after the last one records the check, so telling what is installed reads
//! sizes and that marker and never hashes again.

mod catalog;
mod mirror;
mod store;

use std::io;

pub use catalog::{
    Artifact, ArtifactFile, Availability, Catalog, Feature, ONNX_RUNTIME, PICODET_LAYOUT,
    PP_OCRV6_SMALL, REALESR_GENERAL_X4V3, REALESRGAN_X4PLUS, Site, Source,
};
pub use store::{DownloadReport, Progress, Status, Store};

/// Why a model operation failed. The app maps each to a message: the
/// network ([`ModelError::Offline`]), a damaged download, the disk, or the
/// user's cancel; the rest are mistakes in picos's own catalog or calls.
#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("there is no model `{id}`")]
    Unknown { id: String },
    #[error("`{id}` is not on the model mirror yet")]
    NotPublished { id: String },
    #[error("`{id}` is not available for this OS and processor")]
    Unsupported { id: String },
    #[error("`{id}` is not installed")]
    NotInstalled { id: String },
    /// Neither site could deliver a file: no connection, a proxy that
    /// refuses, or both sites failing.
    #[error("the model mirror could not be reached: {detail}")]
    Offline { detail: String },
    /// A file arrived whole but with the wrong size or SHA-256. It is
    /// deleted, and the other site is not tried: trying again starts over.
    #[error("the download of `{file}` from {site} was damaged")]
    Damaged { file: String, site: Site },
    #[error("there is not enough disk space for the model")]
    DiskFull,
    #[error("the models folder cannot be written: {0}")]
    NotWritable(#[source] io::Error),
    #[error("the download was cancelled")]
    Cancelled,
    #[error("the models folder could not be read or written: {0}")]
    Io(#[source] io::Error),
}

impl From<io::Error> for ModelError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => ModelError::DiskFull,
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
                ModelError::NotWritable(error)
            }
            _ => ModelError::Io(error),
        }
    }
}
