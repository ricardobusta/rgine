use anyhow::{Result, ensure};
use glam::Vec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_LOCAL_LIGHTS: usize = 8;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Lighting2d {
    pub ambient: [f32; 3],
    pub sprites: bool,
    pub lights: Vec<Light2d>,
}

impl Default for Lighting2d {
    fn default() -> Self {
        Self {
            ambient: [1.; 3],
            sprites: false,
            lights: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LightSpace2d {
    #[default]
    Viewport,
    Tilemap,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Light2d {
    pub position: [f32; 2],
    pub color: [f32; 3],
    pub radius: f32,
    #[serde(default = "default_intensity")]
    pub intensity: f32,
    #[serde(default)]
    pub space: LightSpace2d,
}

impl Lighting2d {
    pub(crate) fn validate(&self, has_atlas: bool, has_tilemap: bool) -> Result<()> {
        ensure!(has_atlas, "2D lighting requires a scene atlas");
        ensure!(
            self.lights.len() <= MAX_LOCAL_LIGHTS,
            "expected up to eight 2D lights"
        );
        ensure!(
            self.ambient.iter().all(|n| (0.0..=1.0).contains(n)),
            "invalid 2D ambient color"
        );
        for light in &self.lights {
            ensure!(
                light.position.iter().all(|n| n.abs() <= 1e6),
                "invalid 2D light position"
            );
            ensure!(
                light.color.iter().all(|n| (0.0..=1.0).contains(n)),
                "invalid 2D light color"
            );
            ensure!(
                (1.0..=16384.0).contains(&light.radius),
                "invalid 2D light radius"
            );
            ensure!(
                (0.0..=8.0).contains(&light.intensity),
                "invalid 2D light intensity"
            );
            ensure!(
                !matches!(light.space, LightSpace2d::Tilemap) || has_tilemap,
                "tilemap-space light requires a tilemap"
            );
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LocalLight {
    Point {
        position: [f32; 3],
        color: [f32; 3],
        range: f32,
        #[serde(default = "default_intensity")]
        intensity: f32,
        /// The light is off while this entity is hidden.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entity: Option<String>,
    },
    Spot {
        position: [f32; 3],
        color: [f32; 3],
        range: f32,
        #[serde(default = "default_intensity")]
        intensity: f32,
        direction: [f32; 3],
        inner_angle: f32,
        outer_angle: f32,
        /// The light is off while this entity is hidden.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entity: Option<String>,
    },
}

fn default_intensity() -> f32 {
    1.
}

impl LocalLight {
    /// The entity whose visibility switches this light.
    pub fn entity(&self) -> Option<&str> {
        let (Self::Point { entity, .. } | Self::Spot { entity, .. }) = self;
        entity.as_deref()
    }

    pub(crate) fn validate(&self) -> Result<()> {
        let (position, color, range, intensity) = match self {
            Self::Point {
                position,
                color,
                range,
                intensity,
                ..
            } => (position, color, range, intensity),
            Self::Spot {
                position,
                color,
                range,
                intensity,
                direction,
                inner_angle,
                outer_angle,
                ..
            } => {
                ensure!(
                    Vec3::from_array(*direction).try_normalize().is_some(),
                    "invalid spot direction"
                );
                ensure!(
                    (0.0..=89.0).contains(outer_angle)
                        && *inner_angle >= 0.
                        && *outer_angle - *inner_angle >= 0.1
                        && (inner_angle.to_radians().cos() - outer_angle.to_radians().cos()) > 1e-6,
                    "invalid spot angles"
                );
                (position, color, range, intensity)
            }
        };
        ensure!(
            position.iter().all(|n| n.abs() <= 1e6),
            "invalid local light position"
        );
        ensure!(
            color.iter().all(|n| (0.0..=1.0).contains(n)),
            "invalid local light color"
        );
        ensure!((0.001..=1e4).contains(range), "invalid local light range");
        ensure!(
            (0.0..=32.0).contains(intensity),
            "invalid local light intensity"
        );
        Ok(())
    }
}
