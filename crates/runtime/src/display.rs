use crate::Viewport;
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Cameras that one scene can draw.
pub const MAX_CAMERAS: usize = 8;

/// How a camera draws. A camera without one uses the style of its scene.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum ViewStyle {
    /// Low resolution, enlarged by whole numbers without filtering.
    Pixel {
        width: u32,
        height: u32,
        lock: PixelLock,
    },
    /// The full resolution of the display.
    Realistic {},
}

impl ViewStyle {
    fn grid(self) -> Option<PixelGrid> {
        match self {
            Self::Pixel {
                width,
                height,
                lock,
            } => Some(PixelGrid {
                width,
                height,
                lock,
            }),
            Self::Realistic {} => None,
        }
    }
}

/// One view of a scene. Cameras draw in list order, each over the ones before.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub id: String,
    /// The main camera follows the player or the script's `camera`, and sets
    /// `event.viewport`. It draws sprites, tiles and particles. The first
    /// camera is the main one if none is marked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub main: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_style: Option<ViewStyle>,
    /// Left, top, width and height as fractions of the display.
    #[serde(default = "whole")]
    pub area: [f32; 4],
    /// World x, y, z, yaw and pitch in degrees. The script can replace it in
    /// `cameras`. A camera without a pose looks where the main camera does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pose: Option<[f64; 5]>,
    /// Vertical field of view in degrees. Defaults to that of the scene.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical_fov: Option<f32>,
    /// Whether it draws the 3D world. Without it, the main camera shows the
    /// cameras behind it wherever it has no sprite.
    #[serde(default = "yes")]
    pub world: bool,
}

fn whole() -> [f32; 4] {
    [0., 0., 1., 1.]
}

fn yes() -> bool {
    true
}

/// A camera with its style resolved from the scene and the project.
#[derive(Clone, Debug)]
pub struct SceneView {
    pub id: String,
    pub main: bool,
    pub grid: Option<PixelGrid>,
    pub area: [f32; 4],
    pub pose: Option<[f64; 5]>,
    pub vertical_fov: Option<f32>,
    pub world: bool,
}

impl SceneView {
    pub(crate) fn resolve(
        project: Option<PixelGrid>,
        scene: Option<ViewStyle>,
        cameras: &[Camera],
    ) -> Result<Vec<Self>> {
        let default = scene.map_or(project, ViewStyle::grid);
        let positive = |grid: Option<PixelGrid>| {
            ensure!(
                grid.is_none_or(|grid| grid.width > 0 && grid.height > 0),
                "pixel dimensions must be positive"
            );
            Ok(())
        };
        positive(default)?;
        if cameras.is_empty() {
            return Ok(vec![Self {
                id: "main".into(),
                main: true,
                grid: default,
                area: whole(),
                pose: None,
                vertical_fov: None,
                world: true,
            }]);
        }
        ensure!(
            cameras.len() <= MAX_CAMERAS,
            "a scene can have at most {MAX_CAMERAS} cameras"
        );
        let mut ids = BTreeSet::new();
        ensure!(
            cameras.iter().filter(|camera| camera.main).count() <= 1,
            "only one camera can be the main camera"
        );
        let main = cameras.iter().position(|camera| camera.main).unwrap_or(0);
        let mut views = Vec::with_capacity(cameras.len());
        for (index, camera) in cameras.iter().enumerate() {
            let id = &camera.id;
            ensure!(
                crate::project::valid_id(id) && ids.insert(id),
                "camera {id} needs a valid and unique ID"
            );
            let [x, y, width, height] = camera.area;
            ensure!(
                x >= 0.
                    && y >= 0.
                    && width > 0.
                    && height > 0.
                    && x + width <= 1.0001
                    && y + height <= 1.0001,
                "camera {id}: area must be inside the display, with fractions from 0 to 1"
            );
            let main = index == main;
            ensure!(
                camera.pose.is_none_or(|pose| valid_pose(&pose))
                    && !(main && camera.pose.is_some()),
                "camera {id}: a pose needs five finite numbers with a pitch within 90 degrees, and the main camera takes its pose from the player or script"
            );
            ensure!(
                camera
                    .vertical_fov
                    .is_none_or(|fov| (1.0..=150.0).contains(&fov)),
                "camera {id}: vertical_fov must be in [1,150] degrees"
            );
            ensure!(
                main || camera.world,
                "camera {id}: only the main camera can leave out the world"
            );
            let grid = camera.view_style.map_or(default, ViewStyle::grid);
            positive(grid)?;
            views.push(Self {
                id: id.clone(),
                main,
                grid,
                area: camera.area,
                pose: camera.pose,
                vertical_fov: camera.vertical_fov,
                world: camera.world,
            });
        }
        Ok(views)
    }

    /// Where this camera draws on a surface, and at which resolution.
    pub fn layout(&self, surface: Viewport) -> Presentation {
        let span = |size: u32, start: f32, length: f32| {
            let at = |v: f64| (f64::from(size) * v).round().clamp(0., f64::from(size)) as u32;
            let (start, length) = (f64::from(start), f64::from(length));
            let first = at(start).min(size.saturating_sub(1));
            (first, at(start + length).saturating_sub(first).max(1))
        };
        let [x, y, w, h] = self.area;
        let (left, width) = span(surface.width, x, w);
        let (top, height) = span(surface.height, y, h);
        let [t, r, b, l] = surface.insets;
        let region = Viewport {
            width,
            height,
            // The part of each unsafe edge that reaches into this area.
            insets: [
                t.saturating_sub(top).min(height),
                (left + width + r).saturating_sub(surface.width).min(width),
                (top + height + b)
                    .saturating_sub(surface.height)
                    .min(height),
                l.saturating_sub(left).min(width),
            ],
        };
        let mut layout = self.grid.map_or(
            Presentation {
                viewport: region,
                scale: 1.,
                left: 0,
                top: 0,
            },
            |grid| grid.layout(region),
        );
        layout.left += left;
        layout.top += top;
        layout
    }
}

pub(crate) fn valid_pose(pose: &[f64; 5]) -> bool {
    pose.iter().all(|&n| (n as f32).is_finite()) && pose[4].abs() < 90.
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PixelGrid {
    pub width: u32,
    pub height: u32,
    pub lock: PixelLock,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PixelLock {
    Width,
    Height,
    Fit,
    Expand,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Presentation {
    pub viewport: Viewport,
    pub scale: f64,
    pub left: u32,
    pub top: u32,
}

impl PixelGrid {
    /// A whole number of physical pixels per texel, except if even 1x won't fit.
    pub fn layout(self, surface: Viewport) -> Presentation {
        let sx = f64::from(surface.width) / f64::from(self.width);
        let sy = f64::from(surface.height) / f64::from(self.height);
        let ratio = match self.lock {
            PixelLock::Width => sx,
            PixelLock::Height => sy,
            PixelLock::Fit | PixelLock::Expand => sx.min(sy),
        };
        let scale = if ratio >= 1. { ratio.floor() } else { ratio };
        let axis = |size: u32, base: u32, free: bool, start: u32, end: u32| {
            let logical = if free {
                ((f64::from(size) / scale).floor() as u32).max(1)
            } else {
                base
            };
            let spare = size.saturating_sub((f64::from(logical) * scale).round() as u32);
            let offset = spare / 2;
            let inset = |n: u32| (f64::from(n) / scale).ceil() as u32;
            let first = inset(start.saturating_sub(offset)).min(logical - 1);
            let last = inset(end.saturating_sub(spare - offset)).min(logical - first - 1);
            (logical, offset, first, last)
        };
        let [t, r, b, l] = surface.insets;
        let (width, left, l, r) = axis(
            surface.width,
            self.width,
            matches!(self.lock, PixelLock::Height | PixelLock::Expand),
            l,
            r,
        );
        let (height, top, t, b) = axis(
            surface.height,
            self.height,
            matches!(self.lock, PixelLock::Width | PixelLock::Expand),
            t,
            b,
        );
        Presentation {
            viewport: Viewport {
                width,
                height,
                insets: [t, r, b, l],
            },
            scale,
            left,
            top,
        }
    }
}

/// Enlarges the HUD with the screen. Without it, one authored pixel of a HUD is
/// one logical pixel of the display on every screen.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UiScale {
    /// The screen that the HUD was designed for, in logical pixels. The HUD has
    /// its authored size there.
    pub width: u32,
    pub height: u32,
    pub lock: UiLock,
    /// The scale never goes below this. Defaults to 0.25.
    #[serde(default = "smallest_ui")]
    pub min: f32,
    /// The scale never goes above this. Defaults to 4.
    #[serde(default = "largest_ui")]
    pub max: f32,
}

/// What the HUD's scale follows.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum UiLock {
    Width,
    Height,
    /// The smaller of both ratios, so the whole design fits.
    Fit,
    /// The shorter side of each, so turning a phone keeps the scale.
    Short,
}

const UI_SCALES: std::ops::RangeInclusive<f32> = 0.25..=4.;

fn smallest_ui() -> f32 {
    *UI_SCALES.start()
}

fn largest_ui() -> f32 {
    *UI_SCALES.end()
}

impl UiScale {
    pub(crate) fn validate(self) -> Result<()> {
        ensure!(
            self.width > 0 && self.height > 0,
            "game.toml: ui_scale width and height must be positive"
        );
        ensure!(
            UI_SCALES.contains(&self.min) && UI_SCALES.contains(&self.max) && self.min <= self.max,
            "game.toml: ui_scale min and max must be in [0.25,4], with min up to max"
        );
        Ok(())
    }

    /// The scale on a screen of this size in logical pixels.
    pub fn factor(self, width: f32, height: f32) -> f32 {
        let (base_width, base_height) = (self.width as f32, self.height as f32);
        let (x, y) = (width / base_width, height / base_height);
        let ratio = match self.lock {
            UiLock::Width => x,
            UiLock::Height => y,
            UiLock::Fit => x.min(y),
            UiLock::Short => width.min(height) / base_width.min(base_height),
        };
        ratio.clamp(self.min, self.max)
    }
}

#[cfg(test)]
mod tests {
    use super::{UiLock, UiScale};

    fn scale(lock: UiLock, width: f32, height: f32) -> f32 {
        let design = UiScale {
            width: 400,
            height: 800,
            lock,
            min: 0.5,
            max: 2.,
        };
        design.validate().unwrap();
        design.factor(width, height)
    }

    #[test]
    fn ui_scale_follows_the_locked_sides_within_its_limits() {
        assert_eq!(scale(UiLock::Width, 600., 800.), 1.5);
        assert_eq!(scale(UiLock::Height, 600., 1000.), 1.25);
        assert_eq!(scale(UiLock::Fit, 600., 1000.), 1.25);
        assert_eq!(scale(UiLock::Short, 500., 900.), 1.25);
        assert_eq!(scale(UiLock::Short, 900., 500.), 1.25);
        assert_eq!(scale(UiLock::Fit, 100., 100.), 0.5);
        assert_eq!(scale(UiLock::Fit, 4000., 8000.), 2.);
    }

    #[test]
    fn ui_scale_rejects_unusable_settings() {
        let read = |limits: &str| {
            let source = format!("{{\"width\":400,\"height\":800,\"lock\":\"fit\"{limits}}}");
            serde_json::from_str::<UiScale>(&source).unwrap().validate()
        };
        assert!(read("").is_ok());
        assert!(read(",\"min\":2,\"max\":1").is_err());
        assert!(read(",\"max\":9").is_err());
    }
}
