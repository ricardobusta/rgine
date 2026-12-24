//! Chooses the fonts that a project needs besides the two in every player.
//! A package gets only the glyphs that the project's texts use.
use crate::{ui_css::decode_entities, ui_shape::FontSet};
use anyhow::{Context, Result};
use rgine_runtime::{Project, Sources};
use rustybuzz::ttf_parser::Face;
use std::{collections::BTreeSet, sync::Arc};
use subsetter::GlyphRemapper;

const ENGINE: [(&str, &[u8]); 2] = [
    (
        "NotoSansArabic-Regular.ttf",
        include_bytes!("../../../assets/fonts/NotoSansArabic-Regular.ttf"),
    ),
    (
        "NotoSansJP-Regular.otf",
        include_bytes!("../../../assets/fonts/NotoSansJP-Regular.otf"),
    ),
];

/// The fonts for the texts in `sources`, in the order that they are searched.
/// The project's own fonts come first.
pub fn needed(project: &Project, sources: &Sources) -> Result<Vec<(String, Arc<[u8]>)>> {
    let bundled = FontSet::bundled()?;
    let mut open = characters(sources);
    open.retain(|character| !bundled.has(*character) && !character.is_control());
    let localization = project.manifest.localization.as_ref();
    let authored = localization.map_or(&[][..], |l| l.fonts.as_slice());
    let authored = authored.iter().map(|path| {
        let bytes = project.sources.get(path).context("missing font")?;
        anyhow::Ok((path.as_str(), &**bytes))
    });
    let mut fonts = Vec::new();
    for font in authored.chain(ENGINE.map(Ok)) {
        let (path, bytes) = font?;
        if open.is_empty() {
            break;
        }
        let face = Face::parse(bytes, 0).with_context(|| format!("invalid font {path}"))?;
        let found: BTreeSet<_> = open
            .iter()
            .copied()
            .filter(|character| face.glyph_index(*character).is_some_and(|id| id.0 != 0))
            .collect();
        if found.is_empty() {
            continue;
        }
        open.retain(|character| !found.contains(character));
        let bytes = if found.iter().any(|character| joins(*character)) {
            bytes.into()
        } else {
            subset(bytes, &face, &found)
                .with_context(|| format!("font {path}"))?
                .into()
        };
        let file = path.rsplit('/').next().unwrap_or(path);
        fonts.push((format!("{}-{file}", fonts.len()), bytes));
    }
    Ok(fonts)
}

/// Every character in the project's documents, scripts and HUDs. Texts that a
/// script builds are made of these too.
fn characters(sources: &Sources) -> BTreeSet<char> {
    let mut found = BTreeSet::new();
    for (path, bytes) in sources {
        let page = path.ends_with(".html");
        if !page
            && ![".toml", ".json", ".rhai"]
                .iter()
                .any(|kind| path.ends_with(kind))
        {
            continue;
        }
        let Ok(text) = std::str::from_utf8(bytes) else {
            continue;
        };
        found.extend(text.chars());
        if page {
            found.extend(decode_entities(text).chars());
        } else {
            found.extend(escapes(text));
        }
    }
    found
}

/// Characters written as `\uXXXX`, `\UXXXXXXXX` or `\xXX`.
fn escapes(text: &str) -> impl Iterator<Item = char> + '_ {
    let code = |at: usize, length: usize| u32::from_str_radix(text.get(at..at + length)?, 16).ok();
    text.match_indices('\\').filter_map(move |(at, _)| {
        let digits = at + 2;
        let first = match text.as_bytes().get(at + 1)? {
            b'x' => code(digits, 2)?,
            b'u' => code(digits, 4)?,
            b'U' => code(digits, 8)?,
            _ => return None,
        };
        // JSON writes characters outside the first plane as two halves.
        let second = (0xd800..0xdc00)
            .contains(&first)
            .then(|| text.get(digits + 4..)?.strip_prefix("\\u"))
            .flatten()
            .and_then(|_| code(digits + 6, 4));
        char::from_u32(match second {
            Some(second) => 0x10000 + ((first - 0xd800) << 10) + second.checked_sub(0xdc00)?,
            None => first,
        })
    })
}

/// Scripts whose letters change shape or place next to others. The rules for
/// that are lost in a subset, so their fonts stay whole.
fn joins(character: char) -> bool {
    !matches!(character, '\0'..='\u{2ff}' | '\u{370}'..='\u{482}' | '\u{48a}'..='\u{58f}'
        | '\u{1e00}'..='\u{200a}' | '\u{2010}'..='\u{2027}' | '\u{2030}'..='\u{205f}'
        | '\u{2070}'..='\u{20cf}' | '\u{2100}'..='\u{302f}' | '\u{3030}'..='\u{a4cf}'
        | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe4f}'
        | '\u{ff00}'..='\u{ffef}' | '\u{1f000}'..='\u{3ffff}')
}

/// A font with only some characters. Its license texts stay inside.
fn subset(bytes: &[u8], face: &Face<'_>, characters: &BTreeSet<char>) -> Result<Vec<u8>> {
    let mut glyphs = GlyphRemapper::new();
    let map: Vec<(char, u16)> = characters
        .iter()
        .filter_map(|character| Some((*character, glyphs.remap(face.glyph_index(*character)?.0))))
        .collect();
    let font = subsetter::subset(bytes, 0, &glyphs)?;
    with_characters(&font, &map).context("invalid subset")
}

/// Add the table that finds the glyph of a character, which the subset lacks.
/// <https://learn.microsoft.com/en-us/typography/opentype/spec/cmap>
fn with_characters(font: &[u8], map: &[(char, u16)]) -> Option<Vec<u8>> {
    let count = usize::from(u16::from_be_bytes(font.get(4..6)?.try_into().ok()?));
    let word = |record: &[u8], at: usize| {
        let bytes = record.get(at..at + 4)?.try_into().ok()?;
        Some(u32::from_be_bytes(bytes) as usize)
    };
    let mut tables: Vec<([u8; 4], Vec<u8>)> = Vec::new();
    for record in font.get(12..12 + count * 16)?.as_chunks::<16>().0 {
        let (start, length) = (word(record, 8)?, word(record, 12)?);
        let data = font.get(start..start.checked_add(length)?)?;
        tables.push((record[..4].try_into().ok()?, data.to_vec()));
    }
    // One format 12 subtable with a group for each character.
    let mut cmap = Vec::new();
    cmap.extend([0, 0, 0, 1, 0, 3, 0, 10, 0, 0, 0, 12, 0, 12, 0, 0]);
    cmap.extend((16 + map.len() as u32 * 12).to_be_bytes());
    cmap.extend(0u32.to_be_bytes());
    cmap.extend((map.len() as u32).to_be_bytes());
    for &(character, glyph) in map {
        for value in [character as u32, character as u32, u32::from(glyph)] {
            cmap.extend(value.to_be_bytes());
        }
    }
    tables.retain(|(tag, _)| tag != b"cmap");
    tables.push((*b"cmap", cmap));
    tables.sort_by_key(|table| table.0);

    let count = tables.len() as u16;
    let power = 1u16 << count.ilog2();
    let mut output = font.get(..4)?.to_vec();
    for value in [
        count,
        power * 16,
        count.ilog2() as u16,
        (count - power) * 16,
    ] {
        output.extend(value.to_be_bytes());
    }
    let mut offset = 12 + tables.len() * 16;
    for (tag, data) in &tables {
        let sum = data.chunks(4).fold(0u32, |sum, chunk| {
            let mut bytes = [0; 4];
            bytes[..chunk.len()].copy_from_slice(chunk);
            sum.wrapping_add(u32::from_be_bytes(bytes))
        });
        output.extend(tag);
        for value in [sum, offset as u32, data.len() as u32] {
            output.extend(value.to_be_bytes());
        }
        offset += data.len().next_multiple_of(4);
    }
    for (_, data) in tables {
        output.extend(data);
        output.resize(output.len().next_multiple_of(4), 0);
    }
    Some(output)
}
