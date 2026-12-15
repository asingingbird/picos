// picos: CGWindowListCreateImage is deprecated from macOS 14, and its
// replacement, ScreenCaptureKit's screenshot API, needs macOS 14; picos
// supports macOS 11 (PICOS.md).
#![allow(deprecated)]

use image::RgbaImage;
use objc2_core_foundation::CGRect;
use objc2_core_graphics::{
    CGDataProvider, CGImage, CGWindowID, CGWindowImageOption, CGWindowListCreateImage,
    CGWindowListOption,
};

use crate::error::{XCapError, XCapResult};

pub fn capture(
    cg_rect: CGRect,
    list_option: CGWindowListOption,
    window_id: CGWindowID,
) -> XCapResult<RgbaImage> {
    let cg_image = CGWindowListCreateImage(
        cg_rect,
        list_option,
        window_id,
        CGWindowImageOption::Default,
    )
    .ok_or_else(|| XCapError::new("CGWindowListCreateImage failed"))?;

    let width = CGImage::width(Some(cg_image.as_ref()));
    let height = CGImage::height(Some(cg_image.as_ref()));
    let row_bytes = width
        .checked_mul(4)
        .ok_or_else(|| XCapError::new("Captured image width overflow"))?;
    let total_bytes = row_bytes
        .checked_mul(height)
        .ok_or_else(|| XCapError::new("Captured image size overflow"))?;
    if width == 0 || height == 0 {
        return Err(XCapError::new("Captured image is empty"));
    }

    let data_provider = CGImage::data_provider(Some(cg_image.as_ref()))
        .ok_or_else(|| XCapError::new("CGImage::data_provider failed"))?;

    let data = CGDataProvider::data(Some(data_provider.as_ref()))
        .ok_or_else(|| XCapError::new("Failed to copy data"))?
        .to_vec();

    let bytes_per_row = CGImage::bytes_per_row(Some(cg_image.as_ref()));
    if bytes_per_row < row_bytes {
        return Err(XCapError::new("Invalid bytes_per_row from CGImage"));
    }

    // Some platforms e.g. MacOS can have extra bytes at the end of each row.
    // See
    // https://github.com/nashaofu/xcap/issues/29
    // https://github.com/nashaofu/xcap/issues/38
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(total_bytes)
        .map_err(|_| XCapError::new("Failed to allocate capture buffer"))?;
    for row in data.chunks_exact(bytes_per_row).take(height) {
        buffer.extend_from_slice(&row[..row_bytes]);
    }

    for bgra in buffer.chunks_exact_mut(4) {
        bgra.swap(0, 2);
    }

    RgbaImage::from_raw(width as u32, height as u32, buffer)
        .ok_or_else(|| XCapError::new("RgbaImage::from_raw failed"))
}
