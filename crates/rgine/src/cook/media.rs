//! Portable CPU conversions. All resampling weights are integer overlap lengths.
use anyhow::{Context, Result, ensure};
use rgine_runtime::{CookProfile, Image, PngCompression};

// Express a destination interval in units of 1/output of a source sample.
fn coverage(index: u32, input: u32, output: u32) -> impl Iterator<Item = (usize, u64)> {
    let start = u64::from(index) * u64::from(input);
    let end = start + u64::from(input);
    let unit = u64::from(output);
    (start / unit..end.div_ceil(unit)).map(move |i| {
        let weight = end.min((i + 1) * unit) - start.max(i * unit);
        (i as usize, weight)
    })
}

fn resize(image: Image, limit: u32) -> Image {
    let (w, h) = (image.width, image.height);
    let edge = w.max(h);
    if limit >= edge {
        return image;
    }
    let width = ((w * limit + edge / 2) / edge).max(1);
    let height = ((h * limit + edge / 2) / edge).max(1);
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let mut rgb = [0u64; 3];
            let mut alpha = 0;
            for (row, dy) in coverage(y, h, height) {
                for (col, dx) in coverage(x, w, width) {
                    let i = 4 * (row * w as usize + col);
                    let a = u64::from(image.rgba[i + 3]) * dx * dy;
                    alpha += a;
                    for (c, value) in rgb.iter_mut().enumerate() {
                        *value += u64::from(image.rgba[i + c]) * a;
                    }
                }
            }
            rgba.extend(rgb.map(|v| ((v + alpha / 2) / alpha.max(1)) as u8));
            let area = u64::from(w * h);
            rgba.push(((alpha + area / 2) / area) as u8);
        }
    }
    Image {
        width,
        height,
        rgba,
    }
}

pub(super) fn texture(input: &[u8], settings: CookProfile) -> Result<Vec<u8>> {
    let original = Image::decode(input)?;
    let limit = settings.png_max_edge.unwrap_or(8192);
    let resized = original.width.max(original.height) > limit;
    if !resized && settings.png_compression.is_none() {
        return Ok(input.to_vec());
    }
    let image = resize(original, limit);
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(
            match settings.png_compression.unwrap_or(PngCompression::Balanced) {
                PngCompression::High => png::Compression::High,
                PngCompression::Balanced => png::Compression::Balanced,
                PngCompression::Fast => png::Compression::Fast,
            },
        );
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&image.rgba)?;
        writer.finish()?;
    }
    // Already optimized assets (e.g. indexed PNGs) can be smaller than RGBA.
    if !resized && input.len() <= bytes.len() {
        return Ok(input.to_vec());
    }
    Ok(bytes)
}

fn u16le(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn u32le(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

struct Wave<'a> {
    hz: u32,
    channels: u16,
    bits: u16,
    frames: u32,
    data: &'a [u8],
}

impl<'a> Wave<'a> {
    fn read(input: &'a [u8]) -> Result<Self> {
        ensure!(
            input.len() >= 12 && &input[..4] == b"RIFF" && &input[8..12] == b"WAVE",
            "expected a RIFF/WAVE file"
        );
        let size = u32le(input, 4) as usize;
        ensure!(size == input.len() - 8, "invalid RIFF size");
        let (mut format, mut samples) = (None, None);
        let mut rest = &input[12..];
        while !rest.is_empty() {
            ensure!(rest.len() >= 8, "truncated WAV chunk header");
            let n = u32le(rest, 4) as usize;
            let chunk = rest.get(8..8 + n).context("truncated WAV chunk")?;
            match &rest[..4] {
                b"fmt " => ensure!(format.replace(chunk).is_none(), "duplicate WAV format"),
                b"data" => ensure!(samples.replace(chunk).is_none(), "duplicate WAV data"),
                _ => {}
            }
            // Some encoders omit the final pad byte on odd-length data.
            rest = &rest[(8 + n + n % 2).min(rest.len())..];
        }
        let fmt = format.context("missing WAV format")?;
        let data = samples.context("missing WAV data")?;
        ensure!(
            fmt.len() >= 16 && u16le(fmt, 0) == 1,
            "expected uncompressed PCM audio"
        );
        let (channels, hz, bits) = (u16le(fmt, 2), u32le(fmt, 4), u16le(fmt, 14));
        ensure!(
            matches!(channels, 1 | 2) && matches!(bits, 8 | 16) && (1..=384000).contains(&hz),
            "expected 8 or 16-bit mono or stereo PCM audio"
        );
        let stride = channels * (bits / 8);
        ensure!(
            u16le(fmt, 12) == stride
                && u32le(fmt, 8) == hz * u32::from(stride)
                && !data.is_empty()
                && data.len().is_multiple_of(stride as usize),
            "invalid PCM data alignment or rate"
        );
        Ok(Self {
            channels,
            hz,
            bits,
            frames: (data.len() / stride as usize) as u32,
            data,
        })
    }

    fn sample(&self, frame: usize, channel: usize) -> i64 {
        let i = frame * self.channels as usize + channel;
        if self.bits == 16 {
            i64::from(u16le(self.data, 2 * i) as i16)
        } else {
            (i64::from(self.data[i]) - 128) * 256
        }
    }
}

pub(super) fn audio(input: &[u8], settings: CookProfile) -> Result<Vec<u8>> {
    let wave = Wave::read(input)?;
    let hz = settings.wav_max_hz.unwrap_or(wave.hz).min(wave.hz);
    let channels = if settings.wav_mono { 1 } else { wave.channels };
    let bits = settings.wav_bits.map(u16::from).unwrap_or(wave.bits);
    let frames = ((u64::from(wave.frames) * u64::from(hz) + u64::from(wave.hz) / 2)
        / u64::from(wave.hz))
    .max(1) as u32;
    let stride = channels * (bits / 8);
    let size = frames
        .checked_mul(u32::from(stride))
        .context("PCM output too large")?;
    let riff_size = size
        .checked_add(36 + size % 2)
        .context("RIFF output too large")?;
    let mut out = Vec::with_capacity(riff_size as usize + 8);
    out.extend(b"RIFF");
    out.extend(riff_size.to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(channels.to_le_bytes());
    out.extend(hz.to_le_bytes());
    out.extend((hz * u32::from(stride)).to_le_bytes());
    out.extend(stride.to_le_bytes());
    out.extend(bits.to_le_bytes());
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    let mix = wave.channels / channels;
    let weight = i64::from(wave.frames) * i64::from(mix);
    for frame in 0..frames {
        for ch in 0..channels {
            let mut total = 0;
            for (source, len) in coverage(frame, wave.frames, frames) {
                for c in 0..mix {
                    total += wave.sample(source, (ch + c) as usize) * len as i64;
                }
            }
            let sample = (total + total.signum() * (weight / 2)) / weight;
            if bits == 16 {
                out.extend((sample as i16).to_le_bytes());
            } else {
                out.push(((sample + 32768 + 128) / 256).min(255) as u8);
            }
        }
    }
    if size % 2 == 1 {
        out.push(0);
    }
    Ok(out)
}
