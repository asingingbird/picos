//! Batch convert, resize, and rename (DESIGN.md §6.10): files written to a
//! folder as new files, each decoded, resized, and encoded as one set of
//! options says, and named by a pattern.
//!
//! [`plan`] works from header facts alone ([`probe`]), so the UI can show
//! every result's name and size before anything is decoded; [`render`]
//! makes one result's bytes. Writing them, asking before replacing a file,
//! and cancelling belong to the app.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

use crate::edit::{self, Filter, MAX_SIDE, Op};
use crate::export::{self, Embedded, ExportFormat, ExportOptions};
use crate::{ImageFormat, Result, metadata, probe, render};

/// The folder results go to when the user chooses none, beside the files.
pub const DEFAULT_FOLDER: &str = "picos-batch";

/// Most digits `{n:D}` pads the counter to.
pub const MAX_DIGITS: usize = 9;

/// Largest percentage a batch scales by.
pub const MAX_PERCENT: f64 = 1000.0;

/// The longest file name, in UTF-8 bytes, that every common file system
/// takes (NTFS counts 255 UTF-16 units, APFS and ext4 255 bytes).
const MAX_NAME_BYTES: usize = 255;

/// The widest and tallest WebP (`image-webp`'s encoder refuses more).
const WEBP_MAX_SIDE: u32 = 16_384;

/// How results are resized. Serializes with a `kind` tag, e.g.
/// `{"kind":"longEdge","pixels":1600}`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Resize {
    None,
    /// The longer side becomes `pixels`.
    LongEdge {
        pixels: u32,
    },
    /// Both sides scale by `percent` / 100.
    Percent {
        percent: f64,
    },
    /// The largest size inside `width` × `height` with the image's proportions.
    Fit {
        width: u32,
        height: u32,
    },
}

/// What a batch does to each file.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchOptions {
    /// `None` keeps each file's format, or makes a PNG of one picos does
    /// not write (GIF, BMP, ICO, AVIF).
    pub format: Option<ExportFormat>,
    /// JPEG quality, 1 to 100.
    pub quality: u8,
    /// Carry EXIF and XMP over, as Export does; the color profile always
    /// goes in.
    pub keep_metadata: bool,
    pub resize: Resize,
    /// Leaves images already no larger than the size asked for as they are.
    pub dont_enlarge: bool,
    /// How results are named ([`Pattern`]); the extension follows.
    pub pattern: String,
    /// The first value of `{n}`.
    pub start: u32,
}

/// When two names name one file, and which names the file system refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rules {
    /// `A.jpg` and `a.jpg` are one file, as on Windows and on macOS's
    /// default APFS.
    pub case_insensitive: bool,
    /// Windows's rules: none of `<>:"/\|?*` or control characters, and no
    /// device names such as `CON` or `LPT1`. Elsewhere only `/` and NUL are
    /// refused.
    pub windows: bool,
}

impl Rules {
    /// The rules of this OS's usual file systems.
    pub fn native() -> Self {
        Self {
            case_insensitive: cfg!(any(windows, target_os = "macos")),
            windows: cfg!(windows),
        }
    }

    /// What `name` and every name of the same file share. Lowercasing
    /// stands in for the file system's own case folding.
    pub fn key(self, name: &str) -> String {
        if self.case_insensitive {
            name.to_lowercase()
        } else {
            name.to_owned()
        }
    }

    fn refuses(self, character: char) -> bool {
        character == '/'
            || character == '\0'
            || (self.windows && (character < ' ' || "<>:\"\\|?*".contains(character)))
    }

    /// A name Windows keeps for a device, whatever extension follows.
    fn reserved(self, stem: &str) -> bool {
        let base = stem.split('.').next().unwrap_or_default().trim_end();
        self.windows
            && matches!(
                base.to_ascii_uppercase().as_bytes(),
                b"CON"
                    | b"PRN"
                    | b"AUX"
                    | b"NUL"
                    | [b'C', b'O', b'M', b'1'..=b'9']
                    | [b'L', b'P', b'T', b'1'..=b'9']
            )
    }
}

/// Why the options cannot name or size any result. Serializes with a
/// `kind` tag for the UI to explain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PlanError {
    /// The pattern has nothing in it.
    EmptyPattern,
    /// A `{` without its `}`.
    Unclosed,
    /// A `}` without its `{`; `}}` stands for a brace.
    StrayBrace,
    UnknownToken {
        token: String,
    },
    /// `{n:D}` with `D` not 1 to [`MAX_DIGITS`].
    BadPadding {
        token: String,
    },
    /// The pattern's text holds a character the file system refuses.
    RefusedCharacter {
        character: char,
    },
    /// A resize side outside 1 to 65,535 pixels, or a percentage outside
    /// 0 to [`MAX_PERCENT`].
    BadSize,
}

/// A naming pattern: text with tokens in braces, `{{` and `}}` for the
/// braces themselves. `{name}` is the file's name without its extension,
/// `{ext}` that extension, `{n}` a counter (`{n:3}` pads it to three
/// digits), `{date}` the day taken (else modified), `{width}` and
/// `{height}` the result's size. The extension of the result's format
/// follows the name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern(Vec<Part>);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Text(String),
    Name,
    Ext,
    Date,
    Width,
    Height,
    /// Padded with zeros to `digits` (0: not padded).
    Counter {
        digits: usize,
    },
}

/// What a pattern fills its tokens with, for one file.
struct Fields<'a> {
    name: &'a str,
    ext: &'a str,
    date: &'a str,
    width: u32,
    height: u32,
    counter: u64,
}

impl Pattern {
    /// Reads `text`, refusing characters `rules` refuse in its own text.
    pub fn parse(text: &str, rules: Rules) -> Result<Self, PlanError> {
        let mut parts = Vec::new();
        let mut literal = String::new();
        let mut chars = text.chars().peekable();
        while let Some(character) = chars.next() {
            match character {
                '{' | '}' if chars.next_if_eq(&character).is_some() => literal.push(character),
                '}' => return Err(PlanError::StrayBrace),
                '{' => {
                    let mut token = String::new();
                    loop {
                        match chars.next() {
                            Some('}') => break,
                            Some(inner) => token.push(inner),
                            None => return Err(PlanError::Unclosed),
                        }
                    }
                    if !literal.is_empty() {
                        parts.push(Part::Text(std::mem::take(&mut literal)));
                    }
                    parts.push(Part::token(&token)?);
                }
                _ if rules.refuses(character) => {
                    return Err(PlanError::RefusedCharacter { character });
                }
                _ => literal.push(character),
            }
        }
        if !literal.is_empty() {
            parts.push(Part::Text(literal));
        }
        if parts.is_empty() {
            return Err(PlanError::EmptyPattern);
        }
        Ok(Self(parts))
    }

    /// Whether the pattern contains a `{date}` token and therefore requires
    /// probing EXIF/modification dates.
    pub fn needs_date(&self) -> bool {
        self.0.iter().any(|part| matches!(part, Part::Date))
    }

    fn render(&self, fields: &Fields) -> String {
        let mut out = String::new();
        for part in &self.0 {
            match part {
                Part::Text(text) => out.push_str(text),
                Part::Name => out.push_str(fields.name),
                Part::Ext => out.push_str(fields.ext),
                Part::Date => out.push_str(fields.date),
                Part::Width => write!(out, "{}", fields.width).expect("writing to a String"),
                Part::Height => write!(out, "{}", fields.height).expect("writing to a String"),
                Part::Counter { digits } => {
                    write!(out, "{:0digits$}", fields.counter).expect("writing to a String");
                }
            }
        }
        out
    }
}

impl Part {
    fn token(token: &str) -> Result<Self, PlanError> {
        Ok(match token {
            "name" => Self::Name,
            "ext" => Self::Ext,
            "date" => Self::Date,
            "width" => Self::Width,
            "height" => Self::Height,
            "n" => Self::Counter { digits: 0 },
            _ => {
                let Some(digits) = token.strip_prefix("n:") else {
                    return Err(PlanError::UnknownToken {
                        token: token.to_owned(),
                    });
                };
                // Digits only: `parse` would also take a sign.
                let parsed = digits
                    .bytes()
                    .all(|byte| byte.is_ascii_digit())
                    .then(|| digits.parse::<usize>().ok())
                    .flatten();
                match parsed {
                    Some(digits @ 1..=MAX_DIGITS) => Self::Counter { digits },
                    _ => {
                        return Err(PlanError::BadPadding {
                            token: token.to_owned(),
                        });
                    }
                }
            }
        })
    }
}

/// What a batch needs to know of a file, read from its header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub path: PathBuf,
    pub format: ImageFormat,
    /// Width as shown, with the EXIF orientation applied.
    pub width: u32,
    /// Height as shown, with the EXIF orientation applied.
    pub height: u32,
    pub animated: bool,
    /// `YYYY-MM-DD`: the day taken (EXIF), else the day last modified, in
    /// local time. `None` when probed without date lookup (pattern does not
    /// use `{date}`).
    pub date: Option<String>,
}

/// A file whose header could not be read, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    pub path: PathBuf,
    pub message: String,
}

/// Reads what a batch needs of the file at `path` without decoding it,
/// including its date.
pub fn probe(path: &Path) -> Result<Source> {
    probe_with_date(path, true)
}

/// Reads what a batch needs of the file at `path` without decoding it,
/// optionally skipping EXIF/modification date probing when `{date}` is not
/// used in the naming pattern.
pub fn probe_with_date(path: &Path, include_date: bool) -> Result<Source> {
    let info = probe::probe_file(path)?;
    let date = if include_date {
        Some(probe_date(path)?)
    } else {
        None
    };
    Ok(Source {
        path: path.to_owned(),
        format: info.format,
        width: info.width,
        height: info.height,
        animated: info.animated,
        date,
    })
}

/// Reads the `YYYY-MM-DD` date of `path` (EXIF day taken, else file
/// modification day in local time).
pub fn probe_date(path: &Path) -> Result<String> {
    Ok(match metadata::day_taken(path)? {
        Some(day) => day,
        None => day_of(fs::metadata(path)?.modified()?),
    })
}

/// The local day of `time` as `YYYY-MM-DD`.
fn day_of(time: std::time::SystemTime) -> String {
    DateTime::<Local>::from(time).format("%Y-%m-%d").to_string()
}

/// The names already in the folder results go to.
#[derive(Debug, Clone)]
pub struct Existing {
    folder: PathBuf,
    keys: HashSet<String>,
    rules: Rules,
}

impl Existing {
    /// The names in `folder`. A folder that cannot be listed (one that does
    /// not exist yet, or a file) holds none here; writing reports why.
    pub fn read(folder: &Path, rules: Rules) -> Self {
        let names = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .filter_map(|entry| Some(entry.ok()?.file_name().to_string_lossy().into_owned()));
        Self::new(folder, names, rules)
    }

    /// `names` taken as the contents of `folder`.
    pub fn new(folder: &Path, names: impl IntoIterator<Item = String>, rules: Rules) -> Self {
        Self {
            folder: folder.to_owned(),
            keys: names.into_iter().map(|name| rules.key(&name)).collect(),
            rules,
        }
    }

    /// Whether `name` names a file in the folder, as listed or as the file
    /// system itself says (which may fold case where `rules` do not).
    pub fn has(&self, name: &str) -> bool {
        self.keys.contains(&self.rules.key(name)) || self.folder.join(name).exists()
    }

    /// Counts `name` as in the folder, once written there.
    pub fn insert(&mut self, name: &str) {
        self.keys.insert(self.rules.key(name));
    }
}

/// One file of a batch and the result it makes. Serializes to `BatchItem`
/// in `app/src/lib/ipc/api.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanItem {
    pub source: PathBuf,
    /// The source's width as shown; 0 when its header could not be read.
    pub source_width: u32,
    /// The source's height as shown; 0 when its header could not be read.
    pub source_height: u32,
    /// The result's file name, extension included; `None` when the source
    /// could not be read.
    pub name: Option<String>,
    pub width: u32,
    pub height: u32,
    pub format: Option<ExportFormat>,
    /// A file of that name is in the folder: the run asks before replacing it.
    pub exists: bool,
    /// An animated GIF or WebP, of which the result keeps the first frame.
    pub animated: bool,
    /// Why the result cannot be written as planned.
    pub issue: Option<Issue>,
}

/// Why one result cannot be written as planned. Serializes with a `kind` tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Issue {
    /// The header could not be read.
    Unreadable { message: String },
    /// The pattern leaves this file's name empty.
    EmptyName,
    /// A token brought in a character the file system refuses.
    RefusedCharacter { character: char },
    /// A name Windows keeps for a device, such as `CON` or `LPT1`.
    ReservedName,
    /// Longer than file systems allow.
    TooLong,
    /// Another file of the batch gets the same name.
    Duplicate,
    /// The name is another chosen file's, which would be replaced before
    /// it is read.
    ReplacesSource,
    /// Larger than the format or picos allows.
    TooLarge,
}

/// The result of each source, in order, as `options` say, in `folder`,
/// whose present names `existing` holds. `{n}` counts every source,
/// readable or not, from `options.start`.
pub fn plan(
    sources: &[Result<Source, Unreadable>],
    options: &BatchOptions,
    folder: &Path,
    existing: &Existing,
    rules: Rules,
) -> Result<Vec<PlanItem>, PlanError> {
    let pattern = Pattern::parse(&options.pattern, rules)?;
    if !resize_valid(options.resize) {
        return Err(PlanError::BadSize);
    }
    let mut items: Vec<PlanItem> = sources
        .iter()
        .zip(u64::from(options.start)..)
        .map(|(source, counter)| match source {
            Ok(source) => planned(source, options, &pattern, counter, rules),
            Err(unreadable) => PlanItem {
                source: unreadable.path.clone(),
                source_width: 0,
                source_height: 0,
                name: None,
                width: 0,
                height: 0,
                format: None,
                exists: false,
                animated: false,
                issue: Some(Issue::Unreadable {
                    message: unreadable.message.clone(),
                }),
            },
        })
        .collect();

    let mut by_key: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, item) in items.iter().enumerate() {
        if let Some(name) = &item.name {
            by_key.entry(rules.key(name)).or_default().push(index);
        }
    }
    // The names of the chosen files that are in the folder results go to.
    // Canonicalize when both directories exist so symlinks, `/tmp` vs
    // `/private/tmp`, `\\?\`, and case-insensitive paths cannot bypass
    // `ReplacesSource`.
    let folder_canonical = fs::canonicalize(folder).ok();
    let folder_canonical_key = folder_canonical
        .as_deref()
        .map(|p| normalize_dir_key(p, rules));
    let folder_key = normalize_dir_key(folder, rules);
    let in_folder = |path: &Path| {
        let name = path.file_name()?.to_string_lossy();
        let parent = path.parent()?;
        let matches = same_folder(
            parent,
            folder_canonical.as_deref(),
            folder_canonical_key.as_deref(),
            &folder_key,
            rules,
        );
        matches.then(|| rules.key(&name))
    };
    let sources: HashSet<String> = items
        .iter()
        .filter_map(|item| in_folder(&item.source))
        .collect();
    for item in &mut items {
        let Some(name) = &item.name else { continue };
        item.exists = existing.has(name);
        if item.issue.is_some() {
            continue;
        }
        let key = rules.key(name);
        if by_key[&key].len() > 1 {
            item.issue = Some(Issue::Duplicate);
        } else if sources.contains(&key) && in_folder(&item.source) != Some(key) {
            item.issue = Some(Issue::ReplacesSource);
        }
    }
    Ok(items)
}

fn normalize_dir_key(path: &Path, rules: Rules) -> String {
    use std::path::Component;
    let mut parts: Vec<String> = Vec::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if parts
                    .last()
                    .is_some_and(|p| p != ".." && p != "/" && !p.ends_with(':'))
                {
                    parts.pop();
                } else {
                    parts.push("..".to_owned());
                }
            }
            Component::RootDir => parts.push("/".to_owned()),
            Component::Prefix(prefix) => {
                let s = prefix.as_os_str().to_string_lossy();
                let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
                parts.push(rules.key(s));
            }
            Component::Normal(seg) => parts.push(rules.key(&seg.to_string_lossy())),
        }
    }
    parts.join("/")
}

fn same_folder(
    parent: &Path,
    folder_canonical: Option<&Path>,
    folder_canonical_key: Option<&str>,
    folder_key: &str,
    rules: Rules,
) -> bool {
    if let Some(fc) = folder_canonical
        && let Ok(pc) = fs::canonicalize(parent)
    {
        if pc == fc {
            return true;
        }
        if rules.case_insensitive
            && let Some(fc_key) = folder_canonical_key
        {
            return normalize_dir_key(&pc, rules) == fc_key;
        }
        return false;
    }
    normalize_dir_key(parent, rules) == folder_key
}

/// The result of one readable source, before it is compared with the rest.
fn planned(
    source: &Source,
    options: &BatchOptions,
    pattern: &Pattern,
    counter: u64,
    rules: Rules,
) -> PlanItem {
    let size = (source.width, source.height);
    let (width, height) = target_size(size, options.resize, options.dont_enlarge);
    let format = options
        .format
        .unwrap_or_else(|| ExportFormat::for_saving(source.format).unwrap_or(ExportFormat::Png));
    let text =
        |part: Option<&std::ffi::OsStr>| part.map(|part| part.to_string_lossy().into_owned());
    let stem = pattern.render(&Fields {
        name: &text(source.path.file_stem()).unwrap_or_default(),
        ext: &text(source.path.extension()).unwrap_or_default(),
        date: source.date.as_deref().unwrap_or_default(),
        width,
        height,
        counter,
    });
    let name = format!("{stem}.{}", extension(source, format));
    let issue = name_issue(&stem, &name, rules)
        .or_else(|| too_large(size, (width, height), format).then_some(Issue::TooLarge));
    PlanItem {
        source: source.path.clone(),
        source_width: source.width,
        source_height: source.height,
        name: Some(name),
        width,
        height,
        format: Some(format),
        exists: false,
        animated: source.animated,
        issue,
    }
}

/// The result's extension: the source's own, as written, when the format
/// stays the same, else the format's usual one.
fn extension(source: &Source, format: ExportFormat) -> String {
    match source
        .path
        .extension()
        .and_then(|extension| extension.to_str())
    {
        Some(own)
            if ExportFormat::for_saving(source.format) == Some(format)
                && ImageFormat::from_extension(own) == Some(source.format) =>
        {
            own.to_owned()
        }
        _ => format.extension().to_owned(),
    }
}

fn name_issue(stem: &str, name: &str, rules: Rules) -> Option<Issue> {
    if stem.trim().is_empty() {
        Some(Issue::EmptyName)
    } else if let Some(character) = name.chars().find(|&character| rules.refuses(character)) {
        Some(Issue::RefusedCharacter { character })
    } else if rules.reserved(stem) {
        Some(Issue::ReservedName)
    } else if name.len() > MAX_NAME_BYTES {
        Some(Issue::TooLong)
    } else {
        None
    }
}

/// Whether `to`, made from `from`, is larger than `format` takes, or than
/// a resize may make (`Op::Resize`).
fn too_large(from: (u32, u32), to: (u32, u32), format: ExportFormat) -> bool {
    let max_side = match format {
        ExportFormat::Jpeg => MAX_SIDE,
        ExportFormat::Webp => WEBP_MAX_SIDE,
        ExportFormat::Png | ExportFormat::Tiff => u32::MAX,
    };
    let resize = Op::Resize {
        width: to.0,
        height: to.1,
        filter: Filter::default(),
    };
    to.0 > max_side || to.1 > max_side || (from != to && resize.output_size(from).is_err())
}

fn resize_valid(resize: Resize) -> bool {
    let side = |pixels: u32| (1..=MAX_SIDE).contains(&pixels);
    match resize {
        Resize::None => true,
        Resize::LongEdge { pixels } => side(pixels),
        Resize::Percent { percent } => percent > 0.0 && percent <= MAX_PERCENT,
        Resize::Fit { width, height } => side(width) && side(height),
    }
}

/// The size `resize` makes of a `width` × `height` image, never larger
/// when `dont_enlarge`; sides round to the nearest pixel, at least one.
pub fn target_size((width, height): (u32, u32), resize: Resize, dont_enlarge: bool) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (width, height);
    }
    let (w, h) = (f64::from(width), f64::from(height));
    let scale = match resize {
        Resize::None => return (width, height),
        Resize::LongEdge { pixels } => f64::from(pixels) / w.max(h),
        Resize::Percent { percent } => percent / 100.0,
        Resize::Fit {
            width: max_width,
            height: max_height,
        } => (f64::from(max_width) / w).min(f64::from(max_height) / h),
    };
    if !scale.is_finite() || scale <= 0.0 || scale == 1.0 || (dont_enlarge && scale > 1.0) {
        return (width, height);
    }
    // `as` saturates; a side too large for the format is reported, not wrapped.
    let side = |length: f64| ((length * scale).round() as u32).max(1);
    (side(w), side(h))
}

/// What the run does with a result whose name is taken in the folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Conflict {
    /// Leaves the file there and writes nothing.
    Skip,
    Replace,
    /// Writes the result under the first free numbered name ([`numbered`]).
    KeepBoth,
}

/// `name` with the first number that makes it free: `photo (1).jpg`, then
/// `photo (2).jpg`, and so on, truncating the stem at a UTF-8 boundary when
/// needed so the result stays within [`MAX_NAME_BYTES`]. `taken` says whether
/// a name is in use.
pub fn numbered(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let (stem, extension) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    let mut number = 1_u64;
    loop {
        let suffix = format!(" ({number}){extension}");
        let budget = MAX_NAME_BYTES.saturating_sub(suffix.len());
        let clipped_stem = truncate_utf8(stem, budget);
        let candidate = format!("{clipped_stem}{suffix}");
        if !taken(&candidate) {
            return candidate;
        }
        number += 1;
    }
}

fn truncate_utf8(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The bytes of `item`'s result: its source decoded as the viewer shows
/// it, resized, and encoded with `options`. A file kept in its format at
/// its size with its metadata is copied byte for byte instead, so it loses
/// nothing. Edits made in picos are not applied: a batch reads the files.
pub fn render(item: &PlanItem, options: &BatchOptions) -> Result<Vec<u8>> {
    let format = item.format.ok_or(crate::Error::UnsupportedFormat)?;
    let size = (item.width, item.height);
    if options.format.is_none()
        && options.keep_metadata
        && size == (item.source_width, item.source_height)
    {
        let bytes = fs::read(&item.source)?;
        let kept = ImageFormat::detect(&bytes).and_then(ExportFormat::for_saving);
        if kept == Some(format) {
            return Ok(bytes);
        }
    }
    let decoded = render::decode_file(&item.source)?;
    let image = if (decoded.image.width(), decoded.image.height()) == size {
        decoded.image
    } else {
        let resize = Op::Resize {
            width: size.0,
            height: size.1,
            filter: Filter::default(),
        };
        edit::apply(decoded.image, &[resize])?
    };
    let embedded = if options.keep_metadata && format.carries_metadata() {
        export::read_embedded(&item.source)?
    } else {
        Embedded::default()
    };
    export::encode(
        &image,
        decoded.icc_profile.as_deref(),
        &embedded,
        ExportOptions {
            format,
            quality: options.quality,
            keep_metadata: options.keep_metadata,
        },
    )
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::Cursor;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use exif::experimental::Writer;
    use exif::{Field, In, Tag, Value};
    use image::{DynamicImage, ImageFormat as CrateFormat, Rgba, RgbaImage};

    use super::*;
    use crate::probe::tests::{jpeg_bytes, with_exif};

    const POSIX: Rules = Rules {
        case_insensitive: false,
        windows: false,
    };
    const MAC: Rules = Rules {
        case_insensitive: true,
        windows: false,
    };
    const WINDOWS: Rules = Rules {
        case_insensitive: true,
        windows: true,
    };

    fn options(pattern: &str) -> BatchOptions {
        BatchOptions {
            format: None,
            quality: 90,
            keep_metadata: true,
            resize: Resize::None,
            dont_enlarge: true,
            pattern: pattern.to_owned(),
            start: 1,
        }
    }

    /// A readable source at `path`, its format from its extension.
    fn source(path: &str, width: u32, height: u32) -> Result<Source, Unreadable> {
        let path = PathBuf::from(path);
        Ok(Source {
            format: ImageFormat::from_path(&path).unwrap_or(ImageFormat::Png),
            path,
            width,
            height,
            animated: false,
            date: Some("2024-05-01".to_owned()),
        })
    }

    /// Plans `sources` into the folder `in`, which holds `present`.
    fn plan_in(
        sources: &[Result<Source, Unreadable>],
        options: &BatchOptions,
        present: &[&str],
        rules: Rules,
    ) -> Result<Vec<PlanItem>, PlanError> {
        let folder = Path::new("in");
        let existing = Existing::new(folder, present.iter().map(|name| (*name).to_owned()), rules);
        plan(sources, options, folder, &existing, rules)
    }

    fn names(items: &[PlanItem]) -> Vec<&str> {
        items
            .iter()
            .map(|item| item.name.as_deref().unwrap_or("-"))
            .collect()
    }

    fn issues(items: &[PlanItem]) -> Vec<Option<Issue>> {
        items.iter().map(|item| item.issue.clone()).collect()
    }

    #[test]
    fn every_token_fills_in() {
        let mut options = options("{name}_{ext}_{date}_{width}x{height}_{n}_{n:3}");
        options.start = 7;
        options.resize = Resize::LongEdge { pixels: 200 };
        let items = plan_in(&[source("in/photo.JPG", 400, 300)], &options, &[], POSIX).unwrap();
        assert_eq!(names(&items), ["photo_JPG_2024-05-01_200x150_7_007.JPG"]);
        assert_eq!((items[0].width, items[0].height), (200, 150));
        assert_eq!(items[0].format, Some(ExportFormat::Jpeg));
        assert_eq!(items[0].issue, None);
    }

    #[test]
    fn the_counter_counts_from_its_start_and_pads_without_cutting() {
        let mut options = options("img-{n:2}");
        options.start = 98;
        let sources = [
            source("in/a.png", 8, 8),
            source("in/b.png", 8, 8),
            source("in/c.png", 8, 8),
        ];
        let items = plan_in(&sources, &options, &[], POSIX).unwrap();
        assert_eq!(names(&items), ["img-98.png", "img-99.png", "img-100.png"]);

        let items = plan_in(&sources[..1], &self::options("{n:5}"), &[], POSIX).unwrap();
        assert_eq!(names(&items), ["00001.png"]);
        let items = plan_in(&sources[..1], &self::options("{n}"), &[], POSIX).unwrap();
        assert_eq!(names(&items), ["1.png"]);
    }

    #[test]
    fn doubled_braces_stand_for_themselves() {
        let items = plan_in(
            &[source("in/a.png", 8, 8)],
            &options("{{name}}-{name}"),
            &[],
            WINDOWS,
        );
        assert_eq!(names(&items.unwrap()), ["{name}-a.png"]);
    }

    #[test]
    fn a_counter_skips_no_number_for_an_unreadable_file() {
        let unreadable = Err(Unreadable {
            path: PathBuf::from("in/broken.png"),
            message: "damaged".to_owned(),
        });
        let sources = [
            source("in/a.png", 8, 8),
            unreadable,
            source("in/c.png", 8, 8),
        ];
        let items = plan_in(&sources, &options("{n}"), &[], POSIX).unwrap();
        assert_eq!(names(&items), ["1.png", "-", "3.png"]);
        assert_eq!(
            items[1].issue,
            Some(Issue::Unreadable {
                message: "damaged".to_owned()
            })
        );
    }

    #[test]
    fn invalid_patterns_are_refused() {
        let unknown = |token: &str| PlanError::UnknownToken {
            token: token.to_owned(),
        };
        let padding = |token: &str| PlanError::BadPadding {
            token: token.to_owned(),
        };
        let cases = [
            ("", POSIX, PlanError::EmptyPattern),
            ("{name", POSIX, PlanError::Unclosed),
            ("name}", POSIX, PlanError::StrayBrace),
            ("{nam}", POSIX, unknown("nam")),
            ("{Name}", POSIX, unknown("Name")),
            ("{}", POSIX, unknown("")),
            ("{name:3}", POSIX, unknown("name:3")),
            ("{n:0}", POSIX, padding("n:0")),
            ("{n:10}", POSIX, padding("n:10")),
            ("{n:x}", POSIX, padding("n:x")),
            ("{n:+3}", POSIX, padding("n:+3")),
            ("{n:}", POSIX, padding("n:")),
            (
                "a/{name}",
                POSIX,
                PlanError::RefusedCharacter { character: '/' },
            ),
            (
                "a:{name}",
                WINDOWS,
                PlanError::RefusedCharacter { character: ':' },
            ),
            (
                "a?",
                WINDOWS,
                PlanError::RefusedCharacter { character: '?' },
            ),
            (
                "a\tb",
                WINDOWS,
                PlanError::RefusedCharacter { character: '\t' },
            ),
        ];
        for (pattern, rules, expected) in cases {
            let planned = plan_in(&[source("in/a.png", 8, 8)], &options(pattern), &[], rules);
            assert_eq!(planned, Err(expected), "{pattern:?}");
        }
        // What Windows refuses, macOS and Linux take.
        let items = plan_in(&[source("in/a.png", 8, 8)], &options("a:b?"), &[], MAC).unwrap();
        assert_eq!(names(&items), ["a:b?.png"]);
    }

    #[test]
    fn resize_options_out_of_range_are_refused() {
        for resize in [
            Resize::LongEdge { pixels: 0 },
            Resize::LongEdge { pixels: 70_000 },
            Resize::Percent { percent: 0.0 },
            Resize::Percent { percent: f64::NAN },
            Resize::Percent { percent: 1001.0 },
            Resize::Fit {
                width: 0,
                height: 100,
            },
        ] {
            let mut options = options("{name}");
            options.resize = resize;
            let planned = plan_in(&[source("in/a.png", 8, 8)], &options, &[], POSIX);
            assert_eq!(planned, Err(PlanError::BadSize), "{resize:?}");
        }
    }

    #[test]
    fn names_a_file_system_refuses_are_marked() {
        let issue_of = |path: &str, pattern: &str, rules: Rules| {
            let items = plan_in(&[source(path, 8, 8)], &options(pattern), &[], rules).unwrap();
            items[0].issue.clone()
        };
        assert_eq!(issue_of("in/photo", "{ext}", POSIX), Some(Issue::EmptyName));
        assert_eq!(issue_of("in/photo.png", " {ext}", POSIX), None);
        assert_eq!(
            issue_of("in/photo", "  {ext}", POSIX),
            Some(Issue::EmptyName)
        );
        // Only a token can bring in a refused character: the pattern's own
        // text is checked as it is parsed.
        assert_eq!(
            issue_of("in/a:b.png", "{name}", WINDOWS),
            Some(Issue::RefusedCharacter { character: ':' })
        );
        assert_eq!(issue_of("in/a:b.png", "{name}", MAC), None);
        for reserved in ["con", "CON", "Nul", "lpt1", "COM9", "aux.backup", "prn "] {
            assert_eq!(
                issue_of("in/a.png", reserved, WINDOWS),
                Some(Issue::ReservedName),
                "{reserved}"
            );
            assert_eq!(issue_of("in/a.png", reserved, MAC), None, "{reserved}");
        }
        for allowed in ["console", "COM10", "LPT0", "nul-1"] {
            assert_eq!(issue_of("in/a.png", allowed, WINDOWS), None, "{allowed}");
        }
        assert_eq!(issue_of("in/a.png", &"x".repeat(251), POSIX), None);
        assert_eq!(
            issue_of("in/a.png", &"x".repeat(252), POSIX),
            Some(Issue::TooLong)
        );
    }

    #[test]
    fn names_that_collide_in_the_batch_are_marked() {
        let sources = [source("in/a.png", 8, 8), source("in/b.png", 8, 8)];
        let items = plan_in(&sources, &options("same"), &[], POSIX).unwrap();
        assert_eq!(
            issues(&items),
            [Some(Issue::Duplicate), Some(Issue::Duplicate)]
        );

        // One name on a case-insensitive file system, two elsewhere.
        let sources = [source("in/Photo.png", 8, 8), source("in/photo.png", 8, 8)];
        let mut options = options("{name}");
        for rules in [MAC, WINDOWS] {
            let items = plan_in(&sources, &options, &[], rules).unwrap();
            assert_eq!(
                issues(&items),
                [Some(Issue::Duplicate), Some(Issue::Duplicate)]
            );
        }
        let items = plan_in(&sources, &options, &[], POSIX).unwrap();
        assert_eq!(issues(&items), [None, None]);

        // Converted to one format, a.png and a.jpg collide; {ext} parts them.
        options.format = Some(ExportFormat::Webp);
        let sources = [source("in/a.png", 8, 8), source("in/a.jpg", 8, 8)];
        let items = plan_in(&sources, &options, &[], POSIX).unwrap();
        assert_eq!(
            issues(&items),
            [Some(Issue::Duplicate), Some(Issue::Duplicate)]
        );
        options.pattern = "{name}-{ext}".to_owned();
        let items = plan_in(&sources, &options, &[], POSIX).unwrap();
        assert_eq!(names(&items), ["a-png.webp", "a-jpg.webp"]);
        assert_eq!(issues(&items), [None, None]);
    }

    #[test]
    fn files_already_in_the_folder_are_marked_as_the_os_compares_names() {
        let sources = [source("in/a.png", 8, 8), source("in/b.png", 8, 8)];
        let present = ["A.PNG"];
        for (rules, exists) in [(MAC, true), (WINDOWS, true), (POSIX, false)] {
            let items = plan_in(&sources, &options("{name}"), &present, rules).unwrap();
            let marked: Vec<bool> = items.iter().map(|item| item.exists).collect();
            assert_eq!(marked, [exists, false], "{rules:?}");
            // A name taken in the folder is asked about, not refused.
            assert_eq!(issues(&items), [None, None]);
        }
    }

    #[test]
    fn a_folder_on_disk_is_compared_as_this_os_compares_names() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Photo.png"), b"").unwrap();
        let rules = Rules::native();
        let existing = Existing::read(dir.path(), rules);
        assert!(existing.has("Photo.png"));
        assert_eq!(
            existing.has("photo.png"),
            cfg!(any(windows, target_os = "macos"))
        );
        assert!(!existing.has("other.png"));
        // A folder that does not exist yet holds nothing.
        assert!(!Existing::read(&dir.path().join("new"), rules).has("Photo.png"));
    }

    #[test]
    fn a_name_of_another_chosen_file_is_refused() {
        let sources = [source("in/1.png", 8, 8), source("in/2.png", 8, 8)];
        let mut options = options("{n}");
        options.start = 2;
        let items = plan_in(&sources, &options, &[], POSIX).unwrap();
        assert_eq!(names(&items), ["2.png", "3.png"]);
        assert_eq!(issues(&items), [Some(Issue::ReplacesSource), None]);
        // Its own name is asked about like any file in the folder.
        let items = plan_in(
            &sources,
            &self::options("{name}"),
            &["1.png", "2.png"],
            POSIX,
        )
        .unwrap();
        assert_eq!(issues(&items), [None, None]);
        assert!(items.iter().all(|item| item.exists));
    }

    #[test]
    fn sizes_follow_each_resize_mode() {
        let size = |from, resize, dont_enlarge| target_size(from, resize, dont_enlarge);
        let long = |pixels| Resize::LongEdge { pixels };
        let percent = |percent| Resize::Percent { percent };
        let fit = |width, height| Resize::Fit { width, height };

        assert_eq!(size((4000, 3000), Resize::None, true), (4000, 3000));

        assert_eq!(size((4000, 3000), long(1600), true), (1600, 1200));
        assert_eq!(size((3000, 4000), long(1600), true), (1200, 1600));
        assert_eq!(size((4000, 3000), long(4000), true), (4000, 3000));
        assert_eq!(size((800, 600), long(1600), true), (800, 600));
        assert_eq!(size((800, 600), long(1600), false), (1600, 1200));
        assert_eq!(size((5000, 3), long(100), true), (100, 1));

        assert_eq!(size((4001, 3001), percent(50.0), true), (2001, 1501));
        assert_eq!(size((300, 200), percent(33.3), true), (100, 67));
        assert_eq!(size((800, 600), percent(200.0), true), (800, 600));
        assert_eq!(size((800, 600), percent(200.0), false), (1600, 1200));
        assert_eq!(size((10, 10), percent(0.01), true), (1, 1));

        assert_eq!(size((4000, 3000), fit(1920, 1080), true), (1440, 1080));
        assert_eq!(size((3000, 4000), fit(1920, 1080), true), (810, 1080));
        assert_eq!(size((1920, 1080), fit(1920, 1080), true), (1920, 1080));
        assert_eq!(size((1000, 500), fit(1920, 1080), true), (1000, 500));
        assert_eq!(size((1000, 500), fit(1920, 1080), false), (1920, 960));
    }

    #[test]
    fn results_too_large_for_their_format_are_marked() {
        let issue_of = |width, height, format, resize| {
            let mut options = options("{name}");
            options.format = Some(format);
            options.resize = resize;
            options.dont_enlarge = false;
            let items =
                plan_in(&[source("in/big.png", width, height)], &options, &[], POSIX).unwrap();
            items[0].issue.clone()
        };
        let none = Resize::None;
        assert_eq!(
            issue_of(20_000, 100, ExportFormat::Webp, none),
            Some(Issue::TooLarge)
        );
        assert_eq!(issue_of(16_384, 100, ExportFormat::Webp, none), None);
        assert_eq!(issue_of(20_000, 100, ExportFormat::Png, none), None);
        assert_eq!(
            issue_of(70_000, 100, ExportFormat::Jpeg, none),
            Some(Issue::TooLarge)
        );
        let tenfold = Resize::Percent { percent: 1000.0 };
        assert_eq!(
            issue_of(30_000, 30_000, ExportFormat::Png, tenfold),
            Some(Issue::TooLarge)
        );
        assert_eq!(issue_of(1000, 1000, ExportFormat::Png, tenfold), None);
    }

    #[test]
    fn a_kept_format_keeps_its_extension_as_written() {
        let planned = |path: &str, format: Option<ExportFormat>| {
            let mut options = options("{name}");
            options.format = format;
            let items = plan_in(&[source(path, 8, 8)], &options, &[], POSIX).unwrap();
            (items[0].name.clone().unwrap(), items[0].format.unwrap())
        };
        let png = ExportFormat::Png;
        let jpeg = ExportFormat::Jpeg;
        assert_eq!(planned("in/a.JPG", None), ("a.JPG".to_owned(), jpeg));
        assert_eq!(
            planned("in/a.jpeg", Some(jpeg)),
            ("a.jpeg".to_owned(), jpeg)
        );
        assert_eq!(
            planned("in/a.tif", None),
            ("a.tif".to_owned(), ExportFormat::Tiff)
        );
        assert_eq!(planned("in/a.JPG", Some(png)), ("a.png".to_owned(), png));
        assert_eq!(planned("in/a.png", Some(jpeg)), ("a.jpg".to_owned(), jpeg));
        // picos does not write GIF: kept, it becomes a PNG.
        assert_eq!(planned("in/a.gif", None), ("a.png".to_owned(), png));
    }

    #[test]
    fn keep_both_takes_the_first_free_number() {
        let taken = ["a.jpg", "a (1).jpg", "a (3).jpg"];
        let rules = MAC;
        let is_taken = |name: &str| {
            taken
                .iter()
                .any(|other| rules.key(other) == rules.key(name))
        };
        assert_eq!(numbered("a.jpg", is_taken), "a (2).jpg");
        assert_eq!(numbered("A.JPG", is_taken), "A (2).JPG");
        assert_eq!(numbered("b.jpg", is_taken), "b (1).jpg");
        assert_eq!(numbered("README", |_| false), "README (1)");
        assert_eq!(numbered(".hidden", |_| false), ".hidden (1)");
        assert_eq!(numbered("a.b.png", |_| false), "a.b (1).png");
    }

    fn exif_with_date(taken: &str) -> Vec<u8> {
        let field = Field {
            tag: Tag::DateTimeOriginal,
            ifd_num: In::PRIMARY,
            value: Value::Ascii(vec![taken.as_bytes().to_vec()]),
        };
        let mut writer = Writer::new();
        writer.push_field(&field);
        let mut out = Cursor::new(Vec::new());
        writer.write(&mut out, false).unwrap();
        out.into_inner()
    }

    #[test]
    fn the_date_is_the_day_taken_else_the_day_modified() {
        let dir = tempfile::tempdir().unwrap();
        let taken = dir.path().join("taken.jpg");
        let jpeg = jpeg_bytes(16, 8);
        std::fs::write(
            &taken,
            with_exif(&jpeg, &exif_with_date("2019:12:31 23:59:00")),
        )
        .unwrap();
        assert_eq!(probe(&taken).unwrap().date.as_deref(), Some("2019-12-31"));
        assert_eq!(probe_with_date(&taken, false).unwrap().date, None);

        let plain = dir.path().join("plain.jpg");
        std::fs::write(&plain, &jpeg).unwrap();
        // Noon UTC on 2021-06-15: that day or the next or last in any zone.
        let modified = UNIX_EPOCH + Duration::from_secs(1_623_758_400);
        File::options()
            .write(true)
            .open(&plain)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        let date = probe(&plain).unwrap().date.unwrap();
        assert_eq!(date, day_of(modified));
        assert!(date.starts_with("2021-06-1"), "{date}");
        assert_ne!(date, day_of(SystemTime::now()));
    }

    /// `items`'s first result, rendered from `bytes` written to `name`.
    fn rendered(name: &str, bytes: &[u8], options: &BatchOptions) -> (Vec<u8>, Vec<u8>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        let sources = [probe(&path).map_err(|error| Unreadable {
            path: path.clone(),
            message: error.to_string(),
        })];
        let existing = Existing::read(dir.path(), POSIX);
        let items = plan(&sources, options, &dir.path().join("out"), &existing, POSIX).unwrap();
        (bytes.to_vec(), render(&items[0], options).unwrap())
    }

    #[test]
    fn a_png_becomes_a_smaller_jpeg() {
        let image = DynamicImage::ImageRgba8(RgbaImage::from_fn(64, 32, |x, y| {
            Rgba([x as u8 * 4, y as u8 * 8, 128, if x < 8 { 0 } else { 255 }])
        }));
        let mut png = Cursor::new(Vec::new());
        image.write_to(&mut png, CrateFormat::Png).unwrap();
        let mut options = options("{name}");
        options.format = Some(ExportFormat::Jpeg);
        options.resize = Resize::LongEdge { pixels: 32 };
        let (_, jpeg) = rendered("a.png", png.get_ref(), &options);
        assert_eq!(ImageFormat::detect(&jpeg), Some(ImageFormat::Jpeg));
        let result = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((result.width(), result.height()), (32, 16));
        // Transparency is laid over white, as Export does.
        let corner = result.to_rgb8().get_pixel(0, 8).0;
        assert!(corner.iter().all(|&channel| channel > 240), "{corner:?}");
    }

    #[test]
    fn a_file_kept_as_it_is_is_copied_byte_for_byte() {
        let jpeg = with_exif(&jpeg_bytes(16, 8), &exif_with_date("2019:12:31 23:59:00"));
        let mut options = options("{name}-copy");
        options.quality = 10;
        let (source, result) = rendered("a.jpg", &jpeg, &options);
        assert_eq!(result, source);
        // A format chosen, even the same one, encodes again at its quality.
        options.format = Some(ExportFormat::Jpeg);
        let (source, result) = rendered("a.jpg", &jpeg, &options);
        assert_ne!(result, source);
        // So does stripping the metadata.
        options.format = None;
        options.keep_metadata = false;
        let (source, result) = rendered("a.jpg", &jpeg, &options);
        assert_ne!(result, source);
        assert!(!result.windows(4).any(|window| window == b"Exif"));
    }

    #[test]
    fn plan_detects_replaces_source_across_case_and_unnormalized_paths() {
        let dir = tempfile::tempdir().unwrap();
        let photos = dir.path().join("Photos");
        fs::create_dir_all(&photos).unwrap();
        let a = photos.join("a.jpg");
        let b = photos.join("b.jpg");
        fs::write(&a, jpeg_bytes(8, 8)).unwrap();
        fs::write(&b, jpeg_bytes(8, 8)).unwrap();

        let sources: Vec<std::result::Result<Source, Unreadable>> = [&a, &b]
            .into_iter()
            .map(|p| {
                probe(p).map_err(|error| Unreadable {
                    path: p.clone(),
                    message: error.to_string(),
                })
            })
            .collect();
        // Output folder points to the same directory via an unnormalized `sub/..` path.
        let sub = photos.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let alias = sub.join("..");
        let existing = Existing::read(&alias, Rules::native());
        // Rename `a.jpg` -> `b.jpg` and `b.jpg` -> `c.jpg`: `a` would overwrite unread `b`.
        let mut opts = options("b");
        opts.pattern = "{name}".to_owned();
        // Force `a.jpg` to output `b.jpg` by giving a pattern that maps `a` -> `b` using `{n}`:
        // with start=1 and `1.jpg` + `2.jpg`, renaming to `{n}` starting at 2 makes `1.jpg` -> `2.jpg`.
        let f1 = photos.join("1.jpg");
        let f2 = photos.join("2.jpg");
        fs::write(&f1, jpeg_bytes(8, 8)).unwrap();
        fs::write(&f2, jpeg_bytes(8, 8)).unwrap();
        let _ = sources;
        let numbered_sources: Vec<std::result::Result<Source, Unreadable>> = [&f1, &f2]
            .into_iter()
            .map(|p| {
                probe(p).map_err(|error| Unreadable {
                    path: p.clone(),
                    message: error.to_string(),
                })
            })
            .collect();
        let mut opts = options("{n}");
        opts.start = 2;
        let items = plan(&numbered_sources, &opts, &alias, &existing, Rules::native()).unwrap();
        assert_eq!(items[0].issue, Some(Issue::ReplacesSource));
    }

    #[test]
    fn numbered_respects_max_name_bytes_on_utf8_stems() {
        let long = format!("{}.jpg", "é".repeat(125)); // 250 bytes + 4 bytes = 254 bytes
        let next = numbered(&long, |_| false);
        assert!(next.len() <= MAX_NAME_BYTES, "len = {}", next.len());
        assert!(next.ends_with(" (1).jpg"));
    }
}
