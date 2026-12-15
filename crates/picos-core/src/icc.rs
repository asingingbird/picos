//! Reading ICC color profiles: their description (ICC.1:2001-04 § 6.5.17
//! for version 2, ICC.1:2022 § 10.15 for version 4), the header fields
//! that say which pixels they describe (ICC.1:2022 § 7.2), and the profile
//! a TIFF file embeds.

use std::io::{self, Read, Seek, SeekFrom};

/// Offset of the tag table, right after the 128-byte profile header.
const TAG_TABLE: usize = 128;

/// The TIFF tag that holds an embedded ICC profile (TIFF/EP, ICC.1 Annex B).
const TIFF_ICC_PROFILE: u16 = 34_675;

/// Larger than any real profile; a count past it means a damaged file.
const MAX_TIFF_PROFILE: usize = 64 << 20;

/// Whether `profile` describes the RGB pixels of an image: an input,
/// display, output, or color space profile with RGB data. picos embeds such
/// a profile in the 8-bit RGB(A) copies it encodes; a gray or CMYK profile
/// would not fit them, and a device link or abstract profile describes no
/// image's colors.
pub(crate) fn describes_rgb(profile: &[u8]) -> bool {
    profile.get(36..40) == Some(b"acsp".as_slice())
        && profile.get(16..20) == Some(b"RGB ".as_slice())
        && matches!(
            profile.get(12..16),
            Some(b"scnr" | b"mntr" | b"prtr" | b"spac")
        )
}

/// The profile's description (its `desc` tag), e.g. "Display P3": the
/// ASCII text of a version 2 `textDescriptionType`, or the English record
/// (else the first) of a version 4 `multiLocalizedUnicodeType`. `None` when
/// the profile has no readable description.
pub(crate) fn profile_description(profile: &[u8]) -> Option<String> {
    let tag = find_tag(profile, b"desc")?;
    let text = match tag.get(..4)? {
        b"desc" => ascii_description(tag)?,
        b"mluc" => localized_description(tag)?,
        _ => return None,
    };
    let text = text.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    (!text.is_empty()).then(|| text.to_owned())
}

/// The data of the tag with `signature`, from its type signature on.
fn find_tag<'a>(profile: &'a [u8], signature: &[u8; 4]) -> Option<&'a [u8]> {
    let count = usize::try_from(be_u32(profile, TAG_TABLE)?).ok()?;
    let (entries, _) = profile.get(TAG_TABLE + 4..)?.as_chunks::<12>();
    let entry = entries
        .iter()
        .take(count)
        .find(|entry| entry.starts_with(signature))?;
    let offset = usize::try_from(be_u32(entry, 4)?).ok()?;
    let size = usize::try_from(be_u32(entry, 8)?).ok()?;
    profile.get(offset..offset.checked_add(size)?)
}

/// `textDescriptionType`: type signature, 4 reserved bytes, the ASCII
/// length including its terminating NUL, then the text.
fn ascii_description(tag: &[u8]) -> Option<String> {
    let length = usize::try_from(be_u32(tag, 8)?).ok()?;
    let rest = tag.get(12..)?;
    // Some profiles overstate the length; read what the tag holds.
    let text = &rest[..length.min(rest.len())];
    let text = text.split(|&byte| byte == 0).next().unwrap_or_default();
    Some(String::from_utf8_lossy(text).into_owned())
}

/// `multiLocalizedUnicodeType`: type signature, 4 reserved bytes, record
/// count, record size, then records of language code, country code, and
/// the length and offset (from the start of the tag) of UTF-16BE text.
fn localized_description(tag: &[u8]) -> Option<String> {
    let count = usize::try_from(be_u32(tag, 8)?).ok()?;
    let record_size = usize::try_from(be_u32(tag, 12)?).ok()?;
    if record_size < 12 {
        return None;
    }
    let records = || {
        tag.get(16..)
            .unwrap_or_default()
            .chunks_exact(record_size)
            .take(count)
    };
    let record = records()
        .find(|record| record.starts_with(b"en"))
        .or_else(|| records().next())?;
    let length = usize::try_from(be_u32(record, 4)?).ok()?;
    let offset = usize::try_from(be_u32(record, 8)?).ok()?;
    let text = tag.get(offset..offset.checked_add(length)?)?;
    let (pairs, _) = text.as_chunks::<2>();
    let units = pairs.iter().map(|&pair| u16::from_be_bytes(pair));
    Some(
        char::decode_utf16(units)
            .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect(),
    )
}

fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let field = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(field.try_into().ok()?))
}

/// The profile in the ICCProfile entry of the first IFD of the TIFF file
/// `reader` holds, read directly: the `image` crate (0.25.10, `tiff`
/// 0.11.3) reads it back wrong unless it is a single byte, for picos's own
/// TIFF copies too, while other readers such as Pillow read them right.
/// `None` for BigTIFF, damaged files, and files without one. Leaves
/// `reader` at the start of the file.
pub(crate) fn tiff_profile<R: Read + Seek>(reader: &mut R) -> io::Result<Option<Vec<u8>>> {
    let profile = read_tiff_profile(reader);
    reader.rewind()?;
    Ok(profile)
}

fn read_tiff_profile(reader: &mut (impl Read + Seek)) -> Option<Vec<u8>> {
    let mut header = [0; 8];
    reader.rewind().ok()?;
    reader.read_exact(&mut header).ok()?;
    let big = match &header[..2] {
        b"MM" => true,
        b"II" => false,
        _ => return None,
    };
    let u16_of = |bytes: &[u8]| {
        let pair = [bytes[0], bytes[1]];
        if big {
            u16::from_be_bytes(pair)
        } else {
            u16::from_le_bytes(pair)
        }
    };
    let u32_of = |bytes: &[u8]| {
        let quad = [bytes[0], bytes[1], bytes[2], bytes[3]];
        if big {
            u32::from_be_bytes(quad)
        } else {
            u32::from_le_bytes(quad)
        }
    };
    // 43 would be BigTIFF, whose entries are laid out differently.
    if u16_of(&header[2..4]) != 42 {
        return None;
    }
    let file_len = reader.seek(SeekFrom::End(0)).ok()?;
    let ifd_offset = u64::from(u32_of(&header[4..]));
    if ifd_offset.checked_add(2)? > file_len {
        return None;
    }
    reader.seek(SeekFrom::Start(ifd_offset)).ok()?;
    let mut count = [0; 2];
    reader.read_exact(&mut count).ok()?;
    let entries_bytes = usize::from(u16_of(&count)) * 12;
    if ifd_offset
        .checked_add(2)?
        .checked_add(entries_bytes as u64)?
        > file_len
    {
        return None;
    }
    let mut entries = vec![0; entries_bytes];
    reader.read_exact(&mut entries).ok()?;
    let (entries, _) = entries.as_chunks::<12>();
    let entry = entries
        .iter()
        .find(|entry| u16_of(&entry[..2]) == TIFF_ICC_PROFILE)?;
    // BYTE or UNDEFINED: one byte per value.
    if !matches!(u16_of(&entry[2..4]), 1 | 7) {
        return None;
    }
    let length = usize::try_from(u32_of(&entry[4..8])).ok()?;
    if length <= 4 {
        return Some(entry[8..8 + length].to_vec());
    }
    if length > MAX_TIFF_PROFILE {
        return None;
    }
    let profile_offset = u64::from(u32_of(&entry[8..]));
    if profile_offset.checked_add(length as u64)? > file_len {
        return None;
    }
    reader.seek(SeekFrom::Start(profile_offset)).ok()?;
    let mut profile = vec![0; length];
    reader.read_exact(&mut profile).ok()?;
    Some(profile)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A profile whose tag table lists `tags` (signature, data) in order,
    /// with the data stored one after another behind the table.
    pub(crate) fn profile(tags: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut header = vec![0; TAG_TABLE];
        header[8] = 4; // version 4.0
        header[36..40].copy_from_slice(b"acsp");
        header.extend_from_slice(&u32::try_from(tags.len()).unwrap().to_be_bytes());

        let mut offset = TAG_TABLE + 4 + 12 * tags.len();
        let mut data = Vec::new();
        for (signature, bytes) in tags {
            header.extend_from_slice(*signature);
            header.extend_from_slice(&u32::try_from(offset).unwrap().to_be_bytes());
            header.extend_from_slice(&u32::try_from(bytes.len()).unwrap().to_be_bytes());
            data.extend_from_slice(bytes);
            offset += bytes.len();
        }
        header.extend(data);
        let size = u32::try_from(header.len()).unwrap();
        header[..4].copy_from_slice(&size.to_be_bytes());
        header
    }

    /// A version 2 `textDescriptionType` holding `text`, with the empty
    /// Unicode and ScriptCode parts that follow it.
    pub(crate) fn text_description(text: &str) -> Vec<u8> {
        let mut tag = b"desc\0\0\0\0".to_vec();
        tag.extend_from_slice(&u32::try_from(text.len() + 1).unwrap().to_be_bytes());
        tag.extend_from_slice(text.as_bytes());
        tag.push(0);
        tag.extend_from_slice(&[0; 8]); // Unicode language and count
        tag.extend_from_slice(&[0; 3]); // ScriptCode code and count
        tag.extend_from_slice(&[0; 67]); // ScriptCode text
        tag
    }

    /// A display profile for RGB pixels named `description`, which picos
    /// keeps when it re-encodes an image ([`describes_rgb`]).
    pub(crate) fn rgb_profile(description: &str) -> Vec<u8> {
        with_header(
            &profile(&[(b"desc", text_description(description))]),
            b"mntr",
            b"RGB ",
        )
    }

    /// `icc` with its device class and data color space replaced.
    pub(crate) fn with_header(icc: &[u8], class: &[u8; 4], space: &[u8; 4]) -> Vec<u8> {
        let mut icc = icc.to_vec();
        icc[12..16].copy_from_slice(class);
        icc[16..20].copy_from_slice(space);
        icc
    }

    /// A `multiLocalizedUnicodeType` with one record per (language,
    /// country, text).
    fn localized(records: &[(&[u8; 2], &[u8; 2], &str)]) -> Vec<u8> {
        let mut tag = b"mluc\0\0\0\0".to_vec();
        tag.extend_from_slice(&u32::try_from(records.len()).unwrap().to_be_bytes());
        tag.extend_from_slice(&12u32.to_be_bytes());
        let mut offset = 16 + 12 * records.len();
        let mut strings = Vec::new();
        for (language, country, text) in records {
            let encoded: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
            tag.extend_from_slice(*language);
            tag.extend_from_slice(*country);
            tag.extend_from_slice(&u32::try_from(encoded.len()).unwrap().to_be_bytes());
            tag.extend_from_slice(&u32::try_from(offset).unwrap().to_be_bytes());
            offset += encoded.len();
            strings.extend(encoded);
        }
        tag.extend(strings);
        tag
    }

    fn white_point() -> Vec<u8> {
        let mut tag = b"XYZ \0\0\0\0".to_vec();
        tag.extend_from_slice(&[0; 12]);
        tag
    }

    #[test]
    fn keeps_only_profiles_of_rgb_images() {
        let rgb = rgb_profile("Display P3");
        assert!(describes_rgb(&rgb));
        for class in [b"scnr", b"prtr", b"spac"] {
            assert!(describes_rgb(&with_header(&rgb, class, b"RGB ")));
        }
        assert!(!describes_rgb(&with_header(&rgb, b"mntr", b"GRAY")));
        assert!(!describes_rgb(&with_header(&rgb, b"prtr", b"CMYK")));
        assert!(!describes_rgb(&with_header(&rgb, b"link", b"RGB ")));
        assert!(!describes_rgb(&with_header(&rgb, b"abst", b"RGB ")));

        let mut unsigned = rgb.clone();
        unsigned[36..40].copy_from_slice(b"none");
        assert!(!describes_rgb(&unsigned));
        assert!(!describes_rgb(&rgb[..20]));
    }

    #[test]
    fn reads_a_version_2_text_description() {
        let icc = profile(&[
            (b"wtpt", white_point()),
            (b"desc", text_description("sRGB IEC61966-2.1")),
        ]);
        assert_eq!(
            profile_description(&icc).as_deref(),
            Some("sRGB IEC61966-2.1")
        );
    }

    #[test]
    fn reads_the_english_record_of_a_version_4_description() {
        let icc = profile(&[(
            b"desc",
            localized(&[
                (b"fr", b"FR", "Écran P3"),
                (b"en", b"US", "Display P3"),
                (b"ja", b"JP", "ディスプレイ P3"),
            ]),
        )]);
        assert_eq!(profile_description(&icc).as_deref(), Some("Display P3"));

        let icc = profile(&[(
            b"desc",
            localized(&[(b"de", b"DE", "Bildschirm"), (b"ja", b"JP", "画面")]),
        )]);
        assert_eq!(profile_description(&icc).as_deref(), Some("Bildschirm"));
    }

    #[test]
    fn tolerates_an_overstated_ascii_length() {
        let mut tag = text_description("Adobe RGB (1998)");
        tag[8..12].copy_from_slice(&1000u32.to_be_bytes());
        let icc = profile(&[(b"desc", tag)]);
        assert_eq!(
            profile_description(&icc).as_deref(),
            Some("Adobe RGB (1998)")
        );
    }

    #[test]
    fn damaged_or_missing_descriptions_are_none() {
        assert_eq!(profile_description(&[]), None);
        assert_eq!(profile_description(&[0; 200]), None);
        assert_eq!(
            profile_description(&profile(&[(b"wtpt", white_point())])),
            None
        );
        assert_eq!(
            profile_description(&profile(&[(b"desc", text_description("  "))])),
            None
        );

        // A tag pointing past the end of the profile.
        let mut icc = profile(&[(b"desc", text_description("Lost"))]);
        icc.truncate(icc.len() - 10);
        assert_eq!(profile_description(&icc), None);

        // A tag count far larger than the table.
        let mut icc = profile(&[(b"wtpt", white_point())]);
        icc[TAG_TABLE..TAG_TABLE + 4].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(profile_description(&icc), None);

        // A record pointing outside its tag.
        let mut tag = localized(&[(b"en", b"US", "Display P3")]);
        tag[24..28].copy_from_slice(&5000u32.to_be_bytes());
        assert_eq!(profile_description(&profile(&[(b"desc", tag)])), None);
    }

    /// A big-endian TIFF header and IFD0 holding `entries` (tag, type,
    /// count, value or offset), followed by `data`.
    fn tiff(entries: &[(u16, u16, u32, [u8; 4])], data: &[u8]) -> Vec<u8> {
        let mut tiff = b"MM\0\x2a\0\0\0\x08".to_vec();
        tiff.extend_from_slice(&u16::try_from(entries.len()).unwrap().to_be_bytes());
        for (tag, kind, count, value) in entries {
            tiff.extend_from_slice(&tag.to_be_bytes());
            tiff.extend_from_slice(&kind.to_be_bytes());
            tiff.extend_from_slice(&count.to_be_bytes());
            tiff.extend_from_slice(value);
        }
        tiff.extend_from_slice(&[0; 4]);
        tiff.extend_from_slice(data);
        tiff
    }

    #[test]
    fn tiff_profiles_come_from_the_first_ifd_in_either_byte_order() {
        use std::io::Cursor;

        let read = |bytes: Vec<u8>| {
            let mut reader = Cursor::new(bytes);
            let profile = tiff_profile(&mut reader).unwrap();
            assert_eq!(reader.position(), 0, "left where it started");
            profile
        };
        // Behind the IFD: header 8, count 2, two entries 24, next IFD 4.
        let offset = 8 + 2 + 2 * 12 + 4_u32;
        let width = (256, 3, 1, [0, 6, 0, 0]);
        let stored = tiff(
            &[width, (TIFF_ICC_PROFILE, 7, 6, offset.to_be_bytes())],
            b"abcdef",
        );
        assert_eq!(read(stored).as_deref(), Some(&b"abcdef"[..]));
        // Four bytes or fewer sit in the entry itself.
        let inline = tiff(&[(TIFF_ICC_PROFILE, 1, 3, *b"xyz\0")], b"");
        assert_eq!(read(inline).as_deref(), Some(&b"xyz"[..]));

        assert_eq!(read(tiff(&[width], b"")), None);
        // A profile as SHORTs, one past the end of the file, and BigTIFF.
        assert_eq!(read(tiff(&[(TIFF_ICC_PROFILE, 3, 1, [0; 4])], b"")), None);
        let past_end = tiff(&[(TIFF_ICC_PROFILE, 7, 100, 18_u32.to_be_bytes())], b"");
        assert_eq!(read(past_end), None);
        assert_eq!(read(b"MM\0\x2b\0\x08\0\0\0\0\0\0\0\0\0\x10".to_vec()), None);
    }
}
