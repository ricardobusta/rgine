//! Portable Rgine render passes.
#[cfg(not(target_arch = "wasm32"))]
mod capture;
mod compositor;
#[cfg(all(
    any(feature = "desktop-player", feature = "android-player"),
    any(
        target_os = "macos",
        target_os = "ios",
        target_os = "linux",
        target_os = "windows",
        target_os = "android"
    )
))]
mod desktop;
#[cfg(all(
    any(feature = "desktop-player", feature = "android-player"),
    any(
        target_os = "macos",
        target_os = "ios",
        target_os = "linux",
        target_os = "windows",
        target_os = "android"
    )
))]
pub use desktop::{DesktopSurface, touch};
#[cfg(all(target_os = "android", feature = "android-player"))]
mod android_player;
#[cfg(all(
    feature = "desktop-player",
    any(
        target_os = "macos",
        target_os = "ios",
        target_os = "linux",
        target_os = "windows"
    )
))]
pub mod desktop_player;
mod local_lights;
mod lod;
pub mod materials;
mod mips;
#[cfg(any(feature = "desktop-player", feature = "android-player"))]
pub mod native_gamepads;
#[cfg(all(
    any(feature = "desktop-player", feature = "android-player"),
    not(target_arch = "wasm32")
))]
pub mod native_system;
mod outline;
mod pipelines;
mod reflection;
#[cfg(any(
    test,
    all(target_os = "android", feature = "android-player"),
    all(target_os = "ios", feature = "desktop-player")
))]
mod safe_area;
pub mod shaders;
mod shadow;
mod sky_image;
mod sprites;
mod tiers;
#[cfg(not(target_arch = "wasm32"))]
mod ui_flow;
mod ui_image;
mod ui_overlay;
mod ui_text;
use compositor::Compositor;
use pipelines::Solid;
use reflection::Reflection;
#[cfg(all(feature = "embedded-shaders", not(target_arch = "wasm32")))]
pub use rgine_host::fonts;
pub use rgine_host::{ui_html, ui_layout};
use shadow::{Caster, ShadowMap};
use view::View;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(not(target_arch = "wasm32"))]
pub use capture::*;
#[cfg(not(target_arch = "wasm32"))]
mod timings;
mod view;
mod view_effect;
mod water_pattern;
#[cfg(not(target_arch = "wasm32"))]
pub use timings::{AdapterUnavailable, Offscreen};

use anyhow::Result;
use glam::{Mat4, Vec3};
use rgine_runtime::{
    Components, Image, Material, MaterialFilter, MeshLod, Project, Scene, Session,
};
use std::{cell::OnceCell, collections::HashMap};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    position: [f32; 3],
    color: [f32; 3],
    uv: [f32; 2],
    material: [u8; 4],
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct Basis {
    normal: [f32; 3],
    tangent: [f32; 4],
}

/// Mesh vertices and the actor instances that place them.
fn geometry_layout() -> [wgpu::VertexBufferLayout<'static>; 2] {
    const VERTEX: [wgpu::VertexAttribute; 4] =
        wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,4=>Float32x2,5=>Uint8x4];
    const INSTANCE: [wgpu::VertexAttribute; 2] =
        wgpu::vertex_attr_array![2=>Float32x3,3=>Float32x2];
    [
        wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &VERTEX,
        },
        wgpu::VertexBufferLayout {
            array_stride: 20,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &INSTANCE,
        },
    ]
}

fn geometry_basis_layout() -> [wgpu::VertexBufferLayout<'static>; 3] {
    const BASIS: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![6=>Float32x3,7=>Float32x4];
    let [vertex, instance] = geometry_layout();
    [
        vertex,
        instance,
        wgpu::VertexBufferLayout {
            array_stride: size_of::<Basis>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &BASIS,
        },
    ]
}

// Keep the 36-byte vertex stride. Roughness byte zero selects legacy diffuse shading.
fn surface(components: &rgine_runtime::Components, has_uv: bool) -> [u8; 4] {
    let kind = match components.material {
        Material::VertexColor if !has_uv => 3,
        Material::VertexColor | Material::Water => 0,
        Material::Foliage => 1,
        Material::Cascade => 2,
    };
    let byte = |v: f32| (v * 255.).round() as u8;
    match components.pbr {
        Some(p) => [
            kind,
            byte(p.roughness).max(1),
            byte(p.metallic),
            byte(p.relief.sqrt()),
        ],
        None => [kind, 0, 0, 0],
    }
}

fn mesh_basis(mesh: &rgine_runtime::Mesh) -> impl Iterator<Item = Basis> + '_ {
    (0..mesh.vertices.len()).map(|index| Basis {
        normal: mesh.normals.get(index).copied().unwrap_or([0.; 3]),
        tangent: mesh.tangents.get(index).copied().unwrap_or([0.; 4]),
    })
}

struct MaterialTexture {
    view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    bytes: u64,
}

struct ActorBatch {
    vertices: std::ops::Range<u32>,
    smooth: bool,
    asset: String,
    skin_entity: Option<usize>,
    skin_tick: Option<u64>,
    /// Measured when the mesh is first highlighted.
    bounds: OnceCell<lod::Bounds>,
}

/// One entity in the static geometry.
struct StaticPart {
    entity: usize,
    vertices: std::ops::Range<u32>,
    smooth: bool,
    bounds: OnceCell<lod::Bounds>,
}

/// The batches one actor can use.
struct ActorMeshes {
    /// The detailed mesh and its other frames.
    base: Vec<usize>,
    /// Each LOD threshold with its frames.
    alternatives: Vec<(f32, Vec<usize>)>,
}

impl ActorMeshes {
    /// `batch` returns the batch of a mesh.
    fn new(
        asset: &str,
        frames: &[String],
        lod: &[MeshLod],
        batch: &mut dyn FnMut(&str) -> usize,
    ) -> Self {
        let mut all = |asset: &str, frames: &[String]| {
            let rest = frames.iter().map(String::as_str);
            std::iter::once(asset)
                .chain(rest)
                .map(&mut *batch)
                .collect()
        };
        Self {
            base: all(asset, frames),
            alternatives: lod
                .iter()
                .map(|level| {
                    let threshold = level.screen_height.unwrap_or_else(|| {
                        let distance = level.distance.expect("validated LOD distance");
                        distance * distance
                    });
                    (threshold, all(&level.asset, &level.frames))
                })
                .collect(),
        }
    }

    fn by_distance(&self, distance_sq: f32) -> usize {
        self.alternatives
            .partition_point(|(threshold, _)| distance_sq >= *threshold)
    }

    /// The batch of a frame. A level with fewer frames spreads them evenly.
    fn batch(&self, level: usize, frame: usize) -> usize {
        let frames = level
            .checked_sub(1)
            .map_or(&self.base, |index| &self.alternatives[index].1);
        frames[frame * frames.len() / self.base.len()]
    }
}

struct ActorPlan {
    entity: usize,
    meshes: ActorMeshes,
    screen_bounds: Option<lod::Bounds>,
}

struct CrowdPlan {
    id: String,
    members: Vec<ActorMeshes>,
}

#[derive(Default)]
struct GeometryStats {
    vertices: u32,
    draws: u32,
    instances: u32,
}

impl MaterialTexture {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        atlas: Option<&Image>,
        extra_mips: u8,
        filter: MaterialFilter,
    ) -> Self {
        let mag_filter = match filter {
            MaterialFilter::Linear => wgpu::FilterMode::Linear,
            MaterialFilter::Nearest => wgpu::FilterMode::Nearest,
        };
        let fallback;
        let image = if let Some(image) = atlas {
            image
        } else {
            fallback = Image {
                width: 1,
                height: 1,
                rgba: vec![255; 4],
            };
            &fallback
        };
        let (mip_level_count, pixels) = mips::chain(image, extra_mips);
        let texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("scene material atlas"),
                size: wgpu::Extent3d {
                    width: image.width,
                    height: image.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &pixels,
        );
        let view = texture.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            view,
            sampler,
            // The white binding placeholder belongs to the renderer, not the game.
            bytes: if atlas.is_some() {
                pixels.len() as u64
            } else {
                0
            },
        }
    }

    fn bindings(
        device: &wgpu::Device,
        pipeline: &wgpu::RenderPipeline,
        camera: &wgpu::Buffer,
        view: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene material texture bindings"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }
}

fn box_mesh(vertices: &mut Vec<Vertex>, center: Vec3, size: Vec3, color: Vec3, material: [u8; 4]) {
    for (u, v, shade) in [
        (Vec3::X, Vec3::Y, 0.82),
        (Vec3::Y, Vec3::Z, 0.61),
        (Vec3::Z, Vec3::X, 1.0),
    ] {
        for sign in [-1.0, 1.0] {
            let normal = u.cross(v) * sign;
            for (x, y) in [
                (-1., -1.),
                (1., -1.),
                (1., 1.),
                (-1., -1.),
                (1., 1.),
                (-1., 1.),
            ] {
                let p = center + (normal + x * u + y * v) * size * 0.5;
                vertices.push(Vertex {
                    position: p.to_array(),
                    color: (color * shade).to_array(),
                    uv: [0., 0.],
                    material,
                });
            }
        }
    }
}

/// Live GPU payloads owned by the game. Excludes frame targets, internal driver
/// allocations, timestamp buffers, and objects retained by in-flight commands.
#[derive(Clone, Copy, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuAssets {
    pub geometry_bytes: u64,
    pub pose_bytes: u64,
    pub sprite_bytes: u64,
    pub atlas_bytes: u64,
}

impl GpuAssets {
    pub fn bytes(self) -> u64 {
        self.geometry_bytes + self.pose_bytes + self.sprite_bytes + self.atlas_bytes
    }
}

/// Counts submitted frames, and the ones the GPU has finished.
#[derive(Default)]
struct FrameFences {
    submitted: u64,
    completed: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Payload dropped since the last report.
    retired_bytes: u64,
}

struct Renderer {
    tier: rgine_runtime::Tier,
    fences: FrameFences,
    lost: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    format: wgpu::TextureFormat,
    sprites: Option<sprites::Batch>,
    #[cfg(target_arch = "wasm32")]
    compressed_sprite: Option<sprites::Compressed>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    material: MaterialTexture,
    // Created when a scene first needs them, then kept for the next one.
    solid: Option<Solid>,
    sky: Option<wgpu::RenderPipeline>,
    water: Option<wgpu::RenderPipeline>,
    patterned_water: Option<water_pattern::PatternedWater>,
    materials: Option<materials::Materials>,
    sky_image: Option<sky_image::SkyImage>,
    /// One per camera of the scene, in drawing order.
    views: Vec<View>,
    compositor: Option<Compositor>,
    shadows: ShadowMap,
    caster: Option<Caster>,
    vertices: Option<wgpu::Buffer>,
    basis: Option<wgpu::Buffer>,
    water_vertices: Option<wgpu::Buffer>,
    water_count: u32,
    static_count: u32,
    /// In scene order.
    static_parts: Vec<StaticPart>,
    outliner: Option<outline::Outliner>,
    actors: Vec<ActorBatch>,
    actor_plans: Vec<ActorPlan>,
    crowd_plans: Vec<CrowdPlan>,
    skin_vertices: Vec<Vertex>,
    skin_basis: Vec<Basis>,
    skin_upload_bytes: u64,
    mesh_draw_calls: u32,
    mesh_instances: u32,
    instance_upload_bytes: u64,
    /// Mesh and water vertices in all passes of the last frame.
    submitted_vertices: u32,
    scene: String,
    revision: String,
    srgb_attachment: bool,
    hidden: Vec<String>,
    lod_levels: std::collections::BTreeMap<usize, usize>,
    timestamps: Option<wgpu::QuerySet>,
}

const FAR: f32 = 500.;

impl Renderer {
    fn submitted_triangles(&self) -> u32 {
        self.submitted_vertices / 3 + self.sprites.as_ref().map_or(0, sprites::Batch::triangles)
    }

    fn gpu_assets(&self) -> GpuAssets {
        let (sprite_bytes, atlas_bytes) =
            self.sprites.as_ref().map_or((0, 0), sprites::Batch::sizes);
        GpuAssets {
            geometry_bytes: self.vertices.as_ref().map_or(0, wgpu::Buffer::size)
                + self.basis.as_ref().map_or(0, wgpu::Buffer::size)
                + self.water_vertices.as_ref().map_or(0, wgpu::Buffer::size)
                + self.patterned_water.as_ref().map_or(0, |w| w.bytes())
                + self.materials.as_ref().map_or(0, |m| m.bytes()),
            pose_bytes: self.views.iter().map(View::pose_bytes).sum(),
            sprite_bytes,
            atlas_bytes: atlas_bytes
                + self.material.bytes
                + self
                    .sky_image
                    .as_ref()
                    .map_or(0, sky_image::SkyImage::bytes),
        }
    }

    /// Call this after each submission of a frame that `draw` encoded.
    fn frame_submitted(&mut self) {
        self.fences.submitted += 1;
        let fence = self.fences.submitted;
        let completed = self.fences.completed.clone();
        self.queue.on_submitted_work_done(move || {
            completed.fetch_max(fence, std::sync::atomic::Ordering::AcqRel);
        });
    }

    fn gpu_work(&mut self) -> rgine_runtime::GpuWork {
        rgine_runtime::GpuWork {
            submitted: self.fences.submitted,
            completed: self
                .fences
                .completed
                .load(std::sync::atomic::Ordering::Acquire),
            live_bytes: self.gpu_assets().bytes(),
            retired_bytes: std::mem::take(&mut self.fences.retired_bytes),
        }
    }

    fn drop_sprites(&mut self) {
        if let Some(batch) = self.sprites.take() {
            let (vertices, atlas) = batch.sizes();
            self.fences.retired_bytes += vertices + atlas;
        }
    }

    /// Color and depth images that the cameras and the shadow map draw to.
    #[cfg_attr(
        all(not(target_arch = "wasm32"), not(test)),
        allow(dead_code, reason = "only the browser reports it")
    )]
    fn target_bytes(&self) -> u64 {
        self.shadows.bytes() + self.views.iter().map(View::target_bytes).sum::<u64>()
    }

    /// A lost device cannot draw again. Report it once per attempt.
    fn check_device(&self) -> Result<()> {
        let lost = self.lost.lock().map_or(None, |lost| lost.clone());
        lost.map_or(Ok(()), |message| {
            let message = format!("The graphics device was lost: {message}");
            Err(rgine_runtime::Defect::new(rgine_runtime::Defect::GRAPHICS, message).into())
        })
    }

    async fn new(
        adapter: &wgpu::Adapter,
        format: wgpu::TextureFormat,
        profile: bool,
        range: &rgine_runtime::TierRange,
    ) -> Result<Self> {
        let tier = tiers::select(adapter, range)?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_features: adapter.features()
                    & (if profile {
                        wgpu::Features::TIMESTAMP_QUERY
                    } else {
                        wgpu::Features::empty()
                    } | if adapter.get_info().backend == wgpu::Backend::BrowserWebGpu {
                        wgpu::Features::TEXTURE_COMPRESSION_BC
                    } else {
                        wgpu::Features::empty()
                    }),
                required_limits: tiers::limits(tier, adapter),
                ..Default::default()
            })
            .await?;
        let lost = std::sync::Arc::new(std::sync::Mutex::new(None));
        // The WebGPU backend drops this closure before the browser can call it,
        // so the page listens for a lost device itself.
        #[cfg(not(target_arch = "wasm32"))]
        let report = lost.clone();
        #[cfg(not(target_arch = "wasm32"))]
        device.set_device_lost_callback(move |reason, message| {
            // Dropping a renderer also ends its device.
            if !matches!(reason, wgpu::DeviceLostReason::Destroyed)
                && let Ok(mut report) = report.lock()
            {
                report.get_or_insert(message);
            }
        });
        let material = MaterialTexture::new(&device, &queue, None, 0, MaterialFilter::Linear);
        let shadows = ShadowMap::new(&device, 1);
        Ok(Self {
            tier,
            fences: FrameFences::default(),
            lost,
            format,
            sprites: None,
            #[cfg(target_arch = "wasm32")]
            compressed_sprite: None,
            device,
            queue,
            solid: None,
            material,
            sky: None,
            sky_image: None,
            water: None,
            views: Vec::new(),
            compositor: None,
            shadows,
            caster: None,
            vertices: None,
            basis: None,
            water_vertices: None,
            water_count: 0,
            patterned_water: None,
            materials: None,
            static_count: 0,
            static_parts: Vec::new(),
            outliner: None,
            actors: Vec::new(),
            actor_plans: Vec::new(),
            crowd_plans: Vec::new(),
            skin_vertices: Vec::new(),
            skin_basis: Vec::new(),
            skin_upload_bytes: 0,
            mesh_draw_calls: 0,
            mesh_instances: 0,
            instance_upload_bytes: 0,
            submitted_vertices: 0,
            scene: String::new(),
            revision: String::new(),
            srgb_attachment: format.is_srgb(),
            hidden: vec![],
            lod_levels: Default::default(),
            timestamps: None,
        })
    }

    fn geometry(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        view: &View,
        bindings: &wgpu::BindGroup,
        smooth_pipeline: Option<&wgpu::RenderPipeline>,
    ) -> GeometryStats {
        let mut stats = GeometryStats::default();
        if let (Some(vertices), Some(poses)) = (&self.vertices, &view.poses) {
            pass.set_bind_group(0, bindings, &[]);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.set_vertex_buffer(1, poses.slice(..));
            let smooth_pipeline = smooth_pipeline.filter(|_| self.basis.is_some());
            if let (Some(_), Some(basis)) = (smooth_pipeline, &self.basis) {
                pass.set_vertex_buffer(2, basis.slice(..));
            }
            if self.static_count > 0 {
                pass.set_vertex_buffer(1, poses.slice(..20));
                if let Some(smooth) = smooth_pipeline {
                    let legacy = &self.solid.as_ref().expect("solid scene").pipeline;
                    for part in &self.static_parts {
                        pass.set_pipeline(if part.smooth { smooth } else { legacy });
                        pass.draw(part.vertices.clone(), 0..1);
                        stats.vertices += part.vertices.len() as u32;
                        stats.draws += 1;
                    }
                } else {
                    pass.draw(0..self.static_count, 0..1);
                    stats.vertices += self.static_count;
                    stats.draws += 1;
                }
            }
            pass.set_vertex_buffer(1, poses.slice(..));
            for (batch, instances) in self.actors.iter().zip(&view.instances) {
                if instances.is_empty() {
                    continue;
                }
                if let Some(smooth) = smooth_pipeline {
                    let legacy = &self.solid.as_ref().expect("solid scene").pipeline;
                    pass.set_pipeline(if batch.smooth { smooth } else { legacy });
                }
                pass.draw(batch.vertices.clone(), instances.clone());
                let count = instances.end - instances.start;
                stats.vertices += (batch.vertices.end - batch.vertices.start) * count;
                stats.instances += count;
                stats.draws += 1;
            }
        }
        stats
    }

    fn prepare_skinned_vertices(&mut self, game: &Session, views: &[View]) {
        self.skin_upload_bytes = 0;
        let Some(buffer) = &self.vertices else { return };
        let scene = &game.project.scenes[&game.frame.scene];
        let vertices = &mut self.skin_vertices;
        for (index, batch) in self.actors.iter_mut().enumerate() {
            let shown = |view: &View| view.instances.get(index).is_some_and(|i| !i.is_empty());
            if !views.iter().any(shown) {
                continue;
            }
            let Some(index) = batch.skin_entity else {
                continue;
            };
            let entity = &scene.entities[index];
            let (tick, palette) = game.entity_skin_palette(index).expect("validated skeleton");
            if batch.skin_tick == Some(tick) {
                continue;
            }
            let mesh = game
                .assets
                .mesh(entity.components.asset.as_deref().unwrap())
                .expect("resident skin mesh");
            let material = surface(&entity.components, mesh.has_uv);
            vertices.clear();
            vertices.extend(mesh.vertices.iter().zip(&entity.skin_weights).map(
                |(&[x, y, z, r, g, b, u, v], weights)| Vertex {
                    position: weights.transform([x, y, z], palette),
                    color: [r, g, b],
                    uv: [u, v],
                    material,
                },
            ));
            self.queue.write_buffer(
                buffer,
                u64::from(batch.vertices.start) * size_of::<Vertex>() as u64,
                bytemuck::cast_slice(vertices.as_slice()),
            );
            self.skin_upload_bytes += (vertices.len() * size_of::<Vertex>()) as u64;
            if batch.smooth
                && let Some(basis_buffer) = &self.basis
            {
                let basis = &mut self.skin_basis;
                basis.clear();
                basis.extend(entity.skin_weights.iter().enumerate().map(|(i, weights)| {
                    let normal =
                        Vec3::from_array(weights.transform_vector(mesh.normals[i], palette))
                            .normalize_or_zero();
                    let tangent = Vec3::from_array(weights.transform_vector(
                        mesh.tangents[i][..3].try_into().expect("tangent xyz"),
                        palette,
                    ));
                    let tangent = (tangent - normal * tangent.dot(normal)).normalize_or_zero();
                    Basis {
                        normal: normal.to_array(),
                        tangent: [tangent.x, tangent.y, tangent.z, mesh.tangents[i][3]],
                    }
                }));
                self.queue.write_buffer(
                    basis_buffer,
                    u64::from(batch.vertices.start) * size_of::<Basis>() as u64,
                    bytemuck::cast_slice(basis.as_slice()),
                );
                self.skin_upload_bytes += (basis.len() * size_of::<Basis>()) as u64;
            }
            batch.skin_tick = Some(tick);
        }
    }

    /// Upload the geometry of the active scene and its view of each camera.
    fn rebuild(&mut self, game: &Session, hidden: &[String]) -> Result<()> {
        let frame = &game.frame;
        let scene = &game.project.scenes[&frame.scene];
        let changed = scene.id != self.scene || self.revision != game.project.revision;
        let old = self.gpu_assets();
        self.fences.retired_bytes += old.geometry_bytes + old.pose_bytes;
        // A visibility change rebuilds geometry. Filtering and uploading the
        // atlas again would stall the frame without changing a texel.
        if changed {
            self.prepare_pipelines(&game.project, scene)?;
            self.fences.retired_bytes += self.material.bytes
                + self
                    .sky_image
                    .as_ref()
                    .map_or(0, sky_image::SkyImage::bytes);
            let image = scene
                .material_atlas
                .as_ref()
                .and_then(|id| game.assets.image(id));
            self.material = MaterialTexture::new(
                &self.device,
                &self.queue,
                image,
                scene.material_mips,
                scene.material_filter,
            );
            let limit = self.device.limits().max_texture_dimension_2d;
            let panorama = scene.sky_image.as_ref();
            self.sky_image = panorama
                .and_then(|id| game.assets.image(id))
                .filter(|image| {
                    let drawn = shaders::needed(scene).contains(shaders::SKY_IMAGE);
                    drawn && image.width.max(image.height) <= limit
                })
                .map(|image| {
                    let shader = shaders::module(&self.device, &game.project, shaders::SKY_IMAGE)?;
                    anyhow::Ok(sky_image::SkyImage::new(
                        &self.device,
                        &self.queue,
                        self.format,
                        &shader,
                        image,
                    ))
                })
                .transpose()?;
        }
        let mut vertices = Vec::new();
        let mut basis = Vec::new();
        let mut water_vertices = Vec::new();
        if let Some(water) = &mut self.patterned_water {
            water.rebuild(&self.device, &self.queue, game, hidden);
        }
        if let Some(materials) = &mut self.materials {
            materials.rebuild(&self.device, &self.queue, game, hidden);
        }
        self.static_parts.clear();
        for (index, entity) in scene.entities.iter().enumerate() {
            if entity.movable
                || entity.components.water.is_some()
                || entity.components.custom_material.is_some()
                || hidden.contains(&entity.id)
            {
                continue;
            }
            let start = vertices.len() as u32;
            let mut smooth = false;
            if let Some(mesh) = entity
                .components
                .asset
                .as_deref()
                .and_then(|id| game.assets.mesh(id))
            {
                let offset = Vec3::from_array(frame.scene_position(entity));
                let destination = if entity.components.material == Material::Water {
                    &mut water_vertices
                } else {
                    &mut vertices
                };
                let material = surface(&entity.components, mesh.has_uv);
                destination.extend(
                    mesh.vertices
                        .iter()
                        .map(|&[x, y, z, r, g, b, u, v]| Vertex {
                            position: (Vec3::new(x, y, z) + offset).to_array(),
                            color: [r, g, b],
                            uv: [u, v],
                            material,
                        }),
                );
                if entity.components.material != Material::Water {
                    smooth = !mesh.normals.is_empty();
                    basis.extend(mesh_basis(mesh));
                }
            } else if let (Some(size), Some(rgb)) =
                (entity.components.bounds, entity.components.color)
            {
                box_mesh(
                    &mut vertices,
                    frame.scene_position(entity).into(),
                    size.into(),
                    Vec3::from_array(rgb.map(|v| {
                        let c = v as f32 / 255.;
                        if c <= 0.04045 {
                            c / 12.92
                        } else {
                            ((c + 0.055) / 1.055).powf(2.4)
                        }
                    })),
                    surface(&entity.components, false),
                );
                basis.resize(
                    vertices.len(),
                    Basis {
                        normal: [0.; 3],
                        tangent: [0.; 4],
                    },
                );
            }
            let end = vertices.len() as u32;
            if end > start {
                self.static_parts.push(StaticPart {
                    entity: index,
                    vertices: start..end,
                    smooth,
                    bounds: OnceCell::new(),
                });
            }
        }
        self.static_count = vertices.len() as u32;
        self.actors.clear();
        self.actor_plans.clear();
        self.skin_vertices = Vec::new();
        self.skin_basis = Vec::new();
        let mut actor_lookup = HashMap::new();
        let mut lod_bounds = HashMap::new();
        let mut mesh_batch =
            |asset: &str, components: &Components, skin_entity: Option<usize>| {
                let mesh = game.assets.mesh(asset).expect("resident scene mesh");
                let material = surface(components, mesh.has_uv);
                *actor_lookup
                    .entry((asset.to_owned(), material, skin_entity))
                    .or_insert_with(|| {
                        let start = vertices.len() as u32;
                        vertices.extend(mesh.vertices.iter().map(|&[x, y, z, r, g, b, u, v]| {
                            Vertex {
                                position: [x, y, z],
                                color: [r, g, b],
                                uv: [u, v],
                                material,
                            }
                        }));
                        basis.extend(mesh_basis(mesh));
                        let batch_index = self.actors.len();
                        self.actors.push(ActorBatch {
                            vertices: start..vertices.len() as u32,
                            smooth: !mesh.normals.is_empty(),
                            asset: asset.to_owned(),
                            skin_entity,
                            skin_tick: None,
                            bounds: OnceCell::new(),
                        });
                        batch_index
                    })
            };
        for (index, entity) in scene.entities.iter().enumerate().filter(|(_, e)| e.movable) {
            let skin_entity = entity.skin.as_ref().map(|_| index);
            let base_asset = entity
                .components
                .asset
                .as_deref()
                .expect("validated mesh ID");
            let components = &entity.components;
            let mut batch = |asset: &str| mesh_batch(asset, components, skin_entity);
            let meshes = if let Some(&level) = frame.lod_levels.get(&index) {
                let (asset, frames) = components.mesh_family(level);
                let mut meshes = ActorMeshes::new(asset, frames, &[], &mut batch);
                let detailed_count = components.frames.len() + 1;
                if meshes.base.len() < detailed_count {
                    meshes.base = (0..detailed_count)
                        .map(|frame| meshes.base[frame * meshes.base.len() / detailed_count])
                        .collect();
                }
                meshes
            } else {
                ActorMeshes::new(base_asset, &components.frames, &components.lod, &mut batch)
            };
            let screen_bounds = entity
                .components
                .lod
                .first()
                .filter(|level| level.screen_height.is_some())
                .map(|_| {
                    *lod_bounds.entry(base_asset).or_insert_with(|| {
                        lod::Bounds::from_mesh(game.assets.mesh(base_asset).expect("resident mesh"))
                    })
                });
            self.actor_plans.push(ActorPlan {
                entity: index,
                meshes,
                screen_bounds,
            });
        }
        self.crowd_plans = scene
            .crowds
            .iter()
            .map(|(id, crowd)| {
                let members = crowd.members.iter().map(|member| {
                    let components = Components {
                        pbr: member.pbr,
                        ..Default::default()
                    };
                    let batch = &mut |asset: &str| mesh_batch(asset, &components, None);
                    ActorMeshes::new(&member.asset, &member.frames, &member.lod, batch)
                });
                CrowdPlan {
                    id: id.clone(),
                    members: members.collect(),
                }
            })
            .collect();
        self.vertices = None;
        self.basis = None;
        self.water_vertices = None;
        self.water_count = water_vertices.len() as u32;
        if !vertices.is_empty() {
            self.vertices = Some(self.device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("scene"),
                    contents: bytemuck::cast_slice(&vertices),
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                },
            ));
            if self.static_parts.iter().any(|part| part.smooth)
                || self.actors.iter().any(|batch| batch.smooth)
            {
                self.basis = Some(self.device.create_buffer_init(
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("smooth mesh basis"),
                        contents: bytemuck::cast_slice(&basis),
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    },
                ));
            }
        }
        if !water_vertices.is_empty() {
            self.water_vertices = Some(self.device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("water surface"),
                    contents: bytemuck::cast_slice(&water_vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                },
            ));
        }
        if let Some(solid) = &self.solid {
            let lights = &scene.lighting.local_lights;
            solid.local_lights.update(&self.queue, lights, hidden);
        }
        self.prepare_shadows(&scene.lighting);
        if changed {
            self.views = scene.views.iter().map(|_| View::new(self)).collect();
            // A scene that declares its outline compiles the shaders while it
            // loads, so the first highlight does not stall a frame.
            if scene.outline.is_some() {
                self.prepare_outliner(&game.project, scene)?;
            }
            self.compositor = None;
        }
        let crowded = scene
            .crowds
            .values()
            .map(|crowd| crowd.count as usize)
            .sum();
        let mut views = std::mem::take(&mut self.views);
        for view in &mut views {
            view.reset(self, crowded);
        }
        self.views = views;
        self.scene = scene.id.clone();
        self.revision.clone_from(&game.project.revision);
        self.hidden = hidden.to_vec();
        self.lod_levels.clone_from(&frame.lod_levels);
        Ok(())
    }

    /// Draw every camera of the scene over the whole output.
    fn draw(
        &mut self,
        game: &Session,
        output: &wgpu::TextureView,
        [width, height]: [u32; 2],
        timestamp_range: Option<std::ops::Range<u32>>,
    ) -> Result<wgpu::CommandEncoder> {
        sprites::Batch::prepare(self, game);
        let frame = &game.frame;
        let scene = &game.project.scenes[&frame.scene];
        let hidden: Vec<_> = scene
            .entities
            .iter()
            .filter(|e| {
                let lit = || {
                    let mut lights = scene.lighting.local_lights.iter();
                    lights.any(|light| light.entity() == Some(e.id.as_str()))
                };
                !frame.entity_active(&e.id) && (!e.movable || lit())
            })
            .map(|e| e.id.clone())
            .collect();
        if scene.id != self.scene
            || self.hidden != hidden
            || self.revision != game.project.revision
            || self.lod_levels != frame.lod_levels
        {
            self.rebuild(game, &hidden)?;
        }
        if let Some(materials) = &self.materials {
            materials.check()?;
        }
        let surface = rgine_runtime::Viewport {
            width,
            height,
            insets: [0; 4],
        };
        let mut views = std::mem::take(&mut self.views);
        let result = self.draw_views(game, output, surface, &mut views, timestamp_range);
        self.views = views;
        result
    }
}
