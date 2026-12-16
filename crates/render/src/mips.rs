//! Generate only levels with complete 2x2 footprints to keep atlas tiles aligned.
use super::Image;
use std::borrow::Cow;

pub(super) fn chain(image: &Image, extra: u8) -> (u32, Cow<'_, [u8]>) {
    let (mut w, mut h) = (image.width, image.height);
    let levels = u32::from(extra).min((w | h).trailing_zeros());
    if levels == 0 {
        return (1, Cow::Borrowed(&image.rgba));
    }
    let linear: [f32; 256] = std::array::from_fn(|i| {
        let c = i as f32 / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    let mut pixels = Vec::with_capacity(image.rgba.len() * 4 / 3);
    pixels.extend_from_slice(&image.rgba);
    for _ in 0..levels {
        let start = pixels.len() - (w * h * 4) as usize;
        let stride = (w * 4) as usize;
        for row in 0..h as usize / 2 {
            for col in 0..w as usize / 2 {
                let p = start + 2 * row * stride + 8 * col;
                let mut rgb = [0.; 3];
                let mut alpha = 0u32;
                for offset in [p, p + 4, p + stride, p + stride + 4] {
                    let a = pixels[offset + 3];
                    alpha += u32::from(a);
                    for (k, channel) in rgb.iter_mut().enumerate() {
                        *channel += linear[pixels[offset + k] as usize] * f32::from(a);
                    }
                }
                for channel in rgb {
                    let c = channel / alpha.max(1) as f32;
                    let srgb = if c <= 0.0031308 {
                        12.92 * c
                    } else {
                        1.055 * c.powf(1. / 2.4) - 0.055
                    };
                    pixels.push((srgb * 255.).round() as u8);
                }
                pixels.push(((alpha + 2) / 4) as u8);
            }
        }
        w /= 2;
        h /= 2;
    }
    (levels + 1, Cow::Owned(pixels))
}
