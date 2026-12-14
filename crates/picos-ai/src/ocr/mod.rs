//! OCR (DESIGN.md §6.9): PP-OCRv6 small, detection then recognition, with
//! buddy's verified pipeline as the reference.
//!
//! [`OcrEngine::recognize`] takes a picture decoded upright and returns its
//! lines with their text, confidence and corners, in reading order and
//! grouped into blocks:
//!
//! 1. The picture is flattened to 8-bit RGB, transparency over a background
//!    its ink stands out on ([`raster`]).
//! 2. Detection runs at most 960 px a side; a picture more than twice as
//!    long as wide is detected in overlapping strips at its own scale. The
//!    probability map becomes line boxes, level rows or rectangles along a
//!    line's own axis ([`postprocess`], [`geometry`]).
//! 3. Boxes the detector joined are cut apart at column gutters, and on a
//!    picture shrunk more than 3× small lines are cut at empty rows, reached
//!    along their ink, and detected again at full resolution ([`gutters`]).
//! 4. Each line is cropped with padding (tilted lines along their axis,
//!    short vertical labels down their height), read at 48 px high by greedy
//!    CTC decoding, and read again turned 180° or by the Korean recognizer
//!    when unsure ([`geometry::read_best_way`]).
//! 5. The layout model's blocks, or geometric cuts where it found none,
//!    are ordered by their empty bands, split into paragraph flows and list
//!    items by line spacing, ink, background, dividers and list markers
//!    ([`layout`], [`order`], [`ink`], [`rules`], [`chains`]).

mod chains;
mod engine;
mod geometry;
mod gutters;
mod ink;
mod layout;
mod order;
mod postprocess;
mod raster;
mod rules;

use std::path::PathBuf;
use std::time::Duration;

use serde::Serialize;

pub use engine::{OcrEngine, default_threads};

/// The model files OCR reads: the detector, the recognizer and its
/// dictionary, and the optional Korean recognizer with its dictionary and
/// layout model. The model store installs them under the mirror's names
/// (`ppocrv6_det.onnx`, `ppocrv6_rec.onnx`, `ppocrv6_dict.txt`,
/// `korean_rec.onnx`, `korean_dict.txt`, `layout_cdla.onnx`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OcrModels {
    pub det: PathBuf,
    pub rec: PathBuf,
    pub dict: PathBuf,
    pub korean_rec: Option<PathBuf>,
    pub korean_dict: Option<PathBuf>,
    pub layout: Option<PathBuf>,
}

/// How the engine runs its sessions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OcrOptions {
    /// The threads one model run may use; 0 for [`default_threads`].
    pub threads: usize,
}

/// Why OCR failed.
#[derive(Debug, thiserror::Error)]
pub enum OcrError {
    /// [`crate::runtime::load`] has not succeeded yet.
    #[error("ONNX Runtime is not loaded")]
    RuntimeNotLoaded,
    /// A dictionary could not be read.
    #[error("could not read the OCR dictionary {}: {source}", path.display())]
    Dictionary {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// A model could not be loaded.
    #[error("could not load the OCR model {}: {source}", path.display())]
    Model {
        path: PathBuf,
        #[source]
        source: ort::Error,
    },
    /// A model failed while it ran, or gave an output of the wrong shape.
    #[error("OCR inference failed: {0}")]
    Inference(#[source] ort::Error),
    /// The caller set the cancel flag.
    #[error("OCR was cancelled")]
    Cancelled,
}

/// What OCR read in a picture. Lines are in reading order; blocks, in
/// reading order too, hold the indices of their lines in `lines`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrDocument {
    pub width: u32,
    pub height: u32,
    pub lines: Vec<OcrLine>,
    pub blocks: Vec<OcrBlock>,
}

/// One line of text.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrLine {
    pub text: String,
    /// The mean probability of the line's characters, 0 to 1.
    pub confidence: f32,
    /// Its corners in picture pixels, clockwise from the top-left as the line
    /// reads (for a line read upside down, the picture's bottom-right): its
    /// box, level or along a tilted or vertical line's axis, padded a little
    /// around the text (15 % of its height at the ends, 8 % above and 12 %
    /// below), so an outline drawn on it stays off the ink.
    pub corners: [[f32; 2]; 4],
    /// The turn, in degrees clockwise, that reads the line upright: its long
    /// axis, plus 180 when it reads upside down. 0 for a level line, 90 for a
    /// column read top to bottom.
    pub angle: f32,
}

/// Lines that belong together: a layout block, or a column or paragraph cut
/// out by the empty bands around it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrBlock {
    /// Indices into [`OcrDocument::lines`], in reading order.
    pub lines: Vec<usize>,
}

/// How long each stage of one [`OcrEngine::recognize_timed`] took.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OcrTimings {
    /// Flattening and detection, the small-text pass included.
    pub detect: Duration,
    /// Reading every detected line.
    pub recognize: Duration,
    /// The layout model and the reading order.
    pub layout: Duration,
    /// How many detected lines were read.
    pub lines: usize,
}

/// `s` without leading and trailing whitespace, the byte order mark counted
/// as whitespace as buddy's reference does.
pub(crate) fn trim(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}
