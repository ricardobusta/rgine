//! Project images stretched over HUD nodes. Textures stay until the project
//! revision or the scene changes.

use crate::ui_layout::HudLayout;
use anyhow::{Context, Result, ensure};
use bytemuck::{Pod, Zeroable};
use rgine_runtime::Session;
use std::collections::BTreeMap;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    opacity: f32,
    /// 1 when the target blends linear colours.
    linear: f32,
}

pub(crate) struct ImageOverlay {
    pipeline: wgpu::RenderPipeline,
    samplers: [wgpu::Sampler; 2],
    texture_format: wgpu::TextureFormat,
    owner: (String, String),
    images: BTreeMap<(String, bool), wgpu::BindGroup>,
    pub(crate) image_bytes: u64,
}

impl ImageOverlay {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("HUD image"),
            source: wgpu::ShaderSource::Wgsl(include_str!("ui_image.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("HUD image"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32, 3 => Float32],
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
        let samplers = [wgpu::FilterMode::Linear, wgpu::FilterMode::Nearest].map(|filter| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("HUD image sampler"),
                mag_filter: filter,
                min_filter: filter,
                ..Default::default()
            })
        });
        Self {
            pipeline,
            samplers,
            // Without an sRGB target the stored colours are already final.
            texture_format: if format.is_srgb() {
                wgpu::TextureFormat::Rgba8UnormSrgb
            } else {
                wgpu::TextureFormat::Rgba8Unorm
            },
            owner: Default::default(),
            images: BTreeMap::new(),
            image_bytes: 0,
        }
    }

    /// Free the images of a HUD that no longer shows.
    pub(crate) fn release(&mut self) {
        self.images.clear();
        self.image_bytes = 0;
    }

    pub(crate) fn draw(
        &mut self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        layout: &HudLayout,
        extent: [u32; 2],
        game: Option<&Session>,
    ) -> Result<()> {
        if let Some(game) = game
            && (self.owner.0 != game.project.revision || self.owner.1 != game.frame.scene)
        {
            self.owner = (game.project.revision.clone(), game.frame.scene.clone());
            self.release();
        }
        let [width, height] = extent.map(|axis| axis as f32);
        let (mut vertices, mut keys) = (Vec::new(), Vec::new());
        for node in &layout.nodes {
            let Some(id) = &node.image else { continue };
            if node.opacity <= 0. || node.rect.width <= 0. || node.rect.height <= 0. {
                continue;
            }
            let key = (id.clone(), node.pixelated);
            if !self.images.contains_key(&key) {
                let game = game.context("HUD images need a running game")?;
                let group = self.load(device, queue, game, id, node.pixelated)?;
                self.images.insert(key.clone(), group);
            }
            keys.push(key);
            let x0 = node.rect.x / width * 2. - 1.;
            let x1 = (node.rect.x + node.rect.width) / width * 2. - 1.;
            let y0 = 1. - node.rect.y / height * 2.;
            let y1 = 1. - (node.rect.y + node.rect.height) / height * 2.;
            for (position, uv) in [
                ([x0, y0], [0., 0.]),
                ([x0, y1], [0., 1.]),
                ([x1, y0], [1., 0.]),
                ([x1, y0], [1., 0.]),
                ([x0, y1], [0., 1.]),
                ([x1, y1], [1., 1.]),
            ] {
                vertices.push(Vertex {
                    position,
                    uv,
                    opacity: node.opacity,
                    linear: f32::from(self.texture_format.is_srgb()),
                });
            }
        }
        if vertices.is_empty() {
            return Ok(());
        }
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("HUD images"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("HUD images"),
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
        for (index, key) in (0u32..).zip(&keys) {
            pass.set_bind_group(0, &self.images[key], &[]);
            pass.draw(index * 6..index * 6 + 6, 0..1);
        }
        Ok(())
    }

    fn load(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        game: &Session,
        id: &str,
        pixelated: bool,
    ) -> Result<wgpu::BindGroup> {
        let texture = texture((device, queue), game, id, self.texture_format)?;
        self.image_bytes += bytes(&texture);
        Ok(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("HUD image"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(
                        &self.samplers[usize::from(pixelated)],
                    ),
                },
            ],
        }))
    }
}

/// A project image on the GPU, with its first texel at the top left.
/// Size of a texture with one level.
pub(crate) fn bytes(texture: &wgpu::Texture) -> u64 {
    let texel = texture.format().block_copy_size(None).unwrap_or(0);
    u64::from(texture.width()) * u64::from(texture.height()) * u64::from(texel)
}

pub(crate) fn texture(
    (device, queue): (&wgpu::Device, &wgpu::Queue),
    game: &Session,
    id: &str,
    format: wgpu::TextureFormat,
) -> Result<wgpu::Texture> {
    let image = game.assets.image(id).with_context(|| {
        format!("HUD image {id} is not a loaded PNG asset. List it in the scene's required")
    })?;
    let max = device.limits().max_texture_dimension_2d;
    ensure!(
        image.width <= max && image.height <= max,
        "HUD image {id} exceeds the GPU texture limit"
    );
    Ok(device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("HUD image"),
            size: wgpu::Extent3d {
                width: image.width,
                height: image.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &image.rgba,
    ))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use crate::capture;
    use anyhow::{Result, bail};
    use rgine_runtime::{Input, Project, Session, Viewport};

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn images_fonts_and_opacity_reach_the_capture() -> Result<()> {
        let mut icon = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut icon, 2, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder
                .write_header()?
                .write_image_data(&[255, 0, 0, 255, 0, 0, 0, 128])?;
        }
        let project = Project::read(|path| {
            Ok(match path {
                "game.toml" => br#"version=1
name="HUD media probe"
description="Engine-owned HUD fixture"
entry="room"
actions=["go"]
[scenes]
room="room.json"
[assets]
ui-room={path="room.html"}
icon={path="icon.png"}
title={path="title.ttf"}
"#
                .to_vec(),
                "room.json" => br#"{"id":"room","version":1,"script":"room.rhai","required":["icon","title"],"entities":[]}"#.to_vec(),
                "room.rhai" => br##"fn update(state,event) { #{state:#{half:0.5, words:[#{text:"MM", color:"#00ff00"}, #{text:"MM", color:"#0000ff"}]}} }"##.to_vec(),
                "room.html" => br#"<style>div{position:absolute;top:0;height:20px}p{position:absolute;font-family:"title";left:0;top:20px;width:80px;height:40px;font-size:20px}</style><section data-reference="80x60" style="position:absolute;inset:0"><div style="left:0;width:80px;background:#fff"></div><div style="left:0;width:40px;image-rendering:pixelated" data-image="icon"></div><div style="left:40px;width:40px;image-rendering:pixelated" data-image="icon" data-opacity="half"></div><p data-bind="words"></p></section>"#.to_vec(),
                "icon.png" => icon.clone(),
                "title.ttf" => include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf").to_vec(),
                _ => bail!("unexpected fixture file"),
            })
        })?;
        let mut game = Session::start(project, 1)?;
        game.step(&Input {
            viewport: Some(Viewport {
                width: 160,
                height: 120,
                insets: [0; 4],
            }),
            ..Default::default()
        })?;
        let image = capture(&game)?;
        let mut reader = png::Decoder::new(std::io::Cursor::new(image.png)).read_info()?;
        let mut pixels = vec![0; reader.output_buffer_size().expect("fixture size")];
        reader.next_frame(&mut pixels)?;
        let at = |x: usize, y: usize| {
            let i = (y * 160 + x) * 4;
            [pixels[i], pixels[i + 1], pixels[i + 2]]
        };
        // Sharp halves: red, then black that lets half of the white through.
        assert_eq!(at(38, 20), [255, 0, 0]);
        let shade = at(42, 20);
        assert!((120..=135).contains(&shade[0]), "{shade:?}");
        let faint = at(100, 20);
        assert!(faint[0] == 255 && faint[1] > 150, "{faint:?}");
        // The coloured parts share one line.
        let ink = |channel: usize, columns: std::ops::Range<usize>| {
            (40..120)
                .flat_map(|y| columns.clone().map(move |x| (x, y)))
                .filter(|&(x, y)| at(x, y)[channel] > 200)
                .count()
        };
        assert!(ink(1, 0..70) > 100 && ink(2, 74..150) > 100);
        assert_eq!((ink(2, 0..68), ink(1, 80..160)), (0, 0));
        Ok(())
    }
}
