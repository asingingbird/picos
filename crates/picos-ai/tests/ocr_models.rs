//! OCR with the real models (DESIGN.md §6.9): cases buddy's own tests pin,
//! drawn here with the system's fonts.
//!
//! The models are not in the repository, so every test is ignored by
//! default. Run them with the mirror's OCR files and an ONNX Runtime 1.31
//! library:
//!
//! ```text
//! PICOS_OCR_MODELS=<folder with ppocrv6_det.onnx, ppocrv6_rec.onnx,
//!   ppocrv6_dict.txt, korean_rec.onnx, korean_dict.txt>
//! PICOS_ORT_LIBRARY=<path to onnxruntime.dll / libonnxruntime.so.1.31.0 /
//!   libonnxruntime.1.31.0.dylib>
//! cargo test -p picos-ai --release --test ocr_models -- --ignored
//! ```
//!
//! Text is drawn with Arial, DejaVu Sans or Liberation Sans, whichever the
//! system has, and Chinese and Korean with a CJK font it has (Microsoft
//! YaHei, Noto Sans CJK, PingFang, Malgun Gothic).

use std::path::PathBuf;
use std::sync::LazyLock;
use std::sync::atomic::AtomicBool;

use image::{DynamicImage, RgbImage};
use picos_ai::ocr::{OcrDocument, OcrEngine, OcrError, OcrModels, OcrOptions};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;

const SANS: &str = "Arial, 'DejaVu Sans', 'Liberation Sans', Helvetica, sans-serif";
const CJK: &str = "'Microsoft YaHei', 'Noto Sans CJK SC', 'PingFang SC', 'Malgun Gothic', 'Noto Sans CJK KR', sans-serif";

fn env_path(key: &str) -> PathBuf {
    std::env::var_os(key)
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("set {key}; see this file's header"))
}

/// An engine with the general recognizer only, without the layout model, as
/// buddy's tests make it.
static GENERAL: LazyLock<OcrEngine> = LazyLock::new(|| open_engine(false));

/// [`GENERAL`] with the Korean recognizer too.
static KOREAN: LazyLock<OcrEngine> = LazyLock::new(|| open_engine(true));

fn open_engine(korean: bool) -> OcrEngine {
    picos_ai::runtime::load(&env_path("PICOS_ORT_LIBRARY")).expect("ONNX Runtime loads");
    let dir = env_path("PICOS_OCR_MODELS");
    let models = OcrModels {
        det: dir.join("ppocrv6_det.onnx"),
        rec: dir.join("ppocrv6_rec.onnx"),
        dict: dir.join("ppocrv6_dict.txt"),
        korean_rec: korean.then(|| dir.join("korean_rec.onnx")),
        korean_dict: korean.then(|| dir.join("korean_dict.txt")),
        layout: None,
    };
    OcrEngine::new(&models, &OcrOptions::default()).expect("the models load")
}

fn read(image: &DynamicImage) -> OcrDocument {
    GENERAL
        .recognize(image, &AtomicBool::new(false))
        .expect("OCR runs")
}

fn texts(document: &OcrDocument) -> Vec<&str> {
    document.lines.iter().map(|l| l.text.as_str()).collect()
}

/// Text to draw: its left edge and the top of its line, its size and font.
struct Text<'a> {
    x: f64,
    top: f64,
    size: f64,
    family: &'a str,
    text: &'a str,
}

fn sans(x: f64, top: f64, size: f64, text: &str) -> Text<'_> {
    Text {
        x,
        top,
        size,
        family: SANS,
        text,
    }
}

/// A white `width` × `height` picture with `texts` drawn on it in near-black.
fn draw(width: u32, height: u32, texts: &[Text<'_>]) -> DynamicImage {
    static FONTS: LazyLock<usvg::FontdbResolver> = LazyLock::new(usvg::FontdbResolver::system);
    let fonts: &usvg::FontdbResolver = &FONTS;
    let mut svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='{height}'>\
         <rect width='100%' height='100%' fill='#fff'/>"
    );
    for t in texts {
        let escaped = t
            .text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        // The baseline sits about nine tenths of the size below the line's top.
        svg += &format!(
            "<text x='{}' y='{}' font-size='{}' font-family=\"{}\" fill='#141414'>{escaped}</text>",
            t.x,
            t.top + 0.9 * t.size,
            t.size,
            t.family
        );
    }
    svg += "</svg>";
    let resolvers = usvg::Resolvers {
        font: fonts,
        ..usvg::Resolvers::default()
    };
    let tree =
        usvg::Tree::from_str(&svg, &usvg::Options::default(), &resolvers).expect("the SVG parses");
    let mut pixmap = Pixmap::new(width, height).expect("a picture");
    resvg::render(&tree, Transform::default(), &mut pixmap.as_mut());
    // Opaque everywhere, so premultiplied and straight colours agree.
    let rgb = pixmap
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    DynamicImage::ImageRgb8(RgbImage::from_raw(width, height, rgb).expect("three bytes a pixel"))
}

/// The edits (insertions, deletions, changes) between `a` and `b`.
fn edits(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut next = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            next[j] = (row[j] + 1)
                .min(next[j - 1] + 1)
                .min(row[j - 1] + usize::from(a[i - 1] != b[j - 1]));
        }
        row = next;
    }
    row[b.len()]
}

/// The bounds of a line's corners: left, top, right, bottom.
fn bounds(corners: &[[f32; 2]; 4]) -> [f32; 4] {
    let xs = corners.map(|c| c[0]);
    let ys = corners.map(|c| c[1]);
    let min = |v: [f32; 4]| v.into_iter().fold(f32::INFINITY, f32::min);
    let max = |v: [f32; 4]| v.into_iter().fold(f32::NEG_INFINITY, f32::max);
    [min(xs), min(ys), max(xs), max(ys)]
}

#[test]
#[ignore = "needs the OCR models and ONNX Runtime; see the file's header"]
fn a_short_vertical_label_is_read_down_its_height_as_a_column() {
    // Two characters stacked, as a sign's label: read level, its tall crop
    // is squeezed to 48 px and 出口 reads as one character.
    let page = draw(
        400,
        300,
        &[
            Text {
                x: 120.0,
                top: 60.0,
                size: 40.0,
                family: CJK,
                text: "出",
            },
            Text {
                x: 120.0,
                top: 98.0,
                size: 40.0,
                family: CJK,
                text: "口",
            },
        ],
    );
    let document = read(&page);
    assert_eq!(texts(&document), ["出口"]);
    let line = &document.lines[0];
    assert_eq!(line.angle, 90.0, "a column, read top to bottom");
    // Clockwise from the top-left as it reads: turned a quarter, the first
    // corner is the column's top-right.
    let [left, top, right, _] = bounds(&line.corners);
    assert!(
        (line.corners[0][0] - right).abs() < 1.0 && (line.corners[0][1] - top).abs() < 1.0,
        "{:?}",
        line.corners
    );
    assert!(right - left < 60.0);
}

#[test]
#[ignore = "needs the OCR models and ONNX Runtime; see the file's header"]
fn a_line_turned_90_degrees_keeps_corners_about_as_wide_as_its_text() {
    let page = draw(
        900,
        200,
        &[sans(
            40.0,
            80.0,
            24.0,
            "The museum opens at nine every morning",
        )],
    );
    let turned = page.rotate90();
    let document = read(&turned);
    let line = document
        .lines
        .iter()
        .find(|l| l.text.contains("museum"))
        .expect("the line is read");
    let [left, top, right, bottom] = bounds(&line.corners);
    assert!(bottom - top > 400.0, "the line runs down");
    assert!(right - left < 60.0, "as wide as its 24 px text");
    assert!(
        (line.angle - 90.0).abs() < 1.0,
        "read top to bottom: {}",
        line.angle
    );
}

#[test]
#[ignore = "needs the OCR models and ONNX Runtime; see the file's header"]
fn without_a_layout_model_two_interleaved_columns_are_two_blocks() {
    let mut texts_drawn = Vec::new();
    let labels: Vec<(String, String)> = (0..4)
        .map(|row| {
            (
                format!("Left column line {row}"),
                format!("Right column line {row}"),
            )
        })
        .collect();
    for (row, (left, right)) in labels.iter().enumerate() {
        let row = row as f64;
        texts_drawn.push(sans(40.0, 40.0 + 40.0 * row, 24.0, left));
        // Half a row lower, so the columns' rows interleave down the page.
        texts_drawn.push(sans(600.0, 60.0 + 40.0 * row, 24.0, right));
    }
    let document = read(&draw(1080, 400, &texts_drawn));
    assert_eq!(document.lines.len(), 8);
    let blocks: Vec<Vec<&str>> = document
        .blocks
        .iter()
        .map(|b| {
            b.lines
                .iter()
                .map(|&i| document.lines[i].text.as_str())
                .collect()
        })
        .collect();
    let expected: Vec<Vec<&str>> = vec![
        labels.iter().map(|l| l.0.as_str()).collect(),
        labels.iter().map(|l| l.1.as_str()).collect(),
    ];
    assert_eq!(blocks, expected);
}

const DENSE: [&str; 16] = [
    "Settings were saved successfully",
    "Your order will arrive on Tuesday",
    "Tap here to change the language",
    "Free shipping on orders over 50 dollars",
    "The meeting moved to room B at noon",
    "Download the latest version now",
    "Please enter a valid email address",
    "Battery saver turns on at 20 percent",
    "Opening hours are nine to six daily",
    "Keep this receipt for your records",
    "Price includes tax and service charge",
    "Children under 12 travel free",
    "Do not leave bags unattended",
    "Next stop is Central Station",
    "Scan the code to pay",
    "Your password was changed today",
];

/// The dense lines in 14 px type, 21 px apart, on a 3,840 px wide screenshot
/// `height` tall, from `top` down: on a map shrunk 4× the detector reads
/// them as one block and loses the ends of each line and the first and last
/// lines.
fn dense_screenshot(height: u32, top: f64) -> DynamicImage {
    let texts: Vec<Text<'_>> = DENSE
        .iter()
        .enumerate()
        .map(|(row, line)| sans(300.0, top + 21.0 * row as f64, 14.0, line))
        .collect();
    draw(3840, height, &texts)
}

#[test]
#[ignore = "needs the OCR models and ONNX Runtime; see the file's header"]
fn every_line_of_a_4k_screenshot_of_14_px_text_is_read_whole() {
    let document = read(&dense_screenshot(2160, 400.0));
    let read = texts(&document);
    assert_eq!(read.len(), DENSE.len(), "{read:?}");
    // Each line whole, from its first word to its last, a word a line spared.
    for (got, want) in read.iter().zip(DENSE) {
        let (got, want): (Vec<&str>, Vec<&str>) =
            (got.split(' ').collect(), want.split(' ').collect());
        assert_eq!(got.len(), want.len(), "{got:?}");
        assert_eq!(got[0], want[0], "{got:?}");
        assert!(
            got.iter().zip(&want).filter(|(g, w)| g != w).count() <= 1,
            "{got:?}"
        );
    }
}

#[test]
#[ignore = "needs the OCR models and ONNX Runtime; see the file's header"]
fn a_4k_wide_scroll_capture_detected_in_strips_reads_them_whole_too() {
    // More than twice as tall as wide: detected in strips, whose lines come
    // back in picture pixels and must still count as small.
    let document = read(&dense_screenshot(8000, 5000.0));
    let read = texts(&document);
    assert_eq!(read.len(), DENSE.len(), "{read:?}");
    for (got, want) in read.iter().zip(DENSE) {
        assert!(
            edits(&got.replace(' ', ""), &want.replace(' ', "")) <= 2,
            "{got}"
        );
    }
}

#[test]
#[ignore = "needs the OCR models and ONNX Runtime; see the file's header"]
fn tall_strip_seams_return_each_of_199_lines_once_and_whole() {
    for long in [false, true] {
        let lines: Vec<String> = (0..199)
            .map(|row| {
                if long {
                    format!("Message {row} arrived in the long scrolling chat history")
                } else {
                    format!("Hello world line {row}")
                }
            })
            .collect();
        let x = if long { 30.0 } else { 40.0 };
        let texts: Vec<Text<'_>> = lines
            .iter()
            .enumerate()
            .map(|(row, line)| sans(x, 20.0 + 40.0 * row as f64, 24.0, line))
            .collect();
        let document = read(&draw(1080, 8000, &texts));
        assert_eq!(texts_of(&document), lines);
    }
}

fn texts_of(document: &OcrDocument) -> Vec<String> {
    document.lines.iter().map(|l| l.text.clone()).collect()
}

#[test]
#[ignore = "needs the OCR models and ONNX Runtime; see the file's header"]
fn narrow_cut_edge_glyphs_do_not_become_another_line() {
    let document = read(&draw(64, 2000, &[sans(4.0, 828.0, 24.0, "OK")]));
    assert_eq!(texts(&document), ["OK"]);
}

#[test]
#[ignore = "needs the OCR models and ONNX Runtime; see the file's header"]
fn downscaled_wide_tiles_read_each_small_line_once() {
    let labels: Vec<String> = (0..20)
        .map(|row| format!("Hello world line {row}"))
        .collect();
    let mut texts_drawn = Vec::new();
    for column in 0..15 {
        for (row, label) in labels.iter().enumerate() {
            texts_drawn.push(sans(
                30.0 + 510.0 * f64::from(column),
                30.0 + 100.0 * row as f64,
                14.0,
                label,
            ));
        }
    }
    let document = read(&draw(7680, 2160, &texts_drawn));
    assert_eq!(document.lines.len(), 300);
    for label in &labels {
        assert_eq!(
            document.lines.iter().filter(|l| &l.text == label).count(),
            15,
            "{label}"
        );
    }
}

#[test]
#[ignore = "needs the OCR models and ONNX Runtime; see the file's header"]
fn a_wide_cropped_sentence_is_read_whole_not_in_fragments() {
    let sentence = "Please confirm your email address to continue";
    let document = read(&draw(760, 48, &[sans(8.0, 8.0, 24.0, sentence)]));
    assert_eq!(texts(&document), [sentence]);
}

#[test]
#[ignore = "needs the OCR models and ONNX Runtime; see the file's header"]
fn wide_long_lines_crossing_tiles_merge_before_recognition() {
    let sentence = "Please confirm your email address to continue";
    let document = read(&draw(
        2400,
        180,
        &[
            sans(400.0, 12.0, 48.0, sentence),
            sans(700.0, 92.0, 48.0, sentence),
        ],
    ));
    assert_eq!(texts(&document), [sentence, sentence]);
}

#[test]
#[ignore = "needs the OCR models and ONNX Runtime; see the file's header"]
fn a_narrow_tall_seam_label_is_read_once_and_normal_ocr_still_works() {
    for width in [48, 64] {
        let document = read(&draw(width, 400, &[sans(4.0, 175.0, 24.0, "OK")]));
        assert_eq!(texts(&document), ["OK"], "{width} px wide");
    }
    let document = read(&draw(300, 100, &[sans(8.0, 8.0, 24.0, "Hello world")]));
    assert_eq!(texts(&document), ["Hello world"]);
}

#[test]
#[ignore = "needs the OCR models and ONNX Runtime; see the file's header"]
fn a_wide_14_px_screenshot_keeps_its_small_text_against_a_crop_control() {
    let labels: Vec<String> = (0..40)
        .map(|row| format!("Hello world line {row}"))
        .collect();
    let column = |x: f64| -> Vec<Text<'_>> {
        labels
            .iter()
            .enumerate()
            .map(|(row, label)| sans(x, 30.0 + 34.0 * row as f64, 14.0, label))
            .collect()
    };
    let control = read(&draw(510, 1440, &column(30.0)));
    assert!(control.lines.len() >= 38, "{}", control.lines.len());
    let texts_drawn: Vec<Text<'_>> = (0..10)
        .flat_map(|c| column(30.0 + 510.0 * f64::from(c)))
        .collect();
    let document = read(&draw(5120, 1440, &texts_drawn));
    assert!(
        (380..=400).contains(&document.lines.len()),
        "{}",
        document.lines.len()
    );
    // Every column survives in picture pixels, not just the first tile's.
    for c in 0..10 {
        let (left, right) = (510.0 * c as f32, 510.0 * (c + 1) as f32);
        let found = document
            .lines
            .iter()
            .filter(|l| (left..right).contains(&l.corners[0][0]))
            .count();
        assert!(found >= 38, "column {c}: {found}");
    }
}

#[test]
#[ignore = "needs the OCR models and ONNX Runtime; see the file's header"]
fn wide_tile_seams_keep_each_line_whole_once_where_it_is() {
    // The strips' ownership boundaries are 720, 1200, ...: every line
    // crosses one.
    let labels: Vec<String> = (0..9)
        .map(|seam| format!("Hello world line {seam}"))
        .collect();
    let texts_drawn: Vec<Text<'_>> = labels
        .iter()
        .enumerate()
        .map(|(seam, label)| {
            sans(
                650.0 + seam as f64 * 480.0,
                30.0 + seam as f64 * 120.0,
                14.0,
                label,
            )
        })
        .collect();
    let document = read(&draw(5120, 1440, &texts_drawn));
    assert_eq!(document.lines.len(), 9, "{:?}", texts(&document));
    for (seam, label) in labels.iter().enumerate() {
        let line = document
            .lines
            .iter()
            .find(|l| &l.text == label)
            .unwrap_or_else(|| panic!("{label} is read"));
        let [left, top, ..] = bounds(&line.corners);
        assert!(
            (left - (650.0 + seam as f32 * 480.0)).abs() <= 8.0,
            "{label}: {left}"
        );
        assert!(
            (top - (30.0 + seam as f32 * 120.0)).abs() <= 8.0,
            "{label}: {top}"
        );
    }
}

#[test]
#[ignore = "needs the OCR models and ONNX Runtime; see the file's header"]
fn a_korean_line_is_read_by_the_korean_recognizer() {
    // PP-OCRv6's dictionary has no Hangul: the general recognizer reads a
    // Korean line as junk or a confident space, and the Korean one wins.
    let line = "설정이 저장되었습니다";
    let page = draw(
        700,
        120,
        &[Text {
            x: 40.0,
            top: 40.0,
            size: 32.0,
            family: CJK,
            text: line,
        }],
    );
    let document = KOREAN
        .recognize(&page, &AtomicBool::new(false))
        .expect("OCR runs");
    assert_eq!(texts(&document), [line]);
    let general = read(&page);
    assert_ne!(
        texts(&general),
        [line],
        "a control: the general recognizer alone cannot read it"
    );
}

#[test]
#[ignore = "needs the OCR models and ONNX Runtime; see the file's header"]
fn a_set_cancel_flag_stops_the_read() {
    let page = draw(300, 100, &[sans(8.0, 8.0, 24.0, "Hello world")]);
    let result = GENERAL.recognize(&page, &AtomicBool::new(true));
    assert!(matches!(result, Err(OcrError::Cancelled)));
}

#[test]
#[ignore = "needs the OCR models and ONNX Runtime; see the file's header"]
fn a_picture_with_no_pixels_reads_as_no_text() {
    let document = read(&DynamicImage::new_rgb8(0, 0));
    assert!(document.lines.is_empty() && document.blocks.is_empty());
}
