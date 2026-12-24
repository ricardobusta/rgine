use crate::ui_image::ImageOverlay;
use crate::ui_layout::HudLayout;
use crate::ui_text::TextOverlay;
use anyhow::Result;
use bytemuck::{Pod, Zeroable};
use rgine_runtime::{GpuWork, Session};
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
    reported_bytes: u64,
    #[cfg(not(target_arch = "wasm32"))]
    flow: Flow,
}

/// Draws HUDs with document layout. It is made for the first one.
#[cfg(not(target_arch = "wasm32"))]
struct Flow {
    format: wgpu::TextureFormat,
    overlay: Option<crate::ui_flow::FlowOverlay>,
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
            reported_bytes: 0,
            #[cfg(not(target_arch = "wasm32"))]
            flow: Flow {
                format,
                overlay: None,
            },
        })
    }

    /// Mix translucent colours as browsers do, on targets that also allow
    /// views without the sRGB conversion.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn with_plain_views(mut self) -> Self {
        self.flow.format = self.flow.format.remove_srgb_suffix();
        self
    }

    /// Free what the HUD of an earlier scene used.
    #[cfg_attr(
        not(target_arch = "wasm32"),
        allow(dead_code, reason = "only players keep a HUD between frames")
    )]
    pub(crate) fn release(&mut self) {
        self.images.release();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(overlay) = &mut self.flow.overlay {
            overlay.release();
        }
    }

    /// Add HUD images, and the glyphs and gradients of document layout, to the
    /// renderer's report.
    #[cfg_attr(
        not(target_arch = "wasm32"),
        allow(dead_code, reason = "only players keep a HUD between frames")
    )]
    pub(crate) fn report(&mut self, mut work: GpuWork) -> GpuWork {
        let bytes = self.images.image_bytes;
        #[cfg(not(target_arch = "wasm32"))]
        let bytes = bytes + self.flow.overlay.as_ref().map_or(0, |o| o.gpu_bytes());
        work.live_bytes += bytes;
        work.retired_bytes += self.reported_bytes.saturating_sub(bytes);
        self.reported_bytes = bytes;
        work
    }

    /// A HUD with document layout comes first, in its own order. Then boxes are
    /// painted, then images, then text. Without a game only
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
        #[cfg(not(target_arch = "wasm32"))]
        if !layout.paint.is_empty() {
            let format = self.flow.format;
            let overlay = self
                .flow
                .overlay
                .get_or_insert_with(|| crate::ui_flow::FlowOverlay::new(device, format));
            let plain = view.texture().create_view(&wgpu::TextureViewDescriptor {
                format: Some(format),
                usage: Some(wgpu::TextureUsages::RENDER_ATTACHMENT),
                ..Default::default()
            });
            overlay.draw(
                (device, queue),
                encoder,
                &plain,
                &layout.paint,
                extent,
                game,
            )?;
        } else if let Some(overlay) = &mut self.flow.overlay {
            overlay.release();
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
