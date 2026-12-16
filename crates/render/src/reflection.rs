//! One half-resolution reflection texture for a scene's horizontal water plane.
use super::*;

pub(super) struct Reflection {
    pub size: wgpu::Extent3d,
    pub color: wgpu::TextureView,
    pub depth: wgpu::TextureView,
    pub camera: wgpu::Buffer,
    pub geometry: wgpu::BindGroup,
    pub water: wgpu::BindGroup,
}

impl Reflection {
    pub fn new(renderer: &Renderer, size: wgpu::Extent3d) -> Self {
        let device = &renderer.device;
        let color = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("planar reflection"),
                size,
                format: renderer.format,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let camera = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mirrored camera"),
            size: renderer.camera.size(),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let geometry = MaterialTexture::bindings(
            device,
            &renderer.pipeline,
            &camera,
            &renderer.material.view,
            &renderer.material.sampler,
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let water = MaterialTexture::bindings(
            device,
            &renderer.water_pipeline,
            &renderer.camera,
            &color,
            &sampler,
        );
        Self {
            size,
            color,
            depth: Renderer::make_depth(device, size),
            camera,
            geometry,
            water,
        }
    }
}
