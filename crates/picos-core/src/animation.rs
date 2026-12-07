//! Counting the frames of GIF and WebP files from their container
//! structure, without decoding any pixels.

use std::io::{self, BufRead, ErrorKind, Seek};

/// GIF block introducers (GIF89a specification, §§ 20–27).
const GIF_EXTENSION: u8 = 0x21;
const GIF_IMAGE: u8 = 0x2C;

/// VP8X flag bit set when a WebP file holds an animation (`ANIM` and `ANMF`
/// chunks).
const WEBP_ANIMATION_FLAG: u8 = 0x02;

/// Counts the image descriptors of the GIF that `reader` starts with,
/// stopping once `limit` are found. Extension and image data are skipped
/// sub-block by sub-block, never LZW-decoded. A truncated or malformed file
/// counts the frames found before the damage.
pub(crate) fn gif_frame_count<R: BufRead + Seek>(reader: &mut R, limit: u32) -> io::Result<u32> {
    let mut frames = 0;
    match walk_gif(reader, limit, &mut frames) {
        Err(error) if error.kind() != ErrorKind::UnexpectedEof => Err(error),
        _ => Ok(frames),
    }
}

fn walk_gif<R: BufRead + Seek>(reader: &mut R, limit: u32, frames: &mut u32) -> io::Result<()> {
    // Header (6 bytes) and logical screen descriptor (7 bytes).
    let mut screen = [0; 13];
    reader.read_exact(&mut screen)?;
    if !screen.starts_with(b"GIF8") {
        return Ok(());
    }
    skip_color_table(reader, screen[10])?;

    while *frames < limit {
        match read_byte(reader)? {
            GIF_EXTENSION => {
                read_byte(reader)?; // label
                skip_sub_blocks(reader)?;
            }
            GIF_IMAGE => {
                *frames += 1;
                if *frames == limit {
                    break;
                }
                // Position, size (8 bytes), and packed fields.
                let mut descriptor = [0; 9];
                reader.read_exact(&mut descriptor)?;
                skip_color_table(reader, descriptor[8])?;
                read_byte(reader)?; // LZW minimum code size
                skip_sub_blocks(reader)?;
            }
            // The trailer (0x3B) or a damaged file.
            _ => break,
        }
    }
    Ok(())
}

/// Skips the color table that the packed field `flags` of a logical screen
/// or image descriptor announces, if any.
fn skip_color_table<R: Seek>(reader: &mut R, flags: u8) -> io::Result<()> {
    if flags & 0x80 != 0 {
        reader.seek_relative(3 << ((flags & 0x07) + 1))?;
    }
    Ok(())
}

/// Skips a chain of data sub-blocks up to and including its empty
/// terminator.
fn skip_sub_blocks<R: BufRead + Seek>(reader: &mut R) -> io::Result<()> {
    loop {
        match read_byte(reader)? {
            0 => return Ok(()),
            size => reader.seek_relative(i64::from(size))?,
        }
    }
}

fn read_byte<R: BufRead>(reader: &mut R) -> io::Result<u8> {
    let mut byte = [0];
    reader.read_exact(&mut byte)?;
    Ok(byte[0])
}

/// Whether `header`, the first bytes of a WebP file, announces an animation
/// in its VP8X chunk.
pub(crate) fn webp_is_animated(header: &[u8]) -> bool {
    // "RIFF", size, "WEBP", then the first chunk: "VP8X", size, flags.
    header.len() > 20
        && header.starts_with(b"RIFF")
        && &header[8..16] == b"WEBPVP8X"
        && header[20] & WEBP_ANIMATION_FLAG != 0
}

/// Counts the frames (`ANMF` chunks) of the WebP file that `reader` starts
/// with; 1 for a still image. A truncated file counts the frames found
/// before the damage.
pub(crate) fn webp_frame_count<R: BufRead + Seek>(reader: &mut R) -> io::Result<u32> {
    let header = reader.fill_buf()?;
    if !webp_is_animated(header) {
        return Ok(1);
    }
    let mut frames = 0;
    match walk_webp(reader, &mut frames) {
        Err(error) if error.kind() != ErrorKind::UnexpectedEof => Err(error),
        _ => Ok(frames.max(1)),
    }
}

fn walk_webp<R: BufRead + Seek>(reader: &mut R, frames: &mut u32) -> io::Result<()> {
    reader.seek_relative(12)?; // "RIFF", size, "WEBP"
    loop {
        let mut chunk = [0; 8];
        reader.read_exact(&mut chunk)?;
        if &chunk[..4] == b"ANMF" {
            *frames += 1;
        }
        let size = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        // Chunk payloads are padded to an even length.
        reader.seek_relative(i64::from(size) + i64::from(size & 1))?;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Cursor;

    use image::codecs::gif::{GifEncoder, Repeat};
    use image::codecs::webp::WebPEncoder;
    use image::{Delay, Frame, Rgba, RgbaImage};

    use super::*;

    /// A real GIF with `count` frames, a looping extension, and a graphic
    /// control extension and local color table per frame.
    pub(crate) fn gif_bytes(count: u8) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut out);
            encoder.set_repeat(Repeat::Infinite).unwrap();
            for index in 0..count {
                let image = RgbaImage::from_fn(16, 8, |x, y| {
                    Rgba([index * 60, (x * 16) as u8, (y * 32) as u8, 255])
                });
                let frame = Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(100, 1));
                encoder.encode_frame(frame).unwrap();
            }
        }
        out
    }

    /// The VP8L chunk of a lossless WebP that the image crate encodes.
    fn vp8l_chunk(width: u32, height: u32, shade: u8) -> Vec<u8> {
        let image = RgbaImage::from_pixel(width, height, Rgba([shade, 90, 200, 255]));
        let mut still = Vec::new();
        WebPEncoder::new_lossless(&mut still)
            .encode(
                image.as_raw(),
                width,
                height,
                image::ExtendedColorType::Rgba8,
            )
            .unwrap();
        // A simple lossless file is "RIFF", size, "WEBP", then one VP8L chunk.
        assert_eq!(&still[12..16], b"VP8L");
        still[12..].to_vec()
    }

    fn chunk(fourcc: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = fourcc.to_vec();
        out.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_le_bytes());
        out.extend_from_slice(payload);
        if payload.len() % 2 == 1 {
            out.push(0);
        }
        out
    }

    fn u24(value: u32) -> [u8; 3] {
        let [a, b, c, _] = value.to_le_bytes();
        [a, b, c]
    }

    /// A real animated WebP (VP8X, ANIM, and one ANMF chunk per frame, each
    /// wrapping a lossless bitstream) of `count` frames.
    pub(crate) fn animated_webp_bytes(count: u8) -> Vec<u8> {
        let (width, height) = (12, 10);
        let mut vp8x = vec![WEBP_ANIMATION_FLAG, 0, 0, 0];
        vp8x.extend_from_slice(&u24(width - 1));
        vp8x.extend_from_slice(&u24(height - 1));
        let mut body = b"WEBP".to_vec();
        body.extend(chunk(b"VP8X", &vp8x));
        body.extend(chunk(b"ANIM", &[0, 0, 0, 0, 0, 0])); // background, loop forever
        for index in 0..count {
            let mut frame = Vec::new();
            frame.extend_from_slice(&u24(0)); // x / 2
            frame.extend_from_slice(&u24(0)); // y / 2
            frame.extend_from_slice(&u24(width - 1));
            frame.extend_from_slice(&u24(height - 1));
            frame.extend_from_slice(&u24(100)); // duration in ms
            frame.push(0); // blend, no dispose
            frame.extend(vp8l_chunk(width, height, index * 80));
            body.extend(chunk(b"ANMF", &frame));
        }
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
        out.extend(body);
        out
    }

    /// A still lossless WebP.
    pub(crate) fn still_webp_bytes() -> Vec<u8> {
        let image = RgbaImage::from_pixel(12, 10, Rgba([10, 90, 200, 255]));
        let mut out = Vec::new();
        WebPEncoder::new_lossless(&mut out)
            .encode(image.as_raw(), 12, 10, image::ExtendedColorType::Rgba8)
            .unwrap();
        out
    }

    #[test]
    fn counts_gif_frames_up_to_the_limit() {
        let three = gif_bytes(3);
        assert_eq!(
            gif_frame_count(&mut Cursor::new(&three), u32::MAX).unwrap(),
            3
        );
        assert_eq!(gif_frame_count(&mut Cursor::new(&three), 2).unwrap(), 2);
        let one = gif_bytes(1);
        assert_eq!(
            gif_frame_count(&mut Cursor::new(&one), u32::MAX).unwrap(),
            1
        );
    }

    #[test]
    fn stops_at_the_limit_without_reading_further() {
        let three = gif_bytes(3);
        let mut reader = Cursor::new(&three);
        gif_frame_count(&mut reader, 2).unwrap();
        // Only the start of the second frame's descriptor was read.
        assert!(reader.position() < three.len() as u64 / 2 + 16);
    }

    #[test]
    fn truncated_gif_counts_the_frames_before_the_damage() {
        let three = gif_bytes(3);
        let cut = &three[..three.len() - 20];
        assert_eq!(gif_frame_count(&mut Cursor::new(cut), u32::MAX).unwrap(), 3);
        assert_eq!(
            gif_frame_count(&mut Cursor::new(&three[..20]), 9).unwrap(),
            0
        );
        assert_eq!(gif_frame_count(&mut Cursor::new(b"GIF8"), 9).unwrap(), 0);
    }

    #[test]
    fn recognizes_animated_webp() {
        let animated = animated_webp_bytes(3);
        // Positive control: the image crate decodes it as a three-frame
        // animation, so the hand-built file is valid.
        let decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(&animated)).unwrap();
        assert!(decoder.has_animation());
        let frames = image::AnimationDecoder::into_frames(decoder)
            .collect_frames()
            .unwrap();
        assert_eq!(frames.len(), 3);

        assert!(webp_is_animated(&animated));
        assert_eq!(webp_frame_count(&mut Cursor::new(&animated)).unwrap(), 3);

        let still = still_webp_bytes();
        assert!(!webp_is_animated(&still));
        assert_eq!(webp_frame_count(&mut Cursor::new(&still)).unwrap(), 1);
        assert!(!webp_is_animated(b"RIFF"));
    }
}
