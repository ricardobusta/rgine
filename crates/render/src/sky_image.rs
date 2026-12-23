//! A panorama drawn behind the scene in place of the sky gradient.

use rgine_runtime::Image;
use wgpu::util::DeviceExt;

pub(crate) struct SkyImage {
    pipeline: wgpu::RenderPipeline,
    image: wgpu::BindGroup,
}

impl SkyImage {
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        image: &Image,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sky image"),
            source: wgpu::ShaderSource::Wgsl(include_str!("sky_image.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky image"),
            layout: None,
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
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            cache: None,
            multiview: None,
        });
        let texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("sky image"),
                size: wgpu::Extent3d {
                    width: image.width,
                    height: image.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                // Without an sRGB target the stored colours are already final.
                format: if format.is_srgb() {
                    wgpu::TextureFormat::Rgba8UnormSrgb
                } else {
                    wgpu::TextureFormat::Rgba8Unorm
                },
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &image.rgba,
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sky image"),
            address_mode_u: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let image = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky image"),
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
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        Self { pipeline, image }
    }

    /// The panorama seen through one camera.
    pub(crate) fn bindings(&self, device: &wgpu::Device, camera: &wgpu::Buffer) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky image camera"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera.as_entire_binding(),
            }],
        })
    }

    pub(crate) fn bind(&self, pass: &mut wgpu::RenderPass<'_>, camera: &wgpu::BindGroup) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, &self.image, &[]);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use crate::capture;
    use anyhow::{Result, bail};
    use rgine_runtime::{Input, Project, Session, Viewport};

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn panorama_columns_turn_from_minus_z_to_plus_x() -> Result<()> {
        // Red and green on the left half, blue and white on the right.
        let mut sky = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut sky, 4, 1);
            encoder.set_color(png::ColorType::Rgb);
            encoder
                .write_header()?
                .write_image_data(&[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255])?;
        }
        let look = |yaw: f32| -> Result<[[u8; 3]; 2]> {
            let project = Project::read(|path| {
                Ok(match path {
                    "game.toml" => br#"version=1
name="Sky probe"
description="Engine-owned sky image verification"
entry="room"
actions=[]
[scenes]
room="room.json"
[assets.sky]
path="sky.png"
"#
                    .to_vec(),
                    "room.json" => br#"{"id":"room","version":1,"script":"room.rhai","sky":[[0,0,0],[0,0,0]],"sky_image":"sky","entities":[]}"#.to_vec(),
                    "room.rhai" => format!("fn update(s,e) {{ #{{state:s, camera:[0.0,0.0,0.0,{yaw:.1},0.0]}} }}").into_bytes(),
                    "sky.png" => sky.clone(),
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
            Ok([30, 130].map(|x| {
                let i = (60 * 160 + x) * 4;
                [pixels[i], pixels[i + 1], pixels[i + 2]]
            }))
        };
        let [left, right] = look(0.)?;
        assert!(left[1] > 200 && left[2] < left[1], "{left:?}");
        assert!(right[2] > 200 && right[1] < right[2], "{right:?}");
        // Behind the viewer, white meets red where the panorama wraps.
        let [left, right] = look(180.)?;
        assert!(left.iter().all(|c| *c > 100), "{left:?}");
        assert!(right[0] > 200 && right[1] < 200, "{right:?}");
        Ok(())
    }
}
