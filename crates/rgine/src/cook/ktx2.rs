//! Deterministic base-level BC3 for straight-alpha sRGB color textures.
use rgine_runtime::Image;

const IDENTIFIER: &[u8; 12] = b"\xABKTX 20\xBB\r\n\x1A\n";
const VK_FORMAT_BC3_SRGB_BLOCK: u32 = 138;
const DESCRIPTOR_OFFSET: u32 = 80 + 24;
const DESCRIPTOR_SIZE: u32 = 60;
const BLOCK_SIZE: usize = 16;

pub(super) fn encode(image: &Image) -> Vec<u8> {
    let [blocks_x, blocks_y] = [image.width.div_ceil(4), image.height.div_ceil(4)];
    let length = blocks_x as usize * blocks_y as usize * BLOCK_SIZE;
    let level_offset =
        (DESCRIPTOR_OFFSET as usize + DESCRIPTOR_SIZE as usize).next_multiple_of(BLOCK_SIZE);
    let mut output = Vec::with_capacity(level_offset + length);
    output.extend_from_slice(IDENTIFIER);
    // Single 2D face, one mip, no supercompression or optional metadata.
    for word in [
        VK_FORMAT_BC3_SRGB_BLOCK,
        1,
        image.width,
        image.height,
        0,
        0,
        1,
        1,
        0,
        DESCRIPTOR_OFFSET,
        DESCRIPTOR_SIZE,
        0,
        0,
    ] {
        output.extend_from_slice(&word.to_le_bytes());
    }
    for word in [0, 0, level_offset as u64, length as u64, length as u64] {
        output.extend_from_slice(&word.to_le_bytes());
    }

    // Khronos basic descriptor, BC3 model, BT.709 primaries, sRGB transfer
    // and two 64-bit samples: linear alpha, then color.
    for word in [
        DESCRIPTOR_SIZE,
        0,
        (56 << 16) | 2,
        130 | (1 << 8) | (2 << 16),
        3 | (3 << 8),
        16,
        0,
        (31 << 24) | (63 << 16),
        0,
        0,
        u32::MAX,
        (63 << 16) | 64,
        0,
        0,
        u32::MAX,
    ] {
        output.extend_from_slice(&word.to_le_bytes());
    }
    output.resize(level_offset, 0);
    for y in 0..blocks_y {
        for x in 0..blocks_x {
            let texels = std::array::from_fn(|index| {
                let column = (x * 4 + index as u32 % 4).min(image.width - 1);
                let row = (y * 4 + index as u32 / 4).min(image.height - 1);
                let start = 4 * (row as usize * image.width as usize + column as usize);
                image.rgba[start..start + 4].try_into().unwrap()
            });
            append_block(&mut output, &texels);
        }
    }
    output
}

fn rgb565(color: [u8; 3]) -> u16 {
    let [r, g, b] = color.map(u16::from);
    let quantize = |value, steps| (value * steps + 127) / 255;
    (quantize(r, 31) << 11) | (quantize(g, 63) << 5) | quantize(b, 31)
}

fn rgb888(color: u16) -> [u8; 3] {
    let r = (color >> 11) as u8;
    let g = ((color >> 5) & 63) as u8;
    let b = (color & 31) as u8;
    [
        (r << 3) | (r >> 2),
        (g << 2) | (g >> 4),
        (b << 3) | (b >> 2),
    ]
}

fn append_block(output: &mut Vec<u8>, texels: &[[u8; 4]; 16]) {
    let alpha = texels.map(|pixel| pixel[3]);
    let minimum = *alpha.iter().min().unwrap();
    let maximum = *alpha.iter().max().unwrap();
    let mut palette = [maximum, minimum, 0, 0, 0, 0, 0, 0];
    if maximum != minimum {
        for i in 1..7 {
            palette[i + 1] =
                (((7 - i) as u16 * u16::from(maximum) + i as u16 * u16::from(minimum)) / 7) as u8;
        }
    }
    let mut indices = 0u64;
    for (i, value) in alpha.into_iter().enumerate() {
        let nearest = (0..palette.len())
            .min_by_key(|&j| palette[j].abs_diff(value))
            .unwrap();
        indices |= (nearest as u64) << (3 * i);
    }
    output.extend_from_slice(&[maximum, minimum]);
    output.extend_from_slice(&indices.to_le_bytes()[..6]);

    let mut low = [255; 3];
    let mut high = [0; 3];
    for pixel in texels.iter().filter(|p| p[3] > 0) {
        for c in 0..3 {
            low[c] = low[c].min(pixel[c]);
            high[c] = high[c].max(pixel[c]);
        }
    }
    let (lo, hi) = if low[0] <= high[0] {
        (rgb565(low), rgb565(high))
    } else {
        (0, 0)
    };
    let a = rgb888(hi);
    let b = rgb888(lo);
    let mix = |weight: u16| {
        std::array::from_fn(|c| {
            ((weight * u16::from(a[c]) + (3 - weight) * u16::from(b[c])) / 3) as u8
        })
    };
    let palette = [a, b, mix(2), mix(1)];
    let mut indices = 0u32;
    for (i, pixel) in texels.iter().enumerate() {
        let nearest = (0..palette.len())
            .min_by_key(|&j| {
                (0..3)
                    .map(|c| u32::from(palette[j][c].abs_diff(pixel[c])).pow(2))
                    .sum::<u32>()
            })
            .unwrap();
        indices |= (nearest as u32) << (2 * i);
    }
    output.extend_from_slice(&hi.to_le_bytes());
    output.extend_from_slice(&lo.to_le_bytes());
    output.extend_from_slice(&indices.to_le_bytes());
}
