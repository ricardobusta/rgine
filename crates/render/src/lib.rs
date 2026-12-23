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
mod local_lights;
mod lod;
mod mips;
#[cfg(any(feature = "desktop-player", feature = "android-player"))]
pub mod native_gamepads;
#[cfg(all(
    any(feature = "desktop-player", feature = "android-player"),
    not(target_arch = "wasm32")
))]
pub mod native_system;
mod outline;
mod reflection;
#[cfg(any(
    test,
    all(target_os = "android", feature = "android-player"),
    all(target_os = "ios", feature = "desktop-player")
))]
mod safe_area;
mod shadow;
mod sky_image;
mod sprites;
mod ui_image;
mod ui_overlay;
mod ui_text;
use compositor::Compositor;
use reflection::Reflection;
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
use rgine_runtime::{Image, Material, MaterialFilter, Session};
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

struct MaterialTexture {
    view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    bytes: u64,
}

struct ActorBatch {
    vertices: std::ops::Range<u32>,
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
    bounds: OnceCell<lod::Bounds>,
}

struct ActorPlan {
    entity: usize,
    base_batch: usize,
    alternatives: Vec<(f32, usize)>,
    screen_bounds: Option<lod::Bounds>,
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

struct Renderer {
    lost: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    format: wgpu::TextureFormat,
    sprites: Option<sprites::Batch>,
    #[cfg(target_arch = "wasm32")]
    compressed_sprite: Option<sprites::Compressed>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    solid_shader: wgpu::ShaderModule,
    pipeline: wgpu::RenderPipeline,
    material: MaterialTexture,
    local_lights: local_lights::LocalLights,
    sky_pipeline: wgpu::RenderPipeline,
    sky_image: Option<sky_image::SkyImage>,
    water_pipeline: wgpu::RenderPipeline,
    /// One per camera of the scene, in drawing order.
    views: Vec<View>,
    compositor: Option<Compositor>,
    shadows: ShadowMap,
    shadow_pipeline: wgpu::RenderPipeline,
    caster: Option<Caster>,
    vertices: Option<wgpu::Buffer>,
    water_vertices: Option<wgpu::Buffer>,
    water_count: u32,
    patterned_water: water_pattern::PatternedWater,
    static_count: u32,
    /// In scene order.
    static_parts: Vec<StaticPart>,
    outliner: Option<outline::Outliner>,
    actors: Vec<ActorBatch>,
    actor_plans: Vec<ActorPlan>,
    skin_vertices: Vec<Vertex>,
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
                + self.water_vertices.as_ref().map_or(0, wgpu::Buffer::size)
                + self.patterned_water.bytes(),
            pose_bytes: self.views.iter().map(View::pose_bytes).sum(),
            sprite_bytes,
            atlas_bytes: atlas_bytes + self.material.bytes,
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
    ) -> Result<Self> {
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
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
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
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("solid"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(include_str!("shadow.wgsl"), include_str!("solid.wgsl")).into(),
            ),
        });
        let buffers = geometry_layout();
        let targets = [Some(format.into())];
        let make_geometry = |depth_only: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(if depth_only {
                    "shadow casters"
                } else {
                    "solid geometry"
                }),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &buffers,
                },
                primitive: Default::default(),
                multisample: Default::default(),
                cache: None,
                multiview: None,
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24Plus,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::Less,
                    stencil: Default::default(),
                    bias: if depth_only {
                        wgpu::DepthBiasState {
                            constant: 2,
                            slope_scale: 1.7,
                            clamp: 0.,
                        }
                    } else {
                        Default::default()
                    },
                }),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(if depth_only {
                        "shadow_fragment"
                    } else if format.is_srgb() {
                        "fragment"
                    } else {
                        "encode_srgb"
                    }),
                    compilation_options: Default::default(),
                    targets: if depth_only { &[] } else { &targets },
                }),
            })
        };
        let pipeline = make_geometry(false);
        let local_lights = local_lights::LocalLights::new(&device, &pipeline);
        let shadow_pipeline = make_geometry(true);
        let material = MaterialTexture::new(&device, &queue, None, 0, MaterialFilter::Linear);
        let water_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("water"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("shadow.wgsl"),
                    include_str!("atmosphere.wgsl"),
                    include_str!("water.wgsl")
                )
                .into(),
            ),
        });
        let water_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("animated reflective water"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &water_shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3],
                }],
            },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24Plus,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &water_shader,
                entry_point: Some(if format.is_srgb() {
                    "fragment"
                } else {
                    "encode_srgb"
                }),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            cache: None,
            multiview: None,
        });
        let patterned_water = water_pattern::PatternedWater::new(&device, format);
        let shadows = ShadowMap::new(&device, &pipeline, &water_pipeline, 1);
        let sky_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sky"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(include_str!("atmosphere.wgsl"), include_str!("sky.wgsl")).into(),
            ),
        });
        let sky_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("atmospheric sky"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &sky_shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &sky_shader,
                entry_point: Some(if format.is_srgb() {
                    "fragment"
                } else {
                    "encode_srgb"
                }),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            cache: None,
            multiview: None,
        });
        Ok(Self {
            lost,
            format,
            sprites: None,
            #[cfg(target_arch = "wasm32")]
            compressed_sprite: None,
            device,
            queue,
            solid_shader: shader,
            pipeline,
            material,
            local_lights,
            sky_pipeline,
            sky_image: None,
            water_pipeline,
            views: Vec::new(),
            compositor: None,
            shadows,
            shadow_pipeline,
            caster: None,
            vertices: None,
            water_vertices: None,
            water_count: 0,
            patterned_water,
            static_count: 0,
            static_parts: Vec::new(),
            outliner: None,
            actors: Vec::new(),
            actor_plans: Vec::new(),
            skin_vertices: Vec::new(),
            skin_upload_bytes: 0,
            mesh_draw_calls: 0,
            mesh_instances: 0,
            instance_upload_bytes: 0,
            submitted_vertices: 0,
            scene: String::new(),
            revision: String::new(),
            srgb_attachment: format.is_srgb(),
            hidden: vec![],
            timestamps: None,
        })
    }

    fn geometry(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        view: &View,
        bindings: &wgpu::BindGroup,
    ) -> GeometryStats {
        let mut stats = GeometryStats::default();
        if let (Some(vertices), Some(poses)) = (&self.vertices, &view.poses) {
            pass.set_bind_group(0, bindings, &[]);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.set_vertex_buffer(1, poses.slice(..));
            if self.static_count > 0 {
                pass.set_vertex_buffer(1, poses.slice(..20));
                pass.draw(0..self.static_count, 0..1);
                stats.vertices += self.static_count;
                stats.draws += 1;
            }
            pass.set_vertex_buffer(1, poses.slice(..));
            for (batch, instances) in self.actors.iter().zip(&view.instances) {
                if instances.is_empty() {
                    continue;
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
            batch.skin_tick = Some(tick);
        }
    }

    /// Upload the geometry of the active scene and its view of each camera.
    fn rebuild(&mut self, game: &Session, hidden: &[String]) {
        let frame = &game.frame;
        let scene = &game.project.scenes[&frame.scene];
        let changed = scene.id != self.scene || self.revision != game.project.revision;
        // A visibility change rebuilds geometry. Filtering and uploading the
        // atlas again would stall the frame without changing a texel.
        if changed {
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
                .filter(|image| image.width.max(image.height) <= limit)
                .map(|image| {
                    sky_image::SkyImage::new(&self.device, &self.queue, self.format, image)
                });
        }
        let mut vertices = Vec::new();
        let mut water_vertices = Vec::new();
        self.patterned_water
            .rebuild(&self.device, &self.queue, game, hidden);
        self.static_parts.clear();
        for (index, entity) in scene.entities.iter().enumerate() {
            if entity.movable || entity.components.water.is_some() || hidden.contains(&entity.id) {
                continue;
            }
            let start = vertices.len() as u32;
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
            }
            let end = vertices.len() as u32;
            if end > start {
                self.static_parts.push(StaticPart {
                    entity: index,
                    vertices: start..end,
                    bounds: OnceCell::new(),
                });
            }
        }
        self.static_count = vertices.len() as u32;
        self.actors.clear();
        self.actor_plans.clear();
        self.skin_vertices = Vec::new();
        let mut actor_lookup = HashMap::new();
        let mut lod_bounds = HashMap::new();
        for (index, entity) in scene.entities.iter().enumerate().filter(|(_, e)| e.movable) {
            let skin_entity = entity.skin.as_ref().map(|_| index);
            let mut mesh_batch = |asset: &str| {
                let mesh = game.assets.mesh(asset).expect("resident scene mesh");
                let material = surface(&entity.components, mesh.has_uv);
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
                        let batch_index = self.actors.len();
                        self.actors.push(ActorBatch {
                            vertices: start..vertices.len() as u32,
                            asset: asset.to_owned(),
                            skin_entity,
                            skin_tick: None,
                            bounds: OnceCell::new(),
                        });
                        batch_index
                    })
            };
            let base_asset = entity
                .components
                .asset
                .as_deref()
                .expect("validated mesh ID");
            let base_batch = mesh_batch(base_asset);
            let alternatives = entity
                .components
                .lod
                .iter()
                .map(|level| {
                    let threshold = level.screen_height.unwrap_or_else(|| {
                        let distance = level.distance.expect("validated LOD distance");
                        distance * distance
                    });
                    (threshold, mesh_batch(&level.asset))
                })
                .collect();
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
                base_batch,
                alternatives,
                screen_bounds,
            });
        }
        self.vertices = None;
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
        self.local_lights
            .update(&self.queue, &scene.lighting.local_lights, hidden);
        self.prepare_shadows(&scene.lighting);
        if changed {
            self.views = scene.views.iter().map(|_| View::new(self)).collect();
            // A scene that declares its outline compiles the shaders while it
            // loads, so the first highlight does not stall a frame.
            self.outliner = scene.outline.map(|_| outline::Outliner::new(self));
            self.compositor = None;
        }
        let mut views = std::mem::take(&mut self.views);
        for view in &mut views {
            view.reset(self);
        }
        self.views = views;
        self.scene = scene.id.clone();
        self.revision.clone_from(&game.project.revision);
        self.hidden = hidden.to_vec();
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
        if scene.id != self.scene || self.hidden != hidden || self.revision != game.project.revision
        {
            self.rebuild(game, &hidden);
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
