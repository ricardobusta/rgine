//! Draws HUDs that have document layout: boxes with borders, rounded corners,
//! gradients and shadows, project images and text, in painting order.

use anyhow::{Context, Result, ensure};
use bytemuck::{Pod, Zeroable};
use rgine_host::{
    ui_flow::{Fill, GradientLine, Paint, Shape, TextRun},
    ui_layout::HudRect,
    ui_shape::FontSet,
};
use rgine_runtime::Session;
use std::{
    collections::{BTreeMap, HashMap},
    ops::Range,
    sync::Arc,
};
use wgpu::util::DeviceExt;

const ATLAS: u32 = 2048;
/// Texels of a gradient row: a colour and a position for each stop.
const STOPS: u32 = 32;
/// Empty texels around each glyph keep neighbours out of filtered samples.
const PAD: u32 = 1;

const SOLID: f32 = 0.;
const LINEAR: f32 = 1.;
const RADIAL: f32 = 2.;
const IMAGE: f32 = 3.;
const SHADOW: f32 = 4.;
const GLYPH: f32 = 5.;

/// See `Shape` in ui_flow.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct Instance {
    matrix: [f32; 4],
    place: [f32; 4],
    area: [f32; 4],
    rect: [f32; 4],
    border: [f32; 4],
    color: [f32; 4],
    border_color: [f32; 4],
    gradient: [f32; 4],
    detail: [f32; 4],
}

type ImageKey = (String, bool);

/// Everything the GPU needs to repeat a frame.
struct Prepared {
    paint: Arc<Vec<Paint>>,
    instances: wgpu::Buffer,
    /// Instances that share an image.
    batches: Vec<(Option<ImageKey>, Range<u32>)>,
}

pub(crate) struct FlowOverlay {
    pipeline: wgpu::RenderPipeline,
    screen: wgpu::Buffer,
    extent: [u32; 2],
    linear: bool,
    atlas: Atlas,
    stops: wgpu::Texture,
    samplers: [wgpu::Sampler; 2],
    group: wgpu::BindGroup,
    no_image: wgpu::BindGroup,
    owner: (String, String),
    images: BTreeMap<ImageKey, wgpu::BindGroup>,
    image_bytes: u64,
    prepared: Option<Prepared>,
}

impl FlowOverlay {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("ui_flow.wgsl"));
        let texture = |binding, filterable| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let sampler = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let shared = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("HUD document"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture(1, true),
                texture(2, false),
                sampler(3),
            ],
        });
        let image = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("HUD document image"),
            entries: &[texture(0, true), sampler(1)],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("HUD document"),
            bind_group_layouts: &[&shared, &image],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("HUD document"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Instance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x4, 1 => Float32x4, 2 => Float32x4,
                        3 => Float32x4, 4 => Float32x4, 5 => Float32x4,
                        6 => Float32x4, 7 => Float32x4, 8 => Float32x4
                    ],
                }],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            cache: None,
            multiview: None,
        });
        let samplers = [wgpu::FilterMode::Linear, wgpu::FilterMode::Nearest].map(|filter| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("HUD document"),
                mag_filter: filter,
                min_filter: filter,
                ..Default::default()
            })
        });
        let screen = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("HUD document screen"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let atlas = Atlas::new(device);
        let stops = stops_texture(device, 8);
        let group = shared_group(device, &pipeline, &screen, &atlas, &stops, &samplers[0]);
        let empty = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("HUD document without image"),
            size: Default::default(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let no_image = image_group(device, &pipeline, &empty, &samplers[0]);
        Self {
            pipeline,
            screen,
            extent: [0; 2],
            linear: format.is_srgb(),
            atlas,
            stops,
            samplers,
            group,
            no_image,
            owner: Default::default(),
            images: BTreeMap::new(),
            image_bytes: 0,
            prepared: None,
        }
    }

    /// Images, glyphs and gradients.
    pub(crate) fn gpu_bytes(&self) -> u64 {
        let shared = [&self.atlas.texture, &self.stops].map(crate::ui_image::bytes);
        self.image_bytes + shared.iter().sum::<u64>()
    }

    /// Free the images and shapes of a HUD that no longer shows.
    pub(crate) fn release(&mut self) {
        self.images.clear();
        self.image_bytes = 0;
        self.prepared = None;
    }

    pub(crate) fn draw(
        &mut self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        paint: &Arc<Vec<Paint>>,
        extent: [u32; 2],
        game: Option<&Session>,
    ) -> Result<()> {
        if let Some(game) = game
            && (self.owner.0 != game.project.revision || self.owner.1 != game.frame.scene)
        {
            self.owner = (game.project.revision.clone(), game.frame.scene.clone());
            self.images.clear();
            self.image_bytes = 0;
        }
        if self.extent != extent {
            let [width, height] = extent.map(|axis| axis as f32);
            let screen = [width, height, f32::from(self.linear), 0.];
            queue.write_buffer(&self.screen, 0, bytemuck::cast_slice(&screen));
            self.extent = extent;
        }
        let same = |prepared: &Prepared| Arc::ptr_eq(&prepared.paint, paint);
        if !self.prepared.as_ref().is_some_and(same) {
            self.prepare(device, queue, paint)?;
        }
        let prepared = self.prepared.as_ref().expect("the frame was prepared");
        for (key, _) in &prepared.batches {
            let Some(key) = key else { continue };
            if !self.images.contains_key(key) {
                let game = game.context("HUD images need a running game")?;
                let texture = crate::ui_image::texture(
                    (device, queue),
                    game,
                    &key.0,
                    wgpu::TextureFormat::Rgba8Unorm,
                )?;
                let sampler = &self.samplers[usize::from(key.1)];
                let group = image_group(device, &self.pipeline, &texture, sampler);
                self.images.insert(key.clone(), group);
                self.image_bytes += crate::ui_image::bytes(&texture);
            }
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("HUD document"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_vertex_buffer(0, prepared.instances.slice(..));
        for (key, range) in &prepared.batches {
            let image = key.as_ref().map_or(&self.no_image, |key| &self.images[key]);
            pass.set_bind_group(1, image, &[]);
            pass.draw(0..4, range.clone());
        }
        Ok(())
    }

    fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        paint: &Arc<Vec<Paint>>,
    ) -> Result<()> {
        let mut list = List::default();
        if !list.fill(paint, &mut self.atlas, queue)? {
            // Glyphs of earlier frames filled the atlas.
            self.atlas.clear();
            list = List::default();
            ensure!(
                list.fill(paint, &mut self.atlas, queue)?,
                "HUD text exceeds the glyph texture"
            );
        }
        let rows = (list.stops.len() / STOPS as usize) as u32;
        if rows > self.stops.height() {
            let limit = device.limits().max_texture_dimension_2d;
            ensure!(rows <= limit, "HUD has too many gradients");
            self.stops = stops_texture(device, rows.next_power_of_two().min(limit));
            self.group = shared_group(
                device,
                &self.pipeline,
                &self.screen,
                &self.atlas,
                &self.stops,
                &self.samplers[0],
            );
        }
        if rows > 0 {
            queue.write_texture(
                self.stops.as_image_copy(),
                bytemuck::cast_slice(&list.stops),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(STOPS * 16),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: STOPS,
                    height: rows,
                    depth_or_array_layers: 1,
                },
            );
        }
        if list.instances.is_empty() {
            list.instances.push(Instance::default());
        }
        self.prepared = Some(Prepared {
            paint: Arc::clone(paint),
            instances: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("HUD document"),
                contents: bytemuck::cast_slice(&list.instances),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            batches: list.batches,
        });
        Ok(())
    }
}

fn stops_texture(device: &wgpu::Device, rows: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("HUD gradients"),
        size: wgpu::Extent3d {
            width: STOPS,
            height: rows,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn shared_group(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    screen: &wgpu::Buffer,
    atlas: &Atlas,
    stops: &wgpu::Texture,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    let view = |texture: &wgpu::Texture| texture.create_view(&Default::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("HUD document"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: screen.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&view(&atlas.texture)),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&view(stops)),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn image_group(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    texture: &wgpu::Texture,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("HUD document image"),
        layout: &pipeline.get_bind_group_layout(1),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(
                    &texture.create_view(&Default::default()),
                ),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

/// The instances of a frame before they reach the GPU.
#[derive(Default)]
struct List {
    instances: Vec<Instance>,
    stops: Vec<[f32; 4]>,
    batches: Vec<(Option<ImageKey>, Range<u32>)>,
}

fn grow(rect: HudRect, by: f32) -> [f32; 4] {
    [
        rect.x - by,
        rect.y - by,
        (rect.width + 2. * by).max(0.),
        (rect.height + 2. * by).max(0.),
    ]
}

impl List {
    /// Returns whether the atlas had room for every glyph.
    fn fill(&mut self, paint: &[Paint], atlas: &mut Atlas, queue: &wgpu::Queue) -> Result<bool> {
        for item in paint.iter().filter(|item| item.opacity > 0.) {
            let [a, b, c, d, e, f] = item.matrix;
            let base = Instance {
                matrix: [a, b, c, d],
                place: [e, f, item.opacity, SOLID],
                ..Default::default()
            };
            match &item.shape {
                Shape::Box(shape) => {
                    let mut instance = Instance {
                        // Room for the soft edge of turned boxes.
                        area: grow(shape.rect, 1.),
                        rect: shape.rect.as_array(),
                        border: shape.border,
                        border_color: shape.border_color,
                        detail: [shape.radius, 0., 0., 0.],
                        ..base
                    };
                    let mut image = None;
                    match &shape.fill {
                        Fill::Color(color) => instance.color = *color,
                        Fill::Gradient { shape, stops } => {
                            instance.detail[2] = (self.stops.len() / STOPS as usize) as f32;
                            instance.detail[3] = stops.len().min(STOPS as usize / 2) as f32;
                            (instance.gradient, instance.place[3]) = match *shape {
                                GradientLine::Linear {
                                    start: [x, y],
                                    direction: [dx, dy],
                                } => ([x, y, dx, dy], LINEAR),
                                GradientLine::Radial {
                                    center: [x, y],
                                    radii: [rx, ry],
                                } => ([x, y, rx, ry], RADIAL),
                            };
                            let row = self.stops.len();
                            for ([r, g, b, a], position) in stops.iter().take(STOPS as usize / 2) {
                                self.stops.push([r * a, g * a, b * a, *a]);
                                self.stops.push([*position, 0., 0., 0.]);
                            }
                            self.stops.resize(row + STOPS as usize, [0.; 4]);
                        }
                        Fill::Image { asset, pixelated } => {
                            instance.place[3] = IMAGE;
                            image = Some((asset.clone(), *pixelated));
                        }
                    }
                    self.push(image, instance);
                }
                Shape::Shadow { rect, radius, glow } => {
                    let sigma = glow.blur / 2.;
                    let spread = glow.spread;
                    let [x, y, width, height] = grow(*rect, spread);
                    let shadow = HudRect {
                        x: x + glow.offset[0],
                        y: y + glow.offset[1],
                        width,
                        height,
                    };
                    if width <= 0. || height <= 0. {
                        continue;
                    }
                    // Sharp corners stay sharp however far the shadow spreads.
                    let corner = if *radius > 0. { radius + spread } else { 0. };
                    let corner = corner.clamp(0., width.min(height) / 2.);
                    self.push(
                        None,
                        Instance {
                            place: [e, f, item.opacity, SHADOW],
                            area: grow(shadow, 3. * sigma + 1.),
                            rect: shadow.as_array(),
                            border: [*radius, 0., 0., 0.],
                            color: glow.color,
                            gradient: rect.as_array(),
                            detail: [corner, sigma, 0., 0.],
                            ..base
                        },
                    );
                }
                Shape::Text(run) => {
                    if !self.text(run, base, atlas, queue)? {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(true)
    }

    fn text(
        &mut self,
        run: &TextRun,
        base: Instance,
        atlas: &mut Atlas,
        queue: &wgpu::Queue,
    ) -> Result<bool> {
        let layers = run
            .shadows
            .iter()
            .rev()
            .filter(|glow| glow.color[3] > 0.)
            .map(|glow| (glow.offset, glow.blur / 2., glow.color))
            .chain([([0.; 2], 0., run.color)]);
        for (offset, sigma, color) in layers {
            for glyph in &run.glyphs {
                let [x, y] = glyph.at;
                let (x, y) = (x + offset[0], (y + offset[1]).round());
                // Quarters of a pixel keep the authored spacing.
                let quarter = (x * 4.).round();
                let whole = (quarter / 4.).floor();
                let key = GlyphKey {
                    face: run.fonts.face(glyph.face).id,
                    index: glyph.index,
                    size: run.size.to_bits(),
                    bold: run.bold.to_bits(),
                    italic: run.italic,
                    phase: (quarter - whole * 4.) as u8,
                    sigma: (sigma * 4.).round() as u16,
                };
                let Some(glyph) = atlas.glyph(key, &run.fonts, glyph.face, queue)? else {
                    return Ok(false);
                };
                if glyph.size == [0; 2] {
                    continue;
                }
                let size = glyph.size.map(|axis| axis as f32);
                self.push(
                    None,
                    Instance {
                        place: [base.place[0], base.place[1], base.place[2], GLYPH],
                        area: [
                            whole + glyph.offset[0],
                            y + glyph.offset[1],
                            size[0],
                            size[1],
                        ],
                        rect: [glyph.at[0] as f32, glyph.at[1] as f32, size[0], size[1]],
                        color,
                        ..base
                    },
                );
            }
        }
        Ok(true)
    }

    fn push(&mut self, image: Option<ImageKey>, instance: Instance) {
        let at = self.instances.len() as u32;
        self.instances.push(instance);
        match self.batches.last_mut() {
            // Shapes without an image can use the one before them.
            Some((last, range)) if image.is_none() || *last == image => range.end = at + 1,
            _ => self.batches.push((image, at..at + 1)),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphKey {
    /// The font and the number of the glyph in it.
    face: u32,
    index: u16,
    size: u32,
    bold: u32,
    italic: bool,
    /// Quarters of a pixel to the right.
    phase: u8,
    /// Quarters of a pixel of blur.
    sigma: u16,
}

#[derive(Clone, Copy, Default)]
struct Glyph {
    at: [u32; 2],
    size: [u32; 2],
    /// From the pen on the baseline to the top left corner.
    offset: [f32; 2],
}

/// Glyph coverage in rows of similar height.
struct Atlas {
    texture: wgpu::Texture,
    glyphs: HashMap<GlyphKey, Glyph>,
    /// Top, height and used width.
    rows: Vec<[u32; 3]>,
}

impl Atlas {
    fn new(device: &wgpu::Device) -> Self {
        let side = ATLAS.min(device.limits().max_texture_dimension_2d);
        Self {
            texture: device.create_texture(&wgpu::TextureDescriptor {
                label: Some("HUD glyphs"),
                size: wgpu::Extent3d {
                    width: side,
                    height: side,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            }),
            glyphs: HashMap::new(),
            rows: Vec::new(),
        }
    }

    fn clear(&mut self) {
        self.glyphs.clear();
        self.rows.clear();
    }

    fn room(&mut self, [width, height]: [u32; 2]) -> Option<[u32; 2]> {
        let side = self.texture.width();
        let fits = |row: &&mut [u32; 3]| {
            height <= row[1] && row[1] <= height + height / 4 + 4 && row[2] + width <= side
        };
        if let Some(row) = self.rows.iter_mut().find(fits) {
            let x = row[2];
            row[2] += width;
            return Some([x, row[0]]);
        }
        let top = self.rows.last().map_or(0, |row| row[0] + row[1]);
        (width <= side && top + height <= side).then(|| {
            self.rows.push([top, height, width]);
            [0, top]
        })
    }

    /// `None` when the atlas is full.
    fn glyph(
        &mut self,
        key: GlyphKey,
        fonts: &FontSet,
        face: u8,
        queue: &wgpu::Queue,
    ) -> Result<Option<Glyph>> {
        if let Some(glyph) = self.glyphs.get(&key) {
            return Ok(Some(*glyph));
        }
        let (size, offset, coverage) = rasterize(key, &fonts.face(face).outlines);
        let mut glyph = Glyph {
            size,
            offset,
            ..Default::default()
        };
        if size != [0; 2] {
            let Some(at) = self.room(size) else {
                return Ok(None);
            };
            glyph.at = at;
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: at[0],
                        y: at[1],
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &coverage,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size[0]),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
            );
        }
        self.glyphs.insert(key, glyph);
        Ok(Some(glyph))
    }
}

/// Size, offset and coverage of a glyph. Bold and italic come from the
/// regular outline, drawn at four times its size.
fn rasterize(key: GlyphKey, font: &fontdue::Font) -> ([u32; 2], [f32; 2], Vec<u8>) {
    const FINE: i32 = 4;
    const SLANT: f32 = 0.2;
    let size = f32::from_bits(key.size);
    let (metrics, mask) = font.rasterize_indexed(key.index, size * FINE as f32);
    if metrics.width == 0 || metrics.height == 0 {
        return ([0; 2], [0.; 2], Vec::new());
    }
    let (width, height) = (metrics.width as i32, metrics.height as i32);
    let bold = (f32::from_bits(key.bold) * FINE as f32).round() as i32;
    // Horizontal strokes grow half as much.
    let tall = bold / 2;
    let top = -(metrics.ymin + height);
    let lean = |row: i32| {
        if key.italic {
            (-(top + row) as f32 * SLANT).round() as i32
        } else {
            0
        }
    };
    let sigma = f32::from(key.sigma) / 4.;
    let margin = (3. * sigma).ceil() as i32 + PAD as i32;
    // Bounds in fine pixels, then in whole ones.
    let leans = [lean(-tall), lean(height)];
    // The extra width goes to both sides, because the spacing stays.
    let start = metrics.xmin + i32::from(key.phase) - bold / 2;
    let left = start + leans[0].min(leans[1]);
    let right = start + width + bold + leans[0].max(leans[1]);
    let x0 = left.div_euclid(FINE) - margin;
    let x1 = (right + FINE - 1).div_euclid(FINE) + margin;
    let y0 = (top - tall).div_euclid(FINE) - margin;
    let y1 = (top + height + FINE - 1).div_euclid(FINE) + margin;
    let (columns, rows) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let mut sums = vec![0u32; columns * rows];
    let mut line = vec![0u8; (width + bold) as usize];
    for row in -tall..height {
        line.fill(0);
        // The darkest of the outline moved right and up by the extra width.
        for source in row.max(0)..=(row + tall).min(height - 1) {
            let start = (source * width) as usize;
            for (x, value) in mask[start..start + width as usize].iter().enumerate() {
                if *value > 0 {
                    for target in &mut line[x..=x + bold as usize] {
                        *target = (*target).max(*value);
                    }
                }
            }
        }
        let y = ((top + row).div_euclid(FINE) - y0) as usize;
        let start = start + lean(row);
        for (x, value) in line.iter().enumerate() {
            let x = ((start + x as i32).div_euclid(FINE) - x0) as usize;
            sums[y * columns + x] += u32::from(*value);
        }
    }
    let area = (FINE * FINE) as f32 * 255.;
    let mut coverage: Vec<f32> = sums.iter().map(|sum| *sum as f32 / area).collect();
    if sigma > 0. {
        blur(&mut coverage, columns, sigma);
    }
    let bytes = coverage.iter().map(|value| (value * 255.).round() as u8);
    (
        [columns as u32, rows as u32],
        [x0 as f32, y0 as f32],
        bytes.collect(),
    )
}

fn blur(values: &mut [f32], columns: usize, sigma: f32) {
    let reach = (3. * sigma).ceil() as usize;
    let weights: Vec<f32> = (0..=reach)
        .map(|at| (-0.5 * (at as f32 / sigma).powi(2)).exp())
        .collect();
    let total = weights[0] + 2. * weights[1..].iter().sum::<f32>();
    let rows = values.len() / columns;
    let mut pass = |count: usize, stride: usize, lines: usize, between: usize| {
        let mut source = vec![0.; count];
        for line in 0..lines {
            for (at, value) in source.iter_mut().enumerate() {
                *value = values[line * between + at * stride];
            }
            for at in 0..count {
                let mut sum = source[at] * weights[0];
                for (distance, weight) in weights.iter().enumerate().skip(1) {
                    let before = at.checked_sub(distance).map_or(0., |at| source[at]);
                    let after = source.get(at + distance).copied().unwrap_or(0.);
                    sum += (before + after) * weight;
                }
                values[line * between + at * stride] = sum / total;
            }
        }
    };
    pass(columns, 1, rows, columns);
    pass(rows, columns, columns, 1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ui_html::HudDocument, ui_overlay::UiOverlay};
    use rgine_runtime::Viewport;
    use std::sync::mpsc;

    fn gpu() -> Result<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
        Ok(pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                required_limits: wgpu::Limits::downlevel_webgl2_defaults(),
                ..Default::default()
            },
        ))?)
    }

    /// The pixels of a HUD over black.
    fn draw(hud: &HudDocument, width: u32, height: u32, scale: f32) -> Result<Vec<u8>> {
        let viewport = Viewport {
            width,
            height,
            insets: [0; 4],
        };
        let layout = hud.layout_scaled(viewport, scale)?;
        let (device, queue) = gpu()?;
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[format.remove_srgb_suffix()],
        });
        let view = target.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        }));
        let mut ui = UiOverlay::new(&device, format)?.with_plain_views();
        let extent = [width, height];
        ui.draw(&device, &queue, &mut encoder, &view, &layout, extent, None)?;
        let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(stride * height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            size,
        );
        queue.submit([encoder.finish()]);
        let (send, receive) = mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = send.send(result);
            });
        device.poll(wgpu::PollType::Wait)?;
        receive.recv()??;
        let mapped = buffer.slice(..).get_mapped_range();
        let rows = mapped.chunks(stride as usize);
        Ok(rows
            .flat_map(|row| &row[..width as usize * 4])
            .copied()
            .collect())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn boxes_gradients_shadows_and_text_reach_the_screen() -> Result<()> {
        let hud = HudDocument::parse(
            br"<style>
main{display:grid;grid-template-columns:40px 40px 40px;gap:10px;padding:10px;align-content:start}
div{height:40px}
.a{background:#f00;border:4px solid #0f0;border-radius:20px;box-sizing:border-box}
.b{background:linear-gradient(90deg,#000,#fff)}
.c{background:#00f;box-shadow:0 60px 0 #fff;opacity:.5}
p{position:absolute;left:10px;top:100px;margin:0;font:700 60px/1 system-ui;color:#0ff}
</style><div class='a'></div><div class='b'></div><div class='c'></div><p>&#9632;</p>",
            &[],
        )?;
        let pixels = draw(&hud, 160, 160, 1.)?;
        let at =
            |x: usize, y: usize| <[u8; 3]>::try_from(&pixels[(y * 160 + x) * 4..][..3]).unwrap();
        // Rounded corner, border and fill.
        assert_eq!(at(11, 11), [0, 0, 0]);
        assert_eq!(at(30, 11), [0, 255, 0]);
        assert_eq!(at(30, 30), [255, 0, 0]);
        // Colours mix in sRGB, as in browsers.
        assert!(at(80, 30)[0].abs_diff(128) <= 3 && at(98, 30)[0] > 240);
        assert_eq!(at(130, 30), [0, 0, 128]);
        assert_eq!(at(130, 90), [128, 128, 128]);
        assert_eq!(at(130, 60), [0, 0, 0]);
        // A symbol that only the second bundled font has.
        assert_eq!(at(35, 135), [0, 255, 255]);
        Ok(())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn hud_images_are_reported_and_freed_with_their_scene() -> Result<()> {
        let mut icon = Vec::new();
        png::Encoder::new(&mut icon, 3, 5)
            .write_header()?
            .write_image_data(&[255; 15])?;
        let project = rgine_runtime::Project::read(|path| {
            Ok(match path {
                "game.toml" => br#"version=1
name="HUD memory"
description="Engine-owned HUD fixture"
entry="room"
actions=[]
[scenes]
room="room.json"
[assets]
ui-room={path="room.html"}
icon={path="icon.png"}
"#
                .to_vec(),
                "room.json" => br#"{"id":"room","version":1,"script":"room.rhai","required":["icon"],"entities":[]}"#.to_vec(),
                "room.rhai" => b"fn update(state,event) { #{state:state} }".to_vec(),
                "room.html" => b"<section style='display:flex'><div data-image='icon' style='width:9px;height:9px'></div></section>".to_vec(),
                "icon.png" => icon.clone(),
                _ => anyhow::bail!("unexpected fixture file"),
            })
        })?;
        let game = Session::start(project, 1)?;
        let page = game.assets.payload("ui-room").context("no HUD")?;
        let viewport = Viewport {
            width: 16,
            height: 16,
            insets: [0; 4],
        };
        let layout = HudDocument::parse(page, &[])?.layout_scaled(viewport, 1.)?;
        let (device, queue) = gpu()?;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut ui = UiOverlay::new(&device, format)?;
        assert_eq!(ui.report(Default::default()).live_bytes, 0);
        ui.draw(
            &device,
            &queue,
            &mut encoder,
            &view,
            &layout,
            [16; 2],
            Some(&game),
        )?;
        let shown = ui.report(Default::default());
        ui.release();
        let hidden = ui.report(Default::default());
        assert_eq!(shown.live_bytes - hidden.live_bytes, 3 * 5 * 4);
        assert_eq!((shown.retired_bytes, hidden.retired_bytes), (0, 3 * 5 * 4));
        assert_eq!(ui.report(Default::default()).retired_bytes, 0);
        Ok(())
    }
}
