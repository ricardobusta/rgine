use anyhow::{Context, Result, ensure};

pub(crate) const MAX_WAV_FRAMES: usize = 384_000 * 60 * 10;

pub(crate) struct Pcm<'a> {
    pub rate: u32,
    pub frames: usize,
    #[cfg(not(target_arch = "wasm32"))]
    pub channels: u16,
    #[cfg(not(target_arch = "wasm32"))]
    pub bits: u16,
    #[cfg(not(target_arch = "wasm32"))]
    pub stride: usize,
    #[cfg(not(target_arch = "wasm32"))]
    pub data: &'a [u8],
    #[cfg(target_arch = "wasm32")]
    _data: &'a [u8],
}

fn word(bytes: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(
        bytes.get(at..at + 2).context("truncated WAV")?.try_into()?,
    ))
}

fn dword(bytes: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        bytes.get(at..at + 4).context("truncated WAV")?.try_into()?,
    ))
}

pub(crate) fn parse_wav(bytes: &[u8], max_frames: usize) -> Result<Pcm<'_>> {
    ensure!(
        bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WAVE",
        "expected RIFF/WAVE audio"
    );
    ensure!(
        dword(bytes, 4)? as usize == bytes.len() - 8,
        "invalid RIFF size"
    );
    let mut format = None;
    let mut data = None;
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let size = dword(bytes, at + 4)? as usize;
        let start = at + 8;
        let end = start.checked_add(size).context("WAV chunk overflow")?;
        ensure!(end <= bytes.len(), "truncated WAV chunk");
        match &bytes[at..at + 4] {
            b"fmt " => {
                ensure!(size >= 16, "incomplete WAV format");
                format = Some((
                    word(bytes, start)?,
                    word(bytes, start + 2)?,
                    dword(bytes, start + 4)?,
                    word(bytes, start + 14)?,
                ));
            }
            b"data" => data = Some(&bytes[start..end]),
            _ => {}
        }
        at = end + (size & 1);
    }
    ensure!(at == bytes.len(), "invalid WAV chunk padding");
    let (encoding, channels, rate, bits) = format.context("missing WAV format")?;
    ensure!(encoding == 1, "expected uncompressed PCM WAV");
    ensure!((1..=2).contains(&channels), "expected mono or stereo WAV");
    ensure!(
        (8_000..=384_000).contains(&rate),
        "unsupported WAV sample rate"
    );
    ensure!(bits == 8 || bits == 16, "expected 8-bit or 16-bit PCM");
    let data = data.context("missing WAV data")?;
    let bytes_per_sample = usize::from(bits / 8);
    let stride = bytes_per_sample * usize::from(channels);
    ensure!(data.len().is_multiple_of(stride), "incomplete PCM frame");
    let frames = data.len() / stride;
    ensure!(
        frames > 0 && frames <= max_frames,
        "WAV frame count out of bounds"
    );
    Ok(Pcm {
        rate,
        frames,
        #[cfg(not(target_arch = "wasm32"))]
        channels,
        #[cfg(not(target_arch = "wasm32"))]
        bits,
        #[cfg(not(target_arch = "wasm32"))]
        stride,
        #[cfg(not(target_arch = "wasm32"))]
        data,
        #[cfg(target_arch = "wasm32")]
        _data: data,
    })
}
