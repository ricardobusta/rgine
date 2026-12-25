use crate::{Input, Script, ShaderMaterial};
use anyhow::{Context, Result, ensure};
use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub version: u32,
    /// The lowest rendering tier that the game runs on. Players use the best one
    /// that the device has.
    #[serde(default, skip_serializing_if = "crate::Tier::is_portable")]
    pub tier: crate::Tier,
    #[serde(skip)]
    pub(crate) forced_tier: Option<crate::Tier>,
    #[serde(default, skip_serializing_if = "crate::ServiceConfig::is_empty")]
    pub services: crate::ServiceConfig,
    /// Limit of decoded asset payloads in CPU memory on every target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_budget_bytes: Option<u64>,
    /// Limit of the textures and geometry that one scene keeps on the GPU.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_budget_bytes: Option<u64>,
    /// Limit of decoded sound samples.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_budget_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixel: Option<crate::PixelGrid>,
    /// Enlarges the HUDs with the screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_scale: Option<crate::UiScale>,
    /// What players see while the game or a scene loads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loading: Option<crate::Loading>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub localization: Option<Localization>,
    pub name: String,
    pub description: String,
    pub entry: String,
    pub actions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<crate::InputSettings>,
    pub scenes: BTreeMap<String, String>,
    #[serde(default)]
    pub prefabs: BTreeMap<String, String>,
    #[serde(default)]
    pub assets: BTreeMap<String, Asset>,
    /// Materials drawn with a WGSL shader of the game.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub materials: BTreeMap<String, ShaderMaterial>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_import: Option<ModelImport>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub audio_cues: BTreeMap<String, crate::AudioCue>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cook: BTreeMap<CookTarget, CookProfile>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub budgets: BTreeMap<CookTarget, BuildBudget>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub build_profiles: BTreeMap<String, crate::BuildProfile>,
    /// Pools that may drop new entries during play. Development builds stop
    /// with an error when any other pool overflows.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub allow_overflow: BTreeSet<crate::Pool>,
    /// Rust crates of the game that take part in the simulation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modules: Vec<crate::NativeModule>,
    #[serde(default)]
    pub tests: BTreeMap<String, String>,
    /// Engine shaders in a cooked package. The cook step writes this list.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    #[schemars(skip)]
    pub shaders: BTreeSet<String>,
    /// Fonts for the HUDs of a cooked native package, in the order that they
    /// are searched. The cook step writes this list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(skip)]
    pub fonts: Vec<String>,
}

impl Manifest {
    /// Physical pixels in one authored HUD pixel. `display` is the number of
    /// physical pixels in a logical one.
    pub fn hud_scale(&self, viewport: crate::Viewport, display: f32) -> f32 {
        self.ui_scale.map_or(display, |scale| {
            let [width, height] = [viewport.width, viewport.height].map(|n| n as f32 / display);
            // The range that the HUD layout accepts.
            (display * scale.factor(width, height)).clamp(0.25, 16.)
        })
    }
}

fn shader_path(name: &str) -> String {
    format!("rgine/shaders/{name}.wgsl")
}

fn font_path(name: &str) -> String {
    format!("rgine/fonts/{name}")
}

/// Game-owned UI message catalogs. The fallback catalog supplies keys omitted
/// by the selected locale; markup can refer to keys with `data-l10n`.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Localization {
    pub default: String,
    pub fallback: String,
    /// TTF or OTF files for characters that the engine's fonts lack, searched
    /// in this order. Native builds contain only the glyphs that the project's
    /// texts use. Browsers use the fonts of the system.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fonts: Vec<String>,
    pub locales: BTreeMap<String, Locale>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Locale {
    pub direction: TextDirection,
    pub messages: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum TextDirection {
    Ltr,
    Rtl,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    pub path: String,
    /// Source coordinate space when an atlas is cooked at reduced resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprite_grid: Option<[u32; 2]>,
    /// Sprite sampling on both axes. Defaults to nearest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprite_filter: Option<MaterialFilter>,
    #[serde(default)]
    pub dependencies: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelImport {
    pub blender_version: String,
    pub sources: BTreeMap<String, ModelSource>,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelSource {
    pub path: String,
    #[serde(default)]
    pub dependencies: Vec<String>,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum CookTarget {
    Web,
    Windows,
    Macos,
    Linux,
    Android,
    Ios,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PngCompression {
    Fast,
    Balanced,
    High,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum TextureFormat {
    Ktx2,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum TextureFallback {
    Png,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct CookProfile {
    pub png_max_edge: Option<u32>,
    pub png_compression: Option<PngCompression>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub texture_format: Option<TextureFormat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub texture_fallback: Option<TextureFallback>,
    pub wav_max_hz: Option<u32>,
    pub wav_mono: bool,
    pub wav_bits: Option<u8>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BuildBudget {
    /// Maximum sum of file lengths in a published package before compression.
    pub max_uncompressed_bytes: Option<u64>,
    /// Memory limits that replace the project-wide values on this target.
    pub asset_budget_bytes: Option<u64>,
    pub gpu_budget_bytes: Option<u64>,
    pub audio_budget_bytes: Option<u64>,
    /// Limits for `rgine profile` by scenario name. Desktop targets only.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub performance: BTreeMap<String, PerformanceBudget>,
}

/// Largest accepted measurements of one replay after its warmup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PerformanceBudget {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_update_p95_us: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_render_submit_p95_us: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_gpu_p95_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_triangles: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_mesh_draw_calls: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_live_particles: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_particle_update_p95_us: Option<f64>,
    /// All native modules of a tick together.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_module_update_p95_us: Option<f64>,
}

impl PerformanceBudget {
    /// Each declared limit with its field name.
    pub fn limits(&self) -> impl Iterator<Item = (&'static str, f64)> {
        [
            ("max_update_p95_us", self.max_update_p95_us),
            ("max_render_submit_p95_us", self.max_render_submit_p95_us),
            ("max_gpu_p95_ms", self.max_gpu_p95_ms),
            ("max_triangles", self.max_triangles.map(f64::from)),
            (
                "max_mesh_draw_calls",
                self.max_mesh_draw_calls.map(f64::from),
            ),
            ("max_live_particles", self.max_live_particles.map(f64::from)),
            (
                "max_particle_update_p95_us",
                self.max_particle_update_p95_us,
            ),
            ("max_module_update_p95_us", self.max_module_update_p95_us),
        ]
        .into_iter()
        .filter_map(|(name, limit)| Some((name, limit?)))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physics: Option<crate::physics_scene::PhysicsScene>,
    pub version: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub presentation_capacity: usize,
    pub id: String,
    pub script: String,
    /// Order of the scene's native modules. Defaults to the order of `game.toml`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub module_order: Vec<String>,
    /// Places of the scene's modules in the manifest, in the order they run.
    #[serde(skip)]
    pub(crate) modules: Vec<usize>,
    /// Entity IDs that the modules receive. Empty in a scene without any.
    #[serde(skip)]
    pub(crate) entity_ids: Arc<[String]>,
    #[serde(default)]
    pub atlas: Option<String>,
    /// Additional PNG assets available to scripted sprites.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sprite_atlases: Vec<String>,
    #[serde(skip)]
    sprite_grids: Vec<[u32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tilemap: Option<crate::Tilemap>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub particles: Option<crate::Particles>,
    /// Optional scene-wide albedo texture atlas used by RGM2 meshes.
    #[serde(default)]
    pub material_atlas: Option<String>,
    /// Extra filtered levels. Atlas tiles need padding for the coarsest level.
    #[serde(default)]
    pub material_mips: u8,
    /// Magnification filter for the material atlas. Minification stays filtered.
    #[serde(default, skip_serializing_if = "is_default")]
    pub material_filter: MaterialFilter,
    /// Optional horizontal reflection plane in world space.
    #[serde(default)]
    pub water_reflection_y: Option<f32>,
    /// Maximum lateral displacement of cutout foliage in world units.
    #[serde(default)]
    pub foliage_wind: f32,
    #[serde(skip)]
    pub material_atlas_size: [u32; 2],
    #[serde(skip)]
    pub atlas_size: [u32; 2],
    #[serde(default)]
    pub data: BTreeMap<String, Value>,
    #[serde(default)]
    pub spawn: [f32; 3],
    #[serde(default)]
    pub yaw: f32,
    #[serde(default)]
    pub fixed_camera: bool,
    /// A click on the scene leaves the mouse free and reaches the script as a
    /// pointer, for example to pick something under it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub free_mouse: bool,
    /// Style of the cameras that do not set their own. Defaults to the
    /// `[pixel]` grid of `game.toml`, or to the full display resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_style: Option<crate::ViewStyle>,
    /// Views from back to front. A scene without any has one main camera.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cameras: Vec<crate::Camera>,
    /// The cameras with their styles resolved.
    #[serde(skip)]
    pub views: Vec<crate::SceneView>,
    #[serde(default)]
    pub min_horizontal_fov: f32,
    /// Vertical field of view in degrees. Defaults to 65.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical_fov: Option<f32>,
    /// Screen effects applied while the camera is inside a box. The first match wins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub view_volumes: Vec<ViewVolume>,
    /// Look of the entities that a script returns in `highlight`. Without it they
    /// get a white line two pixels wide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<Outline>,
    /// Looping track played while the scene is active.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub music: Option<Music>,
    #[serde(default = "default_speed")]
    pub move_speed: f32,
    #[serde(default)]
    pub ambient: [f32; 3],
    #[serde(default)]
    pub lighting: Lighting,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lighting_2d: Option<crate::Lighting2d>,
    /// Top and horizon sky colours in linear RGB.
    #[serde(default)]
    pub sky: Option<[[f32; 3]; 2]>,
    /// PNG panorama drawn in place of the sky gradient, which still colours
    /// fog and reflections.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sky_image: Option<String>,
    /// Optional atmospheric scattering and drifting cloud layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atmosphere: Option<Atmosphere>,
    /// Fog start and end distances in world units.
    #[serde(default)]
    pub fog: Option<[f32; 2]>,
    #[serde(default)]
    pub required: Vec<String>,
    /// Lease only the selected mesh family for distance LOD on movable entities.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stream_distance_lod: bool,
    #[serde(skip)]
    pub(crate) streamed_lod_entities: Vec<usize>,
    #[serde(skip)]
    lod_assets: Vec<String>,
    #[serde(default)]
    pub streamed: Vec<String>,
    /// Assets that a likely next scene needs. They load while this scene plays
    /// and give way when another asset needs their space.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preload: Vec<String>,
    #[serde(default)]
    pub entities: Vec<Entity>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub skeletons: BTreeMap<String, crate::Skeleton>,
    /// Many figures walking along paths, by ID.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub crowds: BTreeMap<String, crate::Crowd>,
    #[serde(skip)]
    pub(crate) rigs: BTreeMap<String, crate::animation::Rig>,
}

impl Scene {
    /// Resolved sprite IDs and source grids, default atlas first.
    pub fn sprite_sheets(&self) -> impl Iterator<Item = (&String, [u32; 2])> {
        self.atlas
            .iter()
            .chain(&self.sprite_atlases)
            .zip(self.sprite_grids.iter().copied())
    }

    /// The camera that follows the player and receives the pointers.
    pub fn main_view(&self) -> &crate::SceneView {
        self.views
            .iter()
            .find(|view| view.main)
            .expect("resolved scene cameras")
    }
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MaterialFilter {
    #[default]
    Linear,
    /// Keep hard texel edges when the atlas is magnified.
    Nearest,
}

/// A looping WAV track. Scenes naming the same asset share playback, so a
/// change between them continues the track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Music {
    pub asset: String,
    #[serde(default = "full_gain")]
    pub gain: f32,
}

/// A box that changes how the world looks from inside it, such as deep water.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewVolume {
    pub center: [f32; 3],
    pub size: [f32; 3],
    /// Rotation around Y in degrees, turning local X towards Z.
    #[serde(default)]
    pub yaw: f32,
    /// Linear RGB factors applied to the finished world image.
    #[serde(default = "white")]
    pub tint: [f32; 3],
    /// Hue rotation in degrees, applied after the tint.
    #[serde(default)]
    pub hue_shift: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blur: Option<DistanceBlur>,
}

/// Blur that grows from `start` to `end` world units in front of the camera.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DistanceBlur {
    pub start: f32,
    pub end: f32,
    /// Largest radius in pixels on a view 1080 pixels high.
    pub radius: f32,
}

fn white() -> [f32; 3] {
    [1.; 3]
}

impl ViewVolume {
    pub fn contains(&self, point: [f32; 3]) -> bool {
        let [x, y, z] = std::array::from_fn(|i| point[i] - self.center[i]);
        let (sin, cos) = crate::math::sin_cos(self.yaw.to_radians());
        let local = [x * cos + z * sin, y, z * cos - x * sin];
        local
            .iter()
            .zip(self.size)
            .all(|(offset, size)| offset.abs() <= size * 0.5)
    }

    fn valid(&self) -> bool {
        self.center.iter().all(|v| v.is_finite())
            && self.size.iter().all(|v| v.is_finite() && *v > 0.)
            && self.yaw.is_finite()
            && self.tint.iter().all(|v| (0.0..=4.0).contains(v))
            && (-360.0..=360.0).contains(&self.hue_shift)
            && self.blur.is_none_or(|blur| {
                blur.start >= 0.
                    && blur.end > blur.start
                    && blur.end.is_finite()
                    && (0.0..=64.0).contains(&blur.radius)
            })
    }
}

fn full_gain() -> f32 {
    1.
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Atmosphere {
    pub scattering: f32,
    pub clouds: f32,
}

/// Linear RGB factors applied to geometry. Direction points towards the light.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Lighting {
    pub ambient: [f32; 3],
    pub sunlight: [f32; 3],
    pub direction: [f32; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadows: Option<DirectionalShadows>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub local_lights: Vec<crate::LocalLight>,
}

/// A fixed orthographic shadow volume. The radius is half its width in world units.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DirectionalShadows {
    pub center: [f32; 3],
    pub radius: f32,
    pub resolution: u32,
    pub strength: f32,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            ambient: [1.; 3],
            sunlight: [0.; 3],
            direction: [0., 1., 0.],
            shadows: None,
            local_lights: Vec::new(),
        }
    }
}

fn default_speed() -> f32 {
    3.0
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Entity {
    pub id: String,
    #[serde(default)]
    pub movable: bool,
    pub position: [f32; 3],
    #[serde(default)]
    pub prefab: Option<String>,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub components: Components,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin: Option<crate::Skin>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub foot_ik: Vec<crate::FootIk>,
    #[serde(skip)]
    pub skin_weights: Vec<crate::VertexWeights>,
    #[serde(skip)]
    pub(crate) foot_chains: Vec<crate::foot_ik::Chain>,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Components {
    pub bounds: Option<[f32; 3]>,
    pub color: Option<[u8; 3]>,
    pub solid: Option<bool>,
    pub asset: Option<String>,
    /// Meshes a script can show instead of `asset`, numbered from 1.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frames: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lod: Vec<MeshLod>,
    #[serde(default)]
    pub material: Material,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pbr: Option<Pbr>,
    /// Replaces the reflective surface of a `water` material.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub water: Option<WaterPattern>,
    /// Draws a static mesh with a material of `game.toml`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_material: Option<crate::CustomMaterial>,
    #[serde(default)]
    pub properties: BTreeMap<String, Value>,
}

impl Components {
    pub(crate) fn streams_lod(&self, enabled: bool) -> bool {
        enabled
            && self
                .lod
                .first()
                .is_some_and(|level| level.distance.is_some())
    }

    /// The selected mesh family, including all of its animation frames.
    pub fn mesh_family(&self, level: usize) -> (&str, &[String]) {
        if level == 0 {
            (
                self.asset.as_deref().expect("validated movable mesh"),
                &self.frames,
            )
        } else {
            let alternative = &self.lod[level - 1];
            (&alternative.asset, &alternative.frames)
        }
    }

    /// Whether the entity draws solid geometry that can carry an outline.
    pub fn can_highlight(&self) -> bool {
        let boxed = self.bounds.is_some() && self.color.is_some();
        self.water.is_none()
            && self.custom_material.is_none()
            && self.material != Material::Water
            && (self.asset.is_some() || boxed)
    }
}

/// Alternate render mesh selected by distance or projected viewport height.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MeshLod {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen_height: Option<f32>,
    pub asset: String,
    /// Meshes that follow `asset` when the detailed mesh has frames. A shorter
    /// list plays in the same time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frames: Vec<String>,
}

/// Meshes one entity or crowd member can switch between.
pub const MAX_MESH_FRAMES: usize = 64;

/// Check the frames and LOD of a mesh. Returns every mesh it uses.
fn check_meshes<'a>(
    manifest: &Manifest,
    asset: &'a String,
    frames: &'a [String],
    lod: &'a [MeshLod],
) -> Result<Vec<&'a String>> {
    ensure!(
        lod.len() <= 4 && frames.len() < MAX_MESH_FRAMES,
        "a mesh can have at most four LOD alternatives and {MAX_MESH_FRAMES} frames"
    );
    let registered = |id: &String| {
        let asset = manifest.assets.get(id);
        asset.is_some_and(|asset| asset.path.ends_with(".rgm"))
    };
    let mut seen = BTreeSet::from([asset]);
    let mut meshes: Vec<_> = frames.iter().collect();
    let screen = lod.first().is_some_and(|l| l.screen_height.is_some());
    let mut previous = if screen { f32::INFINITY } else { 0. };
    for level in lod {
        ensure!(
            level.screen_height.is_some() == screen && level.distance.is_some() != screen,
            "use one LOD threshold per level and the same rule for every level"
        );
        if let Some(height) = level.screen_height {
            ensure!(
                (0.0001..=1.).contains(&height) && height < previous,
                "LOD screen heights must decrease and be in [0.0001,1]"
            );
            previous = height;
        } else if let Some(distance) = level.distance {
            ensure!(
                distance > previous && distance <= 1.0e6,
                "LOD distances must increase and be in (0,1000000]"
            );
            previous = distance;
        }
        ensure!(
            seen.insert(&level.asset) && registered(&level.asset),
            "LOD asset {} must be a distinct registered mesh",
            level.asset
        );
        ensure!(
            level.frames.len() <= frames.len(),
            "a LOD level cannot have more frames than the detailed mesh"
        );
        meshes.push(&level.asset);
        meshes.extend(&level.frames);
    }
    meshes.push(asset);
    for id in &meshes {
        ensure!(registered(id), "{id} must be a registered mesh");
    }
    Ok(meshes)
}

fn require(required: &mut Vec<String>, meshes: Vec<&String>) {
    for id in meshes {
        if !required.contains(id) {
            required.push(id.clone());
        }
    }
}

/// Scalar metallic-roughness model for solid surfaces.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pbr {
    pub roughness: f32,
    #[serde(default)]
    pub metallic: f32,
    /// Optional height range derived from linear albedo luminance, in world units.
    #[serde(default)]
    pub relief: f32,
}

impl Pbr {
    fn valid(self) -> bool {
        [self.roughness, self.metallic, self.relief]
            .iter()
            .all(|value| (0.0..=1.0).contains(value))
    }
}

/// Entities one tick can highlight.
pub const MAX_HIGHLIGHTS: usize = 64;

/// How the entities in a script's `highlight` list stand out: a screen-space
/// outline around their visible parts and an optional tint over them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Outline {
    /// Linear RGB.
    #[serde(default = "white")]
    pub color: [f32; 3],
    /// Pixels on a view 1080 pixels high. The line is never thinner than one pixel.
    #[serde(default = "outline_width")]
    pub width: f32,
    /// Linear RGB blended over the entities.
    #[serde(default = "white")]
    pub fill: [f32; 3],
    #[serde(default)]
    pub fill_opacity: f32,
}

fn outline_width() -> f32 {
    2.
}

impl Default for Outline {
    fn default() -> Self {
        Self {
            color: white(),
            width: outline_width(),
            fill: white(),
            fill_opacity: 0.,
        }
    }
}

impl Outline {
    fn valid(&self) -> bool {
        self.color
            .iter()
            .chain(&self.fill)
            .chain([&self.fill_opacity])
            .all(|n| (0.0..=1.0).contains(n))
            && (0.0..=32.0).contains(&self.width)
    }
}

/// The noise that shapes a water pattern.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PatternNoise {
    /// Distance to drifting cell points, like ripples.
    #[default]
    Cellular,
    /// Three octaves of smoothed random values, like a slow boil.
    Value,
}

/// Distinct water patterns one scene can use.
pub const MAX_WATER_PATTERNS: usize = 8;

/// Unlit, translucent water coloured by two drifting layers of noise.
/// RGM2 coordinates times `size` place the pattern. RGM1 meshes use world X and Z.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WaterPattern {
    /// Linear RGB from the darkest band to the brightest.
    pub colors: [[f32; 3]; 3],
    pub opacity: f32,
    #[serde(default)]
    pub noise: PatternNoise,
    /// Surface units covered by the 0 to 1 range of the mesh coordinates.
    #[serde(default = "unit_size")]
    pub size: [f32; 2],
    /// Noise cells per surface unit. Value noise adds octaves at a half and a quarter of it.
    pub cells: f32,
    /// Drift of each noise layer in surface units per second.
    #[serde(default)]
    pub flow: [[f32; 2]; 2],
    /// Exponent applied to the noise. Larger values leave thinner highlights.
    #[serde(default = "full_gain")]
    pub contrast: f32,
    /// Colour bands. Zero keeps a smooth gradient.
    #[serde(default)]
    pub steps: u32,
    /// Square blocks per surface unit. Zero keeps full resolution.
    #[serde(default)]
    pub pixels: f32,
}

fn unit_size() -> [f32; 2] {
    [1.; 2]
}

impl WaterPattern {
    /// The part shared by surfaces of different sizes.
    pub fn look(self) -> Self {
        Self {
            size: unit_size(),
            ..self
        }
    }

    fn valid(&self) -> bool {
        self.colors
            .iter()
            .flatten()
            .chain([&self.opacity])
            .all(|n| (0.0..=1.0).contains(n))
            && (0.001..=1000.0).contains(&self.cells)
            && self.flow.iter().flatten().all(|n| n.abs() <= 1000.)
            && (0.01..=64.0).contains(&self.contrast)
            && self.steps <= 256
            && self.size.iter().all(|n| (0.001..=1.0e5).contains(n))
            && (0.0..=4096.0).contains(&self.pixels)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Material {
    #[default]
    VertexColor,
    Water,
    Cascade,
    Foliage,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub seed: u32,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Step {
    #[serde(default)]
    pub input: Input,
    #[serde(default = "one_tick")]
    pub ticks: u32,
    #[serde(default)]
    pub expect: BTreeMap<String, Value>,
}

fn one_tick() -> u32 {
    1
}

pub type Sources = BTreeMap<String, Arc<[u8]>>;
type BlobReader = Box<dyn Fn(blake3::Hash) -> Result<Arc<[u8]>>>;

/// Metadata emitted after a full authoring-time validation. Players can compile
/// all scene logic without fetching inactive meshes, atlases, sounds or HUDs.
#[derive(Clone, Serialize, Deserialize)]
pub struct StreamIndex {
    pub files: BTreeMap<String, String>,
    #[serde(
        default,
        rename = "portableFiles",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub portable_files: BTreeMap<String, String>,
    pub grids: BTreeMap<String, [u32; 2]>,
    #[serde(default, rename = "materialGrids")]
    pub material_grids: BTreeMap<String, [u32; 2]>,
}

impl StreamIndex {
    fn portable_hash(&self, path: &str) -> Option<&String> {
        self.portable_files
            .get(path)
            .or_else(|| self.files.get(path))
    }
}

pub struct Project {
    pub manifest: Manifest,
    pub revision: String,
    pub scenes: BTreeMap<String, Scene>,
    pub tests: BTreeMap<String, Scenario>,
    pub scripts: BTreeMap<String, Rc<Script>>,
    pub sources: Sources,
    source_hashes: BTreeMap<String, blake3::Hash>,
    deferred: BTreeSet<String>,
    pub(crate) decoded: Option<BTreeMap<String, crate::assets::Resident>>,
    provider: Option<BlobReader>,
    /// Hash of each native module's crate. Packages have none.
    pub module_sources: BTreeMap<String, String>,
}

pub fn schemas() -> Value {
    json!({
        "game.toml": schema_for!(Manifest),
        "scene": schema_for!(Scene),
        "tileEdit": schema_for!(crate::TileEdit),
        "sprite": schema_for!(crate::Sprite),
        "spriteCamera": schema_for!([i32; 2]),
        "particleBurst": schema_for!(crate::ParticleBurst),
        "prefab": schema_for!(Components),
        "scenario": schema_for!(Scenario),
        "input": schema_for!(Input),
        "inputSettings": schema_for!(crate::InputSettings),
        "serviceRequest": schema_for!(crate::ServiceRequest),
        "serviceResult": schema_for!(crate::ServiceResult),
        "clipPlay": schema_for!(crate::ClipPlay),
        "entityActivation": schema_for!(std::collections::BTreeMap<String, bool>),
        "presentationCue": schema_for!(crate::presentation_pool::PresentationCue),
        "audioCue": schema_for!(crate::AudioCue),
        "buildProfile": schema_for!(crate::BuildProfile),
        "modelImport": schema_for!(ModelImport),
        "spatialSound": schema_for!(crate::SpatialSound),
    })
}

#[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
pub fn physics_checkpoint_schema() -> Value {
    json!(schema_for!(crate::physics_scene::Checkpoint))
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_:-.".contains(&c))
}

fn valid_locale(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .split('-')
            .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric()))
}

fn validate_localization(localization: Option<&Localization>) -> Result<()> {
    let Some(localization) = localization else {
        return Ok(());
    };
    for locale in localization.locales.keys() {
        ensure!(valid_locale(locale), "invalid locale tag {locale:?}");
    }
    ensure!(
        localization.locales.contains_key(&localization.default),
        "localization default locale is missing"
    );
    ensure!(
        localization.locales.contains_key(&localization.fallback),
        "localization fallback locale is missing"
    );
    for (tag, locale) in &localization.locales {
        check_names(locale.messages.keys())
            .with_context(|| format!("invalid localization messages for {tag}"))?;
    }
    Ok(())
}

fn check_names<'a>(names: impl Iterator<Item = &'a String>) -> Result<()> {
    let mut ids = BTreeSet::new();
    for id in names {
        ensure!(valid_id(id), "invalid stable ID {id:?}");
        ensure!(ids.insert(id), "duplicate ID {id}");
    }
    Ok(())
}

fn resolve_entities(scene: &mut Scene, prefabs: &BTreeMap<String, Components>) -> Result<()> {
    check_names(scene.entities.iter().map(|e| &e.id))?;
    let indices: BTreeMap<_, _> = scene
        .entities
        .iter()
        .enumerate()
        .map(|(index, entity)| (entity.id.clone(), index))
        .collect();
    // Resolve once from local source coordinates. An iterative walk keeps deeply
    // nested, out-of-order documents off the native and Wasm call stacks.
    let mut resolved = vec![false; scene.entities.len()];
    let mut visiting = vec![false; scene.entities.len()];
    let mut chain = Vec::new();
    for index in 0..scene.entities.len() {
        let mut current = index;
        let mut offset = loop {
            let entity = &scene.entities[current];
            if resolved[current] {
                break entity.position;
            }
            ensure!(!visiting[current], "parent cycle at {}", entity.id);
            visiting[current] = true;
            chain.push(current);
            let Some(id) = &entity.parent else {
                break [0.; 3];
            };
            current = *indices
                .get(id)
                .with_context(|| format!("{}: missing parent {id}", entity.id))?;
            ensure!(
                !scene.entities[current].movable,
                "{}: movable parent {id} cannot anchor children",
                entity.id
            );
        };
        while let Some(i) = chain.pop() {
            let entity = &mut scene.entities[i];
            for (coordinate, parent) in entity.position.iter_mut().zip(offset) {
                *coordinate += parent;
                ensure!(
                    coordinate.is_finite(),
                    "{}: invalid world position",
                    entity.id
                );
            }
            offset = entity.position;
            resolved[i] = true;
            visiting[i] = false;
        }
    }
    for entity in &mut scene.entities {
        let components = &mut entity.components;
        if let Some(id) = &entity.prefab {
            let base = prefabs
                .get(id)
                .with_context(|| format!("{}: missing prefab {id}", entity.id))?;
            components.bounds = components.bounds.or(base.bounds);
            components.color = components.color.or(base.color);
            components.solid = components.solid.or(base.solid);
            components.asset = components.asset.clone().or_else(|| base.asset.clone());
            if components.frames.is_empty() {
                components.frames.clone_from(&base.frames);
            }
            if components.lod.is_empty() {
                components.lod.clone_from(&base.lod);
            }
            components.pbr = components.pbr.or(base.pbr);
            components.water = components.water.or(base.water);
            if components.custom_material.is_none() {
                components.custom_material.clone_from(&base.custom_material);
            }
            if components.material == Material::VertexColor {
                components.material = base.material;
            }
            for (key, value) in &base.properties {
                components
                    .properties
                    .entry(key.clone())
                    .or_insert_with(|| value.clone());
            }
        }
        if let Some(size) = components.bounds {
            ensure!(
                size.iter().all(|v| v.is_finite() && *v > 0.),
                "{}: invalid bounds",
                entity.id
            );
        } else {
            ensure!(
                components.solid != Some(true),
                "{}: solid needs bounds",
                entity.id
            );
        }
        if let Some(asset) = &components.asset
            && !components.streams_lod(scene.stream_distance_lod)
            && !scene.required.contains(asset)
        {
            scene.required.push(asset.clone());
        }
    }
    Ok(())
}

impl Scene {
    /// Distinct water patterns in entity order.
    pub fn water_patterns(&self) -> Vec<WaterPattern> {
        let mut patterns = Vec::new();
        for water in self.entities.iter().filter_map(|e| e.components.water) {
            let water = water.look();
            if !patterns.contains(&water) {
                patterns.push(water);
            }
        }
        patterns
    }
}

impl Project {
    /// A local player can read a verified blob directly when a lease is acquired.
    /// Authoring keeps full inputs. Browser hosts instead handle AssetRequest.
    pub fn from_bundle(
        index: &StreamIndex,
        read: impl Fn(blake3::Hash) -> Result<Arc<[u8]>> + 'static,
    ) -> Result<Self> {
        let mut project = Self::bundle_documents(index, &read)?;
        project.provider = Some(Box::new(read));
        Ok(project)
    }

    pub(crate) fn bundle_documents(
        index: &StreamIndex,
        mut read: impl FnMut(blake3::Hash) -> Result<Arc<[u8]>>,
    ) -> Result<Self> {
        for (path, hash) in &index.portable_files {
            ensure!(
                path.ends_with(".png") && index.files.contains_key(path),
                "invalid portable texture entry {path}"
            );
            blake3::Hash::from_hex(hash)
                .with_context(|| format!("invalid portable digest for {path}"))?;
        }
        Self::read_indexed(None, Some(index), |path| {
            let digest = index
                .portable_hash(path)
                .with_context(|| format!("missing document {path}"))?;
            read(blake3::Hash::from_hex(digest)?)
        })
    }

    pub(crate) fn needs_transfer(&self, path: &str) -> bool {
        self.provider.is_none() && !self.sources.contains_key(path)
    }

    pub(crate) fn asset_source(&self, path: &str) -> Result<Arc<[u8]>> {
        if let Some(source) = self.sources.get(path) {
            return Ok(source.clone());
        }
        let read = self.provider.as_ref().context("no asset provider")?;
        let digest = *self
            .source_hashes
            .get(path)
            .context("unknown asset source")?;
        let bytes = read(digest).with_context(|| format!("loading {path}"))?;
        ensure!(
            blake3::hash(&bytes) == digest,
            "content hash mismatch for {path}"
        );
        Ok(bytes)
    }

    /// An engine shader that the cook step packed with the game.
    pub fn shader(&self, name: &str) -> Option<&str> {
        let source = self.sources.get(&shader_path(name))?;
        std::str::from_utf8(source).ok()
    }

    /// Replace the engine shaders in the output of `cook`.
    pub fn pack_shaders<'a>(
        manifest: &mut Manifest,
        sources: &mut Sources,
        shaders: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) {
        manifest.shaders.clear();
        for (name, source) in shaders {
            manifest.shaders.insert(name.to_owned());
            sources.insert(shader_path(name), source.as_bytes().into());
        }
    }

    /// Fonts that the cook step packed with the game.
    pub fn packed_fonts(&self) -> Vec<(String, Arc<[u8]>)> {
        let fonts = self.manifest.fonts.iter();
        fonts
            .filter_map(|name| Some((name.clone(), self.sources.get(&font_path(name))?.clone())))
            .collect()
    }

    /// Replace the fonts in the output of `cook`.
    pub fn pack_fonts(
        manifest: &mut Manifest,
        sources: &mut Sources,
        fonts: impl IntoIterator<Item = (String, Arc<[u8]>)>,
    ) {
        manifest.fonts.clear();
        for (name, bytes) in fonts {
            sources.insert(font_path(&name), bytes);
            manifest.fonts.push(name);
        }
    }

    pub fn stream_plan(&self) -> Result<Value> {
        let mut start = BTreeSet::from(["game.toml".to_owned()]);
        start.extend(self.manifest.scenes.values().cloned());
        start.extend(self.manifest.prefabs.values().cloned());
        start.extend(self.manifest.tests.values().cloned());
        start.extend(self.manifest.shaders.iter().map(|name| shader_path(name)));
        start.extend(self.manifest.fonts.iter().map(|name| font_path(name)));
        let materials = self.manifest.materials.values();
        start.extend(materials.flat_map(|m| m.shaders(self.manifest.tier).map(|(_, s)| s.clone())));
        start.extend(self.scenes.values().map(|s| s.script.clone()));
        let documents = start.clone();
        for id in &self.scenes[&self.manifest.entry].required {
            for dep in dependencies(&self.manifest.assets, id)? {
                start.insert(self.manifest.assets[&dep].path.clone());
            }
        }
        let grids: BTreeMap<_, _> = self
            .scenes
            .values()
            .flat_map(Scene::sprite_sheets)
            .collect();
        let material_grids: BTreeMap<_, _> = self
            .scenes
            .values()
            .filter_map(|s| {
                s.material_atlas
                    .as_ref()
                    .map(|id| (id, s.material_atlas_size))
            })
            .collect();
        let mut unique = BTreeMap::new();
        for path in &start {
            let bytes = self
                .sources
                .get(path)
                .with_context(|| format!("cannot size unloaded bootstrap source {path}"))?;
            unique.insert(
                self.source_hash(path).to_hex().to_string(),
                bytes.len() as u64,
            );
        }
        let bytes = unique.values().sum::<u64>();
        Ok(
            json!({"bootstrap":start,"bootstrapBytes":bytes,"bootstrapFiles":unique.len(),"documents":documents,"grids":grids,"materialGrids":material_grids}),
        )
    }

    /// Attach a transfer batch without changing the revision. A bad digest
    /// rejects the entire batch before a single payload can become visible.
    pub fn supply(&mut self, incoming: Sources) -> Result<()> {
        for (path, bytes) in &incoming {
            ensure!(
                self.deferred.contains(path),
                "unexpected deferred source {path}"
            );
            ensure!(
                blake3::hash(bytes) == self.source_hash(path),
                "content hash mismatch for {path}"
            );
        }
        self.sources.extend(incoming);
        Ok(())
    }

    pub fn discard_transfers(&mut self) {
        if let Some(decoded) = &mut self.decoded {
            decoded.clear();
        }
        if self.sources.len() + self.deferred.len() > self.source_hashes.len() {
            self.sources.retain(|name, _| !self.deferred.contains(name));
        }
    }

    pub fn is_deferred(&self, path: &str) -> bool {
        self.deferred.contains(path)
    }

    pub fn transfer_bytes(&self) -> usize {
        self.sources
            .iter()
            .filter(|(path, _)| self.deferred.contains(*path))
            .map(|(_, data)| data.len())
            .sum::<usize>()
            + self.decoded.as_ref().map_or(0, |batch| {
                batch
                    .values()
                    .map(crate::assets::Resident::len)
                    .sum::<usize>()
            })
    }
    // A single reader is shared by disk projects, candidate edits and cooked bundles.
    pub fn read(mut read: impl FnMut(&str) -> Result<Vec<u8>>) -> Result<Self> {
        Self::read_cached(None, |name| Ok(read(name)?.into()))
    }

    pub fn source_hash(&self, name: &str) -> blake3::Hash {
        self.source_hashes[name]
    }

    /// Reuse immutable inputs from a previous successful revision. The reader
    /// still resolves the complete candidate graph, including new dependencies.
    pub fn read_cached(
        previous: Option<&Self>,
        read: impl FnMut(&str) -> Result<Arc<[u8]>>,
    ) -> Result<Self> {
        Self::read_indexed(previous, None, read)
    }

    pub fn read_indexed(
        previous: Option<&Self>,
        index: Option<&StreamIndex>,
        mut read: impl FnMut(&str) -> Result<Arc<[u8]>>,
    ) -> Result<Self> {
        let mut sources = BTreeMap::<String, Arc<[u8]>>::new();
        let old_source = |path: &str| previous.and_then(|p| p.sources.get(path));
        let unchanged = |path: &str, bytes: &Arc<[u8]>| {
            old_source(path).is_some_and(|old| Arc::ptr_eq(old, bytes))
        };
        let validate_path = |path: &str| -> Result<()> {
            ensure!(
                !path.contains(['\\', ':'])
                    && !path
                        .split('/')
                        .next()
                        .is_some_and(|root| root.eq_ignore_ascii_case(".rgine"))
                    && path
                        .split('/')
                        .all(|p| !p.is_empty() && p != "." && p != ".."),
                "expected project-relative path, got {path:?}"
            );
            Ok(())
        };
        let mut load = |path: &str| -> Result<Arc<[u8]>> {
            validate_path(path)?;
            if let Some(bytes) = sources.get(path) {
                return Ok(bytes.clone());
            }
            let mut bytes = read(path).with_context(|| path.to_owned())?;
            if let Some(old) = old_source(path)
                && (Arc::ptr_eq(old, &bytes) || *old == bytes)
            {
                bytes = old.clone();
            }
            sources.insert(path.into(), bytes.clone());
            Ok(bytes)
        };
        let manifest: Manifest =
            toml::from_str(std::str::from_utf8(&load("game.toml")?)?).context("game.toml")?;
        ensure!(manifest.version == 1, "unsupported game.toml version");
        if let Some(import) = &manifest.model_import {
            ensure!(
                index.is_none(),
                "model import settings cannot be shipped in a runtime bundle"
            );
            for source in import.sources.values() {
                for path in std::iter::once(&source.path).chain(&source.dependencies) {
                    load(path)?;
                }
            }
        }
        for name in &manifest.shaders {
            load(&shader_path(name))?;
        }
        for name in &manifest.fonts {
            load(&font_path(name))?;
        }
        if let Some(localization) = &manifest.localization {
            for path in &localization.fonts {
                ensure!(
                    path.ends_with(".ttf") || path.ends_with(".otf"),
                    "localization font {path} is not a TTF or OTF file"
                );
                load(path)?;
            }
        }
        manifest.validate_memory()?;
        manifest.validate_modules()?;
        for path in manifest.modules.iter().filter_map(|m| m.path.as_ref()) {
            validate_path(path)?;
        }
        check_names(manifest.materials.keys())?;
        for (id, material) in &manifest.materials {
            material
                .validate(manifest.tier)
                .with_context(|| format!("game.toml: material {id}"))?;
            for (_, shader) in material.shaders(manifest.tier) {
                let source = load(shader)?;
                ensure!(
                    source.len() <= crate::material::MAX_SHADER_BYTES
                        && std::str::from_utf8(&source).is_ok(),
                    "{shader}: expected UTF-8 text up to 256 KiB"
                );
            }
        }
        for (target, budget) in &manifest.budgets {
            ensure!(
                budget.max_uncompressed_bytes != Some(0),
                "game.toml: {target:?} max_uncompressed_bytes budget must be positive"
            );
            for (scenario, limits) in &budget.performance {
                let at = format!("game.toml: {target:?} performance budget {scenario}");
                ensure!(
                    matches!(
                        target,
                        CookTarget::Windows | CookTarget::Macos | CookTarget::Linux
                    ),
                    "{at} requires a desktop target, where rgine profile runs"
                );
                ensure!(
                    manifest.tests.contains_key(scenario),
                    "{at} names an unknown scenario"
                );
                ensure!(limits.limits().next().is_some(), "{at} has no limits");
                for (name, limit) in limits.limits() {
                    ensure!(
                        limit.is_finite() && limit > 0.,
                        "{at} {name} must be positive"
                    );
                }
            }
        }
        for (target, profile) in &manifest.cook {
            ensure!(
                profile.texture_format.is_some() == profile.texture_fallback.is_some(),
                "game.toml: {target:?} texture_format and texture_fallback must be set together"
            );
            ensure!(
                profile.png_max_edge.is_none_or(|n| (1..=8192).contains(&n)),
                "game.toml: {target:?} png_max_edge must be in [1,8192]"
            );
            ensure!(
                profile
                    .wav_max_hz
                    .is_none_or(|n| (8000..=192000).contains(&n)),
                "game.toml: {target:?} wav_max_hz must be in [8000,192000]"
            );
            ensure!(
                matches!(profile.wav_bits, None | Some(8 | 16)),
                "game.toml: {target:?} wav_bits must be 8 or 16"
            );
        }
        if let Some(pixel) = manifest.pixel {
            ensure!(
                pixel.width > 0 && pixel.height > 0,
                "game.toml: pixel dimensions must be positive"
            );
        }
        if let Some(scale) = manifest.ui_scale {
            scale.validate()?;
        }
        if let Some(loading) = &manifest.loading {
            loading.validate()?;
        }
        ensure!(
            manifest.save_id.as_deref().is_none_or(valid_id),
            "invalid save_id"
        );
        validate_localization(manifest.localization.as_ref())?;
        ensure!(
            manifest.scenes.contains_key(&manifest.entry),
            "missing entry scene {}",
            manifest.entry
        );
        check_names(manifest.actions.iter())?;
        if let Some(input) = &manifest.input {
            input.resolve_players(&manifest.actions)?;
        }
        check_names(manifest.tests.keys())?;
        check_names(manifest.scenes.keys())?;
        check_names(manifest.prefabs.keys())?;
        check_names(manifest.assets.keys())?;
        for (name, profile) in &manifest.build_profiles {
            profile.validate(name)?;
        }
        check_names(manifest.audio_cues.keys())?;
        for (id, cue) in &manifest.audio_cues {
            cue.validate(id, &manifest.assets)?;
        }
        for (id, asset) in &manifest.assets {
            dependencies(&manifest.assets, id)?;
            if index.is_some() {
                validate_path(&asset.path)?;
                continue;
            }
            let bytes = load(&asset.path)?;
            if asset.path.ends_with(".rgm")
                && !(unchanged(&asset.path, &bytes)
                    && previous.is_some_and(|p| {
                        p.manifest
                            .assets
                            .get(id)
                            .is_some_and(|a| a.path == asset.path)
                    }))
            {
                crate::Mesh::decode(&bytes).with_context(|| asset.path.clone())?;
            }
        }
        let mut prefabs = BTreeMap::new();
        for (id, path) in &manifest.prefabs {
            let prefab: Components =
                serde_json::from_slice(&load(path)?).with_context(|| path.clone())?;
            prefabs.insert(id.clone(), prefab);
        }
        let mut scenes = BTreeMap::new();
        let mut scripts = BTreeMap::new();
        for (id, path) in &manifest.scenes {
            let mut scene: Scene =
                serde_json::from_slice(&load(path)?).with_context(|| path.clone())?;
            ensure!(
                scene.version == 1 && scene.id == *id,
                "{path}: expected scene {id} version 1"
            );
            ensure!(
                scene.presentation_capacity <= crate::presentation_pool::MAX_SCENE_CUES,
                "{path}: presentation_capacity must be in [0,64]"
            );
            scene.views =
                crate::SceneView::resolve(manifest.pixel, scene.view_style, &scene.cameras)
                    .with_context(|| path.clone())?;
            #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
            if let Some(physics) = &scene.physics {
                physics
                    .validate()
                    .with_context(|| format!("{path}: physics"))?;
            }
            let light = &scene.lighting;
            ensure!(
                light.local_lights.len() <= 4 * crate::MAX_LOCAL_LIGHTS
                    && light
                        .local_lights
                        .iter()
                        .filter(|l| l.entity().is_none())
                        .count()
                        <= crate::MAX_LOCAL_LIGHTS,
                "{path}: expected up to eight local lights, or 32 when the others name an entity"
            );
            for (index, light) in light.local_lights.iter().enumerate() {
                light
                    .validate()
                    .with_context(|| format!("{path}: local light {index}"))?;
                if let Some(id) = light.entity() {
                    ensure!(
                        scene.entities.iter().any(|e| e.id == id),
                        "{path}: local light {index} names missing entity {id}"
                    );
                }
            }
            ensure!(
                light
                    .ambient
                    .iter()
                    .chain(&light.sunlight)
                    .chain(&scene.ambient)
                    .all(|n| (0.0..=1.0).contains(n)),
                "{path}: lighting and background RGB values must be in [0,1]"
            );
            let length = glam::Vec3::from_array(light.direction).length();
            if let Some(map) = light.shadows {
                ensure!(
                    map.center.iter().all(|v| v.is_finite())
                        && (0.01..=1.0e6).contains(&map.radius)
                        && (0.0..=1.0).contains(&map.strength)
                        && map.resolution.is_power_of_two()
                        && (128..=4096).contains(&map.resolution),
                    "{path}: shadows require a finite center, radius in [0.01,1000000], strength in [0,1] and a power-of-two resolution from 128 to 4096"
                );
            }
            ensure!(
                scene.material_mips <= 8
                    && (scene.material_mips == 0 || scene.material_atlas.is_some()),
                "{path}: material_mips requires an atlas and at most 8 extra levels"
            );
            ensure!(
                scene.foliage_wind.is_finite()
                    && scene.foliage_wind >= 0.
                    && scene.water_reflection_y.is_none_or(f32::is_finite),
                "{path}: invalid foliage wind or water reflection height"
            );
            if let Some(sky) = scene.sky {
                ensure!(
                    sky.iter().flatten().all(|v| (0.0..=1.0).contains(v)),
                    "{path}: sky RGB values must be in [0,1]"
                );
            }
            if let Some(id) = &scene.sky_image {
                let asset = manifest.assets.get(id);
                ensure!(
                    scene.sky.is_some() && asset.is_some_and(|a| a.path.ends_with(".png")),
                    "{path}: sky_image requires a sky and names a PNG asset"
                );
                if !scene.required.contains(id) {
                    scene.required.push(id.clone());
                }
            }
            if let Some(atmosphere) = scene.atmosphere {
                ensure!(
                    scene.sky.is_some()
                        && (0.0..=1.0).contains(&atmosphere.scattering)
                        && (0.0..=1.0).contains(&atmosphere.clouds),
                    "{path}: atmosphere requires a sky and scattering and clouds in [0,1]"
                );
            }
            if let Some(fog) = scene.fog {
                ensure!(
                    fog.iter().all(|v| v.is_finite()) && fog[0] >= 0.0 && fog[1] > fog[0],
                    "{path}: fog end must be greater than its non-negative start"
                );
            }
            ensure!(
                length.is_finite() && length > 1e-6,
                "{path}: invalid light direction"
            );
            resolve_entities(&mut scene, &prefabs).with_context(|| path.clone())?;
            scene.modules = manifest.scene_modules(id, &scene.module_order)?;
            if !scene.modules.is_empty() {
                scene.entity_ids = scene.entities.iter().map(|e| e.id.clone()).collect();
            }
            for (index, entity) in scene.entities.iter().enumerate() {
                let Components {
                    asset, frames, lod, ..
                } = &entity.components;
                if lod.is_empty() && frames.is_empty() {
                    continue;
                }
                ensure!(
                    entity.movable && entity.skin.is_none(),
                    "{path}: {} requires an unskinned movable mesh for frames and LOD",
                    entity.id
                );
                let asset = asset
                    .as_ref()
                    .with_context(|| format!("{path}: {} needs an asset", entity.id))?;
                let meshes = check_meshes(&manifest, asset, frames, lod)
                    .with_context(|| format!("{path}: {}", entity.id))?;
                if entity.components.streams_lod(scene.stream_distance_lod) {
                    scene.streamed_lod_entities.push(index);
                    require(&mut scene.lod_assets, meshes);
                } else {
                    require(&mut scene.required, meshes);
                }
            }
            for (id, crowd) in &mut scene.crowds {
                ensure!(valid_id(id), "{path}: invalid crowd ID {id:?}");
                crowd
                    .compile()
                    .with_context(|| format!("{path}: crowd {id}"))?;
                for member in &crowd.members {
                    ensure!(
                        member.lod.iter().all(|level| level.distance.is_some()),
                        "{path}: crowd {id} supports LOD by distance only"
                    );
                    let meshes =
                        check_meshes(&manifest, &member.asset, &member.frames, &member.lod)
                            .with_context(|| format!("{path}: crowd {id}"))?;
                    ensure!(
                        member.pbr.is_none_or(Pbr::valid),
                        "{path}: crowd {id} has an invalid pbr surface"
                    );
                    require(&mut scene.required, meshes);
                }
            }
            ensure!(
                scene
                    .skeletons
                    .values()
                    .map(|s| s.joints.len())
                    .sum::<usize>()
                    <= crate::animation::MAX_JOINTS,
                "{path}: scene joint limit exceeded"
            );
            for (name, skeleton) in &scene.skeletons {
                ensure!(valid_id(name), "{path}: invalid skeleton ID {name:?}");
                scene.rigs.insert(
                    name.clone(),
                    crate::animation::Rig::compile(skeleton)
                        .with_context(|| format!("{path}: skeleton {name}"))?,
                );
            }
            let mut skinned_vertices = 0;
            let has_ground_world = {
                #[cfg(feature = "physics-3d")]
                {
                    matches!(
                        scene.physics,
                        Some(crate::physics_scene::PhysicsScene::Three { .. })
                    )
                }
                #[cfg(not(feature = "physics-3d"))]
                {
                    false
                }
            };
            ensure!(
                scene
                    .entities
                    .iter()
                    .map(|entity| entity.foot_ik.len())
                    .sum::<usize>()
                    <= 64,
                "{path}: scene foot IK chain limit exceeded"
            );
            for entity in &mut scene.entities {
                ensure!(
                    entity.foot_ik.is_empty() || (entity.skin.is_some() && has_ground_world),
                    "{path}: foot IK on {} requires a skinned mesh and 3D physics",
                    entity.id
                );
                if let Some(skin) = &entity.skin {
                    let mesh_path = entity
                        .components
                        .asset
                        .as_ref()
                        .and_then(|id| manifest.assets.get(id))
                        .map(|asset| asset.path.as_str())
                        .filter(|path| path.ends_with(".rgm"));
                    ensure!(
                        entity.movable && mesh_path.is_some(),
                        "{path}: skin on {} requires a movable mesh",
                        entity.id
                    );
                    skinned_vertices += skin.weights.len();
                    ensure!(
                        skinned_vertices <= crate::animation::MAX_SKIN_VERTICES,
                        "{path}: scene skin vertex limit exceeded"
                    );
                    let rig = scene
                        .rigs
                        .get(&skin.skeleton)
                        .with_context(|| format!("{path}: unknown skeleton {}", skin.skeleton))?;
                    entity.skin_weights = rig
                        .weights(skin)
                        .with_context(|| format!("{path}: skin on {}", entity.id))?;
                    entity.foot_chains = crate::foot_ik::compile(
                        &entity.foot_ik,
                        rig,
                        &scene.skeletons[&skin.skeleton],
                    )
                    .with_context(|| format!("{path}: foot IK on {}", entity.id))?;
                    if index.is_none() {
                        let count = crate::Mesh::vertex_count(&load(mesh_path.unwrap())?)?;
                        ensure!(
                            count == skin.weights.len(),
                            "{path}: one skin weight record required per mesh vertex on {}",
                            entity.id
                        );
                    }
                }
            }
            for entity in &scene.entities {
                if let Some(pbr) = entity.components.pbr {
                    let mesh = entity
                        .components
                        .asset
                        .as_ref()
                        .and_then(|id| manifest.assets.get(id))
                        .is_some_and(|a| a.path.ends_with(".rgm"));
                    ensure!(
                        entity.components.material == Material::VertexColor
                            && (mesh
                                || (entity.components.color.is_some()
                                    && entity.components.bounds.is_some())),
                        "{path}: {} needs a solid mesh or coloured box for PBR",
                        entity.id
                    );
                    ensure!(
                        pbr.valid(),
                        "{path}: {} PBR roughness, metallic and relief must be in [0,1]",
                        entity.id
                    );
                }
                if let Some(water) = &entity.components.water {
                    ensure!(
                        entity.components.material == Material::Water && water.valid(),
                        "{path}: {} water pattern needs the water material, colours and opacity in [0,1], cells in [0.001,1000], flow within 1000, contrast in [0.01,64], size in [0.001,100000], at most 256 steps and pixels in [0,4096]",
                        entity.id
                    );
                }
                if let Some(custom) = &entity.components.custom_material {
                    let look = &entity.components;
                    let mesh = look
                        .asset
                        .as_ref()
                        .and_then(|id| manifest.assets.get(id))
                        .is_some_and(|a| a.path.ends_with(".rgm"));
                    ensure!(
                        mesh && !entity.movable
                            && look.material == Material::VertexColor
                            && look.pbr.is_none()
                            && look.water.is_none(),
                        "{path}: custom_material on {} requires a static mesh without material, pbr or water",
                        entity.id
                    );
                    let material = manifest.materials.get(&custom.id).with_context(|| {
                        format!("{path}: {} uses unknown material {}", entity.id, custom.id)
                    })?;
                    custom
                        .validate(material)
                        .with_context(|| format!("{path}: custom_material on {}", entity.id))?;
                }
                if matches!(
                    entity.components.material,
                    Material::Water | Material::Cascade
                ) {
                    ensure!(
                        !entity.movable,
                        "{path}: water material requires a static mesh (including cascades)"
                    );
                    ensure!(
                        entity
                            .components
                            .asset
                            .as_deref()
                            .is_some_and(|asset| manifest
                                .assets
                                .get(asset)
                                .is_some_and(|a| a.path.ends_with(".rgm"))),
                        "{path}: water material requires an RGM mesh asset"
                    );
                }
                if entity.components.material == Material::Foliage {
                    ensure!(
                        entity.components.asset.as_deref().is_some_and(|asset| {
                            manifest
                                .assets
                                .get(asset)
                                .is_some_and(|a| a.path.ends_with(".rgm"))
                        }) && scene.material_atlas.is_some(),
                        "{path}: foliage material requires a mesh and scene material atlas"
                    );
                }
            }
            let hud = format!("ui-{id}");
            if manifest.assets.contains_key(&hud) && !scene.required.contains(&hud) {
                scene.required.push(hud);
            }
            for entity in scene.entities.iter().filter(|e| e.movable) {
                ensure!(
                    entity.components.bounds.is_none()
                        && entity
                            .components
                            .asset
                            .as_ref()
                            .and_then(|id| manifest.assets.get(id))
                            .is_some_and(|a| a.path.ends_with(".rgm")),
                    "{}: movable visuals require a mesh asset and script-owned collision",
                    entity.id
                );
            }
            ensure!(
                scene.sprite_atlases.is_empty() || scene.atlas.is_some(),
                "{path}: sprite_atlases requires atlas"
            );
            ensure!(
                scene.sprite_atlases.len() < 16,
                "{path}: at most 16 sprite atlases per scene"
            );
            let mut declared = BTreeSet::new();
            for id in scene.atlas.iter().chain(&scene.sprite_atlases) {
                ensure!(declared.insert(id), "{path}: duplicate sprite atlas {id}");
                let grid;
                let asset = manifest
                    .assets
                    .get(id)
                    .with_context(|| format!("{path}: missing atlas {id}"))?;
                ensure!(asset.path.ends_with(".png"), "{path}: expected a PNG atlas");
                if let Some(index) = index {
                    grid = *index
                        .grids
                        .get(id)
                        .with_context(|| format!("{path}: missing atlas grid {id}"))?;
                    ensure!(
                        grid.iter().all(|n| (1..=2048).contains(n)),
                        "{path}: invalid atlas grid"
                    );
                    ensure!(
                        asset.sprite_grid.is_none_or(|size| size == grid),
                        "{path}: atlas grid mismatch"
                    );
                } else {
                    let bytes = load(&asset.path)?;
                    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
                    let info = decoder.read_info().with_context(|| asset.path.clone())?;
                    let (w, h) = info.info().size();
                    ensure!(
                        w <= 2048 && h <= 2048 && info.info().animation_control.is_none(),
                        "{path}: portable atlas must be static and at most 2048 pixels per side"
                    );
                    grid = asset.sprite_grid.unwrap_or([w, h]);
                    let [x, y] = grid;
                    ensure!(
                        x >= w && y >= h && x <= 2048 && y <= 2048,
                        "{path}: invalid sprite_grid"
                    );
                }
                scene.sprite_grids.push(grid);
                if !scene.required.contains(id) {
                    scene.required.push(id.clone());
                }
            }
            if let Some(grid) = scene.sprite_grids.first() {
                scene.atlas_size = *grid;
            }
            if let Some(tilemap) = &scene.tilemap {
                tilemap
                    .validate(scene.atlas_size)
                    .with_context(|| path.clone())?;
            }
            if let Some(particles) = &scene.particles {
                particles
                    .validate(scene.atlas_size)
                    .with_context(|| path.clone())?;
            }
            if let Some(lighting) = &scene.lighting_2d {
                lighting
                    .validate(scene.atlas.is_some(), scene.tilemap.is_some())
                    .with_context(|| path.clone())?;
            }
            if let Some(id) = &scene.material_atlas {
                let asset = manifest
                    .assets
                    .get(id)
                    .with_context(|| format!("{path}: missing material atlas {id}"))?;
                ensure!(
                    asset.path.ends_with(".png"),
                    "{path}: material atlas must be PNG"
                );
                if let Some(index) = index {
                    scene.material_atlas_size =
                        *index.material_grids.get(id).with_context(|| {
                            format!("{path}: missing material atlas dimensions {id}")
                        })?;
                    let [w, h] = scene.material_atlas_size;
                    ensure!(
                        (1..=8192).contains(&w) && (1..=8192).contains(&h),
                        "{path}: invalid material atlas dimensions"
                    );
                } else {
                    let bytes = load(&asset.path)?;
                    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
                    let info = decoder.read_info().with_context(|| asset.path.clone())?;
                    let (w, h) = info.info().size();
                    ensure!(
                        w <= 8192 && h <= 8192 && info.info().animation_control.is_none(),
                        "{path}: material atlas must be a static PNG up to 8192 pixels per side"
                    );
                    scene.material_atlas_size = [w, h];
                }
                if !scene.required.contains(id) {
                    scene.required.push(id.clone());
                }
            }
            ensure!(
                (0.0..=150.0).contains(&scene.min_horizontal_fov),
                "{path}: min_horizontal_fov must be in [0,150] degrees"
            );
            ensure!(
                scene
                    .vertical_fov
                    .is_none_or(|fov| (1.0..=150.0).contains(&fov)),
                "{path}: vertical_fov must be in [1,150] degrees"
            );
            ensure!(
                scene.water_patterns().len() <= MAX_WATER_PATTERNS,
                "{path}: a scene can use at most {MAX_WATER_PATTERNS} distinct water patterns"
            );
            ensure!(
                scene.outline.is_none_or(|outline| outline.valid()),
                "{path}: outline needs colours and fill_opacity in [0,1] and width in [0,32]"
            );
            ensure!(
                scene.view_volumes.iter().all(ViewVolume::valid),
                "{path}: view volumes need a positive size, tint in [0,4], hue_shift within 360 degrees, and blur with 0 <= start < end and radius in [0,64]"
            );
            if let Some(music) = &scene.music {
                ensure!(
                    (0.0..=4.0).contains(&music.gain),
                    "{path}: music gain must be in [0,4]"
                );
                let asset = manifest
                    .assets
                    .get(&music.asset)
                    .with_context(|| format!("{path}: missing music asset {}", music.asset))?;
                ensure!(
                    asset.path.ends_with(".wav"),
                    "{path}: music must be a WAV asset"
                );
                if index.is_none() {
                    crate::pcm::parse_wav(&load(&asset.path)?, crate::pcm::MAX_WAV_FRAMES)
                        .with_context(|| asset.path.clone())?;
                }
                if !scene.required.contains(&music.asset) {
                    scene.required.push(music.asset.clone());
                }
            }
            ensure!(
                (0.0..=120.0).contains(&scene.move_speed),
                "{path}: move_speed must be in [0,120]"
            );
            let assets = scene.required.iter().chain(&scene.streamed);
            for asset in assets.chain(&scene.preload) {
                ensure!(
                    manifest.assets.contains_key(asset),
                    "{path}: unknown asset {asset}"
                );
            }
            let source = load(&scene.script)?;
            let cached = previous
                .filter(|p| {
                    unchanged(&scene.script, &source)
                        && p.scenes.get(id).is_some_and(|s| s.script == scene.script)
                })
                .and_then(|p| p.scripts.get(id));
            let script = match cached {
                Some(script) => script.clone(),
                None => {
                    let text =
                        std::str::from_utf8(&source).with_context(|| scene.script.clone())?;
                    Rc::new(Script::compile(&scene.script, text)?)
                }
            };
            scripts.insert(id.clone(), script);
            scenes.insert(id.clone(), scene);
        }
        let mut tests = BTreeMap::new();
        for (name, path) in &manifest.tests {
            let scenario: Scenario =
                serde_json::from_slice(&load(path)?).with_context(|| path.clone())?;
            ensure!(
                !scenario.steps.is_empty() && scenario.steps.iter().any(|s| !s.expect.is_empty()),
                "{path}: a scenario needs at least one assertion"
            );
            let mut ticks = 0_u64;
            for step in &scenario.steps {
                ticks += u64::from(step.ticks);
                ensure!(
                    step.ticks > 0 && ticks <= 1_000_000,
                    "{path}: invalid replay length"
                );
                step.input
                    .validate(&manifest)
                    .with_context(|| path.clone())?;
                for key in step.expect.keys() {
                    ensure!(
                        key.starts_with('/'),
                        "{path}: expected JSON pointer at {key}"
                    );
                }
            }
            tests.insert(name.clone(), scenario);
        }
        let mut source_hashes = BTreeMap::new();
        for (path, bytes) in &sources {
            let digest = previous
                .filter(|_| unchanged(path, bytes))
                .map_or_else(|| blake3::hash(bytes), |p| p.source_hash(path));
            source_hashes.insert(path.clone(), digest);
        }
        let mut deferred = BTreeSet::new();
        if let Some(index) = index {
            for asset in manifest.assets.values() {
                if !sources.contains_key(&asset.path) {
                    deferred.insert(asset.path.clone());
                    let value = index
                        .portable_hash(&asset.path)
                        .with_context(|| format!("missing bundle entry {}", asset.path))?;
                    source_hashes.insert(asset.path.clone(), blake3::Hash::from_hex(value)?);
                }
            }
            ensure!(
                source_hashes.len() == index.files.len(),
                "bundle inventory mismatch"
            );
        }
        if let Some(index) = index {
            for (path, digest) in &source_hashes {
                ensure!(
                    index
                        .portable_hash(path)
                        .is_some_and(|s| s == digest.to_hex().as_str()),
                    "content hash mismatch for {path}"
                );
            }
        }
        let mut module_sources =
            previous.map_or_else(BTreeMap::new, |project| project.module_sources.clone());
        module_sources.retain(|id, _| manifest.modules.iter().any(|module| &module.id == id));
        Ok(Self {
            provider: None,
            decoded: None,
            deferred,
            manifest,
            revision: revision(&source_hashes, &module_sources),
            sources,
            source_hashes,
            scripts,
            scenes,
            tests,
            module_sources,
        })
    }

    /// Record the hash of each module's crate, which the revision then covers.
    pub fn set_module_sources(&mut self, sources: BTreeMap<String, String>) {
        self.revision = revision(&self.source_hashes, &sources);
        self.module_sources = sources;
    }

    /// One player runs every registered scene, including deferred scenes.
    pub fn web_features(&self) -> &'static str {
        #[cfg(feature = "physics-2d")]
        let two = self.scenes.values().any(|scene| {
            matches!(
                scene.physics,
                Some(crate::physics_scene::PhysicsScene::Two { .. })
            )
        });
        #[cfg(not(feature = "physics-2d"))]
        let two = false;
        #[cfg(feature = "physics-3d")]
        let three = self.scenes.values().any(|scene| {
            matches!(
                scene.physics,
                Some(crate::physics_scene::PhysicsScene::Three { .. })
            )
        });
        #[cfg(not(feature = "physics-3d"))]
        let three = false;
        match (two, three) {
            (false, false) => "",
            (true, false) => "physics-2d",
            (false, true) => "physics-3d",
            (true, true) => "physics-2d,physics-3d",
        }
    }

    pub fn web_build_command(&self) -> String {
        match self.web_features() {
            _ if !self.manifest.modules.is_empty() => "rgine modules build --target web".to_owned(),
            "" => "tools/build-web".to_owned(),
            features => format!("tools/build-web {features}"),
        }
    }

    pub fn guide(&self) -> String {
        let build = self.web_build_command();
        let folders: BTreeSet<_> = self
            .sources
            .keys()
            .map(|path| match path.rsplit_once('/') {
                Some((folder, _)) => format!("`{folder}/`"),
                None => "the project root".to_owned(),
            })
            .collect();
        let folders = folders.into_iter().collect::<Vec<_>>().join(", ");
        let modules = if self.manifest.modules.is_empty() {
            ""
        } else {
            "\nThis game has native Rust modules, listed under `modules` in `game.toml`. After you change one, run `rgine modules build`, or queue the `build_modules` task with `job_start`, and restart the MCP server. Rhai reads the committed state in `event.modules`.\n"
        };
        format!(
            "# {}\n\n{}\n\nEntry scene: {}. Actions: {}.\nScenes: {}.\nPrefabs: {}.\nAssets: {}.\nScenarios: {}.\n\n## Agent workflow\n\n- Read `rgine://project/schemas` and inspect the project with `project_inspect`. Use its `assets`, `prefabs`, `tests`, `scenes/ID`, `prefabs/ID`, `assets/ID`, and `tests/ID` views to find content and fixtures.\n- Read a registered gameplay script or `ui-*` HTML file with `project_read_source` before changing it. Use `project_plan_source` and `project_apply_source` for source edits. For entity collections, parenting, lighting or coordinated changes, inspect `source-scenes/ID` for local positions and overrides, then use `project_plan_batch` and `project_apply_batch` with the same batch and both returned revisions. `scenes/ID` shows world positions and inherited components. Use `project_plan_edit` and `project_apply_edit` for scene JSON fields, or `project_plan_prefab_edit` and `project_apply_prefab_edit` for prefab component fields. Apply the exact planned revision and a unique operation ID.\n- Create and move files with the batch changes `create_scene`, `create_script`, `create_prefab`, `create_hud` and `move_file`, or with `rgine create` and `rgine move`. They create missing folders, register the file in `game.toml` and keep every ID. Keep authored files in `game/`, grouped as `scenes/`, `scripts/`, `prefabs/`, `ui/`, `tests/`, `source/` and `assets/` with `textures/`, `sprites/`, `models/`, `audio/` and `fonts/`. A project with several small games repeats these folders in `game/NAME/`. Existing projects may use another arrangement. Follow the one in use. Builds, exports and caches go to the ignored `.rgine/`. `rgine new` adds root-only ignore rules for common generated outputs and local settings; keep authored source files in version control. `rgine validate` warns about generated files that Git would add or already tracks. An export outside the ignored workspace reports a warning if Git would add it. The registered files are in {folders}.\n- Show a project PNG in a HUD with `data-image=\"ID\"` and list it in the scene's `required`. A HUD cannot load `url()` addresses or linked stylesheets.\n- Start a preview with `preview_start`, reload validated changes with `preview_reload`, and check the returned `appliedRevision`. Use `preview_snapshot` to inspect state and `preview_input` or `preview_step` to advance the simulation. Verify the changed behavior. Refresh cached scene parameters from `event.data` on both `enter` and `reload` in Rhai. Use `print` and `debug` in a script and read the lines in the `log` field of the result. Reading a missing map property is an error, so read an optional one with `state.get(\"key\")`.\n- For a separate playable browser session, run `rgine --project PATH preview` from the engine checkout after `{build}`. The tab automatically reloads compatible changes. For physics, read `physicsCommands` in the schemas resource and inspect `event.physics` in Rhai. Return commands only while `event.physics.active` is true. Restart the active scene after editing its physics declaration.\n- Run each relevant named scenario with `test_run`. Pass its optional `target` to replay cooked content in the native simulator and inspect `bundleReads` and `bundleStreaming` for read and decode timings, peak staging bytes and outstanding transfers. Use `profile_run` for a repeatable CPU or optional render profile.\n- Inspect the manifest's cook settings and use `asset_cook` with a target from `cookTargets` to prepare the bundle and compare asset bytes. `bootstrapBytes` covers the initial content set.\n- For long runs, submit `job_start` with the inspected revision, a fresh operation ID and a test, profile or cook task. Use `build_export` for a web-static or itch-html5-zip target and explicit development or release profile. Poll `job_status` by jobId until terminal. Request `job_cancel` to stop early. Read the successful build result’s `manifestUri` to verify the exported revision.\n\nFrom the project folder, run `rgine validate`, then `rgine test --scenario NAME`. Use `rgine://project/capabilities` to check the available runner, export and profiling features.\n{modules}",
            self.manifest.name,
            self.manifest.description,
            self.manifest.entry,
            self.manifest.actions.join(", "),
            self.manifest
                .scenes
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(", "),
            self.manifest
                .prefabs
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(", "),
            self.manifest
                .assets
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(", "),
            self.tests.keys().cloned().collect::<Vec<_>>().join(", ")
        )
    }

    /// The runtime manifest and sources of a build for one target.
    pub fn cook(&self, target: CookTarget) -> Result<(Manifest, Sources)> {
        let mut manifest = self.manifest.clone();
        manifest.set_memory_limits(self.manifest.memory_limits(target));
        manifest.cook.clear();
        manifest.budgets.clear();
        manifest.build_profiles.clear();
        manifest.model_import = None;
        manifest.tests.clear();
        if let Some(localization) = &mut manifest.localization {
            localization.fonts.clear();
        }
        for module in &mut manifest.modules {
            module.path = None;
        }
        let mut used = BTreeSet::new();
        for scene in self.scenes.values() {
            let assets = scene.required.iter().chain(&scene.streamed);
            for asset in assets.chain(&scene.preload).chain(&scene.lod_assets) {
                used.extend(dependencies(&manifest.assets, asset)?);
            }
        }
        manifest.assets.retain(|key, _| used.contains(key));
        manifest.audio_cues.retain(|_, cue| {
            self.scenes.values().any(|scene| {
                cue.clips
                    .iter()
                    .all(|clip| scene.required.contains(clip) || scene.streamed.contains(clip))
            })
        });
        manifest.materials.retain(|key, _| {
            self.scenes
                .values()
                .flat_map(|scene| &scene.entities)
                .filter_map(|entity| entity.components.custom_material.as_ref())
                .any(|custom| custom.id == *key)
        });
        for material in manifest.materials.values_mut() {
            material.tiers.retain(|tier, _| *tier <= target.tier());
        }
        manifest.prefabs.retain(|key, _| {
            self.scenes.values().any(|scene| {
                scene
                    .entities
                    .iter()
                    .any(|entity| entity.prefab.as_ref() == Some(key))
            })
        });
        let game = toml::to_string(&manifest)?;
        let cooked = Self::read_cached(Some(self), |path| {
            if path == "game.toml" {
                return Ok(game.as_bytes().into());
            }
            Ok(self
                .sources
                .get(path)
                .context("missing cook source")?
                .clone())
        })?;
        Ok((manifest, cooked.sources))
    }
}

fn revision(
    sources: &BTreeMap<String, blake3::Hash>,
    modules: &BTreeMap<String, String>,
) -> String {
    let mut hash = blake3::Hasher::new();
    for (path, digest) in sources {
        hash.update(path.as_bytes())
            .update(&[0])
            .update(digest.as_bytes());
    }
    for (id, digest) in modules {
        // No source path contains a colon.
        hash.update(format!("module:{id}\0{digest}").as_bytes());
    }
    hash.finalize().to_hex().to_string()
}

pub fn dependencies(assets: &BTreeMap<String, Asset>, id: &str) -> Result<BTreeSet<String>> {
    fn visit(
        assets: &BTreeMap<String, Asset>,
        id: &str,
        stack: &mut BTreeSet<String>,
        done: &mut BTreeSet<String>,
    ) -> Result<()> {
        if done.contains(id) {
            return Ok(());
        }
        ensure!(
            stack.len() < 128 && stack.insert(id.to_string()),
            "asset cycle or excessive depth at {id}"
        );
        for next in &assets
            .get(id)
            .with_context(|| format!("unknown asset {id}"))?
            .dependencies
        {
            visit(assets, next, stack, done)?;
        }
        stack.remove(id);
        done.insert(id.to_string());
        Ok(())
    }
    let mut result = BTreeSet::new();
    visit(assets, id, &mut BTreeSet::new(), &mut result)?;
    Ok(result)
}
