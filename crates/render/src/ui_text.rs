//! A retained glyph-mask pass for the bounded native HUD subset.
//! Text is rasterized only when its content or viewport layout changes.

use crate::ui_layout::{HudLayout, PlacedHudNode};
use anyhow::{Context, Result, ensure};
use bytemuck::{Pod, Zeroable};
use fontdue::{Font, FontSettings};
use rgine_runtime::Session;
use std::collections::{BTreeMap, btree_map::Entry};
use wgpu::util::DeviceExt;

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
    /// Project fonts of the cached revision, by asset ID.
    fonts: BTreeMap<String, Font>,
    revision: String,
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
            fonts: BTreeMap::new(),
            revision: String::new(),
            cached: None,
            layers: Vec::new(),
        })
    }

    pub(super) fn draw(
        &mut self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        layout: &HudLayout,
        extent: [u32; 2],
        game: Option<&Session>,
    ) -> Result<()> {
        if let Some(game) = game
            && self.revision != game.project.revision
        {
            self.revision.clone_from(&game.project.revision);
            self.fonts.clear();
            self.cached = None;
        }
        if self
            .cached
            .as_ref()
            .is_none_or(|(previous, size)| previous != layout || *size != extent)
        {
            self.layers.clear();
            let mut pixel_budget = 0u64;
            for node in &layout.nodes {
                if node.opacity <= 0. {
                    continue;
                }
                if rich(node) || !self.plain(node, layout) {
                    self.load_font(game, node.font.as_deref())?;
                    let layers =
                        self.rich_layers((device, queue), node, layout, extent, &mut pixel_budget)?;
                    self.layers.extend(layers);
                } else if let Some(layer) =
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
        let mut color = node.color.unwrap_or([1., 1., 1., 1.]);
        color[3] *= node.opacity;
        let mask = Mask {
            coverage,
            stride,
            size: [width, height],
        };
        Ok(Some(self.quad(
            device,
            queue,
            &mask,
            [x, y],
            extent,
            [color; 2],
        )))
    }

    /// Upload one glyph mask. `colors` tint its top and bottom edges.
    fn quad(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mask: &Mask,
        [x, y]: [f32; 2],
        extent: [u32; 2],
        mut colors: [[f32; 4]; 2],
    ) -> Layer {
        let ([width, height], stride) = (mask.size, mask.stride);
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
            &mask.coverage,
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
        let x0 = x / extent[0] as f32 * 2. - 1.;
        let x1 = (x + width as f32) / extent[0] as f32 * 2. - 1.;
        let y0 = 1. - y / extent[1] as f32 * 2.;
        let y1 = 1. - (y + height as f32) / extent[1] as f32 * 2.;
        for color in &mut colors {
            for channel in color[..3].iter_mut().filter(|_| self.srgb_attachment) {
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
            color: colors[usize::from(uv[1] > 0.)],
        });
        let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("HUD text quad"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        Layer {
            _texture: texture,
            bind_group,
            vertices,
        }
    }

    fn load_font(&mut self, game: Option<&Session>, id: Option<&str>) -> Result<()> {
        let Some(id) = id else { return Ok(()) };
        if let Entry::Vacant(slot) = self.fonts.entry(id.to_owned()) {
            let game = game.context("HUD fonts need a running game")?;
            let bytes = game.assets.payload(id).with_context(|| {
                format!("HUD font {id} is not a loaded TTF asset. List it in the scene's required")
            })?;
            slot.insert(
                Font::from_bytes(bytes, FontSettings::default())
                    .map_err(|error| anyhow::anyhow!("invalid HUD font {id}: {error}"))?,
            );
        }
        Ok(())
    }

    /// Whether the text runs from left to right in letters that the bundled
    /// font has. The web canvas shows no other text.
    #[cfg(not(target_arch = "wasm32"))]
    fn plain(&self, node: &PlacedHudNode, layout: &HudLayout) -> bool {
        let known = |character: char| {
            character.is_control() || self.font.lookup_glyph_index(character) != 0
        };
        let text = node.text.as_deref().unwrap_or_default();
        node.font.is_some() || !layout.rtl && text.chars().all(known)
    }

    #[cfg(target_arch = "wasm32")]
    fn plain(&self, _: &PlacedHudNode, _: &HudLayout) -> bool {
        true
    }

    #[cfg(target_arch = "wasm32")]
    fn shaped_glyphs(&self, _: &PlacedHudNode, _: &HudLayout) -> Result<Vec<Placed>> {
        Ok(Vec::new())
    }

    /// Glyphs of a text in any script.
    #[cfg(not(target_arch = "wasm32"))]
    fn shaped_glyphs(&self, node: &PlacedHudNode, layout: &HudLayout) -> Result<Vec<Placed>> {
        use rgine_host::{ui_flow::shape_lines, ui_shape::FontSet};
        let fonts = match &layout.fonts {
            Some(fonts) => std::sync::Arc::clone(fonts),
            None => FontSet::bundled()?,
        };
        let text: Vec<char> = node.text.iter().flat_map(|text| text.chars()).collect();
        let text = &text[..text.len().min(1024)];
        // Where each colour starts.
        let mut starts = vec![0];
        for (count, _) in &node.runs {
            starts.push((starts[starts.len() - 1] + count).min(text.len()));
        }
        let parts = starts.iter().enumerate().map(|(part, start)| {
            let end = starts.get(part + 1).copied().unwrap_or(text.len());
            text[*start..end].iter().collect()
        });
        let parts: Vec<String> = parts.collect();
        let size = node.font_size.unwrap_or(16.);
        // Text without any other style keeps clear of the edges of its box.
        let inset = if rich(node) { 0. } else { PLAIN_INSET };
        let limit = if node.wrap {
            node.rect.width
        } else {
            f32::INFINITY
        };
        let parts = parts.iter().map(String::as_str);
        let lines = shape_lines(parts, size, layout.rtl, limit, &fonts);
        let metrics = self
            .font
            .horizontal_line_metrics(size)
            .context("HUD font has no horizontal metrics")?;
        let top = if node.text_centered {
            let block = metrics.new_line_size * lines.len() as f32;
            node.rect.y + (node.rect.height - block) / 2.
        } else {
            node.rect.y + inset
        };
        let mut placed = Vec::new();
        for (row, line) in lines.iter().enumerate() {
            let space = node.rect.width - line.width;
            let left = node.rect.x
                + if node.text_centered {
                    space / 2.
                } else if layout.rtl {
                    space - inset
                } else {
                    inset
                };
            let baseline = top + metrics.ascent + metrics.new_line_size * row as f32;
            for (part, glyph) in &line.glyphs {
                let font = &fonts.face(glyph.face).outlines;
                let (shape, bitmap) = font.rasterize_indexed(glyph.index, size);
                let x = (left + glyph.at[0]).round() as i32 + shape.xmin;
                let y = (baseline + glyph.at[1]).round() as i32 - shape.ymin - shape.height as i32;
                placed.push((starts[*part], x, y, shape, bitmap));
            }
        }
        Ok(placed)
    }

    /// Glyphs of one font without joining, from left to right. The first line
    /// starts exactly at the node's edge, or at its centre.
    fn simple_glyphs(
        &self,
        node: &PlacedHudNode,
        characters: &[char],
        size: f32,
    ) -> Result<Vec<Placed>> {
        let font = node.font.as_ref().map_or(&self.font, |id| &self.fonts[id]);
        let metrics = font
            .horizontal_line_metrics(size)
            .context("HUD font has no horizontal metrics")?;
        let limit = if node.wrap {
            node.rect.width
        } else {
            f32::INFINITY
        };
        let lines = break_lines(font, characters, size, limit);
        let block = metrics.new_line_size * lines.len() as f32;
        let top = if node.text_centered {
            node.rect.y + (node.rect.height - block) / 2.
        } else {
            node.rect.y
        };
        let mut glyphs = Vec::new();
        for (row, line) in lines.iter().enumerate() {
            let left = if node.text_centered {
                node.rect.x + (node.rect.width - line.width) / 2.
            } else {
                node.rect.x
            };
            let baseline = top + metrics.ascent + metrics.new_line_size * row as f32;
            for &(index, pen) in &line.glyphs {
                let (shape, bitmap) = font.rasterize(characters[index], size);
                let x = (left + pen).round() as i32 + shape.xmin;
                let y = baseline.round() as i32 - shape.ymin - shape.height as i32;
                glyphs.push((index, x, y, shape, bitmap));
            }
        }
        Ok(glyphs)
    }

    /// Text with a project font, wrapping, a shadow, coloured runs or another
    /// script.
    fn rich_layers(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        node: &PlacedHudNode,
        layout: &HudLayout,
        extent: [u32; 2],
        pixel_budget: &mut u64,
    ) -> Result<Vec<Layer>> {
        let Some(text) = node.text.as_deref() else {
            return Ok(Vec::new());
        };
        let size = node.font_size.unwrap_or(16.);
        ensure!(
            size.is_finite() && (1. ..=512.).contains(&size),
            "invalid HUD font size"
        );
        let characters: Vec<char> = text.chars().take(1024).collect();
        let glyphs = if self.plain(node, layout) {
            self.simple_glyphs(node, &characters, size)?
        } else {
            self.shaped_glyphs(node, layout)?
        };
        let base = node.color.unwrap_or([1.; 4]);
        let mut passes = Vec::new();
        if let Some(shadow) = node.shadow {
            passes.push((
                0..characters.len(),
                shadow.offset.map(f32::round),
                [shadow.color; 2],
            ));
        }
        if node.runs.is_empty() {
            let end = node.color_end.unwrap_or(base);
            passes.push((0..characters.len(), [0.; 2], [base, end]));
        }
        let mut start = 0;
        for &(count, color) in &node.runs {
            passes.push((start..start + count, [0.; 2], [color; 2]));
            start += count;
        }
        let max = device.limits().max_texture_dimension_2d;
        let mut layers = Vec::new();
        for (range, offset, mut colors) in passes {
            let parts = || {
                glyphs
                    .iter()
                    .filter(|(index, _, _, shape, _)| range.contains(index) && shape.width > 0)
            };
            let Some(x0) = parts().map(|part| part.1).min() else {
                continue;
            };
            let y0 = parts().map(|part| part.2).min().unwrap_or(0);
            let right = parts().map(|part| part.1 + part.3.width as i32).max();
            let bottom = parts().map(|part| part.2 + part.3.height as i32).max();
            // A clear border keeps linear sampling away from the edge.
            let width = (right.unwrap_or(x0) - x0 + 2) as u32;
            let height = (bottom.unwrap_or(y0) - y0 + 2) as u32;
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
            for (_, x, y, shape, bitmap) in parts() {
                let origin = (y - y0 + 1) as usize * stride as usize + (x - x0 + 1) as usize;
                for (row, source) in bitmap.chunks_exact(shape.width).enumerate() {
                    let at = origin + row * stride as usize;
                    for (target, value) in coverage[at..].iter_mut().zip(source) {
                        *target = (*target).max(*value);
                    }
                }
            }
            for color in &mut colors {
                color[3] *= node.opacity;
            }
            let mask = Mask {
                coverage,
                stride,
                size: [width, height],
            };
            let origin = [(x0 - 1) as f32 + offset[0], (y0 - 1) as f32 + offset[1]];
            layers.push(self.quad(device, queue, &mask, origin, extent, colors));
        }
        Ok(layers)
    }
}

/// Space around text without any other style.
#[cfg(not(target_arch = "wasm32"))]
const PLAIN_INSET: f32 = 12.;

/// Character index, left and top edge, size and coverage of a glyph.
type Placed = (usize, i32, i32, fontdue::Metrics, Vec<u8>);

struct Mask {
    coverage: Vec<u8>,
    stride: u32,
    size: [u32; 2],
}

fn rich(node: &PlacedHudNode) -> bool {
    node.font.is_some()
        || node.wrap
        || node.shadow.is_some()
        || node.color_end.is_some()
        || !node.runs.is_empty()
}

#[derive(Debug, Default)]
struct Line {
    /// Character index and pen position.
    glyphs: Vec<(usize, f32)>,
    width: f32,
}

/// Break at spaces so that each line fits `limit`. A longer word keeps its
/// own line. A newline always breaks.
fn break_lines(font: &Font, text: &[char], size: f32, limit: f32) -> Vec<Line> {
    let mut lines = vec![Line::default()];
    let (mut pen, mut previous) = (0f32, None);
    let mut word = None;
    for (index, &character) in text.iter().enumerate() {
        if character == '\n' {
            lines.push(Line::default());
            (pen, previous, word) = (0., None, None);
            continue;
        }
        if let Some(previous) = previous {
            pen += font
                .horizontal_kern(previous, character, size)
                .unwrap_or(0.);
        }
        let advance = font.metrics(character, size).advance_width;
        let line = lines.last_mut().expect("a line always exists");
        if character == ' ' {
            line.glyphs.push((index, pen));
            word = Some((line.glyphs.len(), line.width));
        } else {
            if pen + advance > limit
                && let Some((start, width)) = word.take()
            {
                let moved = line.glyphs.split_off(start);
                line.width = width;
                let origin = moved.first().map_or(pen, |glyph| glyph.1);
                pen -= origin;
                lines.push(Line {
                    glyphs: moved.into_iter().map(|(i, x)| (i, x - origin)).collect(),
                    width: 0.,
                });
            }
            let line = lines.last_mut().expect("a line always exists");
            line.glyphs.push((index, pen));
            line.width = pen + advance;
        }
        pen += advance;
        previous = Some(character);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_break_at_spaces_and_newlines() {
        let bytes = include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf") as &[u8];
        let font = Font::from_bytes(bytes, FontSettings::default()).unwrap();
        let split = |text: &str, limit| {
            let text: Vec<char> = text.chars().collect();
            let lines = break_lines(&font, &text, 16., limit);
            for line in &lines {
                assert!(line.glyphs.first().is_none_or(|glyph| glyph.1 == 0.));
            }
            lines
                .iter()
                .map(|line| line.glyphs.iter().map(|glyph| text[glyph.0]).collect())
                .collect::<Vec<String>>()
        };
        assert_eq!(split("one two three", f32::INFINITY), ["one two three"]);
        assert_eq!(split("one two three", 66.), ["one two ", "three"]);
        assert_eq!(split("unbreakable two", 20.), ["unbreakable ", "two"]);
        assert_eq!(split("a\nb", 200.), ["a", "b"]);
    }
}
