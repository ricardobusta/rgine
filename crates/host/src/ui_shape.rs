//! Fonts and shaping of native HUD text: which font draws a character, how
//! letters join, and the order of text that runs from right to left.
use anyhow::{Context, Result, ensure};
use fontdue::{Font, FontSettings};
use rgine_runtime::Project;
use rustybuzz::{Direction, Feature, UnicodeBuffer, ttf_parser::Tag};
use std::{
    borrow::Cow,
    cell::OnceCell,
    ops::Range,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU32, Ordering},
    },
};

const SYMBOLS: &[u8] = include_bytes!("../../../assets/fonts/NotoSansSymbols-Subset.ttf");

/// One font file.
pub struct Typeface {
    /// Unique in this process, for glyph caches.
    pub id: u32,
    pub outlines: Font,
    bytes: Cow<'static, [u8]>,
}

impl Typeface {
    pub fn new(bytes: impl Into<Cow<'static, [u8]>>) -> Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let bytes = bytes.into();
        let outlines = Font::from_bytes(&*bytes, FontSettings::default())
            .map_err(|error| anyhow::anyhow!("invalid font: {error}"))?;
        ensure!(
            rustybuzz::Face::from_slice(&bytes, 0).is_some(),
            "invalid font tables"
        );
        Ok(Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            outlines,
            bytes,
        })
    }

    fn has(&self, character: char) -> bool {
        self.outlines.lookup_glyph_index(character) != 0
    }
}

/// The fonts of a HUD. Each character uses the first one that has it.
#[derive(Clone)]
pub struct FontSet(Vec<Arc<Typeface>>);

impl std::fmt::Debug for FontSet {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ids = self.0.iter().map(|face| face.id);
        formatter.debug_list().entries(ids).finish()
    }
}

impl PartialEq for FontSet {
    fn eq(&self, other: &Self) -> bool {
        self.0.len() == other.0.len() && self.0.iter().zip(&other.0).all(|(a, b)| a.id == b.id)
    }
}

impl FontSet {
    /// The two fonts that every native player contains.
    pub fn bundled() -> Result<Arc<Self>> {
        static FONTS: OnceLock<Result<Arc<FontSet>, String>> = OnceLock::new();
        let fonts = FONTS.get_or_init(|| {
            let load = |bytes: &'static [u8]| Typeface::new(bytes).map(Arc::new);
            let fonts = [crate::ui_font::BUNDLED, SYMBOLS].map(load);
            let fonts: Result<Vec<_>> = fonts.into_iter().collect();
            fonts
                .map(|fonts| Arc::new(Self(fonts)))
                .map_err(|error| format!("invalid bundled HUD font: {error:#}"))
        });
        fonts.clone().map_err(anyhow::Error::msg)
    }

    /// The bundled fonts, and those that the project's texts need besides.
    pub fn of_project(project: &Project) -> Result<Arc<Self>> {
        #[cfg_attr(not(feature = "embedded-fonts"), allow(unused_mut))]
        let mut files = project.packed_fonts();
        #[cfg(feature = "embedded-fonts")]
        if files.is_empty() {
            files = crate::fonts::needed(project, &project.sources)?;
        }
        let bundled = Self::bundled()?;
        if files.is_empty() {
            return Ok(bundled);
        }
        let mut fonts = bundled.0.clone();
        for (name, bytes) in files {
            let face = Typeface::new(bytes.to_vec()).with_context(|| format!("font {name}"))?;
            fonts.push(Arc::new(face));
        }
        Ok(Arc::new(Self(fonts)))
    }

    pub fn face(&self, index: u8) -> &Typeface {
        &self.0[usize::from(index)]
    }

    /// Whether some font has the character.
    pub fn has(&self, character: char) -> bool {
        self.0.iter().any(|face| face.has(character))
    }

    fn pick(&self, character: char, current: Option<u8>) -> u8 {
        // Marks and joiners belong to the letter before them.
        if let Some(current) = current
            && is_mark(character)
            && (self.face(current).has(character) || !self.has(character))
        {
            return current;
        }
        self.0
            .iter()
            .position(|face| face.has(character))
            .unwrap_or(0) as u8
    }
}

fn is_mark(character: char) -> bool {
    crate::ui_font::needs_shaping(character)
        || matches!(character, '\u{591}'..='\u{5c7}' | '\u{610}'..='\u{61a}'
            | '\u{64b}'..='\u{65f}' | '\u{670}' | '\u{6d6}'..='\u{6ed}'
            | '\u{3099}'..='\u{309a}' | '\u{fe00}'..='\u{fe0f}')
}

/// A glyph with its pen position. Positions grow to the right in any script.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub face: u8,
    pub index: u16,
    pub at: [f32; 2],
}

/// Shapes the texts of one layout.
pub struct Shaper<'a> {
    pub fonts: &'a Arc<FontSet>,
    faces: Vec<OnceCell<rustybuzz::Face<'a>>>,
}

impl<'a> Shaper<'a> {
    pub fn new(fonts: &'a Arc<FontSet>) -> Self {
        Self {
            fonts,
            faces: fonts.0.iter().map(|_| OnceCell::new()).collect(),
        }
    }

    /// Parts of a word that one font draws.
    pub fn split(&self, word: &str) -> Vec<(Range<usize>, u8)> {
        let mut parts: Vec<(Range<usize>, u8)> = Vec::new();
        for (at, character) in word.char_indices() {
            let end = at + character.len_utf8();
            let face = self
                .fonts
                .pick(character, parts.last().map(|(_, face)| *face));
            match parts.last_mut() {
                Some((range, last)) if *last == face => range.end = end,
                _ => parts.push((at..end, face)),
            }
        }
        parts
    }

    /// Glyphs and width of a text in one font and direction.
    pub fn shape(
        &self,
        text: &str,
        face: u8,
        rtl: bool,
        size: f32,
        spacing: f32,
    ) -> (Vec<Glyph>, f32) {
        let font = self.faces[usize::from(face)].get_or_init(|| {
            rustybuzz::Face::from_slice(&self.fonts.face(face).bytes, 0)
                .expect("the font was read before")
        });
        let mut buffer = UnicodeBuffer::new();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        buffer.set_direction(if rtl {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        });
        // Joined letters cannot move apart. Others that do no longer merge.
        let spacing = if joins(text) { 0. } else { spacing };
        let apart = [b"liga", b"clig"].map(|tag| Feature::new(Tag::from_bytes(tag), 0, ..));
        let features = if spacing == 0. { &[][..] } else { &apart[..] };
        let shaped = rustybuzz::shape(font, features, buffer);
        let scale = size / font.units_per_em() as f32;
        let (infos, positions) = (shaped.glyph_infos(), shaped.glyph_positions());
        let mut pen = 0.;
        let mut glyphs = Vec::with_capacity(infos.len());
        for (at, (info, position)) in infos.iter().zip(positions).enumerate() {
            glyphs.push(Glyph {
                face,
                index: info.glyph_id as u16,
                at: [
                    pen + position.x_offset as f32 * scale,
                    -position.y_offset as f32 * scale,
                ],
            });
            pen += position.x_advance as f32 * scale;
            // A letter and its marks share one cluster.
            if infos
                .get(at + 1)
                .is_none_or(|next| next.cluster != info.cluster)
            {
                pen += spacing;
            }
        }
        (glyphs, pen)
    }
}

/// Whether a text is in a script that joins its letters, as in handwriting.
/// Browsers ignore the letter spacing of such a text.
fn joins(text: &str) -> bool {
    text.chars().any(|character| {
        matches!(character, '\u{600}'..='\u{8ff}' | '\u{1800}'..='\u{18af}'
            | '\u{a840}'..='\u{a877}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{fefe}')
    })
}

/// Characters that can change the order of the text around them.
pub fn has_rtl(text: &str) -> bool {
    text.chars().any(|character| {
        matches!(character, '\u{590}'..='\u{8ff}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}'
            | '\u{10800}'..='\u{10fff}' | '\u{1e800}'..='\u{1efff}')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "embedded-fonts")]
    fn project(message: &str) -> Project {
        let manifest = format!(
            "version = 1\nname = 'Text'\ndescription = 'Text'\nentry = 'room'\nactions = []\n\
             [localization]\ndefault = 'ar'\nfallback = 'ar'\n\
             [localization.locales.ar]\ndirection = 'rtl'\n\
             [localization.locales.ar.messages]\ntitle = \"{message}\"\n\
             [scenes]\nroom = 'room.json'"
        );
        Project::read(|path| {
            Ok(match path {
                "game.toml" => manifest.clone().into_bytes(),
                "room.json" => br#"{"version":1,"id":"room","script":"room.rhai"}"#.to_vec(),
                _ => b"fn update(state, event) { #{state:#{}} }".to_vec(),
            })
        })
        .unwrap()
    }

    #[test]
    fn letters_can_carry_marks_and_move_apart() {
        let fonts = FontSet::bundled().unwrap();
        let shaper = Shaper::new(&fonts);
        let shape = |text, spacing| shaper.shape(text, 0, false, 20., spacing);
        let (plain, width) = shape("ab", 0.);
        let (spaced, wide) = shape("ab", 3.);
        assert_eq!((plain.len(), spaced.len()), (2, 2));
        assert!((wide - width - 6.).abs() < 0.01);
        // A letter with an accent of its own is as wide as the letter.
        assert_eq!(shape("e\u{301}", 3.).1, shape("e", 3.).1);
        assert_eq!(shaper.split("a→b"), [(0..1, 0), (1..4, 1), (4..5, 0)]);
        assert!(fonts.has('→') && !fonts.has('あ') && !fonts.has('م'));
    }

    #[test]
    #[cfg(feature = "embedded-fonts")]
    fn arabic_letters_join_from_right_to_left() {
        let fonts = FontSet::of_project(&project("مرحبا")).unwrap();
        let shaper = Shaper::new(&fonts);
        assert_eq!(shaper.split("بب"), [(0..4, 2)]);
        let shape = |text, spacing| shaper.shape(text, 2, true, 20., spacing);
        let (alone, _) = shape("ب", 0.);
        let (pair, width) = shape("ببب", 0.);
        let forms: std::collections::BTreeSet<_> = pair.iter().map(|glyph| glyph.index).collect();
        // Joined letters differ from each other and from a lone one.
        assert!(forms.len() >= 3);
        assert!(alone.iter().any(|glyph| !forms.contains(&glyph.index)));
        assert_eq!(shape("ببب", 5.).1, width);
    }

    #[test]
    #[cfg(feature = "embedded-fonts")]
    fn packages_get_only_the_characters_of_the_project() {
        let needed = |message| {
            let project = project(message);
            crate::fonts::needed(&project, &project.sources).unwrap()
        };
        assert!(needed("Olá, мир →").is_empty());
        let japanese = needed("ポケット \\u3042");
        assert_eq!(japanese.len(), 1);
        assert_eq!(japanese[0].0, "0-NotoSansJP-Regular.otf");
        assert!(japanese[0].1.len() < 10_000);
        let face = Typeface::new(japanese[0].1.to_vec()).unwrap();
        assert!("ポケットあ".chars().all(|character| face.has(character)));
        assert!(!face.has('い') && !face.has('A'));
        let whole =
            Typeface::new(include_bytes!("../../../assets/fonts/NotoSansJP-Regular.otf") as &[u8]);
        let outline = |face: &Typeface| face.outlines.rasterize('ポ', 40.).1;
        assert!(outline(&face) == outline(&whole.unwrap()));
        assert_eq!(needed("مرحبا")[0].0, "0-NotoSansArabic-Regular.ttf");
        assert_eq!(needed("ポ مرحبا").len(), 2);
    }
}
