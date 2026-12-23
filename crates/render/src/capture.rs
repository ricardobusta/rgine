use super::*;
use crate::{ui_html::HudDocument, ui_overlay::UiOverlay};
use anyhow::Context;
use std::sync::mpsc;

pub struct Capture {
    pub png: Vec<u8>,
    pub backend: String,
    pub adapter: String,
}

pub fn capture(game: &Session) -> Result<Capture> {
    let width = game.frame.viewport.width;
    let height = game.frame.viewport.height;
    anyhow::ensure!(
        width <= 4096 && height <= 4096,
        "capture size limited to 4096 on each axis"
    );
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
    let info = adapter.get_info();
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut render = pollster::block_on(Renderer::new(&adapter, format, size, false))?;
    let target = render.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("capture"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = render.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (stride * height) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let view = target.create_view(&Default::default());
    let mut encoder = render.draw(game, &view, None);
    let hud_id = format!("ui-{}", game.frame.scene);
    if game.project.manifest.assets.contains_key(&hud_id) {
        let bytes = game
            .assets
            .payload(&hud_id)
            .with_context(|| format!("HUD asset {hud_id} is not resident for capture"))?;
        let hud = HudDocument::parse(bytes, &game.project.manifest.actions)?
            .layout(game.frame.viewport)?;
        UiOverlay::new(&render.device, format)?.draw(
            &render.device,
            &render.queue,
            &mut encoder,
            &view,
            &hud,
            [width, height],
        )?;
    }
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: Some(height),
            },
        },
        size,
    );
    render.queue.submit([encoder.finish()]);
    let (send, recv) = mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = send.send(r);
    });
    render.device.poll(wgpu::PollType::Wait)?;
    recv.recv()??;
    let mapped = buffer.slice(..).get_mapped_range();
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for row in mapped.chunks_exact(stride as usize) {
        pixels.extend_from_slice(&row[..(width * 4) as usize]);
    }
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&pixels)?;
    Ok(Capture {
        png,
        backend: format!("{:?}", info.backend),
        adapter: info.name,
    })
}
