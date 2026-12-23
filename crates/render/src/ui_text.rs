//! A retained glyph-mask pass for the bounded native HUD subset.
//! Text is rasterized only when its content or viewport layout changes.

use crate::ui_layout::{HudLayout, PlacedHudNode};
use anyhow::{Context, Result, ensure};
use bytemuck::{Pod, Zeroable};
use fontdue::{Font, FontSettings};
use std::sync::OnceLock;
use wgpu::util::DeviceExt;

/// Largest display scale and texture size in the portable browser profile.
const PORTABLE_SCALE: f32 = 2.;
const PORTABLE_TEXTURE: u32 = 2048;

/// Whether one unshaped line of text fits the bundled font and glyph texture
/// at every browser display scale. `size` is the authored font size.
pub(crate) fn supports_simple_text(text: &str, size: f32) -> bool {
    static FONT: OnceLock<Option<Font>> = OnceLock::new();
    let Some(font) = FONT
        .get_or_init(|| {
            Font::from_bytes(
                include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf") as &[u8],
                FontSettings::default(),
            )
            .ok()
        })
        .as_ref()
    else {
        return false;
    };
    let size = size * PORTABLE_SCALE;
    if !(1. ..=512.).contains(&size)
        || text.chars().count() > 1024
        || !text.chars().all(|character| {
            !character.is_control()
                && !needs_shaping(character)
                && font.lookup_glyph_index(character) != 0
        })
    {
        return false;
    }
    let mut width = 0f32;
    let mut previous = None;
    for character in text.chars() {
        if let Some(previous) = previous {
            width += font
                .horizontal_kern(previous, character, size)
                .unwrap_or(0.);
        }
        width += font.metrics(character, size).advance_width;
        // Leave room for the glyph padding and fractional display scales.
        if width.ceil() as u32 + 32 > PORTABLE_TEXTURE {
            return false;
        }
        previous = Some(character);
    }
    true
}

/// Combining marks, joiners and directional controls in the bundled font.
fn needs_shaping(character: char) -> bool {
    matches!(
        character,
        '\u{300}'..='\u{36f}'
            | '\u{483}'..='\u{489}'
            | '\u{1ab0}'..='\u{1aff}'
            | '\u{1dc0}'..='\u{1dff}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{20d0}'..='\u{20ff}'
            | '\u{fe20}'..='\u{fe2f}'
    )
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
}

struct Layer {
    _texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    vertices: wgpu::Buffer,
}

pub(super) struct TextOverlay {
    font: Font,
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    srgb_attachment: bool,
    cached: Option<(HudLayout, [u32; 2])>,
    layers: Vec<Layer>,
}

impl TextOverlay {
    pub(super) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Result<Self> {
        let font = Font::from_bytes(
            include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf") as &[u8],
            FontSettings::default(),
        )
        .map_err(|error| anyhow::anyhow!("invalid bundled HUD font: {error}"))?;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("native HUD text"),
            source: wgpu::ShaderSource::Wgsl(include_str!("ui_text.wgsl").into()),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("HUD glyph mask layout"),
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
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("HUD text pipeline layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("HUD text pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4],
                }],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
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
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            cache: None,
            multiview: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("HUD glyph sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Ok(Self {
            font,
            pipeline,
            bind_group_layout,
            sampler,
            srgb_attachment: format.is_srgb(),
            cached: None,
            layers: Vec::new(),
        })
    }

    pub(super) fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        layout: &HudLayout,
        extent: [u32; 2],
    ) -> Result<()> {
        if self
            .cached
            .as_ref()
            .is_none_or(|(previous, size)| previous != layout || *size != extent)
        {
            self.layers.clear();
            let mut pixel_budget = 0u64;
            for node in &layout.nodes {
                if let Some(layer) =
                    self.make_layer(device, queue, node, extent, &mut pixel_budget)?
                {
                    self.layers.push(layer);
                }
            }
            self.cached = Some((layout.clone(), extent));
        }
        if self.layers.is_empty() {
            return Ok(());
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("HUD glyphs"),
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
        for layer in &self.layers {
            pass.set_bind_group(0, &layer.bind_group, &[]);
            pass.set_vertex_buffer(0, layer.vertices.slice(..));
            pass.draw(0..6, 0..1);
        }
        Ok(())
    }

    fn make_layer(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        node: &PlacedHudNode,
        extent: [u32; 2],
        pixel_budget: &mut u64,
    ) -> Result<Option<Layer>> {
        let Some(text) = node.text.as_deref() else {
            return Ok(None);
        };
        let size = node.font_size.unwrap_or(16.);
        ensure!(
            size.is_finite() && (1. ..=512.).contains(&size),
            "invalid HUD font size"
        );
        ensure!(
            text.chars().count() <= 1024,
            "HUD text node exceeds 1024 characters"
        );
        let line = self
            .font
            .horizontal_line_metrics(size)
            .context("HUD font has no horizontal metrics")?;
        let max = device.limits().max_texture_dimension_2d;
        ensure!(
            line.new_line_size.ceil() as u32 + 16 <= max,
            "HUD text exceeds GPU texture limit"
        );
        let mut pen = 0f32;
        let mut previous = None;
        let mut glyphs = Vec::new();
        for character in text.chars() {
            if let Some(previous) = previous {
                pen += self
                    .font
                    .horizontal_kern(previous, character, size)
                    .unwrap_or(0.);
            }
            let (metrics, bitmap) = self.font.rasterize(character, size);
            glyphs.push((pen, metrics, bitmap));
            pen += metrics.advance_width;
            ensure!(
                pen.is_finite() && pen.ceil() as u32 + 16 <= max,
                "HUD text exceeds GPU texture limit"
            );
            previous = Some(character);
        }
        let width = (pen.ceil() as u32).saturating_add(16).max(1);
        let height = (line.new_line_size.ceil() as u32).saturating_add(16).max(1);
        ensure!(
            width <= max && height <= max,
            "HUD text exceeds GPU texture limit"
        );
        *pixel_budget += u64::from(width) * u64::from(height);
        ensure!(
            *pixel_budget <= 16_777_216,
            "HUD text texture budget exceeded"
        );
        let stride = width.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let mut coverage = vec![0u8; stride as usize * height as usize];
        let baseline = line.ascent.ceil() as i32 + 8;
        for (pen, metrics, bitmap) in glyphs {
            let left = pen.round() as i32 + metrics.xmin + 8;
            let top = baseline - metrics.ymin - metrics.height as i32;
            for y in 0..metrics.height {
                for x in 0..metrics.width {
                    let (px, py) = (left + x as i32, top + y as i32);
                    if px >= 0 && py >= 0 && px < width as i32 && py < height as i32 {
                        let index = py as usize * stride as usize + px as usize;
                        coverage[index] = coverage[index].max(bitmap[y * metrics.width + x]);
                    }
                }
            }
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("HUD text mask"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            texture.as_image_copy(),
            &coverage,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("HUD text mask binding"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        let rect = node.rect;
        let x = if node.text_centered {
            rect.x + (rect.width - width as f32) / 2.
        } else {
            rect.x + 4.
        };
        let y = if node.text_centered {
            rect.y + (rect.height - height as f32) / 2.
        } else {
            rect.y + 4.
        };
        let x0 = x / extent[0] as f32 * 2. - 1.;
        let x1 = (x + width as f32) / extent[0] as f32 * 2. - 1.;
        let y0 = 1. - y / extent[1] as f32 * 2.;
        let y1 = 1. - (y + height as f32) / extent[1] as f32 * 2.;
        let mut color = node.color.unwrap_or([1., 1., 1., 1.]);
        if self.srgb_attachment {
            for channel in &mut color[..3] {
                *channel = if *channel <= 0.04045 {
                    *channel / 12.92
                } else {
                    ((*channel + 0.055) / 1.055).powf(2.4)
                };
            }
        }
        let points = [
            ([x0, y0], [0., 0.]),
            ([x0, y1], [0., 1.]),
            ([x1, y0], [1., 0.]),
            ([x1, y0], [1., 0.]),
            ([x0, y1], [0., 1.]),
            ([x1, y1], [1., 1.]),
        ];
        let vertices = points.map(|(position, uv)| Vertex {
            position,
            uv,
            color,
        });
        let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("HUD text quad"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        Ok(Some(Layer {
            _texture: texture,
            bind_group,
            vertices,
        }))
    }
}
