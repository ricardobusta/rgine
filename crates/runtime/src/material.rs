//! Materials that a game draws with its own WGSL shader.
use crate::Tier;
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_MATERIAL_PARAMS: usize = 16;
pub(crate) const MAX_SHADER_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShaderMaterial {
    /// Project path of a WGSL file that defines `fn material(surface: Surface) -> vec4<f32>`.
    pub shader: String,
    /// Lets the shader call `scene_color`. Costs a copy of the camera's image.
    #[serde(default)]
    pub reads_scene: bool,
    #[serde(default)]
    pub blend: Blend,
    /// Every parameter of the shader with its default.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, MaterialParam>,
    /// Shaders for tiers above the project's lowest one. A device draws with
    /// the best one that it reaches, and otherwise with `shader`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tiers: BTreeMap<Tier, MaterialTier>,
}

/// What a material changes on one tier and the tiers above it.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaterialTier {
    pub shader: String,
    /// Defaults to the setting of the material.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reads_scene: Option<bool>,
    /// Defaults to the setting of the material.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend: Option<Blend>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    /// Replace the image and ignore the returned opacity.
    #[default]
    Opaque,
    /// Mix with the image by the returned opacity.
    Alpha,
}

/// One number, or a vector of two to four.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MaterialParam {
    Number(f32),
    Vector(Vec<f32>),
}

/// The material of one entity and the parameters it changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CustomMaterial {
    pub id: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, MaterialParam>,
}

impl MaterialParam {
    pub fn values(&self) -> &[f32] {
        match self {
            Self::Number(value) => std::slice::from_ref(value),
            Self::Vector(values) => values,
        }
    }

    fn validate(&self, name: &str) -> Result<()> {
        ensure!(
            matches!(self, Self::Number(_)) || (2..=4).contains(&self.values().len()),
            "parameter {name} must be a number or a list of two to four numbers"
        );
        ensure!(
            self.values().iter().all(|v| v.is_finite()),
            "parameter {name} must be finite"
        );
        Ok(())
    }
}

impl ShaderMaterial {
    /// Every shader file, with the lowest tier that draws with it.
    pub fn shaders(&self, lowest: Tier) -> impl Iterator<Item = (Tier, &String)> {
        let others = self.tiers.iter().map(|(tier, own)| (*tier, &own.shader));
        std::iter::once((lowest, &self.shader)).chain(others)
    }

    /// The material as a device of one tier draws it.
    pub fn on(&self, tier: Tier) -> Self {
        let mut look = self.clone();
        look.tiers.clear();
        if let Some((_, own)) = self.tiers.range(..=tier).next_back() {
            look.shader.clone_from(&own.shader);
            look.reads_scene = own.reads_scene.unwrap_or(self.reads_scene);
            look.blend = own.blend.unwrap_or(self.blend);
        }
        look
    }

    pub(crate) fn validate(&self, lowest: Tier) -> Result<()> {
        if let Some((tier, _)) = self.tiers.first_key_value() {
            ensure!(
                *tier > lowest,
                "the {} tier needs no shader of its own, because the project runs on {} or better",
                tier.name(),
                lowest.name()
            );
        }
        for (_, shader) in self.shaders(lowest) {
            ensure!(shader.ends_with(".wgsl"), "expected a .wgsl shader");
        }
        ensure!(
            self.params.len() <= MAX_MATERIAL_PARAMS,
            "at most {MAX_MATERIAL_PARAMS} parameters"
        );
        for (name, value) in &self.params {
            ensure!(
                name.len() <= 64
                    && name.starts_with(|c: char| c.is_ascii_lowercase())
                    && !name.starts_with("rg_")
                    && name
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_'),
                "parameter {name:?} needs a name of lowercase letters, digits and underscores"
            );
            value.validate(name)?;
        }
        Ok(())
    }
}

impl CustomMaterial {
    pub(crate) fn validate(&self, material: &ShaderMaterial) -> Result<()> {
        for (name, value) in &self.params {
            let default = material.params.get(name);
            ensure!(
                default.is_some(),
                "material {} has no parameter {name}",
                self.id
            );
            value.validate(name)?;
            ensure!(
                default.is_some_and(|d| d.values().len() == value.values().len()),
                "parameter {name} needs as many numbers as its default"
            );
        }
        Ok(())
    }

    /// One vector for each declared parameter, in name order.
    pub fn uniforms(&self, material: &ShaderMaterial) -> [[f32; 4]; MAX_MATERIAL_PARAMS] {
        let mut slots = [[0.; 4]; MAX_MATERIAL_PARAMS];
        for (slot, (name, default)) in slots.iter_mut().zip(&material.params) {
            let values = self.params.get(name).unwrap_or(default).values();
            slot[..values.len()].copy_from_slice(values);
        }
        slots
    }
}
