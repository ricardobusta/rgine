use crate::ui_image::ImageOverlay;
use crate::ui_layout::HudLayout;
use crate::ui_text::TextOverlay;
use anyhow::Result;
use bytemuck::{Pod, Zeroable};
use rgine_runtime::Session;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 2],
    color: [f32; 4],
}

pub(crate) struct UiOverlay {
    pipeline: wgpu::RenderPipeline,
    srgb_attachment: bool,
    images: ImageOverlay,
    text: TextOverlay,
}

impl UiOverlay {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Result<Self> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("native HUD overlay"),
            source: wgpu::ShaderSource::Wgsl(include_str!("ui_overlay.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("native HUD overlay"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4],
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
        Ok(Self {
            pipeline,
            srgb_attachment: format.is_srgb(),
            images: ImageOverlay::new(device, format),
            text: TextOverlay::new(device, format)?,
        })
    }

    /// Boxes are painted first, then images, then text. Without a game only
    /// layouts that use no project assets can be drawn, as in the error window.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        layout: &HudLayout,
        extent: [u32; 2],
        game: Option<&Session>,
    ) -> Result<()> {
        let mut vertices = Vec::new();
        let [width, height] = extent.map(|axis| axis as f32);
        if width == 0. || height == 0. {
            return Ok(());
        }
        for node in &layout.nodes {
            let Some(mut color) = node.background else {
                continue;
            };
            color[3] *= node.opacity;
            if color[3] <= 0. || node.rect.width <= 0. || node.rect.height <= 0. {
                continue;
            }
            if self.srgb_attachment {
                for channel in &mut color[..3] {
                    *channel = if *channel <= 0.04045 {
                        *channel / 12.92
                    } else {
                        ((*channel + 0.055) / 1.055).powf(2.4)
                    };
                }
            }
            let x0 = node.rect.x / width * 2. - 1.;
            let x1 = (node.rect.x + node.rect.width) / width * 2. - 1.;
            let y0 = 1. - node.rect.y / height * 2.;
            let y1 = 1. - (node.rect.y + node.rect.height) / height * 2.;
            for position in [[x0, y0], [x0, y1], [x1, y0], [x1, y0], [x0, y1], [x1, y1]] {
                vertices.push(Vertex { position, color });
            }
        }
        if !vertices.is_empty() {
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("native HUD boxes"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("native HUD boxes"),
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
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..vertices.len() as u32, 0..1);
        }
        self.images
            .draw((device, queue), encoder, view, layout, extent, game)?;
        self.text
            .draw((device, queue), encoder, view, layout, extent, game)?;
        Ok(())
    }
}
