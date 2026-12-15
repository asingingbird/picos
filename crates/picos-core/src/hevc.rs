//! What an HEVC sequence parameter set says about the samples of its
//! pictures (ITU-T H.265 § 7.3.2.2): their bit depth, and the color
//! description its VUI carries (§ E.2.1), read from an HEIF file's `hvcC`
//! property (ISO/IEC 14496-15 § 8.3.3.1). HEIF's `nclx` property takes the
//! place of the VUI's description where a file has both.

use crate::avif::be_u16;

/// The NAL unit type of a sequence parameter set.
const SPS: u8 = 33;

/// The VUI's color description: H.273 codes, as an `nclx` property holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ColorDescription {
    pub primaries: u8,
    pub transfer: u8,
    pub matrix: u8,
}

/// What picos reads from a sequence parameter set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sps {
    /// Bits per luma sample.
    pub bit_depth: u32,
    /// `None` when the VUI is missing or describes no colors.
    pub color: Option<ColorDescription>,
}

/// Reads the first sequence parameter set of the `hvcC` payload `hvcc`.
/// `None` when it holds none, it is damaged, or it lists short-term
/// reference picture sets, which come before the VUI and which no still
/// picture picos has seen uses.
pub(crate) fn sps(hvcc: &[u8]) -> Option<Sps> {
    let nal = first_sps(hvcc)?;
    // A two-byte NAL unit header, then the payload.
    let payload = unescape(nal.get(2..)?);
    let mut bits = Bits::new(&payload);
    bits.skip(4)?; // sps_video_parameter_set_id
    let sub_layers = bits.read(3)?; // sps_max_sub_layers_minus1
    bits.skip(1)?; // sps_temporal_id_nesting_flag
    profile_tier_level(&mut bits, sub_layers)?;
    bits.ue()?; // sps_seq_parameter_set_id
    if bits.ue()? == 3 {
        bits.skip(1)?; // separate_colour_plane_flag
    }
    bits.ue()?; // pic_width_in_luma_samples
    bits.ue()?; // pic_height_in_luma_samples
    if bits.flag()? {
        // The conformance window's four offsets.
        for _ in 0..4 {
            bits.ue()?;
        }
    }
    let bit_depth = bits.ue()?.checked_add(8)?;
    bits.ue()?; // bit_depth_chroma_minus8
    let poc_lsb_bits = bits.ue()?.checked_add(4)?;
    let first = if bits.flag()? { 0 } else { sub_layers };
    for _ in first..=sub_layers {
        // The decoded picture buffer's size, reorder count, and latency.
        for _ in 0..3 {
            bits.ue()?;
        }
    }
    // Coding and transform block sizes, and the transform hierarchy's
    // depths.
    for _ in 0..6 {
        bits.ue()?;
    }
    // scaling_list_enabled_flag, then sps_scaling_list_data_present_flag.
    if bits.flag()? && bits.flag()? {
        scaling_list_data(&mut bits)?;
    }
    bits.skip(2)?; // amp_enabled_flag, sample_adaptive_offset_enabled_flag
    if bits.flag()? {
        // PCM: sample depths, block sizes, the loop filter flag.
        bits.skip(8)?;
        bits.ue()?;
        bits.ue()?;
        bits.skip(1)?;
    }
    if bits.ue()? != 0 {
        return None;
    }
    if bits.flag()? {
        // Each long-term reference picture: its POC's low bits and a flag.
        let skip = usize::try_from(poc_lsb_bits).ok()?.checked_add(1)?;
        for _ in 0..bits.ue()? {
            bits.skip(skip)?;
        }
    }
    bits.skip(2)?; // sps_temporal_mvp_enabled_flag, strong_intra_smoothing_enabled_flag
    let color = if bits.flag()? {
        vui_color(&mut bits)?
    } else {
        None
    };
    Some(Sps { bit_depth, color })
}

/// The first NAL unit of type [`SPS`] in the arrays that follow the
/// 22-byte configuration at the start of `hvcc`.
fn first_sps(hvcc: &[u8]) -> Option<&[u8]> {
    let arrays = *hvcc.get(22)?;
    let mut at = 23;
    for _ in 0..arrays {
        let kind = hvcc.get(at)? & 0x3F;
        let count = be_u16(hvcc, at + 1)?;
        at += 3;
        for _ in 0..count {
            let length = usize::from(be_u16(hvcc, at)?);
            let nal = hvcc.get(at + 2..at + 2 + length)?;
            at += 2 + length;
            if kind == SPS {
                return Some(nal);
            }
        }
    }
    None
}

/// `payload` without its emulation prevention bytes: each 3 after two
/// zeros (H.265 § 7.4.2).
fn unescape(payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(payload.len());
    let mut zeros = 0;
    for &byte in payload {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        bytes.push(byte);
    }
    bytes
}

/// `profile_tier_level(1, sub_layers)` (§ 7.3.3): the general profile,
/// tier, and level, and each sub-layer's where present.
fn profile_tier_level(bits: &mut Bits<'_>, sub_layers: u32) -> Option<()> {
    // Profile space, tier, profile, its 32 compatibility flags, four
    // source flags, 43 constraint bits, one more, then the level.
    bits.skip(88 + 8)?;
    let mut present = [(false, false); 7];
    for layer in present.iter_mut().take(sub_layers as usize) {
        *layer = (bits.flag()?, bits.flag()?);
    }
    if sub_layers > 0 {
        // Two reserved bits for each sub-layer up to eight.
        bits.skip(2 * (8 - sub_layers as usize))?;
    }
    for &(profile, level) in present.iter().take(sub_layers as usize) {
        if profile {
            bits.skip(88)?;
        }
        if level {
            bits.skip(8)?;
        }
    }
    Some(())
}

/// `scaling_list_data()` (§ 7.3.4), skipped.
fn scaling_list_data(bits: &mut Bits<'_>) -> Option<()> {
    for size in 0..4 {
        let step = if size == 3 { 3 } else { 1 };
        for _ in (0..6).step_by(step) {
            if !bits.flag()? {
                bits.ue()?; // scaling_list_pred_matrix_id_delta
                continue;
            }
            if size > 1 {
                bits.se()?; // scaling_list_dc_coef_minus8
            }
            for _ in 0..64.min(1 << (4 + 2 * size)) {
                bits.se()?; // scaling_list_delta_coef
            }
        }
    }
    Some(())
}

/// The color description of `vui_parameters()` (§ E.2.1), which comes
/// before anything else that could make it unreadable.
fn vui_color(bits: &mut Bits<'_>) -> Option<Option<ColorDescription>> {
    if bits.flag()? && bits.read(8)? == 255 {
        // An extended sample aspect ratio: its width and height.
        bits.skip(32)?;
    }
    if bits.flag()? {
        bits.skip(1)?; // overscan_appropriate_flag
    }
    if !bits.flag()? {
        // No video signal type.
        return Some(None);
    }
    bits.skip(4)?; // video_format, video_full_range_flag
    if !bits.flag()? {
        return Some(None);
    }
    let mut code = || u8::try_from(bits.read(8)?).ok();
    Some(Some(ColorDescription {
        primaries: code()?,
        transfer: code()?,
        matrix: code()?,
    }))
}

/// Bits of a payload, most significant first.
struct Bits<'a> {
    bytes: &'a [u8],
    /// The next bit's position.
    at: usize,
}

impl<'a> Bits<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    fn flag(&mut self) -> Option<bool> {
        Some(self.read(1)? == 1)
    }

    /// The next `count` bits, at most 32, as a number.
    fn read(&mut self, count: u32) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..count {
            let byte = *self.bytes.get(self.at / 8)?;
            let bit = (byte >> (7 - self.at % 8)) & 1;
            value = (value << 1) | u32::from(bit);
            self.at += 1;
        }
        Some(value)
    }

    fn skip(&mut self, count: usize) -> Option<()> {
        let at = self.at.checked_add(count)?;
        (at <= self.bytes.len() * 8).then(|| self.at = at)
    }

    /// An unsigned Exp-Golomb number, `ue(v)` (§ 9.2).
    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while !self.flag()? {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        let rest = self.read(zeros)?;
        ((1u64 << zeros) - 1 + u64::from(rest)).try_into().ok()
    }

    /// A signed Exp-Golomb number, `se(v)`.
    fn se(&mut self) -> Option<i64> {
        let code = i64::from(self.ue()?);
        Some(if code % 2 == 1 {
            (code + 1) / 2
        } else {
            -code / 2
        })
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::avif::primary_item_properties;
    use crate::heif::read_head;

    /// The `hvcC` payload of the HEIF file `file`'s primary picture.
    fn hvcc(file: &[u8]) -> Vec<u8> {
        let head = read_head(&mut Cursor::new(file)).unwrap();
        primary_item_properties(&head)
            .unwrap()
            .into_iter()
            .find(|property| property.kind == *b"hvcC")
            .unwrap()
            .body
            .to_vec()
    }

    #[test]
    fn reads_the_bit_depth_and_the_color_description() {
        // libheif's defaults: BT.709 primaries, the sRGB transfer, and the
        // BT.601 matrix. The SPS has emulation prevention bytes before its
        // VUI.
        let expected = Sps {
            bit_depth: 8,
            color: Some(ColorDescription {
                primaries: 1,
                transfer: 13,
                matrix: 6,
            }),
        };
        for file in [
            &include_bytes!("../fixtures/quadrants.heic")[..],
            include_bytes!("../fixtures/quadrants-turned.heic"),
        ] {
            assert_eq!(sps(&hvcc(file)), Some(expected));
        }
        assert_eq!(
            sps(&hvcc(include_bytes!("../fixtures/photo-10bit.heic"))).map(|sps| sps.bit_depth),
            Some(10)
        );
    }

    #[test]
    fn damaged_configurations_read_as_nothing() {
        let hvcc = hvcc(include_bytes!("../fixtures/quadrants.heic"));
        let whole = sps(&hvcc);
        assert!(whole.is_some());
        // Cut before its SPS ends, nothing reads; after, all of it.
        let cut: Vec<_> = (0..=hvcc.len())
            .map(|length| sps(&hvcc[..length]))
            .collect();
        let end = cut.iter().position(Option::is_some).unwrap();
        assert!(cut[..end].iter().all(Option::is_none));
        assert!(cut[end..].iter().all(|read| *read == whole));
        // Garbage after a cut neither panics nor loops.
        for length in 0..hvcc.len() {
            let mut damaged = hvcc[..length].to_vec();
            damaged.resize(hvcc.len(), 0xFF);
            let _ = sps(&damaged);
        }
    }

    #[test]
    fn exp_golomb_numbers_read_as_h265_codes_them() {
        // 1 → 0, 010 → 1, 011 → 2, 00100 → 3; se: 1, -1.
        let mut bits = Bits::new(&[0b1010_0110, 0b0100_0100, 0b1100_0000]);
        assert_eq!(
            [bits.ue(), bits.ue(), bits.ue(), bits.ue()],
            [Some(0), Some(1), Some(2), Some(3)]
        );
        assert_eq!([bits.se(), bits.se()], [Some(1), Some(-1)]);
        // 32 leading zeros: no number.
        assert_eq!(Bits::new(&[0; 5]).ue(), None);
    }
}
