//! Pipelines that a scene creates when it first needs them.
use super::*;

/// Lit geometry, and its depth as seen by the sun.
pub(super) struct Solid {
    shader: wgpu::ShaderModule,
    pub pipeline: wgpu::RenderPipeline,
    pub shadow: wgpu::RenderPipeline,
    pub local_lights: local_lights::LocalLights,
}

impl Solid {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, shader: wgpu::ShaderModule) -> Self {
        let targets = [Some(format.into())];
        let make_geometry = |depth_only: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(if depth_only {
                    "shadow casters"
                } else {
                    "solid geometry"
                }),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &geometry_layout(),
                },
                primitive: Default::default(),
                multisample: Default::default(),
                cache: None,
                multiview: None,
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24Plus,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::Less,
                    stencil: Default::default(),
                    bias: if depth_only {
                        wgpu::DepthBiasState {
                            constant: 2,
                            slope_scale: 1.7,
                            clamp: 0.,
                        }
                    } else {
                        Default::default()
                    },
                }),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(if depth_only {
                        "shadow_fragment"
                    } else if format.is_srgb() {
                        "fragment"
                    } else {
                        "encode_srgb"
                    }),
                    compilation_options: Default::default(),
                    targets: if depth_only { &[] } else { &targets },
                }),
            })
        };
        let pipeline = make_geometry(false);
        Self {
            local_lights: local_lights::LocalLights::new(device, &pipeline),
            shadow: make_geometry(true),
            pipeline,
            shader,
        }
    }
}

fn water(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("animated reflective water"),
        layout: None,
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: size_of::<Vertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3],
            }],
        },
        primitive: Default::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth24Plus,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(if format.is_srgb() {
                "fragment"
            } else {
                "encode_srgb"
            }),
            compilation_options: Default::default(),
            targets: &[Some(format.into())],
        }),
        cache: None,
        multiview: None,
    })
}

fn sky(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("atmospheric sky"),
        layout: None,
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(if format.is_srgb() {
                "fragment"
            } else {
                "encode_srgb"
            }),
            compilation_options: Default::default(),
            targets: &[Some(format.into())],
        }),
        cache: None,
        multiview: None,
    })
}

impl Renderer {
    /// Create what the cameras of this scene need and earlier scenes did not.
    pub(super) fn prepare_pipelines(&mut self, project: &Project, scene: &Scene) -> Result<()> {
        let needed = shaders::needed(scene);
        let (device, format) = (&self.device, self.format);
        let module = |name| shaders::module(device, project, name);
        if self.solid.is_none() && needed.contains(shaders::SOLID) {
            let solid = Solid::new(device, format, module(shaders::SOLID)?);
            self.shadows.receive_solid(device, &solid.pipeline);
            self.solid = Some(solid);
        }
        if self.water.is_none() && needed.contains(shaders::WATER) {
            let water = water(device, format, &module(shaders::WATER)?);
            self.shadows.receive_water(device, &water);
            self.water = Some(water);
        }
        if self.sky.is_none() && needed.contains(shaders::SKY) {
            self.sky = Some(sky(device, format, &module(shaders::SKY)?));
        }
        if self.patterned_water.is_none() && needed.contains(shaders::WATER_PATTERN) {
            let shader = module(shaders::WATER_PATTERN)?;
            self.patterned_water =
                Some(water_pattern::PatternedWater::new(device, format, &shader));
        }
        if needed.contains(shaders::MATERIAL) {
            let entities = scene.entities.iter();
            let used: std::collections::BTreeSet<_> = entities
                .filter_map(|e| Some(&e.components.custom_material.as_ref()?.id))
                .collect();
            self.prepare_materials(project, used)?;
        }
        Ok(())
    }

    /// Compile the named game materials.
    pub(super) fn prepare_materials<'a>(
        &mut self,
        project: &Project,
        names: impl IntoIterator<Item = &'a String>,
    ) -> Result<()> {
        let materials = match &mut self.materials {
            Some(materials) => materials,
            none => {
                let copy = shaders::module(&self.device, project, shaders::SCENE_COPY)?;
                none.insert(materials::Materials::new(
                    &self.device,
                    self.format,
                    self.tier,
                    &copy,
                ))
            }
        };
        materials.compile(&self.device, project, names)
    }

    /// Create what highlighted entities need, unless the scene has none to outline.
    pub(super) fn prepare_outliner(&mut self, project: &Project, scene: &Scene) -> Result<()> {
        if self.outliner.is_some() || !shaders::needed(scene).contains(shaders::OUTLINE) {
            return Ok(());
        }
        if let Some(solid) = &self.solid {
            let shader = shaders::module(&self.device, project, shaders::OUTLINE)?;
            let outliner =
                outline::Outliner::new(&self.device, self.format, &solid.shader, &shader);
            self.outliner = Some(outliner);
        }
        Ok(())
    }
}
