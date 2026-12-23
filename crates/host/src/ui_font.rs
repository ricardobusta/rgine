//! The bundled font, and which text the engine can draw with it alone.
use fontdue::{Font, FontSettings};
use std::sync::OnceLock;

/// Largest display scale and texture size in the portable browser profile.
const PORTABLE_SCALE: f32 = 2.;
const PORTABLE_TEXTURE: u32 = 2048;

/// Whether one unshaped line of text fits the bundled font and glyph texture
/// at every browser display scale. `size` is the authored font size.
pub(crate) fn supports_simple_text(text: &str, size: f32) -> bool {
    static FONT: OnceLock<Option<Font>> = OnceLock::new();
    let Some(font) = FONT
        .get_or_init(|| {
            Font::from_bytes(
                include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf") as &[u8],
                FontSettings::default(),
            )
            .ok()
        })
        .as_ref()
    else {
        return false;
    };
    let size = size * PORTABLE_SCALE;
    if !(1. ..=512.).contains(&size)
        || text.chars().count() > 1024
        || !text.chars().all(|character| {
            !character.is_control()
                && !needs_shaping(character)
                && font.lookup_glyph_index(character) != 0
        })
    {
        return false;
    }
    let mut width = 0f32;
    let mut previous = None;
    for character in text.chars() {
        if let Some(previous) = previous {
            width += font
                .horizontal_kern(previous, character, size)
                .unwrap_or(0.);
        }
        width += font.metrics(character, size).advance_width;
        // Leave room for the glyph padding and fractional display scales.
        if width.ceil() as u32 + 32 > PORTABLE_TEXTURE {
            return false;
        }
        previous = Some(character);
    }
    true
}

/// Combining marks, joiners and directional controls in the bundled font.
fn needs_shaping(character: char) -> bool {
    matches!(
        character,
        '\u{300}'..='\u{36f}'
            | '\u{483}'..='\u{489}'
            | '\u{1ab0}'..='\u{1aff}'
            | '\u{1dc0}'..='\u{1dff}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{20d0}'..='\u{20ff}'
            | '\u{fe20}'..='\u{fe2f}'
    )
}
