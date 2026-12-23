//! Tint, hue and distance blur over the finished world, before the HUD.
use rgine_runtime::ViewVolume;

pub struct ViewEffect {
    pub size: wgpu::Extent3d,
    pub color: wgpu::TextureView,
    pub depth: wgpu::TextureView,
    settings: wgpu::Buffer,
    bindings: wgpu::BindGroup,
    pipeline: wgpu::RenderPipeline,
}

impl ViewEffect {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, size: wgpu::Extent3d) -> Self {
        let texture = |label, format| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let color = texture("view effect colour", format);
        let depth = texture("view effect depth", wgpu::TextureFormat::Depth24Plus);
        let settings = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("view effect settings"),
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let image = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("view effect layout"),
            entries: &[
                image(0),
                image(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering),
                    count: None,
                },
            ],
        });
        // WebGL2 reads zero from a depth texture unless a nearest sampler is bound.
        let exact = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("view effect depth"),
            ..Default::default()
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("view effect bindings"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&color),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&depth),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: settings.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&exact),
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("view effect"),
            source: wgpu::ShaderSource::Wgsl(include_str!("view_effect.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("view effect"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("view effect"),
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
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            cache: None,
            multiview: None,
        });
        Self {
            size,
            color,
            depth,
            settings,
            bindings,
            pipeline,
        }
    }

    /// `encoded` marks an attachment whose shaders write sRGB values themselves.
    pub fn prepare(&self, queue: &wgpu::Queue, volume: &ViewVolume, encoded: bool) {
        let [r, g, b] = volume.tint;
        let (start, end, radius) = volume
            .blur
            .map_or((0., 1., 0.), |blur| (blur.start, blur.end, blur.radius));
        let settings = [
            [r, g, b, volume.hue_shift / 360.],
            [start, end, radius * self.size.height as f32 / 1080., 0.],
            [super::lod::NEAR, super::FAR, f32::from(encoded), 0.],
        ];
        queue.write_buffer(&self.settings, 0, bytemuck::cast_slice(&settings));
    }

    pub fn apply(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("view effect"),
            timestamp_writes,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use crate::capture;
    use anyhow::Result;
    use rgine_runtime::{Input, Project, Session, Viewport};
    use serde_json::{Value, json};

    // A half-screen white wall in front of a black background.
    fn row(volumes: Value, distance: f32) -> Result<Vec<[u8; 3]>> {
        let scene = json!({"id":"room","version":1,"script":"room.rhai","fixed_camera":true,
            "spawn":[0,0,0],"lighting":{"ambient":[1,1,1],"sunlight":[0,0,0]},
            "view_volumes":volumes,
            "entities":[{"id":"wall","position":[-50,0,-distance],"components":{"asset":"wall"}}]});
        let mut wall = b"RGM1".to_vec();
        for [x, y] in [
            [-1., -1.],
            [1., -1.],
            [1., 1.],
            [-1., -1.],
            [1., 1.],
            [-1., 1.],
        ] {
            for v in [x * 50., y * 50., 0., 1., 1., 1_f32] {
                wall.extend(v.to_le_bytes());
            }
        }
        let project = Project::read(|path| {
            Ok(match path {
                "game.toml" => br#"version=1
name="View probe"
description="Engine-owned view fixture"
entry="room"
actions=[]
[scenes]
room="room.json"
[assets.wall]
path="wall.rgm"
"#
                .to_vec(),
                "room.json" => serde_json::to_vec(&scene)?,
                "room.rhai" => b"fn update(s,e) { #{state:s} }".to_vec(),
                "wall.rgm" => wall.clone(),
                _ => anyhow::bail!("unexpected fixture file {path}"),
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
        Ok(pixels[60 * 160 * 4..61 * 160 * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| [p[0], p[1], p[2]])
            .collect())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn view_volume_tints_turns_hue_and_blurs_by_distance() -> Result<()> {
        let volume = |extra: Value| {
            let mut volume = json!({"center":[0,0,0],"size":[2,2,2]});
            volume
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            json!([volume])
        };
        let plain = row(json!([]), 4.)?;
        assert_eq!((plain[10], plain[150]), ([255; 3], [0; 3]));
        // Outside the box nothing changes.
        let away = json!([{"center":[5,0,0],"size":[2,2,2],"tint":[1,0,0]}]);
        assert_eq!(row(away, 4.)?, plain);
        assert_eq!(row(volume(json!({"tint":[1,0,0]})), 4.)?[10], [255, 0, 0]);
        let turned = row(volume(json!({"tint":[1,0,0],"hue_shift":120})), 4.)?[10];
        assert!(
            turned[0] <= 1 && turned[1] >= 254 && turned[2] <= 1,
            "{turned:?}"
        );
        let blur = json!({"blur":{"start":1,"end":3,"radius":60}});
        let soft = |row: &[[u8; 3]]| row.iter().filter(|p| (10..245).contains(&p[0])).count();
        assert!(soft(&row(volume(blur.clone()), 4.)?) >= 4);
        assert_eq!(soft(&row(volume(blur), 0.8)?), 0);
        Ok(())
    }

    #[test]
    fn view_volume_rotates_with_yaw() {
        let volume: rgine_runtime::ViewVolume =
            serde_json::from_value(json!({"center":[10,0,0],"size":[20,2,2],"yaw":45}))
                .expect("volume");
        assert!(volume.contains([15., 0., 5.]));
        assert!(!volume.contains([15., 0., -5.]));
        assert!(!volume.contains([15., 1.5, 5.]));
    }
}
