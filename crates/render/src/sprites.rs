use super::*;

#[cfg(target_arch = "wasm32")]
pub(super) struct Compressed {
    pub(super) path: String,
    pub(super) blocks: Vec<u8>,
}

pub(super) struct Batch {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    hash: String,
    buffer: wgpu::Buffer,
    atlas_bytes: u64,
    vertices: Vec<[f32; 4]>,
}

impl Batch {
    pub(super) fn sizes(&self) -> (u64, u64) {
        (self.buffer.size(), self.atlas_bytes)
    }

    fn allocate(device: &wgpu::Device, sprites: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sprite vertices"),
            size: sprites.max(1).next_power_of_two() as u64 * 6 * 16,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn new(renderer: &Renderer, image: &rgine_runtime::Image, hash: String, path: &str) -> Self {
        let device = &renderer.device;
        let format = renderer.format;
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
        let shader = device.create_shader_module(wgpu::include_wgsl!("sprites.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pixel sprites"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: 16,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0=>Float32x4],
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
                entry_point: Some(if format.is_srgb() {
                    "fragment"
                } else {
                    "encode_srgb"
                }),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
        });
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
        let sampler = device.create_sampler(&Default::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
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
        let buffer = Self::allocate(device, 1);
        Self {
            pipeline,
            bind,
            hash,
            buffer,
            atlas_bytes: pixels.len() as u64,
            vertices: Vec::new(),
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
            renderer.sprites = None;
        }
        let Some(id) = &scene.atlas else {
            renderer.sprites = None;
            return;
        };
        let path = &game.project.manifest.assets[id].path;
        let hash = game.project.source_hash(path).to_hex();
        if renderer
            .sprites
            .as_ref()
            .is_none_or(|batch| batch.hash != hash.as_str())
        {
            let image = game.assets.image(id).expect("active scene owns its atlas");
            renderer.sprites = Some(Self::new(renderer, image, hash.to_string(), path));
        }
        let batch = renderer.sprites.as_mut().unwrap();
        let count = game.frame.sprites.len();
        if count as u64 * 96 > batch.buffer.size() {
            batch.buffer = Self::allocate(&renderer.device, count);
        }
        batch.vertices.clear();
        let [aw, ah] = scene.atlas_size;
        let view = game.frame.viewport;
        for &[u, v, w, h, x, y] in &game.frame.sprites {
            for (dx, dy) in [(0, 0), (w, 0), (0, h), (0, h), (w, 0), (w, h)] {
                batch.vertices.push([
                    2. * (x as f32 + dx as f32) / view.width as f32 - 1.,
                    1. - 2. * (y as f32 + dy as f32) / view.height as f32,
                    (u + dx) as f32 / aw as f32,
                    (v + dy) as f32 / ah as f32,
                ]);
            }
        }
        if !batch.vertices.is_empty() {
            renderer
                .queue
                .write_buffer(&batch.buffer, 0, bytemuck::cast_slice(&batch.vertices));
        }
    }

    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.vertices.is_empty() {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..self.vertices.len() as u32, 0..1);
    }
}
