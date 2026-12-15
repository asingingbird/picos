//! HEIF through ImageIO, which decodes HEIC on every macOS version picos
//! supports. ImageIO hands out the picture as stored and reports the
//! container's rotation and mirroring as its orientation property, which
//! picos applies.

use std::path::Path;

use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType, CFURL};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGColorSpaceModel, CGContext, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo, kCGColorSpaceSRGB,
};
use objc2_image_io::{CGImageSource, CGImageSourceStatus, kCGImagePropertyOrientation};

use crate::{Codec, Error, Image, Pixels, checked_buffer_bytes, too_large, try_vec};

pub(crate) fn check(_codec: Codec) -> Result<(), Error> {
    Ok(())
}

pub(crate) fn decode(path: &Path, _codec: Codec) -> Result<Image, Error> {
    let url = CFURL::from_file_path(path)
        .ok_or_else(|| Error::Unsupported("the path cannot be a file URL".to_owned()))?;
    // Read before ImageIO, which says only that it could not open a file.
    std::fs::File::open(path)?;
    // SAFETY: no options dictionary is passed.
    let source = unsafe { CGImageSource::with_url(&url, None) }
        .ok_or_else(|| Error::Damaged("ImageIO could not open the file".to_owned()))?;
    // SAFETY: no options dictionary is passed; a missing first picture
    // makes ImageIO return `None`, not fail.
    let image = unsafe { source.image_at_index(0, None) }.ok_or_else(|| refused(&source))?;
    let image: &CGImage = &image;
    // SAFETY: as above.
    let orientation = unsafe { source.properties_at_index(0, None) }
        .and_then(|properties| orientation(&properties))
        .unwrap_or(1);

    let width = CGImage::width(Some(image));
    let height = CGImage::height(Some(image));
    let deep = CGImage::bits_per_component(Some(image)) > 8;
    let alpha = !matches!(
        CGImage::alpha_info(Some(image)),
        CGImageAlphaInfo::None | CGImageAlphaInfo::NoneSkipLast | CGImageAlphaInfo::NoneSkipFirst
    );
    // Drawn in the picture's own color space, so that nothing is converted
    // and its profile describes the pixels; one that is not RGB (gray) is
    // drawn in sRGB.
    let space = CGImage::color_space(Some(image))
        .filter(|space| CGColorSpace::model(Some(space)) == CGColorSpaceModel::RGB)
        .or_else(|| {
            // SAFETY: `kCGColorSpaceSRGB` is a constant CoreGraphics
            // defines.
            CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))
        })
        .ok_or_else(|| Error::Unsupported("no RGB color space".to_owned()))?;
    let space: &CGColorSpace = &space;
    let icc_profile = CGColorSpace::icc_data(Some(space)).map(|data| data.to_vec());

    let (width_u32, height_u32) = (
        u32::try_from(width).map_err(|_| too_large())?,
        u32::try_from(height).map_err(|_| too_large())?,
    );
    let channel_bytes = if deep { 2 } else { 1 };
    // CoreGraphics draws only into four channels, alpha premultiplied or
    // skipped (Quartz 2D Programming Guide, "Supported Pixel Formats").
    let (row, bytes) = checked_buffer_bytes(width_u32, height_u32, 4, channel_bytes)?;
    let mut buffer = try_vec::<u8>(bytes)?;
    buffer.resize(bytes, 0u8);
    let alpha_info = if alpha {
        CGImageAlphaInfo::PremultipliedLast
    } else {
        CGImageAlphaInfo::NoneSkipLast
    };
    let byte_order = if deep {
        CGImageByteOrderInfo::Order16Little
    } else {
        CGImageByteOrderInfo::OrderDefault
    };
    // SAFETY: `buffer` holds `height` rows of `row` bytes and outlives the
    // context, which is dropped before the buffer is read; the format is
    // one CoreGraphics supports for bitmap contexts.
    let context = unsafe {
        CGBitmapContextCreate(
            buffer.as_mut_ptr().cast(),
            width,
            height,
            8 * channel_bytes,
            row,
            Some(space),
            alpha_info.0 | byte_order.0,
        )
    }
    .ok_or_else(|| Error::Unsupported("CoreGraphics refused the pixel format".to_owned()))?;
    let rect = CGRect::new(
        CGPoint::new(0.0, 0.0),
        CGSize::new(width as f64, height as f64),
    );
    CGContext::draw_image(Some(&context), rect, Some(image));
    drop(context);

    let pixels = if deep {
        let chunks = buffer.as_chunks::<2>().0;
        let mut samples = try_vec::<u16>(chunks.len())?;
        samples.extend(chunks.iter().map(|sample| u16::from_le_bytes(*sample)));
        drop(buffer);
        if alpha {
            unpremultiply(&mut samples, u16::MAX);
            Pixels::Rgba16(samples)
        } else {
            Pixels::Rgb16(rgb(&samples)?)
        }
    } else if alpha {
        unpremultiply(&mut buffer, u8::MAX);
        Pixels::Rgba8(buffer)
    } else {
        Pixels::Rgb8(rgb(&buffer)?)
    };
    Image::new(width_u32, height_u32, pixels, icc_profile, orientation)
}

/// The EXIF orientation among an image's properties.
fn orientation(properties: &CFDictionary) -> Option<u8> {
    // SAFETY: ImageIO's property dictionaries have string keys and
    // CoreFoundation values.
    let properties: &CFDictionary<CFString, CFType> = unsafe { properties.cast_unchecked() };
    // SAFETY: `kCGImagePropertyOrientation` is a constant ImageIO defines.
    let value = properties.get(unsafe { kCGImagePropertyOrientation })?;
    let value: CFRetained<CFNumber> = value.downcast().ok()?;
    u8::try_from(value.as_i32()?)
        .ok()
        .filter(|orientation| (1..=8).contains(orientation))
}

/// Why ImageIO made no picture of `source`.
fn refused(source: &CGImageSource) -> Error {
    // SAFETY: a plain query of a live image source.
    match unsafe { source.status_at_index(0) } {
        CGImageSourceStatus::StatusUnknownType => {
            Error::Unsupported("ImageIO does not know this kind of file".to_owned())
        }
        _ => Error::Damaged("ImageIO could not decode the picture".to_owned()),
    }
}

/// Drops the fourth sample of every pixel.
fn rgb<T: Copy>(rgbx: &[T]) -> Result<Vec<T>, Error> {
    let chunks = rgbx.as_chunks::<4>().0;
    let out_len = chunks.len().checked_mul(3).ok_or_else(too_large)?;
    let mut out = try_vec::<T>(out_len)?;
    for &[r, g, b, _] in chunks {
        out.extend_from_slice(&[r, g, b]);
    }
    Ok(out)
}

/// Divides the color samples of every RGBA pixel by its alpha.
fn unpremultiply<T: Copy + Into<u32> + TryFrom<u32>>(rgba: &mut [T], max: T) {
    let max: u32 = max.into();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let alpha: u32 = pixel[3].into();
        if alpha == 0 || alpha == max {
            continue;
        }
        for sample in &mut pixel[..3] {
            let value: u32 = (*sample).into();
            let straight = ((value * max + alpha / 2) / alpha).min(max);
            if let Ok(straight) = T::try_from(straight) {
                *sample = straight;
            }
        }
    }
}
