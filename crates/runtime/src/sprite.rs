//! Scripted quads in the logical pixels of the main view.
use crate::Scene;
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::de::{Error, IgnoredAny, MapAccess, SeqAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Sprite {
    /// Source x, y, width, height, then destination x, y in the default atlas.
    Rect([i32; 6]),
    Styled(StyledSprite),
}

// Read the common six-integer form directly, without buffering each sprite
// to try both alternatives. Rhai's tuple reader otherwise ignores excess items.
impl<'de> Deserialize<'de> for Sprite {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ReadSprite;

        impl<'de> Visitor<'de> for ReadSprite {
            type Value = Sprite;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a sprite map or a rectangle of six integers")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Sprite, A::Error> {
                let mut rect = [0; 6];
                for (i, n) in rect.iter_mut().enumerate() {
                    *n = seq
                        .next_element()?
                        .ok_or_else(|| A::Error::invalid_length(i, &self))?;
                }
                if seq.next_element::<IgnoredAny>()?.is_some() {
                    return Err(A::Error::invalid_length(7, &self));
                }
                Ok(Sprite::Rect(rect))
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Sprite, A::Error> {
                // Normalize Rhai integer and float literals and check tuple lengths.
                let fields = serde_json::Value::deserialize(MapAccessDeserializer::new(map))?;
                serde_json::from_value(fields)
                    .map(Sprite::Styled)
                    .map_err(A::Error::custom)
            }
        }

        deserializer.deserialize_any(ReadSprite)
    }
}

pub(crate) fn camera<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<[i32; 2]>, D::Error> {
    Option::<Vec<i32>>::deserialize(deserializer)?
        .map(|v| {
            v.try_into()
                .map_err(|_| D::Error::custom("sprite_camera requires exactly two integers"))
        })
        .transpose()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StyledSprite {
    /// Same coordinates as a plain sprite.
    pub rect: [i32; 6],
    /// The default atlas or one of the scene's sprite_atlases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atlas: Option<String>,
    /// Clockwise degrees.
    #[serde(default)]
    pub rotation: f32,
    /// Local pixels from the top left, before scaling. Defaults to the centre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pivot: Option<[f32; 2]>,
    #[serde(default = "ones::<2>")]
    pub scale: [f32; 2],
    /// Horizontal and vertical source flips.
    #[serde(default)]
    pub flip: [bool; 2],
    /// Linear RGB multipliers from zero to one.
    #[serde(default = "ones::<3>")]
    pub tint: [f32; 3],
    #[serde(default = "opaque")]
    pub opacity: f32,
}

fn ones<const N: usize>() -> [f32; N] {
    [1.; N]
}

fn opaque() -> f32 {
    1.
}

impl Sprite {
    pub fn parts(&self) -> ([i32; 6], Option<&StyledSprite>) {
        match self {
            Self::Rect(rect) => (*rect, None),
            Self::Styled(style) => (style.rect, Some(style)),
        }
    }

    fn validate(&self, scene: &Scene) -> Result<()> {
        let ([x, y, w, h, _, _], style) = self.parts();
        let grid = match style.and_then(|s| s.atlas.as_deref()) {
            Some(id) => {
                scene
                    .sprite_sheets()
                    .find(|(name, _)| *name == id)
                    .with_context(|| format!("undeclared sprite atlas {id}"))?
                    .1
            }
            None => scene.atlas_size,
        };
        ensure!(
            x >= 0
                && y >= 0
                && w > 0
                && h > 0
                && x.saturating_add(w) <= grid[0] as i32
                && y.saturating_add(h) <= grid[1] as i32,
            "sprite outside scene atlas"
        );
        if let Some(style) = style {
            ensure!(
                style.scale.iter().all(|&v| v > 0. && v <= 4096.),
                "sprite scale must be positive and at most 4096"
            );
            ensure!(
                style
                    .pivot
                    .is_none_or(|p| p.iter().all(|v| v.abs() <= 65536.)),
                "sprite pivot exceeds 65536 pixels"
            );
            ensure!(style.rotation.is_finite(), "sprite rotation must be finite");
            ensure!(
                style.tint.iter().all(|v| (0.0..=1.).contains(v)),
                "sprite tint must be in 0..1"
            );
            ensure!(
                (0.0..=1.).contains(&style.opacity),
                "sprite opacity must be in 0..1"
            );
        }
        Ok(())
    }
}

pub(crate) fn validate(scene: &Scene, sprites: &[Sprite]) -> Result<()> {
    ensure!(sprites.len() <= 4096, "too many sprites");
    for (i, sprite) in sprites.iter().enumerate() {
        sprite
            .validate(scene)
            .with_context(|| format!("{}: sprites[{i}]", scene.script))?;
    }
    Ok(())
}
