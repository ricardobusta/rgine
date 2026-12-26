//! One orthographic depth map shared by all views of a scene.
use super::*;

pub(super) struct ShadowMap {
    resolution: u32,
    depth: wgpu::TextureView,
    params: wgpu::Buffer,
    sampler: wgpu::Sampler,
    pub solid: Option<wgpu::BindGroup>,
    pub water: Option<wgpu::BindGroup>,
}

impl ShadowMap {
    pub fn bytes(&self) -> u64 {
        4 * u64::from(self.resolution) * u64::from(self.resolution)
    }

    pub fn new(device: &wgpu::Device, resolution: u32) -> Self {
        // A single texel satisfies the shared shader layout when shadows are off.
        let depth = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("directional shadow map"),
                size: wgpu::Extent3d {
                    width: resolution,
                    height: resolution,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth24Plus,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            compare: Some(wgpu::CompareFunction::LessEqual),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("shadow projection and filter"),
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            resolution,
            depth,
            params,
            sampler,
            solid: None,
            water: None,
        }
    }

    pub fn receive_solid(&mut self, device: &wgpu::Device, pipeline: &wgpu::RenderPipeline) {
        self.solid = Some(self.receiver(device, pipeline));
    }

    pub fn receive_water(&mut self, device: &wgpu::Device, pipeline: &wgpu::RenderPipeline) {
        self.water = Some(self.receiver(device, pipeline));
    }

    fn receiver(&self, device: &wgpu::Device, pipeline: &wgpu::RenderPipeline) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow receiver"),
            layout: &pipeline.get_bind_group_layout(1),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&self.depth),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }
}

pub(super) struct Caster {
    camera: wgpu::Buffer,
    bindings: wgpu::BindGroup,
    projection: Mat4,
}

impl Renderer {
    pub(super) fn prepare_shadows(&mut self, light: &rgine_runtime::Lighting) {
        let settings = light
            .shadows
            .filter(|s| s.strength > 0. && light.sunlight != [0.; 3] && self.vertices.is_some());
        let resolution = settings.map_or(1, |s| {
            s.resolution
                .min(self.device.limits().max_texture_dimension_2d)
        });
        if resolution != self.shadows.resolution {
            self.shadows = ShadowMap::new(&self.device, resolution);
            if let Some(solid) = &self.solid {
                self.shadows.receive_solid(&self.device, &solid.pipeline);
            }
            if let Some(water) = &self.water {
                self.shadows.receive_water(&self.device, water);
            }
        }
        self.caster = settings.zip(self.solid.as_ref()).map(|(s, solid)| {
            let r = s.radius;
            let sun = Vec3::from_array(light.direction).normalize();
            let up = if sun.y.abs() > 0.98 { Vec3::Z } else { Vec3::Y };
            let view = Mat4::look_to_rh(Vec3::from_array(s.center) + sun * (2. * r), -sun, up);
            let projection = Mat4::orthographic_rh(-r, r, -r, r, 0., 4. * r) * view;
            let mut params = [[0_f32; 4]; 5];
            params[..4].copy_from_slice(&projection.to_cols_array_2d());
            let texel = 1. / resolution as f32;
            params[4] = [texel, s.strength, texel * 0.35, 0.];
            self.queue
                .write_buffer(&self.shadows.params, 0, bytemuck::cast_slice(&params));
            let camera = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sun camera"),
                size: view::CAMERA_BYTES,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bindings = MaterialTexture::bindings(
                &self.device,
                &solid.shadow,
                &camera,
                &self.material.view,
                &self.material.sampler,
            );
            Caster {
                camera,
                bindings,
                projection,
            }
        });
    }

    /// The view decides the level of detail of what casts shadows.
    pub(super) fn cast_shadows(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &View,
        mut uniforms: [[f32; 4]; 12],
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) -> GeometryStats {
        let (Some(caster), Some(solid)) = (&self.caster, &self.solid) else {
            return GeometryStats::default();
        };
        uniforms[..4].copy_from_slice(&caster.projection.to_cols_array_2d());
        self.queue
            .write_buffer(&caster.camera, 0, bytemuck::cast_slice(&uniforms));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("sun depth"),
            timestamp_writes,
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.shadows.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&solid.shadow);
        self.geometry(&mut pass, view, &caster.bindings, None)
    }
}
