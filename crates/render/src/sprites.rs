use super::*;
use rgine_runtime::{MaterialFilter, StyledSprite};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    xyuv: [f32; 4],
    color: [u8; 4],
}

struct Atlas {
    bind: wgpu::BindGroup,
    hash: blake3::Hash,
    filter: MaterialFilter,
    bytes: u64,
}

#[cfg(target_arch = "wasm32")]
pub(super) struct Compressed {
    pub(super) path: String,
    pub(super) blocks: Vec<u8>,
}

pub(super) struct Batch {
    pipeline: wgpu::RenderPipeline,
    atlases: Vec<Atlas>,
    buffer: wgpu::Buffer,
    vertices: Vec<Vertex>,
    tile_frame: Option<TileFrame>,
    tiles: usize,
    upload_bytes: u64,
    lighting: Option<Lighting>,
    runs: Vec<Run>,
}

type LightUniforms = [[f32; 4]; 2 + 2 * rgine_runtime::MAX_LOCAL_LIGHTS];

struct Lighting {
    pipeline: wgpu::RenderPipeline,
    binding: wgpu::BindGroup,
    buffer: wgpu::Buffer,
    current: Option<LightUniforms>,
}

struct Run {
    atlas: usize,
    lit: bool,
    vertices: std::ops::Range<u32>,
}

impl Lighting {
    fn update(
        &mut self,
        queue: &wgpu::Queue,
        config: &rgine_runtime::Lighting2d,
        viewport: [u32; 2],
        offset: [i32; 2],
    ) {
        let mut data = [[0.; 4]; 2 + 2 * rgine_runtime::MAX_LOCAL_LIGHTS];
        data[0] = [
            viewport[0] as f32,
            viewport[1] as f32,
            config.lights.len() as f32,
            0.,
        ];
        data[1][..3].copy_from_slice(&config.ambient);
        for (i, light) in config.lights.iter().enumerate() {
            let [x, y] = light.position;
            let [ox, oy] = match light.space {
                rgine_runtime::LightSpace2d::Tilemap => offset,
                rgine_runtime::LightSpace2d::Viewport => [0, 0],
            };
            data[2 + 2 * i] = [x + ox as f32, y + oy as f32, light.radius.recip(), 0.];
            data[3 + 2 * i] = (Vec3::from_array(light.color) * light.intensity)
                .extend(0.)
                .to_array();
        }
        if self.current.as_ref() != Some(&data) {
            queue.write_buffer(
                &self.buffer,
                0,
                bytemuck::cast_slice(&data[..2 + 2 * config.lights.len()]),
            );
            self.current = Some(data);
        }
    }
}

struct TileFrame {
    scene: String,
    revision: String,
    signature: (u64, u64),
    viewport: [u32; 2],
    sprites: Vec<rgine_runtime::Sprite>,
    camera: [i32; 2],
}

impl Batch {
    pub(super) fn sizes(&self) -> (u64, u64) {
        (
            self.buffer.size(),
            self.atlases.iter().map(|a| a.bytes).sum(),
        )
    }

    pub(super) fn triangles(&self) -> u32 {
        self.vertices.len() as u32 / 3
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn stats(&self) -> (usize, u64, usize) {
        (self.tiles, self.upload_bytes, self.runs.len())
    }

    fn allocate(device: &wgpu::Device, sprites: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sprite vertices"),
            size: sprites.max(1).next_power_of_two() as u64 * 6 * size_of::<Vertex>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn atlas(
        renderer: &Renderer,
        texture_layout: &wgpu::BindGroupLayout,
        image: &rgine_runtime::Image,
        path: &str,
        hash: blake3::Hash,
        filter: MaterialFilter,
    ) -> Atlas {
        let device = &renderer.device;
        #[cfg(target_arch = "wasm32")]
        let compressed = renderer
            .compressed_sprite
            .as_ref()
            .filter(|atlas| atlas.path == path)
            .map(|atlas| atlas.blocks.as_slice());
        #[cfg(not(target_arch = "wasm32"))]
        let compressed: Option<&[u8]> = {
            let _ = path;
            None
        };
        let pixels = compressed.unwrap_or(&image.rgba);
        let texture = device.create_texture_with_data(
            &renderer.queue,
            &wgpu::TextureDescriptor {
                label: Some("sprite atlas"),
                size: wgpu::Extent3d {
                    width: image.width,
                    height: image.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: if compressed.is_some() {
                    wgpu::TextureFormat::Bc3RgbaUnormSrgb
                } else {
                    wgpu::TextureFormat::Rgba8UnormSrgb
                },
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            pixels,
        );
        let view = texture.create_view(&Default::default());
        let mode = match filter {
            MaterialFilter::Nearest => wgpu::FilterMode::Nearest,
            MaterialFilter::Linear => wgpu::FilterMode::Linear,
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: mode,
            min_filter: mode,
            ..Default::default()
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: texture_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        Atlas {
            bind,
            hash,
            filter,
            bytes: pixels.len() as u64,
        }
    }

    fn new(renderer: &Renderer, game: &Session, scene: &rgine_runtime::Scene) -> Self {
        let device = &renderer.device;
        let format = renderer.format;
        let lit = scene.lighting_2d.is_some();
        let shader = device.create_shader_module(wgpu::include_wgsl!("sprites.wgsl"));
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sprite atlas layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let make_pipeline = |groups: &[&wgpu::BindGroupLayout], entry| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("sprite layout"),
                bind_group_layouts: groups,
                push_constant_ranges: &[],
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("pixel sprites"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0=>Float32x4, 1=>Unorm8x4],
                    }],
                },
                primitive: Default::default(),
                multisample: Default::default(),
                multiview: None,
                cache: None,
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24Plus,
                    depth_write_enabled: false,
                    depth_compare: wgpu::CompareFunction::Always,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
            })
        };
        let pipeline = make_pipeline(
            &[&texture_layout],
            if format.is_srgb() {
                "fragment"
            } else {
                "encode_srgb"
            },
        );
        let lighting = lit.then(|| {
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("sprite lights layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    count: None,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(size_of::<LightUniforms>() as u64),
                    },
                }],
            });
            let pipeline = make_pipeline(
                &[&texture_layout, &layout],
                if format.is_srgb() {
                    "lit_fragment"
                } else {
                    "lit_encode_srgb"
                },
            );
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sprite lights"),
                size: size_of::<LightUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let binding = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("sprite lights"),
                layout: &layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            });
            Lighting {
                pipeline,
                binding,
                buffer,
                current: None,
            }
        });
        let atlases = scene
            .sprite_sheets()
            .map(|(id, _)| {
                let asset = &game.project.manifest.assets[id];
                let image = game.assets.image(id).expect("active scene owns its atlas");
                Self::atlas(
                    renderer,
                    &texture_layout,
                    image,
                    &asset.path,
                    game.project.source_hash(&asset.path),
                    asset.sprite_filter.unwrap_or(MaterialFilter::Nearest),
                )
            })
            .collect();
        let buffer = Self::allocate(device, 1);
        Self {
            pipeline,
            atlases,
            buffer,
            vertices: Vec::new(),
            tile_frame: None,
            tiles: 0,
            upload_bytes: 0,
            lighting,
            runs: Vec::new(),
        }
    }

    pub(super) fn prepare(renderer: &mut Renderer, game: &Session) {
        let scene = &game.project.scenes[&game.frame.scene];
        #[cfg(target_arch = "wasm32")]
        if renderer.compressed_sprite.as_ref().is_some_and(|atlas| {
            scene
                .atlas
                .as_ref()
                .is_none_or(|id| game.project.manifest.assets[id].path != atlas.path)
        }) {
            renderer.compressed_sprite = None;
            renderer.drop_sprites();
        }
        if scene.atlas.is_none() {
            renderer.drop_sprites();
            return;
        }
        if renderer.sprites.as_ref().is_none_or(|batch| {
            batch.lighting.is_some() != scene.lighting_2d.is_some()
                || batch
                    .atlases
                    .iter()
                    .map(|a| (a.hash, a.filter))
                    .ne(scene.sprite_sheets().map(|(id, _)| {
                        let asset = &game.project.manifest.assets[id];
                        (
                            game.project.source_hash(&asset.path),
                            asset.sprite_filter.unwrap_or(MaterialFilter::Nearest),
                        )
                    }))
        }) {
            renderer.drop_sprites();
            renderer.sprites = Some(Self::new(renderer, game, scene));
        }
        let batch = renderer.sprites.as_mut().unwrap();
        batch.upload_bytes = 0;
        let view = [game.frame.viewport.width, game.frame.viewport.height];
        let camera = game.frame.sprite_camera.unwrap_or_default();
        let tilemap = scene.tilemap.as_ref().zip(game.tilemap());
        let particle_count = game.particle_stats().map_or(0, |stats| stats.active);
        if let (Some(lighting), Some(config)) = (&mut batch.lighting, &scene.lighting_2d) {
            let offset = game
                .tilemap()
                .map_or([0, 0], rgine_runtime::TilemapState::offset);
            lighting.update(&renderer.queue, config, view, offset);
        }
        if let Some((_, tiles)) = tilemap.filter(|_| particle_count == 0) {
            if batch.tile_frame.as_ref().is_some_and(|prior| {
                prior.scene == scene.id
                    && prior.revision == game.project.revision
                    && prior.signature == tiles.signature()
                    && prior.viewport == view
                    && prior.camera == camera
                    && prior.sprites == game.frame.sprites
            }) {
                return;
            }
            let prior = batch.tile_frame.get_or_insert_with(|| TileFrame {
                scene: String::new(),
                revision: String::new(),
                signature: (0, 0),
                viewport: [0, 0],
                sprites: Vec::new(),
                camera,
            });
            prior.scene.clone_from(&scene.id);
            prior.revision.clone_from(&game.project.revision);
            prior.signature = tiles.signature();
            prior.viewport = view;
            prior.camera = camera;
            prior.sprites.clone_from(&game.frame.sprites);
        } else {
            batch.tile_frame = None;
        }
        batch.vertices.clear();
        batch.runs.clear();
        let mut quad = |[u, v, tw, th]: [i32; 4],
                        [x, y, w, h]: [f32; 4],
                        lit: bool,
                        style: Option<&StyledSprite>| {
            let (atlas, grid) =
                style
                    .and_then(|s| s.atlas.as_ref())
                    .map_or((0, scene.atlas_size), |id| {
                        let (slot, (_, grid)) = scene
                            .sprite_sheets()
                            .enumerate()
                            .find(|(_, (name, _))| *name == id)
                            .expect("validated sprite atlas");
                        (slot, grid)
                    });
            let start = batch.vertices.len() as u32;
            if let Some(run) = batch
                .runs
                .last_mut()
                .filter(|run| run.atlas == atlas && run.lit == lit)
            {
                run.vertices.end += 6;
            } else {
                batch.runs.push(Run {
                    atlas,
                    lit,
                    vertices: start..start + 6,
                });
            }
            let mut color = [255; 4];
            let mut flip = [false; 2];
            let mut origin = [x, y];
            let mut right = [w, 0.];
            let mut down = [0., h];
            if let Some(style) = style {
                let [r, g, b] = style.tint;
                color = [r, g, b, style.opacity].map(|v| (v * 255.).round() as u8);
                flip = style.flip;
                let [px, py] = style.pivot.unwrap_or([w * 0.5, h * 0.5]);
                let [sx, sy] = style.scale;
                let (sin, cos) = (style.rotation % 360.).to_radians().sin_cos();
                origin = [
                    x + px - cos * px * sx + sin * py * sy,
                    y + py - sin * px * sx - cos * py * sy,
                ];
                right = [cos * w * sx, sin * w * sx];
                down = [-sin * h * sy, cos * h * sy];
            }
            for (s, t) in [(0., 0.), (1., 0.), (0., 1.), (0., 1.), (1., 0.), (1., 1.)] {
                let x = origin[0] + s * right[0] + t * down[0];
                let y = origin[1] + s * right[1] + t * down[1];
                let s = if flip[0] { 1. - s } else { s };
                let t = if flip[1] { 1. - t } else { t };
                batch.vertices.push(Vertex {
                    xyuv: [
                        2. * x / view[0] as f32 - 1.,
                        1. - 2. * y / view[1] as f32,
                        (u as f32 + s * tw as f32) / grid[0] as f32,
                        (v as f32 + t * th as f32) / grid[1] as f32,
                    ],
                    color,
                });
            }
        };
        if let Some((map, tiles)) = tilemap {
            tiles.visible(
                map,
                rgine_runtime::TilePhase::Background,
                scene.atlas_size,
                view,
                |sprite, rect, lit| quad(sprite, rect.map(|n| n as f32), lit, None),
            );
        }
        let light_sprites = scene
            .lighting_2d
            .as_ref()
            .is_some_and(|lighting| lighting.sprites);
        for sprite in &game.frame.sprites {
            let ([u, v, w, h, x, y], style) = sprite.parts();
            let x = x.saturating_sub(camera[0]) as f32;
            let y = y.saturating_sub(camera[1]) as f32;
            quad(
                [u, v, w, h],
                [x, y, w as f32, h as f32],
                light_sprites,
                style,
            );
        }
        for particle in game.particles() {
            let [x, y] = particle.position;
            let size = particle.size;
            quad(particle.sprite, [x, y, size, size], particle.lit, None);
        }
        if let Some((map, tiles)) = tilemap {
            tiles.visible(
                map,
                rgine_runtime::TilePhase::Foreground,
                scene.atlas_size,
                view,
                |sprite, rect, lit| quad(sprite, rect.map(|n| n as f32), lit, None),
            );
        }
        let count = batch.vertices.len() / 6;
        batch.tiles = count - game.frame.sprites.len() - particle_count;
        let bytes = size_of_val(batch.vertices.as_slice()) as u64;
        if bytes > batch.buffer.size() {
            renderer.fences.retired_bytes += batch.buffer.size();
            batch.buffer = Self::allocate(&renderer.device, count);
        }
        if !batch.vertices.is_empty() {
            batch.upload_bytes = bytes;
            renderer
                .queue
                .write_buffer(&batch.buffer, 0, bytemuck::cast_slice(&batch.vertices));
        }
    }

    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.vertices.is_empty() {
            return;
        }
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        for run in &self.runs {
            if let Some(lighting) = self.lighting.as_ref().filter(|_| run.lit) {
                pass.set_pipeline(&lighting.pipeline);
                pass.set_bind_group(1, &lighting.binding, &[]);
            } else {
                pass.set_pipeline(&self.pipeline);
            }
            pass.set_bind_group(0, &self.atlases[run.atlas].bind, &[]);
            pass.draw(run.vertices.clone(), 0..1);
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use crate::capture;
    use anyhow::Result;
    use rgine_runtime::{Input, Project, Session, Viewport};
    use serde_json::json;
    use std::io::Cursor;

    fn capture_pixels(game: &Session) -> Result<Vec<u8>> {
        let image = capture(game)?;
        let mut reader = png::Decoder::new(Cursor::new(image.png)).read_info()?;
        let mut pixels = vec![0; reader.output_buffer_size().expect("fixture size")];
        reader.next_frame(&mut pixels)?;
        Ok(pixels)
    }

    fn pixel(image: &[u8], x: usize, y: usize) -> [u8; 4] {
        let start = (y * 160 + x) * 4;
        image[start..start + 4].try_into().expect("fixture pixel")
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn radial_light_moves_with_tiles_and_preserves_unlit_layer_order() -> Result<()> {
        let mut atlas = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut atlas, 16, 16);
            encoder.set_color(png::ColorType::Rgba);
            encoder
                .write_header()?
                .write_image_data(&[255; 16 * 16 * 4])?;
        }
        let scene = json!({
            "id":"room", "version":1, "script":"room.rhai", "atlas":"atlas", "fixed_camera":true,
            "lighting_2d":{"ambient":[0.06,0.06,0.06], "sprites":true,"lights":[
                {"position":[12,12],"color":[1,0,0],"radius":22,"space":"tilemap"}]},
            "tilemap":{"tile_size":[16,16],"cell_size":[24,24],"chunk_size":2,"layers":[
                {"id":"ground","lit":true,"chunks":[{"at":[0,0],"tiles":[1,1,0,0]}]},
                {"id":"unlit","phase":"foreground","chunks":[{"at":[0,0],"tiles":[0,1,0,0]}]}
            ]}
        });
        let mut game = Session::start(
            Project::read(|path| {
                Ok(match path {
                    "game.toml" => br#"version=1
name="Sprite lighting probe"
description="Engine-owned radial light fixture"
entry="room"
actions=["scroll"]
[scenes]
room="room.json"
[assets.atlas]
path="atlas.png"
"#
                    .to_vec(),
                    "room.json" => serde_json::to_vec(&scene)?,
                    "room.rhai" => br#"fn update(s,e) {
                let offset = if "scroll" in e.input.actions { [40,0] } else { [0,0] };
                #{state:s, sprites:[[0,0,16,16,110,0]], tilemap_offset:offset}
            }"#
                    .to_vec(),
                    "atlas.png" => atlas.clone(),
                    _ => anyhow::bail!("unexpected fixture file"),
                })
            })?,
            1,
        )?;
        game.step(&Input {
            viewport: Some(Viewport {
                width: 160,
                height: 120,
                insets: [0; 4],
            }),
            ..Default::default()
        })?;
        let image = capture_pixels(&game)?;
        let lit = pixel(&image, 12, 12);
        assert!(
            lit[0] > 240 && (65..=75).contains(&lit[1]) && lit[1] == lit[2],
            "{lit:?}"
        );
        assert_eq!(pixel(&image, 30, 12), [255; 4]);
        let sprite = pixel(&image, 114, 5);
        assert_eq!(sprite, [lit[1], lit[1], lit[1], 255]);
        game.step(&Input {
            actions: vec!["scroll".into()],
            ..Default::default()
        })?;
        let moved = capture_pixels(&game)?;
        assert_eq!(pixel(&moved, 52, 12), lit);
        assert_eq!(pixel(&moved, 70, 12), [255; 4]);
        assert_eq!(pixel(&moved, 12, 12), [0, 0, 0, 255]);
        Ok(())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn cpu_particles_draw_between_sprites_and_foreground_tiles() -> Result<()> {
        let mut atlas = Vec::new();
        {
            let colors = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];
            let pixels: Vec<_> = (0..24 * 8).flat_map(|i| colors[(i % 24) / 8]).collect();
            let mut encoder = png::Encoder::new(&mut atlas, 24, 8);
            encoder.set_color(png::ColorType::Rgba);
            encoder.write_header()?.write_image_data(&pixels)?;
        }
        let scene = json!({
            "id":"room", "version":1, "script":"room.rhai", "atlas":"atlas", "fixed_camera":true,
            "lighting_2d":{"ambient":[0.25,0.25,0.25]},
            "tilemap":{"tile_size":[8,8],"cell_size":[8,8],"chunk_size":1,"layers":[
                {"id":"front","phase":"foreground","chunks":[{"at":[2,1],"tiles":[3]}]}
            ]},
            "particles":{"capacity":2,"emitters":{
                "lit":{"sprite":[8,0,8,8],"size":[8,8],"lifetime":[1,1],"lit":true},
                "unlit":{"sprite":[8,0,8,8],"size":[8,8],"lifetime":[1,1]}
            }}
        });
        let mut game = Session::start(
            Project::read(|path| {
                Ok(match path {
                    "game.toml" => br#"version=1
name="Particle rendering probe"
description="Engine-owned sprite particle fixture"
entry="room"
actions=["burst"]
[scenes]
room="room.json"
[assets.atlas]
path="atlas.png"
"#
                    .to_vec(),
                    "room.json" => serde_json::to_vec(&scene)?,
                    "room.rhai" => br#"fn update(s,e) {
                let bursts = if "burst" in e.input.actions {
                    [#{emitter:"lit", position:[8,8], count:1},
                     #{emitter:"unlit", position:[14.5,8], count:1}]
                } else { [] };
                #{state:s, sprites:[[0,0,8,8,8,8]], emit_particles:bursts}
            }"#
                    .to_vec(),
                    "atlas.png" => atlas.clone(),
                    _ => anyhow::bail!("unexpected fixture file"),
                })
            })?,
            1,
        )?;
        game.step(&Input {
            viewport: Some(Viewport {
                width: 160,
                height: 120,
                insets: [0; 4],
            }),
            ..Default::default()
        })?;
        let initial = capture_pixels(&game)?;
        assert_eq!(pixel(&initial, 12, 12), [255, 0, 0, 255]);
        assert_eq!(pixel(&initial, 18, 12), [0, 0, 255, 255]);
        game.step(&Input {
            actions: vec!["burst".into()],
            ..Default::default()
        })?;
        let emitted = capture_pixels(&game)?;
        let lit = pixel(&emitted, 12, 12);
        assert!(
            lit[0] == 0 && (132..=142).contains(&lit[1]) && lit[2] == 0,
            "{lit:?}"
        );
        assert_eq!(pixel(&emitted, 15, 12), [0, 255, 0, 255]);
        assert_eq!(pixel(&emitted, 18, 12), [0, 0, 255, 255]);
        game.step(&Input::default())?;
        let expired = capture_pixels(&game)?;
        assert_eq!(expired, initial);
        Ok(())
    }
}
