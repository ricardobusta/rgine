//! Portable Rgine render passes.
#[cfg(not(target_arch = "wasm32"))]
mod capture;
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
pub use desktop::DesktopSurface;
#[cfg(all(target_os = "android", feature = "android-player"))]
mod android_player;
mod local_lights;
mod lod;
mod mips;
#[cfg(any(feature = "desktop-player", feature = "android-player"))]
pub mod native_audio;
#[cfg(any(feature = "desktop-player", feature = "android-player"))]
pub mod native_checkpoint;
#[cfg(any(feature = "desktop-player", feature = "android-player"))]
pub mod native_controls;
#[cfg(all(
    any(feature = "desktop-player", feature = "android-player"),
    not(target_arch = "wasm32")
))]
pub mod native_failure;
#[cfg(any(feature = "desktop-player", feature = "android-player"))]
pub mod native_gamepads;
#[cfg(any(feature = "desktop-player", feature = "android-player"))]
pub mod native_host;
mod pixel_presenter;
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
pub mod ui_html;
mod ui_image;
pub mod ui_layout;
mod ui_overlay;
mod ui_text;
use reflection::Reflection;
use shadow::{Caster, ShadowMap};
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(not(target_arch = "wasm32"))]
pub use capture::*;
#[cfg(not(target_arch = "wasm32"))]
mod timings;
mod view_effect;
mod water_pattern;
#[cfg(not(target_arch = "wasm32"))]
pub use timings::{AdapterUnavailable, Offscreen};

use anyhow::Result;
use glam::{Mat4, Vec3};
use rgine_runtime::{Image, Material, MaterialFilter, Session};
use std::collections::HashMap;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    position: [f32; 3],
    color: [f32; 3],
    uv: [f32; 2],
    material: [u8; 4],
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
    bind_group: wgpu::BindGroup,
    bytes: u64,
}

struct ActorBatch {
    vertices: std::ops::Range<u32>,
    skin_entity: Option<usize>,
    instances: std::ops::Range<u32>,
    skin_tick: Option<u64>,
}

struct ActorPlan {
    entity: usize,
    base_batch: usize,
    alternatives: Vec<(f32, usize)>,
    screen_bounds: Option<lod::Bounds>,
    screen_level: usize,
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
        pipeline: &wgpu::RenderPipeline,
        camera: &wgpu::Buffer,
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
        let bind_group = Self::bindings(device, pipeline, camera, &view, &sampler);
        Self {
            view,
            sampler,
            bind_group,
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
    pipeline: wgpu::RenderPipeline,
    material: MaterialTexture,
    local_lights: local_lights::LocalLights,
    sky_pipeline: wgpu::RenderPipeline,
    sky_image: Option<sky_image::SkyImage>,
    water_pipeline: wgpu::RenderPipeline,
    camera: wgpu::Buffer,
    sky_bind_group: wgpu::BindGroup,
    water_bind_group: wgpu::BindGroup,
    reflection: Option<Reflection>,
    shadows: ShadowMap,
    shadow_pipeline: wgpu::RenderPipeline,
    caster: Option<Caster>,
    depth: wgpu::TextureView,
    vertices: Option<wgpu::Buffer>,
    water_vertices: Option<wgpu::Buffer>,
    water_count: u32,
    patterned_water: water_pattern::PatternedWater,
    view_effect: Option<view_effect::ViewEffect>,
    static_count: u32,
    poses: Option<wgpu::Buffer>,
    transforms: Vec<[f32; 5]>,
    next_transforms: Vec<[f32; 5]>,
    actors: Vec<ActorBatch>,
    actor_plans: Vec<ActorPlan>,
    selected_instances: Vec<(usize, [f32; 5])>,
    skin_vertices: Vec<Vertex>,
    skin_upload_bytes: u64,
    mesh_draw_calls: u32,
    mesh_instances: u32,
    instance_upload_bytes: u64,
    count: u32,
    size: wgpu::Extent3d,
    scene: String,
    revision: String,
    srgb_attachment: bool,
    hidden: Vec<String>,
    timestamps: Option<wgpu::QuerySet>,
}

const FAR: f32 = 500.;

impl Renderer {
    fn submitted_triangles(&self) -> u32 {
        let passes = 1 + u32::from(self.reflection.is_some()) + u32::from(self.caster.is_some());
        (passes * self.count + self.water_count + self.patterned_water.count()) / 3
            + self.sprites.as_ref().map_or(0, sprites::Batch::triangles)
    }

    fn gpu_assets(&self) -> GpuAssets {
        let (sprite_bytes, atlas_bytes) =
            self.sprites.as_ref().map_or((0, 0), sprites::Batch::sizes);
        GpuAssets {
            geometry_bytes: self.vertices.as_ref().map_or(0, wgpu::Buffer::size)
                + self.water_vertices.as_ref().map_or(0, wgpu::Buffer::size)
                + self.patterned_water.bytes(),
            pose_bytes: self.poses.as_ref().map_or(0, wgpu::Buffer::size),
            sprite_bytes,
            atlas_bytes: atlas_bytes + self.material.bytes,
        }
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
        size: wgpu::Extent3d,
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
        let targets = [Some(format.into())];
        let make_geometry = |depth_only: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(if depth_only { "shadow casters" } else { "solid geometry" }),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[
                    wgpu::VertexBufferLayout {
                        array_stride: size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,4=>Float32x2,5=>Uint8x4],
                    },
                    wgpu::VertexBufferLayout {
                        array_stride: 20,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![2=>Float32x3,3=>Float32x2],
                    },
                ],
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
                    wgpu::DepthBiasState { constant: 2, slope_scale: 1.7, clamp: 0. }
                } else { Default::default() },
            }),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(if depth_only { "shadow_fragment" } else if format.is_srgb() {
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
        let camera = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera"),
            size: 192,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let material = MaterialTexture::new(
            &device,
            &queue,
            &pipeline,
            &camera,
            None,
            0,
            MaterialFilter::Linear,
        );
        let depth = Self::make_depth(&device, size);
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
        let patterned_water = water_pattern::PatternedWater::new(&device, format, &camera);
        let shadows = ShadowMap::new(&device, &pipeline, &water_pipeline, 1);
        let water_bind_group = MaterialTexture::bindings(
            &device,
            &water_pipeline,
            &camera,
            &material.view,
            &material.sampler,
        );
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
        let sky_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky uniforms"),
            layout: &sky_pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera.as_entire_binding(),
            }],
        });
        Ok(Self {
            lost,
            format,
            sprites: None,
            #[cfg(target_arch = "wasm32")]
            compressed_sprite: None,
            device,
            queue,
            pipeline,
            material,
            local_lights,
            sky_pipeline,
            sky_image: None,
            water_pipeline,
            camera,
            sky_bind_group,
            water_bind_group,
            reflection: None,
            shadows,
            shadow_pipeline,
            caster: None,
            depth,
            vertices: None,
            water_vertices: None,
            water_count: 0,
            patterned_water,
            view_effect: None,
            static_count: 0,
            poses: None,
            transforms: Vec::new(),
            next_transforms: Vec::new(),
            actors: Vec::new(),
            actor_plans: Vec::new(),
            selected_instances: Vec::new(),
            skin_vertices: Vec::new(),
            skin_upload_bytes: 0,
            mesh_draw_calls: 0,
            mesh_instances: 0,
            instance_upload_bytes: 0,
            count: 0,
            size,
            scene: String::new(),
            revision: String::new(),
            srgb_attachment: format.is_srgb(),
            hidden: vec![],
            timestamps: None,
        })
    }

    fn make_depth(device: &wgpu::Device, size: wgpu::Extent3d) -> wgpu::TextureView {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("depth"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth24Plus,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default())
    }

    fn geometry(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        bindings: &wgpu::BindGroup,
    ) -> GeometryStats {
        let mut stats = GeometryStats::default();
        if let (Some(vertices), Some(poses)) = (&self.vertices, &self.poses) {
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
            for batch in &self.actors {
                if batch.instances.is_empty() {
                    continue;
                }
                pass.draw(batch.vertices.clone(), batch.instances.clone());
                stats.vertices += (batch.vertices.end - batch.vertices.start)
                    * (batch.instances.end - batch.instances.start);
                stats.instances += batch.instances.end - batch.instances.start;
                stats.draws += 1;
            }
        }
        stats
    }

    fn prepare_actor_instances(&mut self, game: &Session, view: Mat4, projection_y: f32) {
        self.next_transforms.clear();
        self.next_transforms.push([0., 0., 0., 0., 1.]);
        let scene = &game.project.scenes[&game.frame.scene];
        let eye = game.frame.view().0;
        self.selected_instances.clear();
        for batch in &mut self.actors {
            batch.instances = 0..0;
        }
        for plan in &mut self.actor_plans {
            let entity = &scene.entities[plan.entity];
            if !game.frame.entity_active(&entity.id) {
                continue;
            }
            let ([x, y, z], yaw) = game.frame.actor_pose(entity);
            let (sin, cos) = yaw.to_radians().sin_cos();
            let position = Vec3::new(x, y, z);
            let level = if let Some(bounds) = &plan.screen_bounds {
                let height = bounds.projected_height(view, projection_y, position, sin, cos);
                plan.screen_level =
                    lod::screen_level(&plan.alternatives, height, plan.screen_level);
                plan.screen_level
            } else if !plan.alternatives.is_empty() {
                let distance_sq = Vec3::new(x, y, z).distance_squared(eye);
                plan.alternatives
                    .partition_point(|(threshold, _)| distance_sq >= *threshold)
            } else {
                0
            };
            let batch = level
                .checked_sub(1)
                .map_or(plan.base_batch, |i| plan.alternatives[i].1);
            self.actors[batch].instances.end += 1;
            self.selected_instances.push((batch, [x, y, z, sin, cos]));
        }
        let mut offset = 1;
        for batch in &mut self.actors {
            let count = batch.instances.end;
            batch.instances = offset..offset;
            offset += count;
        }
        self.next_transforms.resize(offset as usize, [0.; 5]);
        for &(batch, transform) in &self.selected_instances {
            let range = &mut self.actors[batch].instances;
            self.next_transforms[range.end as usize] = transform;
            range.end += 1;
        }
        let mut dirty_start = None;
        let mut uploaded = 0_u64;
        for index in 1..=self.next_transforms.len() {
            let dirty = index < self.next_transforms.len()
                && self.transforms.get(index) != Some(&self.next_transforms[index]);
            if dirty {
                dirty_start.get_or_insert(index);
            } else if let Some(start) = dirty_start.take()
                && let Some(buffer) = &self.poses
            {
                self.queue.write_buffer(
                    buffer,
                    (start * 20) as u64,
                    bytemuck::cast_slice(&self.next_transforms[start..index]),
                );
                uploaded += ((index - start) * 20) as u64;
            }
        }
        self.instance_upload_bytes = uploaded;
        std::mem::swap(&mut self.transforms, &mut self.next_transforms);
    }

    fn prepare_skinned_vertices(&mut self, game: &Session) {
        self.skin_upload_bytes = 0;
        let Some(buffer) = &self.vertices else { return };
        let scene = &game.project.scenes[&game.frame.scene];
        let vertices = &mut self.skin_vertices;
        for batch in &mut self.actors {
            if batch.instances.is_empty() {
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

    fn draw(
        &mut self,
        game: &Session,
        view: &wgpu::TextureView,
        timestamp_range: Option<std::ops::Range<u32>>,
    ) -> wgpu::CommandEncoder {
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
            // A visibility change rebuilds geometry. Filtering and uploading the
            // atlas again would stall the frame without changing a texel.
            if scene.id != self.scene || self.revision != game.project.revision {
                let image = scene
                    .material_atlas
                    .as_ref()
                    .and_then(|id| game.assets.image(id));
                self.material = MaterialTexture::new(
                    &self.device,
                    &self.queue,
                    &self.pipeline,
                    &self.camera,
                    image,
                    scene.material_mips,
                    scene.material_filter,
                );
                self.reflection = None;
                let limit = self.device.limits().max_texture_dimension_2d;
                let panorama = scene.sky_image.as_ref();
                self.sky_image = panorama
                    .and_then(|id| game.assets.image(id))
                    .filter(|image| image.width.max(image.height) <= limit)
                    .map(|image| {
                        sky_image::SkyImage::new(
                            &self.device,
                            &self.queue,
                            self.format,
                            &self.camera,
                            image,
                        )
                    });
            }
            let mut vertices = Vec::new();
            let mut water_vertices = Vec::new();
            self.patterned_water
                .rebuild(&self.device, &self.queue, game, &hidden);
            for entity in &scene.entities {
                if entity.movable
                    || entity.components.water.is_some()
                    || hidden.contains(&entity.id)
                {
                    continue;
                }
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
                    destination.extend(mesh.vertices.iter().map(|&[x, y, z, r, g, b, u, v]| {
                        Vertex {
                            position: (Vec3::new(x, y, z) + offset).to_array(),
                            color: [r, g, b],
                            uv: [u, v],
                            material,
                        }
                    }));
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
                            vertices.extend(mesh.vertices.iter().map(
                                |&[x, y, z, r, g, b, u, v]| Vertex {
                                    position: [x, y, z],
                                    color: [r, g, b],
                                    uv: [u, v],
                                    material,
                                },
                            ));
                            let batch_index = self.actors.len();
                            self.actors.push(ActorBatch {
                                vertices: start..vertices.len() as u32,
                                skin_entity,
                                instances: 1..1,
                                skin_tick: None,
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
                            lod::Bounds::from_mesh(
                                game.assets.mesh(base_asset).expect("resident mesh"),
                            )
                        })
                    });
                self.actor_plans.push(ActorPlan {
                    entity: index,
                    base_batch,
                    alternatives,
                    screen_bounds,
                    screen_level: 0,
                });
            }
            let actor_count = self.actor_plans.len();
            self.selected_instances = Vec::with_capacity(actor_count);
            let identity = [0., 0., 0., 0., 1.];
            self.transforms = vec![identity; actor_count + 1];
            self.next_transforms = Vec::with_capacity(actor_count + 1);
            self.vertices = None;
            self.water_vertices = None;
            self.water_count = water_vertices.len() as u32;
            if self.water_count == 0 {
                self.reflection = None;
            }
            self.poses = None;
            if !vertices.is_empty() {
                self.poses = Some(self.device.create_buffer_init(
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("poses"),
                        contents: bytemuck::cast_slice(&self.transforms),
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    },
                ));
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
                .update(&self.queue, &scene.lighting.local_lights, &hidden);
            self.prepare_shadows(&scene.lighting);
            self.scene = scene.id.clone();
            self.revision.clone_from(&game.project.revision);
            self.hidden = hidden;
        }
        let (eye, direction) = frame.view();
        let aspect = self.size.width as f32 / self.size.height as f32;
        let required = 2. * ((scene.min_horizontal_fov.to_radians() * 0.5).tan() / aspect).atan();
        let baseline = scene.vertical_fov.unwrap_or(65.).to_radians();
        let desired = match game.project.manifest.pixel {
            Some(grid) if matches!(grid.lock, rgine_runtime::PixelLock::Width) => {
                let base_aspect = grid.width as f32 / grid.height as f32;
                2. * ((baseline * 0.5).tan() * base_aspect / aspect).atan()
            }
            _ => baseline,
        };
        let vertical_fov = desired.max(required).min(150_f32.to_radians());
        let projection = Mat4::perspective_rh(vertical_fov, aspect, lod::NEAR, FAR);
        let view_matrix = Mat4::look_to_rh(eye, direction, Vec3::Y);
        self.prepare_actor_instances(game, view_matrix, projection.y_axis.y);
        self.prepare_skinned_vertices(game);
        let matrix = projection * view_matrix;
        let light = &scene.lighting;
        let mut uniforms = [[0_f32; 4]; 12];
        uniforms[..4].copy_from_slice(&matrix.to_cols_array_2d());
        uniforms[4] = eye.extend(1.).to_array();
        uniforms[5][..3].copy_from_slice(&light.ambient);
        uniforms[6][..3].copy_from_slice(&light.sunlight);
        uniforms[7] = Vec3::from_array(light.direction)
            .normalize()
            .extend(f32::from(scene.sky.is_some()))
            .to_array();
        let sky = scene.sky.unwrap_or([scene.ambient; 2]);
        uniforms[8][..3].copy_from_slice(&sky[0]);
        uniforms[9][..3].copy_from_slice(&sky[1]);
        if let Some(atmosphere) = scene.atmosphere {
            uniforms[8][3] = atmosphere.scattering;
            uniforms[9][3] = atmosphere.clouds;
        }
        let fog = scene.fog.unwrap_or([1.0e6, 1.0e6 + 1.]);
        uniforms[10] = [
            fog[0],
            fog[1],
            frame.tick as f32 / rgine_runtime::TICK_RATE as f32,
            0.,
        ];
        let plane = scene.water_reflection_y.filter(|_| self.water_count > 0);
        uniforms[11] = [
            scene.foliage_wind,
            plane.unwrap_or_default(),
            f32::from(plane.is_some()),
            self.size.height as f32,
        ];
        uniforms[10][3] = f32::from(!self.srgb_attachment);

        self.queue
            .write_buffer(&self.camera, 0, bytemuck::cast_slice(&uniforms));
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let timestamp = |first: bool, last: bool| {
            self.timestamps
                .as_ref()
                .zip(timestamp_range.as_ref())
                .map(|(set, range)| wgpu::RenderPassTimestampWrites {
                    query_set: set,
                    beginning_of_pass_write_index: first.then_some(range.start),
                    end_of_pass_write_index: last.then_some(range.end - 1),
                })
        };
        self.cast_shadows(&mut encoder, uniforms, timestamp(true, false));
        let volume = scene
            .view_volumes
            .iter()
            .find(|volume| volume.contains(eye.to_array()));
        if let Some(volume) = volume {
            if self
                .view_effect
                .as_ref()
                .is_none_or(|effect| effect.size != self.size)
            {
                self.view_effect = Some(view_effect::ViewEffect::new(
                    &self.device,
                    self.format,
                    self.size,
                ));
            }
            self.view_effect
                .as_ref()
                .unwrap()
                .prepare(&self.queue, volume, !self.srgb_attachment);
        } else {
            self.view_effect = None;
        }
        let effect = self.view_effect.as_ref();
        let output = view;
        let view = effect.map_or(output, |effect| &effect.color);
        let depth = effect.map_or(&self.depth, |effect| &effect.depth);
        let start_view = || {
            if self.caster.is_none() {
                timestamp(true, false)
            } else {
                None
            }
        };
        if let Some(y) = plane {
            let size = wgpu::Extent3d {
                width: self.size.width.div_ceil(2),
                height: self.size.height.div_ceil(2),
                depth_or_array_layers: 1,
            };
            if self.reflection.as_ref().is_none_or(|r| r.size != size) {
                self.reflection = Some(Reflection::new(self, size));
            }
            let r = self.reflection.as_ref().unwrap();
            let mirror = Mat4::from_translation(Vec3::Y * (2. * y))
                * Mat4::from_scale(Vec3::new(1., -1., 1.));
            uniforms[..4].copy_from_slice(&(matrix * mirror).to_cols_array_2d());
            uniforms[4] = mirror.transform_point3(eye).extend(1.).to_array();
            uniforms[11][2] = -1.;
            self.queue
                .write_buffer(&r.camera, 0, bytemuck::cast_slice(&uniforms));
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("planar reflection"),
                timestamp_writes: start_view(),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &r.color,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &r.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(1, &self.shadows.solid, &[]);
            pass.set_bind_group(2, &self.local_lights.bindings, &[]);
            self.geometry(&mut pass, &r.geometry);
        }
        let [r, g, b] = scene.ambient.map(|linear| {
            let c = f64::from(linear);
            if self.srgb_attachment {
                c
            } else if c <= 0.0031308 {
                12.92 * c
            } else {
                1.055 * c.powf(1. / 2.4) - 0.055
            }
        });
        let background = wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1. });
        if scene.sky.is_some() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sky gradient"),
                timestamp_writes: if plane.is_none() { start_view() } else { None },
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: background,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            if let Some(panorama) = &self.sky_image {
                panorama.bind(&mut pass);
            } else {
                pass.set_pipeline(&self.sky_pipeline);
                pass.set_bind_group(0, &self.sky_bind_group, &[]);
            }
            pass.draw(0..3, 0..1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                timestamp_writes: timestamp(
                    self.caster.is_none() && plane.is_none() && scene.sky.is_none(),
                    effect.is_none(),
                ),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: if scene.sky.is_some() {
                            wgpu::LoadOp::Load
                        } else {
                            background
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.),
                        store: if effect.is_some() {
                            wgpu::StoreOp::Store
                        } else {
                            wgpu::StoreOp::Discard
                        },
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(1, &self.shadows.solid, &[]);
            pass.set_bind_group(2, &self.local_lights.bindings, &[]);
            let stats = self.geometry(&mut pass, &self.material.bind_group);
            self.count = stats.vertices;
            self.mesh_draw_calls = stats.draws;
            self.mesh_instances = stats.instances;
            if let Some(water) = &self.water_vertices {
                pass.set_pipeline(&self.water_pipeline);
                pass.set_bind_group(1, &self.shadows.water, &[]);
                pass.set_bind_group(
                    0,
                    self.reflection
                        .as_ref()
                        .map_or(&self.water_bind_group, |r| &r.water),
                    &[],
                );
                pass.set_vertex_buffer(0, water.slice(..));
                pass.draw(0..self.water_count, 0..1);
            }
            self.patterned_water.draw(&mut pass, eye);
            if let Some(batch) = &self.sprites {
                batch.draw(&mut pass);
            }
        }
        if let Some(effect) = effect {
            effect.apply(&mut encoder, output, timestamp(false, true));
        }
        encoder
    }
}
