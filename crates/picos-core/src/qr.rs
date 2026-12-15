//! QR codes (DESIGN.md §6.6). [`decode`] finds every 2D barcode in an
//! image with `rxing`; [`classify`] reads what a code says as one
//! [`Content`] type, which the UI pairs with an action; [`encode_png`] and
//! [`encode_svg`] make a QR code of a `Content` with `qrcode`, with a logo
//! in the middle if asked.

use std::fmt::Write as _;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{DynamicImage, ExtendedColorType, ImageEncoder, LumaA, Rgba, RgbaImage};
use qrcode::bits::Bits;
use qrcode::optimize::{Optimizer, Parser, Segment};
use qrcode::types::{Mode, QrError};
use qrcode::{Color, EcLevel, QrCode, Version};
use rxing::{BarcodeFormat, DecodeHints};
use serde::{Deserialize, Serialize};

use crate::annotate::Point;
use crate::{Error, Result, render};

/// The largest share of a code's area a logo may cover. How much of a code
/// a logo hides also depends on the version, so codes with a logo are read
/// back as they are made (see [`encode_png`]).
pub const MAX_LOGO_AREA: f64 = 0.20;

/// Above this share of a code's area picos warns that a logo may keep the
/// code from reading everywhere.
pub const WARN_LOGO_AREA: f64 = 0.15;

/// The widest quiet zone, in modules. The standard asks for at least 4.
pub const MAX_QUIET_ZONE: u32 = 16;

/// The most pixels a module may take.
pub const MAX_MODULE: u32 = 64;

/// What a code says, read as one type that the UI pairs with an action
/// (the table in DESIGN.md §6.6). Serializes with a `kind` tag, e.g.
/// `{"kind":"url","url":"https://example.com"}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Content {
    /// Anything the other types do not match, exactly as the code holds it.
    Text { text: String },
    /// An `http://` or `https://` address.
    Url { url: String },
    /// A Wi-Fi network, from `WIFI:T:…;S:…;P:…;H:…;;`. An open network's
    /// password is empty.
    Wifi {
        ssid: String,
        password: String,
        security: WifiSecurity,
        hidden: bool,
    },
    /// A contact, from a vCard 3.0 or 4.0. Fields the card leaves out or
    /// leaves empty are `None`.
    Vcard {
        name: String,
        phone: Option<String>,
        email: Option<String>,
        organization: Option<String>,
        url: Option<String>,
    },
    /// An email to write, from `mailto:` or `MATMSG:`.
    Email {
        address: String,
        subject: Option<String>,
        body: Option<String>,
    },
    /// A phone number, from `tel:`.
    Phone { number: String },
}

/// How a Wi-Fi network is protected, as its QR code names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WifiSecurity {
    Open,
    Wep,
    /// WPA, WPA2, or WPA3, which phones tell apart when they connect.
    Wpa,
}

/// Reads `text`, as a code holds it, as one [`Content`] type (the table
/// in DESIGN.md §6.6). Prefixes such as `WIFI:` and `mailto:` match in
/// any case; anything unknown or garbled is [`Content::Text`].
pub fn classify(text: &str) -> Content {
    let trimmed = text.trim();
    let readers: [fn(&str) -> Option<Content>; 6] = [url, wifi, vcard, mailto, matmsg, phone];
    readers
        .iter()
        .find_map(|read| read(trimmed))
        .unwrap_or_else(|| Content::Text {
            text: text.to_owned(),
        })
}

/// An address with a scheme and no white space.
fn url(text: &str) -> Option<Content> {
    let rest = strip_prefix_ignore_case(text, "http://")
        .or_else(|| strip_prefix_ignore_case(text, "https://"))?;
    (!rest.is_empty() && !text.contains(char::is_whitespace)).then(|| Content::Url {
        url: text.to_owned(),
    })
}

/// `WIFI:T:WPA;S:name;P:password;H:true;;`, fields in any order: the
/// format ZXing documents, which phones read.
fn wifi(text: &str) -> Option<Content> {
    let fields = mecard_fields(strip_prefix_ignore_case(text, "WIFI:")?)?;
    let ssid = wifi_value(field(&fields, "S")?);
    if ssid.is_empty() {
        return None;
    }
    let password = field(&fields, "P").map(wifi_value).unwrap_or_default();
    let security = match field(&fields, "T").unwrap_or_default() {
        "" if password.is_empty() => WifiSecurity::Open,
        kind if kind.eq_ignore_ascii_case("nopass") => WifiSecurity::Open,
        kind if kind.eq_ignore_ascii_case("WEP") => WifiSecurity::Wep,
        // WPA, WPA2, WPA3, SAE, WPA2-EAP, or no type but a password.
        _ => WifiSecurity::Wpa,
    };
    let hidden = field(&fields, "H").is_some_and(|hidden| hidden.eq_ignore_ascii_case("true"));
    Some(Content::Wifi {
        ssid,
        password,
        security,
        hidden,
    })
}

/// A Wi-Fi field's value, unescaped, without the double quotes that mark
/// a value made only of hex digits as text.
fn wifi_value(raw: &str) -> String {
    let quoted = raw
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        // The closing quote is not itself escaped.
        .filter(|inner| {
            inner
                .bytes()
                .rev()
                .take_while(|&byte| byte == b'\\')
                .count()
                % 2
                == 0
        });
    unescape(quoted.unwrap_or(raw), mecard_escape)
}

/// `MATMSG:TO:address;SUB:subject;BODY:text;;`, NTT DoCoMo's format.
fn matmsg(text: &str) -> Option<Content> {
    let fields = mecard_fields(strip_prefix_ignore_case(text, "MATMSG:")?)?;
    let address = unescape(field(&fields, "TO")?, mecard_escape);
    let value = |key| field(&fields, key).map(|value| unescape(value, mecard_escape));
    (!address.is_empty()).then(|| Content::Email {
        address,
        subject: value("SUB"),
        body: value("BODY"),
    })
}

/// `mailto:address?subject=…&body=…` (RFC 6068), percent-encoded.
fn mailto(text: &str) -> Option<Content> {
    let rest = strip_prefix_ignore_case(text, "mailto:")?;
    let (address, query) = rest.split_once('?').unwrap_or((rest, ""));
    let address = percent_decode(address);
    if address.is_empty() {
        return None;
    }
    let (mut subject, mut body) = (None, None);
    for (key, value) in query.split('&').filter_map(|pair| pair.split_once('=')) {
        let slot = if key.eq_ignore_ascii_case("subject") {
            &mut subject
        } else if key.eq_ignore_ascii_case("body") {
            &mut body
        } else {
            continue;
        };
        slot.get_or_insert_with(|| percent_decode(value));
    }
    Some(Content::Email {
        address,
        subject,
        body,
    })
}

/// `tel:number` (RFC 3966), percent-encoded.
fn phone(text: &str) -> Option<Content> {
    let number = percent_decode(strip_prefix_ignore_case(text, "tel:")?);
    (!number.is_empty()).then_some(Content::Phone { number })
}

/// The vCard properties [`vcard`] reads, in the order it keeps them.
const VCARD_PROPERTIES: [&str; 6] = ["FN", "N", "TEL", "EMAIL", "ORG", "URL"];

/// A vCard 3.0 or 4.0 (RFC 2426, RFC 6350), `BEGIN:VCARD` to `END:VCARD`.
/// The first of each property counts; the name is `FN`, or else `N`
/// written out.
fn vcard(text: &str) -> Option<Content> {
    strip_prefix_ignore_case(text, "BEGIN:VCARD")?;
    let unfolded = unfold(text);
    let mut lines = unfolded.lines();
    lines
        .next()
        .filter(|first| first.trim_end().eq_ignore_ascii_case("BEGIN:VCARD"))?;
    let mut values = [None; VCARD_PROPERTIES.len()];
    for line in lines {
        if line.trim_end().eq_ignore_ascii_case("END:VCARD") {
            let [full_name, name, phone, email, organization, url] = values;
            let text = |value: Option<&str>| {
                value
                    .map(|value| unescape(value, vcard_escape))
                    .filter(|value| !value.is_empty())
            };
            let organization = organization
                .map(|units| {
                    split_escaped(units, b';')
                        .into_iter()
                        .map(|unit| unescape(unit, vcard_escape))
                        .filter(|unit| !unit.is_empty())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .filter(|organization| !organization.is_empty());
            return Some(Content::Vcard {
                name: text(full_name)
                    .or_else(|| name.map(structured_name))
                    .unwrap_or_default(),
                // vCard 4.0 may give the number as a `tel:` URI.
                phone: text(
                    phone.map(|phone| strip_prefix_ignore_case(phone, "tel:").unwrap_or(phone)),
                ),
                email: text(email),
                organization,
                // A URI, which vCard does not escape.
                url: url.filter(|url| !url.is_empty()).map(str::to_owned),
            });
        }
        if let Some((property, value)) = content_line(line)
            && !value.trim().is_empty()
            && let Some(slot) = VCARD_PROPERTIES
                .iter()
                .position(|known| known.eq_ignore_ascii_case(property))
        {
            values[slot].get_or_insert(value);
        }
    }
    // No END:VCARD.
    None
}

/// Joins a vCard's folded lines: a line break followed by a space or a
/// tab only continues the line.
fn unfold(card: &str) -> String {
    let mut unfolded = String::with_capacity(card.len());
    let mut rest = card;
    while let Some(at) = rest.find('\n') {
        let next = &rest[at + 1..];
        match next.strip_prefix([' ', '\t']) {
            Some(continued) => {
                let line = &rest[..at];
                unfolded.push_str(line.strip_suffix('\r').unwrap_or(line));
                rest = continued;
            }
            None => {
                unfolded.push_str(&rest[..=at]);
                rest = next;
            }
        }
    }
    unfolded.push_str(rest);
    unfolded
}

/// A vCard content line's property name and its value, still escaped:
/// `group.NAME;param=x:value`. The value starts at the first colon outside
/// a quoted parameter.
fn content_line(line: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    let colon = line.bytes().position(|byte| {
        quoted ^= byte == b'"';
        byte == b':' && !quoted
    })?;
    let head = &line[..colon];
    let name = head.split_once(';').map_or(head, |(name, _)| name);
    let name = name.rsplit_once('.').map_or(name, |(_, name)| name);
    Some((name, &line[colon + 1..]))
}

/// The name a vCard's `N` spells out as family; given; additional;
/// prefixes; suffixes, in the usual order.
fn structured_name(value: &str) -> String {
    let parts = split_escaped(value, b';');
    [3, 1, 2, 0, 4]
        .into_iter()
        .filter_map(|index| parts.get(index))
        .map(|part| unescape(part, vcard_escape))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The `KEY:value` fields of a MECARD-style list (`WIFI:`, `MATMSG:`),
/// values still escaped, up to the empty field of the closing `;;`. None
/// when a field has no key.
fn mecard_fields(list: &str) -> Option<Vec<(&str, &str)>> {
    split_escaped(list, b';')
        .into_iter()
        .take_while(|field| !field.is_empty())
        .map(|field| field.split_once(':'))
        .collect()
}

/// The value of the first field named `key`, in any case.
fn field<'a>(fields: &[(&str, &'a str)], key: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .map(|&(_, value)| value)
}

/// `text` split at each `separator` no backslash escapes.
fn split_escaped(text: &str, separator: u8) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut start, mut escaped) = (0, false);
    for (index, byte) in text.bytes().enumerate() {
        if escaped {
            escaped = false;
        } else if byte == b'\\' {
            escaped = true;
        } else if byte == separator {
            parts.push(&text[start..index]);
            start = index + 1;
        }
    }
    parts.push(&text[start..]);
    parts
}

/// The characters MECARD-style values (`WIFI:`, `MATMSG:`) escape with a
/// backslash.
const MECARD_SPECIAL: [char; 5] = ['\\', ';', ',', ':', '"'];

/// What a backslash before `next` stands for in a MECARD-style value.
fn mecard_escape(next: char) -> Option<char> {
    MECARD_SPECIAL.contains(&next).then_some(next)
}

/// What a backslash before `next` stands for in a vCard text value.
fn vcard_escape(next: char) -> Option<char> {
    match next {
        '\\' | ';' | ',' => Some(next),
        'n' | 'N' => Some('\n'),
        _ => None,
    }
}

/// `value` with its backslash escapes undone by `escape`. A backslash
/// before anything `escape` does not know stays.
fn unescape(value: &str, escape: fn(char) -> Option<char>) -> String {
    let mut unescaped = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.peek().copied().filter(|_| c == '\\').and_then(escape) {
            Some(escaped) => {
                unescaped.push(escaped);
                chars.next();
            }
            None => unescaped.push(c),
        }
    }
    unescaped
}

/// `text` without `prefix`, which matches in any ASCII case.
fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// `text` with `%XX` escapes decoded; a `%` without two hex digits stays.
fn percent_decode(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        match tail {
            [high, low, after @ ..]
                if byte == b'%' && high.is_ascii_hexdigit() && low.is_ascii_hexdigit() =>
            {
                bytes.push((hex_digit(*high) << 4) | hex_digit(*low));
                rest = after;
            }
            _ => {
                bytes.push(byte);
                rest = tail;
            }
        }
    }
    String::from_utf8(bytes)
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())
}

/// The value of an ASCII hex digit.
fn hex_digit(digit: u8) -> u8 {
    char::from(digit)
        .to_digit(16)
        .map_or(0, |value| value as u8)
}

/// The text a QR code of `content` holds, which [`classify`] reads back as
/// the same content. An open network's password is left out, as the Wi-Fi
/// format asks; so are a contact's empty fields.
pub fn payload(content: &Content) -> Result<String> {
    let required = |value: &str, message: &'static str| {
        if value.is_empty() {
            Err(Error::InvalidEdit(message))
        } else {
            Ok(())
        }
    };
    match content {
        Content::Text { text } => {
            required(text, "a QR code needs some text")?;
            Ok(text.clone())
        }
        Content::Url { url } => {
            required(url, "a link needs an address")?;
            Ok(url.clone())
        }
        Content::Wifi {
            ssid,
            password,
            security,
            hidden,
        } => {
            required(ssid, "a Wi-Fi network needs a name")?;
            let mut text = String::from("WIFI:T:");
            text.push_str(match security {
                WifiSecurity::Open => "nopass",
                WifiSecurity::Wep => "WEP",
                WifiSecurity::Wpa => "WPA",
            });
            text.push_str(";S:");
            push_wifi_value(&mut text, ssid);
            if *security != WifiSecurity::Open && !password.is_empty() {
                text.push_str(";P:");
                push_wifi_value(&mut text, password);
            }
            if *hidden {
                text.push_str(";H:true");
            }
            text.push_str(";;");
            Ok(text)
        }
        Content::Vcard {
            name,
            phone,
            email,
            organization,
            url,
        } => {
            let url = filled(url);
            if url.is_some_and(|url| url.contains(['\r', '\n'])) {
                return Err(Error::InvalidEdit("a contact's URL is one line"));
            }
            // 3.0 is the version phones read best. It requires N, which
            // holds the whole name here, and FN.
            let mut card = String::from("BEGIN:VCARD\r\nVERSION:3.0\r\n");
            let texts = [
                ("N", Some(name.as_str())),
                ("FN", Some(name.as_str())),
                ("ORG", filled(organization)),
                ("TEL", filled(phone)),
                ("EMAIL", filled(email)),
            ];
            for (property, value) in texts {
                if let Some(value) = value {
                    card.push_str(property);
                    card.push(':');
                    push_vcard_text(&mut card, value);
                    card.push_str("\r\n");
                }
            }
            if let Some(url) = url {
                card.push_str("URL:");
                card.push_str(url);
                card.push_str("\r\n");
            }
            card.push_str("END:VCARD\r\n");
            Ok(card)
        }
        Content::Email {
            address,
            subject,
            body,
        } => {
            required(address, "an email needs an address")?;
            let mut text = String::from("mailto:");
            percent_encode(&mut text, address, b"@+");
            let mut separator = '?';
            for (key, value) in [("subject", subject), ("body", body)] {
                if let Some(value) = value {
                    text.push(separator);
                    text.push_str(key);
                    text.push('=');
                    percent_encode(&mut text, value, b"");
                    separator = '&';
                }
            }
            Ok(text)
        }
        Content::Phone { number } => {
            required(number, "a phone number is empty")?;
            let mut text = String::from("tel:");
            percent_encode(&mut text, number, b"+()*");
            Ok(text)
        }
    }
}

/// Appends a Wi-Fi field's value with `\ ; , : "` escaped, in double
/// quotes when it is made only of hex digits, so that readers do not take
/// it for hex-encoded bytes.
fn push_wifi_value(out: &mut String, value: &str) {
    let hex = !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_hexdigit());
    if hex {
        out.push('"');
    }
    for c in value.chars() {
        if MECARD_SPECIAL.contains(&c) {
            out.push('\\');
        }
        out.push(c);
    }
    if hex {
        out.push('"');
    }
}

/// A contact's field, unless it is missing or empty.
fn filled(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|value| !value.is_empty())
}

/// Appends a vCard text value with `\`, `,`, and `;` escaped and line
/// breaks written as `\n`.
fn push_vcard_text(out: &mut String, value: &str) {
    for c in value.chars() {
        match c {
            '\\' | ',' | ';' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\n"),
            '\r' => {}
            _ => out.push(c),
        }
    }
}

/// Appends `text` with every byte but ASCII letters, digits, `-._~`, and
/// `keep` percent-encoded.
fn percent_encode(out: &mut String, text: &str, keep: &[u8]) {
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) || keep.contains(&byte) {
            out.push(char::from(byte));
        } else {
            write!(out, "%{byte:02X}").expect("writing to a String cannot fail");
        }
    }
}

/// How much of a QR code may be lost and the code still read: about 7 %
/// (L), 15 % (M), 25 % (Q), or 30 % (H). Serialized as the letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Ecc {
    L,
    #[default]
    M,
    Q,
    H,
}

impl Ecc {
    fn level(self) -> EcLevel {
        match self {
            Ecc::L => EcLevel::L,
            Ecc::M => EcLevel::M,
            Ecc::Q => EcLevel::Q,
            Ecc::H => EcLevel::H,
        }
    }
}

/// How [`encode_png`] and [`encode_svg`] draw a code (DESIGN.md §6.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EncodeOptions {
    /// Error correction; a logo forces [`Ecc::H`].
    pub ecc: Ecc,
    /// The modules' color, `#rrggbb`.
    pub dark: String,
    /// The background's color, `#rrggbb`, or `transparent`.
    pub light: String,
    /// The light border around the code, in modules, up to
    /// [`MAX_QUIET_ZONE`].
    pub quiet_zone: u32,
    /// Pixels per module, 1 to [`MAX_MODULE`].
    pub module: u32,
}

impl Default for EncodeOptions {
    /// Black on white at level M, with the standard's 4-module quiet zone.
    fn default() -> Self {
        Self {
            ecc: Ecc::M,
            dark: "#000000".to_owned(),
            light: "#ffffff".to_owned(),
            quiet_zone: 4,
            module: 8,
        }
    }
}

/// A picture for the middle of a code, drawn on a square of the
/// background color where no modules are drawn.
#[derive(Debug, Clone, Copy)]
pub struct Logo<'a> {
    pub image: &'a DynamicImage,
    /// The share of the code's area, quiet zone left out, that the square
    /// takes: above 0 and at most [`MAX_LOGO_AREA`]. The square is rounded
    /// down to an odd number of modules, at least one, so it sits on the
    /// module grid in the middle of the code.
    pub area: f64,
}

/// A drawn QR code and what the UI shows about it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Encoded<T> {
    /// PNG bytes or SVG text.
    pub data: T,
    /// The side in pixels, quiet zone included; codes are square.
    pub width: u32,
    /// Modules per side, quiet zone left out.
    pub modules: u32,
    /// The share of the code's area the logo's square takes once rounded
    /// to whole modules.
    pub logo_area: Option<f64>,
    /// The logo's square takes more than [`WARN_LOGO_AREA`].
    pub warn: bool,
}

/// Draws a QR code of `content` as a PNG: RGB, or RGBA when the background
/// is transparent. A logo forces level H, and the code is first read back
/// with rxing, its logo's square left light, a version larger each time
/// until it reads.
pub fn encode_png(
    content: &Content,
    options: &EncodeOptions,
    logo: Option<Logo<'_>>,
) -> Result<Encoded<Vec<u8>>> {
    let drawing = Drawing::new(content, options, logo)?;
    let width = drawing.span() * drawing.module;
    let (channels, color_type) = match drawing.light {
        Some(_) => (3, ExtendedColorType::Rgb8),
        None => (4, ExtendedColorType::Rgba8),
    };
    let [red, green, blue] = drawing.dark;
    let dark = [red, green, blue, u8::MAX];
    let light = drawing
        .light
        .map_or([0; 4], |[red, green, blue]| [red, green, blue, u8::MAX]);
    let mut pixels = drawing.raster(&dark[..channels], &light[..channels]);
    if let (Some(square), Some(picture)) = (drawing.square, &drawing.picture) {
        let (first, side) = square.picture_box();
        let start = (drawing.quiet_zone + first) * drawing.module;
        let room = side * drawing.module;
        let left = start + (room - picture.width()) / 2;
        let top = start + (room - picture.height()) / 2;
        for (x, y, &Rgba(source)) in picture.enumerate_pixels() {
            let at = ((top + y) as usize * width as usize + (left + x) as usize) * channels;
            let target = &mut pixels[at..at + channels];
            if drawing.light.is_some() {
                // Over the light square.
                let alpha = u32::from(source[3]);
                for (target, source) in target.iter_mut().zip(source) {
                    let mixed = u32::from(source) * alpha + u32::from(*target) * (255 - alpha);
                    *target = ((mixed + 127) / 255) as u8;
                }
            } else {
                // Over nothing.
                target.copy_from_slice(&source);
            }
        }
    }
    let png = write_png(&pixels, width, width, color_type)?;
    Ok(drawing.encoded(png))
}

/// Draws a QR code of `content` as SVG, measured in modules and sized in
/// pixels: one path of dark modules with crisp edges, on a rectangle of
/// the background color unless it is transparent. A logo is embedded as a
/// PNG data URL, at the size [`encode_png`] draws it.
pub fn encode_svg(
    content: &Content,
    options: &EncodeOptions,
    logo: Option<Logo<'_>>,
) -> Result<Encoded<String>> {
    const WRITE: &str = "writing to a String cannot fail";
    let drawing = Drawing::new(content, options, logo)?;
    let span = drawing.span();
    let width = span * drawing.module;
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{width}" viewBox="0 0 {span} {span}" shape-rendering="crispEdges">"#
    );
    if drawing.light.is_some() {
        write!(
            svg,
            r#"<rect width="{span}" height="{span}" fill="{}"/>"#,
            options.light
        )
        .expect(WRITE);
    }
    write!(svg, r#"<path fill="{}" d=""#, options.dark).expect(WRITE);
    let symbol = drawing.quiet_zone..drawing.quiet_zone + drawing.modules;
    for y in symbol.clone() {
        let mut x = symbol.start;
        while x < symbol.end {
            let run = (x..symbol.end)
                .take_while(|&x| drawing.is_dark(x, y))
                .count() as u32;
            if run == 0 {
                x += 1;
            } else {
                write!(svg, "M{x} {y}h{run}v1h-{run}z").expect(WRITE);
                x += run;
            }
        }
    }
    svg.push_str(r#""/>"#);
    if let (Some(square), Some(picture)) = (drawing.square, &drawing.picture) {
        let (first, side) = square.picture_box();
        let at = drawing.quiet_zone + first;
        // Fitted to the box and centered, as SVG does by default.
        write!(
            svg,
            r#"<image x="{at}" y="{at}" width="{side}" height="{side}" href="data:image/png;base64,"#
        )
        .expect(WRITE);
        let png = write_png(
            picture.as_raw(),
            picture.width(),
            picture.height(),
            ExtendedColorType::Rgba8,
        )?;
        BASE64.encode_string(png, &mut svg);
        svg.push_str(r#""/>"#);
    }
    svg.push_str("</svg>");
    Ok(drawing.encoded(svg))
}

/// Everything [`encode_png`] and [`encode_svg`] draw, checked.
struct Drawing {
    code: QrCode,
    /// Modules per side, quiet zone left out.
    modules: u32,
    quiet_zone: u32,
    /// Pixels per module.
    module: u32,
    dark: [u8; 3],
    /// None for a transparent background.
    light: Option<[u8; 3]>,
    /// Where the logo goes.
    square: Option<Square>,
    /// The logo, fitted to its box in the square at `module` pixels a
    /// module; None while checking that the code reads.
    picture: Option<RgbaImage>,
}

impl Drawing {
    fn new(content: &Content, options: &EncodeOptions, logo: Option<Logo<'_>>) -> Result<Self> {
        if options.quiet_zone > MAX_QUIET_ZONE {
            return Err(Error::InvalidEdit("the quiet zone is 0 to 16 modules"));
        }
        if !(1..=MAX_MODULE).contains(&options.module) {
            return Err(Error::InvalidEdit("a module is 1 to 64 pixels"));
        }
        let dark = parse_color(&options.dark)
            .ok_or(Error::InvalidEdit("the module color is not #rrggbb"))?;
        let light = match options.light.as_str() {
            "transparent" => None,
            color => Some(parse_color(color).ok_or(Error::InvalidEdit(
                "the background is neither #rrggbb nor transparent",
            ))?),
        };
        if let Some(logo) = &logo {
            if !(logo.area > 0.0 && logo.area <= MAX_LOGO_AREA) {
                return Err(Error::InvalidEdit(
                    "a logo covers more than 0 and at most 20 % of the code",
                ));
            }
            if logo.image.width() == 0 || logo.image.height() == 0 {
                return Err(Error::InvalidEdit("the logo has no pixels"));
            }
        }
        let data = payload(content)?;
        let mut drawing = match logo {
            Some(logo) => Self::readable_with_logo(&data, logo)?,
            None => Self::plain(symbol(data.as_bytes(), options.ecc.level(), 1)?, None),
        };
        if let (Some(logo), Some(square)) = (logo, drawing.square) {
            drawing.picture = Some(square.fit(logo.image, options.module)?);
        }
        Ok(Self {
            quiet_zone: options.quiet_zone,
            module: options.module,
            dark,
            light,
            ..drawing
        })
    }

    /// `code` black on white, with the standard's quiet zone, at 4 pixels a
    /// module: crisp enough for rxing to detect alignment patterns and logo
    /// contrast accurately during read-back.
    fn plain(code: QrCode, square: Option<Square>) -> Self {
        Self {
            // At most 177.
            modules: code.width() as u32,
            code,
            quiet_zone: 4,
            module: 4,
            dark: [0; 3],
            light: Some([u8::MAX; 3]),
            square,
            picture: None,
        }
    }

    /// The smallest code for `data` at level H that rxing still reads with
    /// the actual fitted `logo` composited in the middle. Testing the real
    /// logo pixels (and decoding without `PureBarcode`) ensures dark logos
    /// that flip light modules or obscure alignment patterns are caught and
    /// bumped to a readable version.
    fn readable_with_logo(data: &str, logo: Logo<'_>) -> Result<Self> {
        let mut first = 1;
        while first <= 40 {
            let code = symbol(data.as_bytes(), EcLevel::H, first)?;
            let (Version::Normal(version) | Version::Micro(version)) = code.version();
            let square = Square::new(logo.area, code.width() as u32);
            let mut drawing = Self::plain(code, Some(square));
            drawing.picture = Some(square.fit(logo.image, drawing.module)?);
            if drawing.reads_back(data) {
                return Ok(drawing);
            }
            first = version + 1;
        }
        Err(Error::InvalidEdit(
            "the logo hides too much of the code for it to read",
        ))
    }

    /// Whether rxing reads `data` back from the drawing with its logo pixels
    /// composited, using full detector/alignment-pattern decoding.
    fn reads_back(&self, data: &str) -> bool {
        let width = self.span() * self.module;
        let mut luma = self.raster(&[0], &[u8::MAX]);
        if let (Some(square), Some(picture)) = (self.square, &self.picture) {
            let (first, side) = square.picture_box();
            let start = (self.quiet_zone + first) * self.module;
            let room = side * self.module;
            let left = start + (room - picture.width()) / 2;
            let top = start + (room - picture.height()) / 2;
            for (x, y, &Rgba([r, g, b, a])) in picture.enumerate_pixels() {
                let alpha = u32::from(a);
                let over_white = |c: u8| (u32::from(c) * alpha + 255 * (255 - alpha) + 127) / 255;
                let lum =
                    (77 * over_white(r) + 150 * over_white(g) + 29 * over_white(b) + 128) >> 8;
                let at = (top + y) as usize * width as usize + (left + x) as usize;
                luma[at] = lum as u8;
            }
        }
        let mut hints = DecodeHints::default();
        rxing::helpers::detect_in_luma_with_hints(
            luma,
            width,
            width,
            Some(BarcodeFormat::QR_CODE),
            &mut hints,
        )
        .is_ok_and(|read| read.getText() == data)
    }

    /// Modules per side, quiet zone included.
    fn span(&self) -> u32 {
        self.modules + 2 * self.quiet_zone
    }

    /// Whether the module at column `x` and row `y`, quiet zone included,
    /// is drawn dark.
    fn is_dark(&self, x: u32, y: u32) -> bool {
        let inside = |at: u32| {
            at.checked_sub(self.quiet_zone)
                .filter(|&at| at < self.modules)
        };
        let (Some(column), Some(row)) = (inside(x), inside(y)) else {
            return false;
        };
        let under_logo = self
            .square
            .is_some_and(|square| square.covers(column) && square.covers(row));
        !under_logo && self.code[(column as usize, row as usize)] == Color::Dark
    }

    /// The modules' pixels, each `dark` or `light`, which give a pixel's
    /// bytes; the logo's picture is not drawn.
    fn raster(&self, dark: &[u8], light: &[u8]) -> Vec<u8> {
        let channels = dark.len();
        let module = self.module as usize;
        let width = (self.span() * self.module) as usize;
        let row_length = width * channels;
        let mut pixels = vec![0; row_length * width];
        // One row of pixels for each row of modules, copied down the module.
        for (y, band) in pixels.chunks_exact_mut(row_length * module).enumerate() {
            let (row, copies) = band.split_at_mut(row_length);
            for (x, cell) in row.chunks_exact_mut(channels * module).enumerate() {
                let color = if self.is_dark(x as u32, y as u32) {
                    dark
                } else {
                    light
                };
                for pixel in cell.chunks_exact_mut(channels) {
                    pixel.copy_from_slice(color);
                }
            }
            for copy in copies.chunks_exact_mut(row_length) {
                copy.copy_from_slice(row);
            }
        }
        pixels
    }

    fn encoded<T>(&self, data: T) -> Encoded<T> {
        let logo_area = self.square.map(|square| {
            let side = f64::from(square.side) / f64::from(self.modules);
            side * side
        });
        Encoded {
            data,
            width: self.span() * self.module,
            modules: self.modules,
            logo_area,
            warn: logo_area.is_some_and(|area| area > WARN_LOGO_AREA),
        }
    }
}

/// Where a logo goes: a square of whole modules in the middle of the code,
/// where no modules are drawn.
#[derive(Debug, Clone, Copy)]
struct Square {
    /// The square's first module across and down, quiet zone left out.
    start: u32,
    /// The square's side, in modules.
    side: u32,
    /// Modules between the square's edge and the picture's box: 1, or 0
    /// in a square too small to spare them.
    inset: u32,
}

impl Square {
    /// The square of a code `modules` wide that takes `area` of it.
    fn new(area: f64, modules: u32) -> Self {
        // Odd, like the code's side, so the square is centered on the
        // module grid. The nudge keeps an exact fit from rounding down.
        let fit = (area.sqrt() * f64::from(modules) + 1e-9).floor() as u32;
        let side = if fit % 2 == 1 {
            fit
        } else {
            fit.saturating_sub(1).max(1)
        };
        Self {
            start: (modules - side) / 2,
            side,
            inset: if side >= 3 { 1 } else { 0 },
        }
    }

    /// Whether the square spans column or row `at`, quiet zone left out.
    fn covers(self, at: u32) -> bool {
        (self.start..self.start + self.side).contains(&at)
    }

    /// The picture's box: its first module across and down, quiet zone
    /// left out, and its side in modules.
    fn picture_box(self) -> (u32, u32) {
        (self.start + self.inset, self.side - 2 * self.inset)
    }

    /// `image` scaled to fit the picture's box at `module` pixels a module.
    fn fit(self, image: &DynamicImage, module: u32) -> Result<RgbaImage> {
        let room = self.picture_box().1 * module;
        let (width, height) = (image.width(), image.height());
        let scale = f64::min(
            f64::from(room) / f64::from(width),
            f64::from(room) / f64::from(height),
        );
        let scaled = |length: u32| ((f64::from(length) * scale).round() as u32).clamp(1, room);
        Ok(render::resize(image, scaled(width), scaled(height))?.into_rgba8())
    }
}

/// The smallest QR code, from version `first` to 40, that holds `data` at
/// `level`. It is split into segments as qrcode splits it, but never in
/// Kanji mode: qrcode takes any byte pair that is valid Shift JIS for a
/// kanji, which would turn UTF-8 text such as "日本" into other characters.
fn symbol(data: &[u8], level: EcLevel, first: i16) -> Result<QrCode> {
    let segments: Vec<Segment> = Parser::new(data)
        .map(|segment| match segment.mode {
            Mode::Kanji => Segment {
                mode: Mode::Byte,
                ..segment
            },
            _ => segment,
        })
        .collect();
    let failed = |error: QrError| Error::Encode(error.to_string());
    for version in (first..=40).map(Version::Normal) {
        let mut bits = Bits::new(version);
        let pushed = bits
            .push_segments(data, Optimizer::new(segments.iter().copied(), version))
            .and_then(|()| bits.push_terminator(level));
        match pushed {
            Ok(()) => return QrCode::with_bits(bits, level).map_err(failed),
            Err(QrError::DataTooLong) => {}
            Err(error) => return Err(failed(error)),
        }
    }
    Err(Error::Encode(format!(
        "{} bytes is more than a QR code holds at level {level:?}",
        data.len()
    )))
}

/// `#rrggbb` as red, green, and blue.
fn parse_color(color: &str) -> Option<[u8; 3]> {
    match color.as_bytes() {
        [b'#', digits @ ..] if digits.len() == 6 && digits.iter().all(u8::is_ascii_hexdigit) => {
            let [_, red, green, blue] = u32::from_str_radix(&color[1..], 16).ok()?.to_be_bytes();
            Some([red, green, blue])
        }
        _ => None,
    }
}

fn write_png(
    pixels: &[u8],
    width: u32,
    height: u32,
    color_type: ExtendedColorType,
) -> Result<Vec<u8>> {
    let mut png = Vec::new();
    PngEncoder::new_with_quality(&mut png, CompressionType::Default, FilterType::Adaptive)
        .write_image(pixels, width, height, color_type)
        .map_err(|error| Error::Encode(error.to_string()))?;
    Ok(png)
}

/// One barcode [`decode`] found.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    /// What the code holds.
    pub text: String,
    /// `text` read by [`classify`].
    pub content: Content,
    /// rxing's name for the barcode format: `qrcode`, `mqr`, `rmqr`,
    /// `datamatrix`, `aztec`, `pdf 417`, or `maxicode`.
    pub format: String,
    /// Where the code is, in pixels of the image, in order around it so
    /// that they outline it: a QR code's four corners clockwise from the
    /// top left. How many points there are depends on the format.
    pub corners: Vec<Point>,
}

/// Every 2D barcode in `image`, read with rxing's multi-barcode reader
/// trying hard; empty when there is none. A code rxing reads twice in one
/// place is listed once. One-dimensional barcodes are left out: rxing
/// finds them in lines of text, too.
pub fn decode(image: &DynamicImage) -> Vec<Found> {
    let mut hints = DecodeHints {
        TryHarder: Some(true),
        ..DecodeHints::default()
    };
    // rxing reports "not found" as an error.
    let results = rxing::helpers::detect_multiple_in_luma_with_hints(
        luminance(image),
        image.width(),
        image.height(),
        &mut hints,
    )
    .unwrap_or_default();
    let mut found: Vec<Found> = Vec::with_capacity(results.len());
    for result in results {
        let text = result.getText();
        let mut corners: Vec<Point> = result
            .getPoints()
            .iter()
            .map(|point| Point {
                x: f64::from(point.x),
                y: f64::from(point.y),
            })
            .collect();
        around(&mut corners);
        if found
            .iter()
            .any(|seen| seen.text == text && overlap(&seen.corners, &corners))
        {
            continue;
        }
        found.push(Found {
            text: text.to_owned(),
            content: classify(text),
            format: result.getBarcodeFormat().to_string(),
            corners,
        });
    }
    found
}

/// The image's luminance, a byte a pixel, with transparent pixels over
/// white: a code saved on a transparent background would otherwise read
/// as dark modules on black.
fn luminance(image: &DynamicImage) -> Vec<u8> {
    if !image.color().has_alpha() {
        return image.to_luma8().into_raw();
    }
    image
        .to_luma_alpha8()
        .pixels()
        .map(|&LumaA([luma, alpha])| {
            let (luma, alpha) = (u32::from(luma), u32::from(alpha));
            ((luma * alpha + 255 * (255 - alpha) + 127) / 255) as u8
        })
        .collect()
}

/// Whether the boxes around two sets of points meet. Two codes without
/// points are taken to be in the same place.
fn overlap(a: &[Point], b: &[Point]) -> bool {
    match (bounds(a), bounds(b)) {
        (Some([a_left, a_top, a_right, a_bottom]), Some([b_left, b_top, b_right, b_bottom])) => {
            a_left <= b_right && b_left <= a_right && a_top <= b_bottom && b_top <= a_bottom
        }
        (None, None) => true,
        _ => false,
    }
}

/// Puts `points` in order around their middle, clockwise on screen, from
/// the top left for a square. rxing gives a QR code's corners as top left,
/// top right, bottom left, and bottom right, which do not outline it.
fn around(points: &mut [Point]) {
    let count = points.len() as f64;
    let (x, y) = points.iter().fold((0.0, 0.0), |(x, y), point| {
        (x + point.x / count, y + point.y / count)
    });
    let angle = |point: &Point| (point.y - y).atan2(point.x - x);
    points.sort_by(|a, b| angle(a).total_cmp(&angle(b)));
}

/// Left, top, right, and bottom of `points`; None without points.
fn bounds(points: &[Point]) -> Option<[f64; 4]> {
    let first = points.first()?;
    Some(points.iter().fold(
        [first.x, first.y, first.x, first.y],
        |[left, top, right, bottom], point| {
            [
                left.min(point.x),
                top.min(point.y),
                right.max(point.x),
                bottom.max(point.y),
            ]
        },
    ))
}

#[cfg(test)]
mod tests {
    use image::{GenericImage, Rgb, RgbImage};
    use resvg::tiny_skia::{Pixmap, Transform};
    use resvg::usvg;

    use super::*;

    fn text(text: &str) -> Content {
        Content::Text {
            text: text.to_owned(),
        }
    }

    fn network(ssid: &str, password: &str, security: WifiSecurity, hidden: bool) -> Content {
        Content::Wifi {
            ssid: ssid.to_owned(),
            password: password.to_owned(),
            security,
            hidden,
        }
    }

    fn email(address: &str, subject: Option<&str>, body: Option<&str>) -> Content {
        Content::Email {
            address: address.to_owned(),
            subject: subject.map(str::to_owned),
            body: body.map(str::to_owned),
        }
    }

    /// One content of each type, with the characters its format escapes.
    fn samples() -> Vec<Content> {
        vec![
            text("Grüße aus 日本語のテキスト, ☕ \"quoted\"; a:b\\c"),
            Content::Url {
                url: "https://example.com/a?b=c&d=%20e#f".to_owned(),
            },
            network("\"foo;bar\\baz\"", "p:a,s;s\\w\"d", WifiSecurity::Wpa, true),
            Content::Vcard {
                name: "Jane Q. Doe; Jr.".to_owned(),
                phone: Some("+1 555 010 9999".to_owned()),
                email: Some("jane@example.com".to_owned()),
                organization: Some("Acme, Inc.\\R&D".to_owned()),
                url: Some("https://example.com/~jane;x".to_owned()),
            },
            email(
                "jane+qr@example.com",
                Some("Hello & welcome?"),
                Some("Line one\nLine two: 100% ☺ a+b=c"),
            ),
            Content::Phone {
                number: "+1 (555) 010-9999 #2".to_owned(),
            },
        ]
    }

    fn png_options(ecc: Ecc) -> EncodeOptions {
        EncodeOptions {
            ecc,
            module: 3,
            ..EncodeOptions::default()
        }
    }

    fn read_png(png: &[u8]) -> Vec<Found> {
        decode(&image::load_from_memory(png).unwrap())
    }

    /// A logo of strong colors and some transparency, the hardest kind
    /// for a reader.
    fn logo_image() -> DynamicImage {
        DynamicImage::ImageRgba8(RgbaImage::from_fn(60, 40, |x, y| {
            let alpha = if x < 5 { 0 } else { 255 };
            Rgba([(x * 4) as u8, 40, (y * 6) as u8, alpha])
        }))
    }

    #[test]
    fn payloads_read_back_as_their_content() {
        let mut contents = samples();
        contents.extend([
            text("  leading and trailing space "),
            text("WIFI:not a field list"),
            network("Open Café", "", WifiSecurity::Open, false),
            network("CAFE01", "0123456789", WifiSecurity::Wep, false),
            network("net", "DEADBEEF", WifiSecurity::Wpa, false),
            network("net", "", WifiSecurity::Wpa, false),
            network("trailing\\", "\\", WifiSecurity::Wpa, false),
            Content::Vcard {
                name: "Line\nbreak, back\\slash".to_owned(),
                phone: None,
                email: None,
                organization: None,
                url: None,
            },
            email("a@example.com", None, None),
            email("a@example.com", Some(""), Some("only a body")),
        ]);
        for content in contents {
            let payload = payload(&content).unwrap();
            assert_eq!(classify(&payload), content, "{payload:?}");
        }
    }

    #[test]
    fn wifi_values_are_escaped_and_quoted() {
        // The example of ZXing's documentation, with a type.
        let ssid = network("\"foo;bar\\baz\"", "", WifiSecurity::Open, false);
        assert_eq!(
            payload(&ssid).unwrap(),
            r#"WIFI:T:nopass;S:\"foo\;bar\\baz\";;"#
        );
        let hex = network("CAFE01", "DEADBEEF", WifiSecurity::Wpa, true);
        assert_eq!(
            payload(&hex).unwrap(),
            r#"WIFI:T:WPA;S:"CAFE01";P:"DEADBEEF";H:true;;"#
        );
        // An open network's password is left out.
        let open = network("net", "unused", WifiSecurity::Open, false);
        assert_eq!(payload(&open).unwrap(), "WIFI:T:nopass;S:net;;");

        let read = [
            (
                r#"wifi:p:"ABCDEF0123";s:My\:Net;t:wep;h:TRUE;;"#,
                network("My:Net", "ABCDEF0123", WifiSecurity::Wep, true),
            ),
            // No type but a password; no closing `;;`.
            (
                "WIFI:S:net;P:pw",
                network("net", "pw", WifiSecurity::Wpa, false),
            ),
            (
                "WIFI:T:SAE;S:net;P:pw;;",
                network("net", "pw", WifiSecurity::Wpa, false),
            ),
            // The closing quote is escaped, so the quotes are the name's.
            (
                r#"WIFI:S:"ab\";;"#,
                network("\"ab\"", "", WifiSecurity::Open, false),
            ),
            // A backslash before anything else stays.
            (
                r"WIFI:S:a\b;;",
                network(r"a\b", "", WifiSecurity::Open, false),
            ),
        ];
        for (payload, content) in read {
            assert_eq!(classify(payload), content, "{payload}");
        }
    }

    #[test]
    fn each_format_is_recognized() {
        let cases = [
            (
                "HTTPS://Example.com/x",
                Content::Url {
                    url: "HTTPS://Example.com/x".to_owned(),
                },
            ),
            (
                "  http://example.com \n",
                Content::Url {
                    url: "http://example.com".to_owned(),
                },
            ),
            (
                "MAILTO:jane@example.com?Subject=Hi%20there&body=x%2By+z&cc=b@example.com",
                email("jane@example.com", Some("Hi there"), Some("x+y+z")),
            ),
            (
                r"MATMSG:TO:jane@example.com;SUB:Hi\; there;BODY:See you\: soon;;",
                email("jane@example.com", Some("Hi; there"), Some("See you: soon")),
            ),
            (
                "TEL:+1-555-0100",
                Content::Phone {
                    number: "+1-555-0100".to_owned(),
                },
            ),
        ];
        for (code, content) in cases {
            assert_eq!(classify(code), content, "{code}");
        }
        let garbled = [
            "https://exa mple.com",
            "http://",
            "mailto:?subject=no address",
            "MATMSG:SUB:no address;;",
            "tel:",
            "WIFI:T:WPA;P:no name;;",
            "WIFI:S:;;",
            "BEGIN:VCARD\nFN:no end\n",
            "plain text",
            "",
        ];
        for code in garbled {
            assert_eq!(classify(code), text(code), "{code}");
        }
    }

    #[test]
    fn vcards_are_unfolded_and_read() {
        // vCard 4.0 without FN: folded lines (CRLF and a space, LF and a
        // tab), groups, parameters with a quoted colon, a `tel:` URI.
        let card = "BEGIN:VCARD\r\nVERSION:4.0\r\nN:Doe;Jane;Q.;Dr.;PhD\r\n\
            item1.TEL;VALUE=uri;TYPE=\"voice,cell\":tel:+1-555-\r\n 0100\r\n\
            EMAIL;X-LABEL=\"Work: main\":jane@\n\texample.com\r\n\
            ORG:Acme\\, Inc.;Research\r\nURL:https://example.com/~jane\r\n\
            TEL:+1-555-0199\r\nEND:VCARD\r\n";
        assert_eq!(
            classify(card),
            Content::Vcard {
                name: "Dr. Jane Q. Doe PhD".to_owned(),
                phone: Some("+1-555-0100".to_owned()),
                email: Some("jane@example.com".to_owned()),
                organization: Some("Acme, Inc., Research".to_owned()),
                url: Some("https://example.com/~jane".to_owned()),
            }
        );
        // vCard 3.0 with LF line ends: FN wins over N, and empty fields
        // are missing.
        let card = "begin:vcard\nVERSION:3.0\nN:Doe;Jane\nFN:Jane\\nDoe\nTEL:\nend:vcard";
        assert_eq!(
            classify(card),
            Content::Vcard {
                name: "Jane\nDoe".to_owned(),
                phone: None,
                email: None,
                organization: None,
                url: None,
            }
        );
    }

    #[test]
    fn content_and_options_serialize_as_the_ui_sends_them() {
        let wifi = network("net", "pw", WifiSecurity::Wpa, false);
        assert_eq!(
            serde_json::to_string(&wifi).unwrap(),
            r#"{"kind":"wifi","ssid":"net","password":"pw","security":"wpa","hidden":false}"#
        );
        let card: Content =
            serde_json::from_str(r#"{"kind":"vcard","name":"Jane","phone":"1"}"#).unwrap();
        assert!(matches!(card, Content::Vcard { email: None, .. }));
        let options: EncodeOptions = serde_json::from_str(
            r##"{"ecc":"H","dark":"#112233","light":"transparent","quietZone":2,"module":3}"##,
        )
        .unwrap();
        assert_eq!(options.ecc, Ecc::H);
        assert_eq!(options.quiet_zone, 2);
    }

    #[test]
    fn every_type_reads_back_at_every_level() {
        for content in samples() {
            for ecc in [Ecc::L, Ecc::M, Ecc::Q, Ecc::H] {
                let encoded = encode_png(&content, &png_options(ecc), None).unwrap();
                assert_eq!(encoded.width, (encoded.modules + 8) * 3);
                assert_eq!((encoded.logo_area, encoded.warn), (None, false));
                let found = read_png(&encoded.data);
                assert_eq!(found.len(), 1, "{content:?} at {ecc:?}");
                assert_eq!(found[0].format, "qrcode");
                assert_eq!(found[0].content, content, "{ecc:?}");
            }
        }
    }

    #[test]
    fn utf8_text_is_not_written_as_kanji() {
        // qrcode's own segmentation puts this text in Kanji mode.
        let japanese = "日本語のテキスト";
        assert!(Parser::new(japanese.as_bytes()).any(|segment| segment.mode == Mode::Kanji));
        let encoded = encode_png(&text(japanese), &png_options(Ecc::M), None).unwrap();
        assert_eq!(read_png(&encoded.data)[0].text, japanese);
    }

    #[test]
    fn colored_and_transparent_codes_read_back() {
        let content = &samples()[1];
        for (dark, light) in [("#402000", "#FFE0B0"), ("#1a3c8f", "transparent")] {
            let options = EncodeOptions {
                dark: dark.to_owned(),
                light: light.to_owned(),
                quiet_zone: 2,
                ..png_options(Ecc::M)
            };
            let encoded = encode_png(content, &options, None).unwrap();
            let image = image::load_from_memory(&encoded.data).unwrap();
            assert_eq!(image.color().has_alpha(), light == "transparent");
            assert_eq!(image.width(), (encoded.modules + 4) * 3);
            assert_eq!(decode(&image)[0].content, *content, "{dark} on {light}");
        }
    }

    #[test]
    fn codes_with_a_logo_read_back() {
        let logo = logo_image();
        let samples = samples().into_iter().map(|content| (content, false));
        // A square of 15 % hides more of these codes, versions 2 and 18 at
        // level H, than they restore: they come out a version larger.
        let larger = [
            Content::Phone {
                number: "+15550100".to_owned(),
            },
            text(&"x".repeat(300)),
        ];
        for (content, grows) in samples.chain(larger.map(|content| (content, true))) {
            // The logo forces level H.
            let plain = encode_png(&content, &png_options(Ecc::H), None).unwrap();
            for area in [0.15, MAX_LOGO_AREA] {
                let logo = Some(Logo { image: &logo, area });
                let encoded = encode_png(&content, &png_options(Ecc::L), logo).unwrap();
                let covered = encoded.logo_area.unwrap();
                assert!(covered > area / 2.0 && covered <= area, "{covered}");
                assert_eq!(encoded.warn, covered > WARN_LOGO_AREA);
                assert!(encoded.modules >= plain.modules);
                if grows && area == 0.15 {
                    assert!(encoded.modules > plain.modules, "{content:?}");
                }
                let found = read_png(&encoded.data);
                assert_eq!(found.len(), 1, "{content:?} with {area}");
                assert_eq!(found[0].content, content);
            }
        }
    }

    #[test]
    fn a_logo_is_drawn_on_a_light_square() {
        let logo = DynamicImage::ImageRgb8(RgbImage::from_pixel(10, 10, Rgb([255, 0, 0])));
        let options = EncodeOptions {
            module: 4,
            quiet_zone: 0,
            ..EncodeOptions::default()
        };
        let logo = Some(Logo {
            image: &logo,
            area: 0.2,
        });
        let encoded = encode_png(&samples()[1], &options, logo).unwrap();
        let image = image::load_from_memory(&encoded.data).unwrap().into_rgb8();
        let modules = encoded.modules;
        let side = (encoded.logo_area.unwrap().sqrt() * f64::from(modules)).round() as u32;
        assert_eq!(side % 2, 1);
        assert_eq!(encoded.warn, encoded.logo_area.unwrap() > WARN_LOGO_AREA);
        let start = (modules - side) / 2 * 4;
        // The square's margin is white, and the middle is the logo.
        assert_eq!(image.get_pixel(start, start), &Rgb([255, 255, 255]));
        assert_eq!(
            image.get_pixel(start + 5, start + side * 4 - 1),
            &Rgb([255, 255, 255])
        );
        let middle = modules * 4 / 2;
        assert_eq!(image.get_pixel(middle, middle), &Rgb([255, 0, 0]));
    }

    #[test]
    fn logos_over_20_percent_are_refused() {
        let logo = logo_image();
        let options = EncodeOptions::default();
        for area in [0.21, 0.0, -0.1, f64::NAN] {
            let logo = Some(Logo { image: &logo, area });
            for result in [
                encode_png(&samples()[1], &options, logo).map(|_| ()),
                encode_svg(&samples()[1], &options, logo).map(|_| ()),
            ] {
                assert!(matches!(result, Err(Error::InvalidEdit(_))), "{area}");
            }
        }
    }

    #[test]
    fn bad_options_and_contents_are_refused() {
        let content = &samples()[1];
        let bad = [
            EncodeOptions {
                dark: "#12345".to_owned(),
                ..EncodeOptions::default()
            },
            EncodeOptions {
                dark: "black".to_owned(),
                ..EncodeOptions::default()
            },
            EncodeOptions {
                light: "#gg0000".to_owned(),
                ..EncodeOptions::default()
            },
            EncodeOptions {
                quiet_zone: MAX_QUIET_ZONE + 1,
                ..EncodeOptions::default()
            },
            EncodeOptions {
                module: 0,
                ..EncodeOptions::default()
            },
            EncodeOptions {
                module: MAX_MODULE + 1,
                ..EncodeOptions::default()
            },
        ];
        for options in bad {
            let result = encode_png(content, &options, None);
            assert!(matches!(result, Err(Error::InvalidEdit(_))), "{options:?}");
        }
        let empty = [
            text(""),
            network("", "pw", WifiSecurity::Wpa, false),
            email("", Some("subject"), None),
        ];
        for content in empty {
            assert!(matches!(payload(&content), Err(Error::InvalidEdit(_))));
        }
    }

    #[test]
    fn text_too_long_for_the_level_is_refused() {
        // Level H holds at most 1273 bytes, level L 2953.
        let long = text(&"x".repeat(1300));
        let refused = encode_png(&long, &png_options(Ecc::H), None);
        assert!(matches!(refused, Err(Error::Encode(_))));
        let encoded = encode_png(&long, &png_options(Ecc::L), None).unwrap();
        assert_eq!(read_png(&encoded.data)[0].content, long);
    }

    #[test]
    fn svg_draws_one_path_that_reads_back() {
        let content = &samples()[3];
        let encoded = encode_svg(content, &EncodeOptions::default(), None).unwrap();
        let svg = &encoded.data;
        assert_eq!(svg.matches("<path").count(), 1);
        assert!(svg.contains(r#"shape-rendering="crispEdges""#));
        let span = encoded.modules + 8;
        assert!(svg.contains(&format!(
            r##"<rect width="{span}" height="{span}" fill="#ffffff"/>"##
        )));

        let tree =
            usvg::Tree::from_str(svg, &usvg::Options::default(), &usvg::Resolvers::default())
                .unwrap();
        let mut pixmap = Pixmap::new(encoded.width, encoded.width).unwrap();
        resvg::render(&tree, Transform::identity(), &mut pixmap.as_mut());
        // Opaque, so premultiplied values are the colors.
        let image = RgbaImage::from_raw(encoded.width, encoded.width, pixmap.take()).unwrap();
        let found = decode(&DynamicImage::ImageRgba8(image));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].content, *content);

        let transparent = EncodeOptions {
            light: "transparent".to_owned(),
            ..EncodeOptions::default()
        };
        let logo = logo_image();
        let logo = Some(Logo {
            image: &logo,
            area: 0.1,
        });
        let encoded = encode_svg(content, &transparent, logo).unwrap();
        assert!(!encoded.data.contains("<rect"));
        assert!(
            encoded
                .data
                .contains(r#"href="data:image/png;base64,iVBORw0KGgo"#)
        );
    }

    #[test]
    fn decode_finds_two_codes_side_by_side() {
        let contents = [&samples()[1], &samples()[5]];
        let mut canvas = RgbImage::from_pixel(900, 400, Rgb([255, 255, 255]));
        let mut places = Vec::new();
        for (content, left) in contents.into_iter().zip([40, 480]) {
            let options = EncodeOptions {
                module: 6,
                ..EncodeOptions::default()
            };
            let encoded = encode_png(content, &options, None).unwrap();
            let code = image::load_from_memory(&encoded.data).unwrap().into_rgb8();
            canvas.copy_from(&code, left, 60).unwrap();
            places.push((content, f64::from(left), f64::from(encoded.width)));
        }
        let found = decode(&DynamicImage::ImageRgb8(canvas));
        assert_eq!(found.len(), 2, "{found:?}");
        for (content, left, width) in places {
            let code = found
                .iter()
                .find(|found| found.content == *content)
                .unwrap();
            let [top_left, top_right, bottom_right, bottom_left] = code.corners[..] else {
                panic!("{:?}", code.corners);
            };
            assert!(top_left.x < top_right.x && top_left.y < bottom_left.y);
            assert!(bottom_right.x > bottom_left.x && bottom_right.y > top_right.y);
            for corner in &code.corners {
                assert!((left..left + width).contains(&corner.x), "{corner:?}");
                assert!((60.0..60.0 + width).contains(&corner.y), "{corner:?}");
            }
        }
    }

    #[test]
    fn an_image_without_codes_yields_nothing() {
        let image = RgbImage::from_fn(640, 480, |x, y| {
            let shade = ((x + y) / 5) as u8;
            let stripe = if (x / 40 + y / 30) % 2 == 0 { 40 } else { 0 };
            Rgb([shade, shade.wrapping_add(stripe), 200 - stripe])
        });
        assert!(decode(&DynamicImage::ImageRgb8(image)).is_empty());
        assert!(decode(&DynamicImage::new_rgb8(0, 0)).is_empty());
    }

    #[test]
    fn dark_logo_qr_code_still_reads_back() {
        let dark_logo =
            DynamicImage::ImageRgba8(RgbaImage::from_pixel(64, 64, Rgba([0, 0, 0, 255])));
        let content = Content::Url {
            url: "https://example.com/dark-logo-test".to_owned(),
        };
        let options = EncodeOptions {
            module: 6,
            ..EncodeOptions::default()
        };
        let encoded = encode_png(
            &content,
            &options,
            Some(Logo {
                image: &dark_logo,
                area: 0.16,
            }),
        )
        .unwrap();
        let image = image::load_from_memory(&encoded.data).unwrap();
        let found = decode(&image);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].content, content);
    }

    #[test]
    fn vcard_skips_empty_duplicate_property_values() {
        let card = "BEGIN:VCARD\nVERSION:3.0\nFN:\nFN:Ada Lovelace\nEMAIL:\nEMAIL:ada@example.com\nEND:VCARD";
        assert_eq!(
            vcard(card),
            Some(Content::Vcard {
                name: "Ada Lovelace".to_owned(),
                phone: None,
                email: Some("ada@example.com".to_owned()),
                organization: None,
                url: None,
            })
        );
    }
}
