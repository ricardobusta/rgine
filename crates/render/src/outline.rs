//! Screen-space outline around chosen entities.
//!
//! The entities draw into a one-byte mask that keeps the depth of the finished
//! world. Two passes then turn the mask into a line, the first along rows and
//! the second along columns, so a wide line costs twice its width per pixel
//! and not its square. All but the mask pass stay inside the part of the image
//! that the entities cover.
use super::*;
use glam::Vec2;
use rgine_runtime::Outline;
use std::ops::Range;

const MASK: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;

pub(super) struct Outliner {
    geometry: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    spread: wgpu::RenderPipeline,
    compose: wgpu::RenderPipeline,
}

/// What one camera needs to outline entities.
pub(super) struct Mask {
    pub size: wgpu::Extent3d,
    mask: wgpu::TextureView,
    distance: wgpu::TextureView,
    settings: wgpu::Buffer,
    geometry: wgpu::BindGroup,
    spread: wgpu::BindGroup,
    compose: wgpu::BindGroup,
}

/// The highlighted entities that one camera sees in one frame.
pub(super) struct Highlight {
    /// Scene indices in ascending order.
    entities: Vec<usize>,
    parts: Vec<(Range<u32>, u32)>,
    matrix: Mat4,
    /// How far wind moves foliage.
    margin: f32,
    low: Vec2,
    high: Vec2,
    /// Pixels to process: left, top, width and height.
    area: [u32; 4],
    width: f32,
    crisp: bool,
}

impl Highlight {
    pub fn new(renderer: &Renderer, game: &Session, matrix: Mat4) -> Option<Self> {
        let names = &game.frame.highlight;
        if names.is_empty() {
            return None;
        }
        let scene = &game.project.scenes[&game.frame.scene];
        let entities = scene.entities.iter().enumerate();
        let entities = entities
            .filter(|(_, entity)| names.contains(&entity.id))
            .map(|(index, _)| index)
            .collect();
        let mut highlight = Self {
            entities,
            parts: Vec::new(),
            matrix,
            // The vertex shader moves foliage along a vector shorter than one.
            margin: scene.foliage_wind.abs(),
            low: Vec2::INFINITY,
            high: Vec2::NEG_INFINITY,
            area: [0; 4],
            width: 0.,
            crisp: false,
        };
        for &index in &highlight.entities.clone() {
            let parts = &renderer.static_parts;
            let Ok(part) = parts.binary_search_by_key(&index, |part| part.entity) else {
                continue;
            };
            let part = &parts[part];
            let entity = &scene.entities[index];
            let position = Vec3::from_array(game.frame.scene_position(entity));
            let components = &entity.components;
            let mesh = components.asset.as_deref();
            let bounds =
                part.bounds
                    .get_or_init(|| match mesh.and_then(|id| game.assets.mesh(id)) {
                        Some(mesh) => lod::Bounds::from_mesh(mesh),
                        None => lod::Bounds::from_box(
                            Vec3::ZERO,
                            components.bounds.unwrap_or_default().into(),
                        ),
                    });
            let place = [position.x, position.y, position.z, 0., 1.];
            highlight.add(part.vertices.clone(), 0, Some(*bounds), place);
        }
        Some(highlight)
    }

    /// Add the actor if it is highlighted, at the detail this camera chose.
    pub fn place_actor(
        &mut self,
        renderer: &Renderer,
        game: &Session,
        entity: usize,
        batch: usize,
        instance: u32,
        transform: [f32; 5],
    ) {
        if self.entities.binary_search(&entity).is_err() {
            return;
        }
        let batch = &renderer.actors[batch];
        // A pose can move a skinned mesh out of its authored bounds.
        let bounds = batch.skin_entity.is_none().then(|| {
            *batch.bounds.get_or_init(|| {
                let mesh = game.assets.mesh(&batch.asset);
                lod::Bounds::from_mesh(mesh.expect("resident scene mesh"))
            })
        });
        self.add(batch.vertices.clone(), instance, bounds, transform);
    }

    fn add(
        &mut self,
        vertices: Range<u32>,
        instance: u32,
        bounds: Option<lod::Bounds>,
        transform: [f32; 5],
    ) {
        let [low, high] = bounds
            .and_then(|b| b.screen_rect(self.matrix, transform, self.margin))
            .unwrap_or([Vec2::NEG_ONE, Vec2::ONE]);
        self.low = self.low.min(low);
        self.high = self.high.max(high);
        self.parts.push((vertices, instance));
    }

    /// Choose the pixels to process. Returns whether any are on screen.
    pub fn frame(&mut self, look: &Outline, size: wgpu::Extent3d, crisp: bool) -> bool {
        self.crisp = crisp;
        if look.width > 0. {
            self.width = (look.width * size.height as f32 / 1080.).max(1.);
            if crisp {
                self.width = self.width.round();
            }
        }
        if self.parts.is_empty() || (look.width == 0. && look.fill_opacity == 0.) {
            return false;
        }
        let border = self.radius() + 1.;
        let extent = Vec2::new(size.width as f32, size.height as f32);
        let pixels = |x: f32, y: f32| (Vec2::new(x, -y) * 0.5 + 0.5) * extent;
        let start = pixels(self.low.x, self.high.y).floor() - border;
        let end = pixels(self.high.x, self.low.y).ceil() + border;
        let start = start.clamp(Vec2::ZERO, extent);
        let end = end.clamp(Vec2::ZERO, extent);
        self.area = [start.x, start.y, end.x - start.x, end.y - start.y].map(|n| n as u32);
        self.area[2] > 0 && self.area[3] > 0
    }

    fn radius(&self) -> f32 {
        self.width.ceil().min(254.)
    }

    fn scissor(&self, pass: &mut wgpu::RenderPass<'_>) {
        let [x, y, width, height] = self.area;
        pass.set_scissor_rect(x, y, width, height);
    }
}

impl Outliner {
    pub fn new(renderer: &Renderer) -> Self {
        let device = &renderer.device;
        let geometry = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("outline mask"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &renderer.solid_shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &geometry_layout(),
            },
            primitive: Default::default(),
            multisample: Default::default(),
            cache: None,
            multiview: None,
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24Plus,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: Default::default(),
                // The same surface can differ in the last bit between pipelines.
                bias: wgpu::DepthBiasState {
                    constant: -2,
                    slope_scale: -1.,
                    clamp: 0.,
                },
            }),
            fragment: Some(wgpu::FragmentState {
                module: &renderer.solid_shader,
                entry_point: Some("mask_fragment"),
                compilation_options: Default::default(),
                targets: &[Some(MASK.into())],
            }),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("outline layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("outline"),
            source: wgpu::ShaderSource::Wgsl(include_str!("outline.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("outline"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let fullscreen = |entry_point, target: wgpu::ColorTargetState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry_point),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    targets: &[Some(target)],
                }),
                cache: None,
                multiview: None,
            })
        };
        Self {
            geometry,
            spread: fullscreen("spread", MASK.into()),
            compose: fullscreen(
                "compose",
                wgpu::ColorTargetState {
                    format: renderer.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                },
            ),
            layout,
        }
    }

    pub fn mask(&self, renderer: &Renderer, camera: &wgpu::Buffer, size: wgpu::Extent3d) -> Mask {
        let device = &renderer.device;
        let texture = |label| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: MASK,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let mask = texture("outline mask");
        let distance = texture("outline distance");
        let settings = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("outline settings"),
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bindings = |source| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("outline bindings"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(source),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: settings.as_entire_binding(),
                    },
                ],
            })
        };
        let material = &renderer.material;
        Mask {
            geometry: MaterialTexture::bindings(
                device,
                &self.geometry,
                camera,
                &material.view,
                &material.sampler,
            ),
            spread: bindings(&mask),
            compose: bindings(&distance),
            size,
            mask,
            distance,
            settings,
        }
    }

    /// Mark the visible parts of the entities. Returns the submitted vertices.
    pub fn draw_mask(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        mask: &Mask,
        highlight: &Highlight,
        depth: &wgpu::TextureView,
        [vertices, poses]: [&wgpu::Buffer; 2],
    ) -> u32 {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("outline mask"),
            color_attachments: &[target(
                &mask.mask,
                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            )],
            // Without operations the depth is read-only.
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: None,
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&self.geometry);
        pass.set_bind_group(0, &mask.geometry, &[]);
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_vertex_buffer(1, poses.slice(..));
        highlight.scissor(&mut pass);
        let mut count = 0;
        for (vertices, instance) in &highlight.parts {
            pass.draw(vertices.clone(), *instance..*instance + 1);
            count += vertices.end - vertices.start;
        }
        count
    }

    /// Turn the mask into a line and blend it over the image.
    pub fn compose(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        mask: &Mask,
        highlight: &Highlight,
        image: &wgpu::TextureView,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("outline distance"),
                color_attachments: &[target(
                    &mask.distance,
                    wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                )],
                ..Default::default()
            });
            pass.set_pipeline(&self.spread);
            pass.set_bind_group(0, &mask.spread, &[]);
            highlight.scissor(&mut pass);
            pass.draw(0..3, 0..1);
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("outline"),
            timestamp_writes,
            color_attachments: &[target(image, wgpu::LoadOp::Load)],
            ..Default::default()
        });
        pass.set_pipeline(&self.compose);
        pass.set_bind_group(0, &mask.compose, &[]);
        highlight.scissor(&mut pass);
        pass.draw(0..3, 0..1);
    }
}

fn target(
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> Option<wgpu::RenderPassColorAttachment<'_>> {
    Some(wgpu::RenderPassColorAttachment {
        view,
        resolve_target: None,
        depth_slice: None,
        ops: wgpu::Operations {
            load,
            store: wgpu::StoreOp::Store,
        },
    })
}

impl Mask {
    pub fn bytes(&self) -> u64 {
        2 * u64::from(self.size.width) * u64::from(self.size.height)
    }

    /// `encoded` marks an attachment whose shaders write sRGB values themselves.
    pub fn prepare(
        &self,
        queue: &wgpu::Queue,
        highlight: &Highlight,
        look: &Outline,
        encoded: bool,
    ) {
        let [r, g, b] = look.color;
        let [fr, fg, fb] = look.fill;
        let settings = [
            [r, g, b, 1.],
            [fr, fg, fb, look.fill_opacity],
            [
                highlight.width,
                highlight.radius(),
                f32::from(encoded),
                f32::from(highlight.crisp),
            ],
        ];
        queue.write_buffer(&self.settings, 0, bytemuck::cast_slice(&settings));
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use crate::capture;
    use anyhow::Result;
    use rgine_runtime::{Input, Project, Session, Viewport};
    use serde_json::{Value, json};

    const WIDTH: usize = 320;
    const LINE: [u8; 3] = [0, 255, 0];
    // Four pixels on a view 240 pixels high.
    const WIDE: f32 = 18.;

    /// One world unit is 30 pixels at a distance of 4, with the centre at 160, 120.
    fn draw(highlight: &[&str], scene_fields: Value) -> Result<Vec<[u8; 3]>> {
        let mut atlas = Vec::new();
        let mut encoder = png::Encoder::new(&mut atlas, 8, 8);
        encoder.set_color(png::ColorType::Rgba);
        let texels: Vec<u8> = (0..64)
            .flat_map(|i| [255, 255, 255, if i % 8 < 4 { 255 } else { 0 }])
            .collect();
        encoder.write_header()?.write_image_data(&texels)?;
        let mut quad = b"RGM2".to_vec();
        for [x, y] in [
            [-1., -1.],
            [1., -1.],
            [1., 1.],
            [-1., -1.],
            [1., 1.],
            [-1., 1_f32],
        ] {
            for v in [x, y, 0., 0.5, 0., 0., (x + 1.) / 2., (1. - y) / 2.] {
                quad.extend(v.to_le_bytes());
            }
        }
        let weights = vec![json!([{"joint":"root","weight":1}]); 6];
        let mut scene = json!({"id":"room", "version":1, "script":"room.rhai",
        "fixed_camera":true, "spawn":[0,0,0], "vertical_fov":90, "ambient":[0,0,0],
        "material_atlas":"atlas", "material_filter":"nearest",
        "lighting":{"ambient":[1,1,1],"sunlight":[0,0,0]},
        "outline":{"color":[0,1,0],"width":WIDE},
        "skeletons":{"rig":{"joints":[{"id":"root"}],"clip":{"duration_ticks":1,
            "tracks":[{"joint":"root","translation":[[0,[0,2,0]],[1,[0,2,0]]]}]}}},
        "entities":[
            {"id":"actor","movable":true,"position":[-3,0,-4],"components":{"asset":"quad"}},
            {"id":"cover","position":[-1,0,-2],"components":{"bounds":[1,1,0.01],"color":[0,0,90]}},
            {"id":"box","position":[0,-2,-4],"components":{"bounds":[2,2,0.01],"color":[90,0,0]}},
            {"id":"leaf","position":[3,0,-4],"components":{"asset":"quad","material":"foliage"}},
            {"id":"rigged","movable":true,"position":[0,0.5,-4],"components":{"asset":"quad"},
                "skin":{"skeleton":"rig","weights":weights}},
        ]});
        let fields = scene.as_object_mut().expect("scene object");
        fields.extend(scene_fields.as_object().expect("scene fields").clone());
        let script = format!(
            "fn update(s,e) {{ #{{state:s, camera:[0.0,0.0,0.0,0.0,0.0], highlight:{highlight:?}}} }}"
        );
        let project = Project::read(|path| {
            Ok(match path {
                "game.toml" => br#"version=1
name="Outline probe"
description="Engine-owned outline fixture"
entry="room"
actions=[]
[scenes]
room="room.json"
[assets]
quad={path="quad.rgm"}
atlas={path="atlas.png"}
"#
                .to_vec(),
                "room.json" => serde_json::to_vec(&scene)?,
                "room.rhai" => script.clone().into_bytes(),
                "quad.rgm" => quad.clone(),
                "atlas.png" => atlas.clone(),
                _ => anyhow::bail!("unexpected fixture file {path}"),
            })
        })?;
        let mut game = Session::start(project, 1)?;
        game.step(&Input {
            viewport: Some(Viewport {
                width: WIDTH as u32,
                height: 240,
                insets: [0; 4],
            }),
            ..Default::default()
        })?;
        let image = capture(&game)?;
        let mut reader = png::Decoder::new(std::io::Cursor::new(image.png)).read_info()?;
        let mut data = vec![0; reader.output_buffer_size().expect("fixture size")];
        reader.next_frame(&mut data)?;
        let pixels = data.as_chunks::<4>().0;
        Ok(pixels.iter().map(|p| [p[0], p[1], p[2]]).collect())
    }

    /// Bounds of the line: left, top, right and bottom, all inclusive.
    fn line(image: &[[u8; 3]]) -> Option<[usize; 4]> {
        let mut result: Option<[usize; 4]> = None;
        for (index, _) in image.iter().enumerate().filter(|(_, p)| **p == LINE) {
            let (x, y) = (index % WIDTH, index / WIDTH);
            let [l, t, r, b] = result.unwrap_or([x, y, x, y]);
            result = Some([l.min(x), t.min(y), r.max(x), b.max(y)]);
        }
        result
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn outline_surrounds_static_actor_cutout_and_skinned_entities() -> Result<()> {
        let plain = draw(&[], json!({}))?;
        assert_eq!(line(&plain), None);
        let boxed = draw(&["box"], json!({}))?;
        assert_eq!(line(&boxed), Some([126, 146, 193, 213]));
        // Only the line changes, and it is empty inside and round at the corners.
        for (index, (new, old)) in boxed.iter().zip(&plain).enumerate() {
            let (x, y) = (index % WIDTH, index / WIDTH);
            let inside = (130..190).contains(&x) && (150..210).contains(&y);
            let near = (125..195).contains(&x) && (145..215).contains(&y);
            assert!(new == old || (near && !inside), "pixel at {x},{y}");
        }
        assert_eq!(boxed[180 * WIDTH + 128], LINE);
        assert_ne!(boxed[146 * WIDTH + 126], LINE);
        // The transparent half of the leaf stays out.
        assert_eq!(
            line(&draw(&["leaf"], json!({}))?),
            Some([216, 86, 253, 153])
        );
        // The mesh is authored two units lower than its skeleton puts it.
        assert_eq!(
            line(&draw(&["rigged"], json!({}))?),
            Some([126, 11, 193, 78])
        );
        // One mask holds every entity.
        let both = draw(&["box", "rigged"], json!({}))?;
        assert_eq!(line(&both), Some([126, 11, 193, 213]));
        Ok(())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn outline_follows_the_visible_part() -> Result<()> {
        // The cover spans x 70 to 130 and y 90 to 150, over half of the actor.
        let image = draw(&["actor"], json!({}))?;
        assert_eq!(line(&image), Some([36, 86, 73, 153]));
        assert_eq!(image[120 * WIDTH + 72], LINE);
        Ok(())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn outline_defaults_fills_and_skips_view_effects() -> Result<()> {
        let at = |image: &[[u8; 3]], x: usize, y: usize| image[y * WIDTH + x];
        let default = draw(&["box"], json!({"outline":null}))?;
        assert_eq!(at(&default, 129, 180), [255; 3]);
        assert_eq!(at(&default, 128, 180), [0; 3]);
        let look = json!({"color":[0,1,0],"width":0,"fill":[0,0,1],"fill_opacity":1});
        let filled = draw(&["box"], json!({"outline":look}))?;
        assert_eq!(line(&filled), None);
        assert_eq!(at(&filled, 160, 180), [0, 0, 255]);
        assert_eq!(at(&filled, 129, 180), [0; 3]);
        let volume = json!([{"center":[0,0,0],"size":[2,2,2],"tint":[1,0,0]}]);
        let tinted = draw(&["box"], json!({"view_volumes":volume}))?;
        assert_eq!(line(&tinted), Some([126, 146, 193, 213]));
        Ok(())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn outline_uses_whole_pixels_of_each_camera() -> Result<()> {
        let grid = json!({"kind":"pixel","width":80,"height":60,"lock":"fit"});
        let image = draw(
            &["box"],
            json!({"cameras":[{"id":"main","view_style":grid}]}),
        )?;
        let mut count = 0;
        for y in 0..240 {
            for x in 0..WIDTH {
                let corner = image[(y - y % 4) * WIDTH + x - x % 4];
                assert_eq!(image[y * WIDTH + x], corner, "pixel at {x},{y}");
                count += usize::from(corner == LINE);
            }
        }
        // One logical pixel is four pixels wide on each side of a 60 pixel box.
        assert!((900..=1100).contains(&count), "{count} line pixels");
        // A second camera draws its own line at its own scale.
        let cameras = json!([{"id":"main"},
            {"id":"inset","area":[0.75,0,0.25,0.25],"pose":[0,0,0,0,0]}]);
        let image = draw(&["box"], json!({"cameras":cameras}))?;
        let line = |x: usize, y: usize| image[y * WIDTH + x] == LINE;
        assert!((240..320).any(|x| line(x, 45)) && (126..130).all(|x| line(x, 180)));
        Ok(())
    }
}
