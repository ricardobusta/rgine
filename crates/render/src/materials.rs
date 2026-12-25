//! Static meshes drawn with shaders that the game supplies.
//!
//! The engine puts its own declarations before the game's source, so that a
//! line number minus the length of that part is the line in the game's file.
use super::*;
use rgine_runtime::{Blend, Defect, MAX_MATERIAL_PARAMS, Project, ShaderMaterial, Tier};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fmt::Write as _,
    ops::Range,
    rc::Rc,
    task::{Context as Task, Poll, Waker},
};

type Params = [[f32; 4]; MAX_MATERIAL_PARAMS];

struct Surface {
    material: String,
    low: Vec3,
    high: Vec3,
    vertices: Range<u32>,
    /// Byte offset of its parameters.
    params: u32,
}

#[derive(Clone)]
enum State {
    Compiling,
    Ready,
    /// The message to report once.
    Failed(Option<String>),
}

struct Compiled {
    source: blake3::Hash,
    blend: Blend,
    reads_scene: bool,
    pipeline: wgpu::RenderPipeline,
    state: Rc<RefCell<State>>,
}

pub(super) struct Materials {
    tier: Tier,
    format: wgpu::TextureFormat,
    inputs: wgpu::BindGroupLayout,
    image: wgpu::BindGroupLayout,
    copy: wgpu::RenderPipeline,
    compiled: BTreeMap<String, Compiled>,
    vertices: Option<wgpu::Buffer>,
    params: Option<wgpu::Buffer>,
    surfaces: Vec<Surface>,
    #[cfg(target_arch = "wasm32")]
    pending: Vec<js_sys::Promise>,
}

/// The image of one camera before the first surface that reads it.
pub(super) struct Behind {
    pub size: wgpu::Extent3d,
    pub color: wgpu::TextureView,
    bindings: wgpu::BindGroup,
}

/// The surfaces that one camera sees in one frame, farthest first.
#[derive(Default)]
pub(super) struct Visible {
    surfaces: Vec<usize>,
    /// Position of the first one that reads the scene.
    pub copy_at: Option<usize>,
}

/// The engine's part of a module, then the game's. Returns the lines before it.
fn compose(prelude: &str, material: &ShaderMaterial, source: &str) -> (String, u32) {
    let mut text = prelude.to_owned();
    let opaque = material.blend == Blend::Opaque;
    let _ = write!(text, "\nconst rg_opaque = {opaque};");
    if material.params.is_empty() {
        text += "\nfn rg_load_params() {}\n";
    } else {
        let mut fields = String::new();
        let mut values = String::new();
        for (index, (name, value)) in material.params.iter().enumerate() {
            let (kind, part) = match value.values().len() {
                1 => ("f32", ".x"),
                2 => ("vec2<f32>", ".xy"),
                3 => ("vec3<f32>", ".xyz"),
                _ => ("vec4<f32>", ""),
            };
            let _ = write!(fields, "{name}: {kind}, ");
            let _ = write!(values, "rg_params[{index}]{part}, ");
        }
        let _ = write!(
            text,
            "\nstruct Params {{ {fields}}};\nvar<private> params: Params;\n\
             fn rg_load_params() {{ params = Params({values}); }}\n"
        );
    }
    let lines = text.matches('\n').count() as u32;
    text += source;
    (text, lines)
}

fn game_source<'a>(project: &'a Project, material: &ShaderMaterial) -> Result<&'a str> {
    let bytes = project
        .sources
        .get(&material.shader)
        .ok_or_else(|| anyhow::anyhow!("the package has no {}", material.shader))?;
    Ok(std::str::from_utf8(bytes)?)
}

/// Name the place in the game's file, or explain an error in the engine's part.
fn describe(path: &str, prelude: u32, place: Option<(u32, u32)>, message: &str) -> String {
    match place {
        Some((line, column)) if line > prelude => {
            format!("{path}:{}:{column}: {message}", line - prelude)
        }
        _ => format!(
            "{path}: {message}. The shader must define \
             `fn material(surface: Surface) -> vec4<f32>` and valid parameter names"
        ),
    }
}

async fn failure(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    path: &str,
    prelude: u32,
) -> Option<String> {
    let internal = device.pop_error_scope().await;
    let invalid = device.pop_error_scope().await;
    let error = invalid.or(internal)?;
    let info = shader.get_compilation_info().await;
    let message = info
        .messages
        .iter()
        .find(|m| m.message_type == wgpu::CompilationMessageType::Error);
    Some(match message {
        Some(m) => {
            let place = m.location.map(|at| (at.line_number, at.line_position));
            // Native drivers print the source after the first line.
            let text = m.message.trim().lines().next().unwrap_or_default();
            describe(path, prelude, place, text)
        }
        None => format!("{path}: {error}"),
    })
}

fn layout(
    device: &wgpu::Device,
    label: &str,
    entries: &[wgpu::BindingType],
) -> wgpu::BindGroupLayout {
    let entries: Vec<_> = entries
        .iter()
        .zip(0..)
        .map(|(ty, binding)| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: if binding == 0 {
                wgpu::ShaderStages::VERTEX_FRAGMENT
            } else {
                wgpu::ShaderStages::FRAGMENT
            },
            ty: *ty,
            count: None,
        })
        .collect();
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &entries,
    })
}

impl Materials {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        tier: Tier,
        copy: &wgpu::ShaderModule,
    ) -> Self {
        let texture = |filterable| wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let uniform = |has_dynamic_offset| wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset,
            min_binding_size: None,
        };
        let inputs = layout(
            device,
            "material inputs",
            &[
                uniform(false),
                uniform(true),
                texture(true),
                wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            ],
        );
        let image = layout(device, "image behind a material", &[texture(false)]);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene copy"),
            bind_group_layouts: &[&image],
            push_constant_ranges: &[],
        });
        let copy = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("scene copy"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: copy,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: Some(depth_state(false)),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: copy,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            cache: None,
            multiview: None,
        });
        Self {
            tier,
            format,
            inputs,
            image,
            copy,
            compiled: BTreeMap::new(),
            vertices: None,
            params: None,
            surfaces: Vec::new(),
            #[cfg(target_arch = "wasm32")]
            pending: Vec::new(),
        }
    }

    /// Compile the named materials whose shader or settings changed.
    pub fn compile<'a>(
        &mut self,
        device: &wgpu::Device,
        project: &Project,
        names: impl IntoIterator<Item = &'a String>,
    ) -> Result<()> {
        let declared = &project.manifest.materials;
        #[cfg(target_arch = "wasm32")]
        self.pending.clear();
        self.compiled.retain(|name, _| declared.contains_key(name));
        for name in names {
            let material = &declared[name].on(self.tier);
            let prelude = shaders::source(project, shaders::MATERIAL)?;
            let (text, lines) = compose(prelude, material, game_source(project, material)?);
            let source = blake3::hash(text.as_bytes());
            if self.compiled.get(name).is_some_and(|old| {
                old.source == source
                    && old.blend == material.blend
                    && old.reads_scene == material.reads_scene
            }) {
                continue;
            }
            device.push_error_scope(wgpu::ErrorFilter::Validation);
            device.push_error_scope(wgpu::ErrorFilter::Internal);
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(&material.shader),
                source: wgpu::ShaderSource::Wgsl(text.into()),
            });
            let pipeline = self.pipeline(device, material, &shader);
            let state = Rc::new(RefCell::new(State::Compiling));
            let (result, device) = (state.clone(), device.clone());
            let path = material.shader.clone();
            let mut work = Box::pin(async move {
                let failed = failure(&device, &shader, &path, lines).await;
                *result.borrow_mut() = match failed {
                    Some(message) => State::Failed(Some(message)),
                    None => State::Ready,
                };
            });
            // Native drivers answer at once, and a browser with WebGPU later.
            let ready = work.as_mut().poll(&mut Task::from_waker(Waker::noop()));
            if ready == Poll::Pending {
                #[cfg(target_arch = "wasm32")]
                self.pending
                    .push(wasm_bindgen_futures::future_to_promise(async move {
                        work.await;
                        Ok(wasm_bindgen::JsValue::UNDEFINED)
                    }));
                #[cfg(not(target_arch = "wasm32"))]
                pollster::block_on(work);
            }
            let compiled = Compiled {
                source,
                blend: material.blend,
                reads_scene: material.reads_scene,
                pipeline,
                state,
            };
            self.compiled.insert(name.clone(), compiled);
        }
        Ok(())
    }

    fn pipeline(
        &self,
        device: &wgpu::Device,
        material: &ShaderMaterial,
        shader: &wgpu::ShaderModule,
    ) -> wgpu::RenderPipeline {
        let groups = [&self.inputs, &self.image];
        let used = if material.reads_scene { 2 } else { 1 };
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("game material"),
            bind_group_layouts: &groups[..used],
            push_constant_ranges: &[],
        });
        let blend = match material.blend {
            Blend::Opaque => None,
            Blend::Alpha => Some(wgpu::BlendState::ALPHA_BLENDING),
        };
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("game material"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("rg_vertex"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2],
                }],
            },
            primitive: Default::default(),
            depth_stencil: Some(depth_state(true)),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some(if self.format.is_srgb() {
                    "rg_fragment"
                } else {
                    "rg_encode_srgb"
                }),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: self.format,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            cache: None,
            multiview: None,
        })
    }

    /// Fail once for each shader that the graphics driver rejected.
    pub fn check(&self) -> Result<()> {
        for compiled in self.compiled.values() {
            if let State::Failed(message) = &mut *compiled.state.borrow_mut()
                && let Some(message) = message.take()
            {
                return Err(Defect::new(Defect::SHADER, message).into());
            }
        }
        Ok(())
    }

    #[cfg(target_arch = "wasm32")]
    pub fn take_pending(&mut self) -> Vec<js_sys::Promise> {
        std::mem::take(&mut self.pending)
    }

    pub fn rebuild(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        game: &Session,
        hidden: &[String],
    ) {
        self.vertices = None;
        self.params = None;
        self.surfaces.clear();
        let scene = &game.project.scenes[&game.frame.scene];
        let mut vertices = Vec::new();
        let mut params: Vec<Params> = Vec::new();
        for entity in &scene.entities {
            let look = &entity.components;
            let Some(custom) = &look.custom_material else {
                continue;
            };
            let mesh = look.asset.as_deref().and_then(|id| game.assets.mesh(id));
            let Some(mesh) = mesh.filter(|_| !hidden.contains(&entity.id)) else {
                continue;
            };
            let offset = Vec3::from_array(game.frame.scene_position(entity));
            let start = vertices.len() as u32;
            let mut low = Vec3::INFINITY;
            let mut high = Vec3::NEG_INFINITY;
            vertices.extend(mesh.vertices.iter().map(|&[x, y, z, r, g, b, u, v]| {
                let position = Vec3::new(x, y, z) + offset;
                low = low.min(position);
                high = high.max(position);
                Vertex {
                    position: position.to_array(),
                    color: [r, g, b],
                    uv: [u, v],
                    material: [0; 4],
                }
            }));
            self.surfaces.push(Surface {
                material: custom.id.clone(),
                low,
                high,
                vertices: start..vertices.len() as u32,
                params: (params.len() * size_of::<Params>()) as u32,
            });
            params.push(custom.uniforms(&game.project.manifest.materials[&custom.id]));
        }
        if vertices.is_empty() {
            return;
        }
        self.vertices = Some(
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("game material surfaces"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            }),
        );
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("game material parameters"),
            size: size_of_val(params.as_slice()) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, bytemuck::cast_slice(params.as_flattened()));
        self.params = Some(buffer);
    }

    pub fn bytes(&self) -> u64 {
        self.vertices.as_ref().map_or(0, wgpu::Buffer::size)
            + self.params.as_ref().map_or(0, wgpu::Buffer::size)
    }

    /// The inputs of every material seen through one camera.
    pub fn bindings(
        &self,
        device: &wgpu::Device,
        camera: &wgpu::Buffer,
        atlas: &MaterialTexture,
    ) -> Option<wgpu::BindGroup> {
        let params = self.params.as_ref()?;
        Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("game material inputs"),
            layout: &self.inputs,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: params,
                        offset: 0,
                        size: wgpu::BufferSize::new(size_of::<Params>() as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&atlas.view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&atlas.sampler),
                },
            ],
        }))
    }

    pub fn behind(&self, device: &wgpu::Device, size: wgpu::Extent3d) -> Behind {
        let color = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("image behind materials"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("image behind materials"),
            layout: &self.image,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&color),
            }],
        });
        Behind {
            size,
            color,
            bindings,
        }
    }

    pub fn visible(&self, matrix: Mat4, eye: Vec3) -> Visible {
        let ready = |surface: &Surface| {
            let compiled = self.compiled.get(&surface.material)?;
            matches!(*compiled.state.borrow(), State::Ready).then_some(compiled.reads_scene)
        };
        let mut seen: Vec<_> = self
            .surfaces
            .iter()
            .enumerate()
            .filter(|(_, s)| on_screen(matrix, s.low, s.high))
            .filter_map(|(index, s)| {
                let distance = ((s.low + s.high) * 0.5).distance_squared(eye);
                Some((distance, index, ready(s)?))
            })
            .collect();
        seen.sort_by(|a, b| b.0.total_cmp(&a.0));
        Visible {
            copy_at: seen.iter().position(|(_, _, reads)| *reads),
            surfaces: seen.into_iter().map(|(_, index, _)| index).collect(),
        }
    }

    /// Put the copied image under the surfaces that read it.
    pub fn restore(&self, pass: &mut wgpu::RenderPass<'_>, behind: &Behind) {
        pass.set_pipeline(&self.copy);
        pass.set_bind_group(0, &behind.bindings, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Draw part of the visible surfaces. Returns their vertices.
    pub fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        inputs: &wgpu::BindGroup,
        behind: Option<&Behind>,
        visible: &Visible,
        part: Range<usize>,
    ) -> u32 {
        let Some(vertices) = &self.vertices else {
            return 0;
        };
        let mut count = 0;
        pass.set_vertex_buffer(0, vertices.slice(..));
        for index in &visible.surfaces[part] {
            let surface = &self.surfaces[*index];
            pass.set_pipeline(&self.compiled[&surface.material].pipeline);
            pass.set_bind_group(0, inputs, &[surface.params]);
            if let Some(behind) = behind {
                pass.set_bind_group(1, &behind.bindings, &[]);
            }
            pass.draw(surface.vertices.clone(), 0..1);
            count += surface.vertices.len() as u32;
        }
        count
    }
}

impl Visible {
    pub fn len(&self) -> usize {
        self.surfaces.len()
    }
}

fn depth_state(surface: bool) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: wgpu::TextureFormat::Depth24Plus,
        depth_write_enabled: surface,
        depth_compare: if surface {
            wgpu::CompareFunction::Less
        } else {
            wgpu::CompareFunction::Always
        },
        stencil: Default::default(),
        bias: Default::default(),
    }
}

/// Whether a box may touch the camera's image.
fn on_screen(matrix: Mat4, low: Vec3, high: Vec3) -> bool {
    let corners: [_; 8] = std::array::from_fn(|i| {
        let pick = |bit: usize, a: f32, b: f32| if i & bit == 0 { a } else { b };
        let corner = Vec3::new(
            pick(1, low.x, high.x),
            pick(2, low.y, high.y),
            pick(4, low.z, high.z),
        );
        matrix * corner.extend(1.)
    });
    // Hidden only when every corner lies beyond the same side of the view.
    let beyond = |outside: fn(glam::Vec4) -> bool| corners.iter().all(|c| outside(*c));
    !(beyond(|c| c.x < -c.w)
        || beyond(|c| c.x > c.w)
        || beyond(|c| c.y < -c.w)
        || beyond(|c| c.y > c.w)
        || beyond(|c| c.z < 0.)
        || beyond(|c| c.z > c.w))
}

/// Check every game shader of a project without a graphics device.
#[cfg(any(test, feature = "embedded-shaders"))]
pub fn validate(project: &Project) -> Result<()> {
    let lowest = project.manifest.tier;
    for material in project.manifest.materials.values() {
        for (tier, _) in material.shaders(lowest) {
            let look = material.on(tier);
            check_source(&look, game_source(project, &look)?, tier)
                .map_err(|message| Defect::new(Defect::SHADER, message))?;
        }
    }
    Ok(())
}

#[cfg(any(test, feature = "embedded-shaders"))]
fn check_source(
    material: &ShaderMaterial,
    source: &str,
    tier: Tier,
) -> std::result::Result<(), String> {
    use naga::{back::glsl, front::wgsl, valid};
    let prelude = shaders::embedded(shaders::MATERIAL).expect("tools contain every shader");
    let path = &material.shader;
    let (text, lines) = compose(prelude, material, source);
    let place = |at: naga::SourceLocation| (at.line_number, at.line_position);
    let module = wgsl::parse_str(&text)
        .map_err(|e| describe(path, lines, e.location(&text).map(place), e.message()))?;
    let own = |span: naga::Span| {
        let at = place(span.location(&text));
        (at.0 > lines).then_some(at)
    };
    for (handle, global) in module.global_variables.iter() {
        if let Some(at) = own(module.global_variables.get_span(handle))
            && global.binding.is_some()
        {
            let message = "a material cannot declare bindings. Use parameters";
            return Err(describe(path, lines, Some(at), message));
        }
    }
    let engine_entry = ["rg_vertex", "rg_fragment", "rg_encode_srgb"];
    if let Some(entry) = module
        .entry_points
        .iter()
        .find(|entry| !engine_entry.contains(&entry.name.as_str()))
    {
        return Err(format!(
            "{path}: a material cannot declare the entry point {}",
            entry.name
        ));
    }
    if !module.overrides.is_empty() {
        return Err(format!(
            "{path}: a material cannot declare pipeline overrides"
        ));
    }
    let info = valid::Validator::new(valid::ValidationFlags::all(), valid::Capabilities::empty())
        .validate(&module)
        .map_err(|error| {
            let mut message = error.as_inner().to_string();
            let mut cause = std::error::Error::source(error.as_inner());
            while let Some(next) = cause {
                let _ = write!(message, ": {next}");
                cause = next.source();
            }
            // The innermost label comes last and lies closest to the mistake.
            let place = error
                .spans()
                .filter_map(|(span, _)| own(*span))
                .last()
                .or_else(|| error.location(&text).map(place));
            describe(path, lines, place, &message)
        })?;
    let behind = module
        .global_variables
        .iter()
        .find(|(_, global)| global.name.as_deref() == Some("rg_behind"))
        .expect("engine declaration")
        .0;
    for (index, entry) in module.entry_points.iter().enumerate() {
        if !material.reads_scene && !info.get_entry_point(index)[behind].is_empty() {
            return Err(format!(
                "{path}: scene_color needs reads_scene = true in game.toml"
            ));
        }
        if tier > Tier::Portable {
            continue;
        }
        // WebGL2 has the smallest shading language of the portable backends.
        let options = glsl::Options {
            version: glsl::Version::Embedded {
                version: 300,
                is_webgl: true,
            },
            ..Default::default()
        };
        let pipeline = glsl::PipelineOptions {
            shader_stage: entry.stage,
            entry_point: entry.name.clone(),
            multiview: None,
        };
        let mut output = String::new();
        glsl::Writer::new(
            &mut output,
            &module,
            &info,
            &options,
            &pipeline,
            naga::proc::BoundsCheckPolicies::default(),
        )
        .and_then(|mut writer| writer.write())
        .map_err(|error| format!("{path}: not supported on WebGL2: {error}"))?;
    }
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::{Offscreen, capture};
    use rgine_runtime::{Input, Viewport};

    const SIZE: [u32; 2] = [320, 240];

    /// The materials fixture with some of its files replaced.
    fn project(changes: &[(&str, &dyn Fn(String) -> String)]) -> Result<Project> {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/materials");
        Project::read(|path| {
            let bytes = std::fs::read(root.join(path))?;
            let change = changes.iter().find(|(name, _)| *name == path);
            Ok(match change {
                Some((_, change)) => change(String::from_utf8(bytes)?).into_bytes(),
                None => bytes,
            })
        })
    }

    fn start(project: Project) -> Result<Session> {
        let mut game = Session::start(project, 1)?;
        game.step(&Input {
            viewport: Some(Viewport {
                width: SIZE[0],
                height: SIZE[1],
                insets: [0; 4],
            }),
            ..Default::default()
        })?;
        Ok(game)
    }

    fn go(game: &mut Session, action: &str) -> Result<()> {
        game.step(&Input {
            actions: vec![action.into()],
            ..Default::default()
        })?;
        Ok(())
    }

    fn row(game: &Session) -> Result<Vec<[u8; 4]>> {
        let image = capture(game)?;
        let mut reader = png::Decoder::new(std::io::Cursor::new(image.png)).read_info()?;
        let mut data = vec![0; reader.output_buffer_size().expect("fixture size")];
        reader.next_frame(&mut data)?;
        let start = (SIZE[0] * SIZE[1] / 2) as usize;
        Ok(data.as_chunks::<4>().0[start..start + SIZE[0] as usize].to_vec())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn game_shader_matches_the_view_volume_from_outside() -> Result<()> {
        let mut game = start(project(&[])?)?;
        let outside = row(&game)?;
        let plain = |text: String| {
            text.replace(
                "vec4<f32>(turn_hue(behind * params.tint, params.hue_shift / 360.), 1.)",
                "vec4<f32>(behind, 1.)",
            )
        };
        let copied = row(&start(project(&[("shaders/water.wgsl", &plain)])?)?)?;
        let bare = |text: String| {
            let mut scene: serde_json::Value = serde_json::from_str(&text).unwrap();
            let entities = scene["entities"].as_array_mut().unwrap();
            entities.retain(|e| e["components"]["custom_material"].is_null());
            scene.to_string()
        };
        let without = row(&start(project(&[("outside.json", &bare)])?)?)?;
        assert_eq!(copied, without, "the copy keeps the image exactly");
        go(&mut game, "dive")?;
        let inside = row(&game)?;
        let close = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2);
        let changed = |a: &[u8; 4], b: &[u8; 4]| !close(*a, *b);
        let mut left = 0;
        for x in 0..SIZE[0] as usize / 2 {
            if changed(&outside[x], &without[x]) {
                assert!(
                    close(outside[x], inside[x]),
                    "{x}: {:?} {:?}",
                    outside[x],
                    inside[x]
                );
                left += 1;
            }
        }
        let right = (SIZE[0] as usize / 2..SIZE[0] as usize)
            .filter(|&x| changed(&outside[x], &without[x]) && changed(&outside[x], &inside[x]))
            .count();
        assert!(left > 100 && right > 100, "{left} {right}");
        Ok(())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn alpha_surface_blends_without_a_copy() -> Result<()> {
        let glow = |text: String| {
            text.replacen(
                "\"custom_material\": {\"id\": \"water\"",
                "\"custom_material\": {\"id\": \"glow\"",
                9,
            )
        };
        let strip = |text: String| {
            let mut scene: serde_json::Value = serde_json::from_str(&glow(text)).unwrap();
            for entity in scene["entities"].as_array_mut().unwrap() {
                if let Some(custom) = entity["components"].get_mut("custom_material") {
                    custom.as_object_mut().unwrap().remove("params");
                }
            }
            scene["entities"][0]["components"]["color"] = serde_json::json!([0, 0, 0]);
            scene["entities"][1]["components"]["color"] = serde_json::json!([0, 0, 0]);
            scene.to_string()
        };
        let game = start(project(&[("outside.json", &strip)])?)?;
        // Half of linear white is 188 in sRGB. Drivers round it differently.
        let [r, g, b, a] = row(&game)?[SIZE[0] as usize / 2 - 20];
        assert!([r, g, b].iter().all(|c| c.abs_diff(188) <= 1) && a == 255);
        let mut target = Offscreen::with_size(1, SIZE)?;
        target.draw(&game, None)?;
        // Only the depth image and the one-texel shadow map.
        assert_eq!(target.renderer.target_bytes(), 4 * 320 * 240 + 4);
        Ok(())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn image_is_copied_only_for_a_visible_reader() -> Result<()> {
        let away = |text: String| {
            text.replace("\"yaw\": 0", "")
                .replace("\"spawn\"", "\"yaw\": 180, \"spawn\"")
        };
        let mut target = Offscreen::with_size(1, SIZE)?;
        target.draw(&start(project(&[("outside.json", &away)])?)?, None)?;
        let depth = 4 * 320 * 240 + 4;
        assert_eq!(target.renderer.target_bytes(), depth);
        let mut game = start(project(&[])?)?;
        let mut target = Offscreen::with_size(1, SIZE)?;
        target.draw(&game, None)?;
        assert_eq!(target.renderer.target_bytes(), depth + 4 * 320 * 240);
        // The view volume adds its own colour and depth images to the copy.
        for _ in 0..10 {
            go(&mut game, "dive")?;
            target.draw(&game, None)?;
            assert_eq!(target.renderer.target_bytes(), depth + 3 * 4 * 320 * 240);
            go(&mut game, "rise")?;
            target.draw(&game, None)?;
            assert_eq!(target.renderer.target_bytes(), depth + 4 * 320 * 240);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn rejected_shader_fails_once_and_a_reload_recovers() -> Result<()> {
        let broken = |text: String| text + "\nfn unused() -> f32 { return missing; }\n";
        let lines = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/materials/shaders/water.wgsl"),
        )?
        .lines()
        .count();
        let mut game = start(project(&[("shaders/water.wgsl", &broken)])?)?;
        let mut target = Offscreen::with_size(1, SIZE)?;
        let error = target.draw(&game, None).unwrap_err();
        assert_eq!(rgine_runtime::error_code(&error), "RG-SHADER");
        let place = format!("shaders/water.wgsl:{}:29: ", lines + 2);
        assert!(error.to_string().starts_with(&place), "{error}");
        // Play can continue without the surface.
        target.draw(&game, None)?;
        let depth = 4 * 320 * 240 + 4;
        assert_eq!(target.renderer.target_bytes(), depth);
        game.reload(project(&[])?)?;
        target.draw(&game, None)?;
        assert_eq!(target.renderer.target_bytes(), depth + 4 * 320 * 240);
        Ok(())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn each_tier_draws_with_its_own_shader() -> Result<()> {
        let sheet = |text: String| {
            text + "\n[materials.water.tiers.standard]\nshader = \"shaders/glow.wgsl\"\n\
                    reads_scene = false\nblend = \"alpha\"\n"
        };
        let draw = |tier: Option<Tier>| -> Result<_> {
            let mut project = project(&[("game.toml", &sheet)])?;
            validate(&project)?;
            if let Some(tier) = tier {
                project.manifest.force_tier(tier)?;
            }
            row(&start(project)?)
        };
        let base = row(&start(project(&[])?)?)?;
        assert_eq!(draw(Some(Tier::Portable))?, base);
        let standard = draw(Some(Tier::Standard))?;
        assert_ne!(standard, base);
        // A tier without a shader of its own uses the one below it.
        assert_eq!(draw(Some(Tier::Advanced))?, standard);
        assert_eq!(draw(None)?, standard);
        Ok(())
    }

    #[test]
    fn higher_tiers_accept_shaders_that_webgl2_lacks() {
        let material: ShaderMaterial =
            serde_json::from_value(serde_json::json!({"shader":"shaders/a.wgsl"})).unwrap();
        let source = "fn material(surface: Surface) -> vec4<f32> {
            return vec4<f32>(f32(textureNumLevels(rg_atlas)) / 32.);
        }";
        let error = check_source(&material, source, Tier::Portable).unwrap_err();
        assert!(error.contains("not supported on WebGL2"), "{error}");
        assert_eq!(check_source(&material, source, Tier::Standard), Ok(()));
    }

    fn check(source: &str) -> String {
        let material: ShaderMaterial = serde_json::from_value(serde_json::json!({
            "shader":"shaders/a.wgsl", "params":{"level":0.5, "tint":[1,1,1]}
        }))
        .expect("material");
        check_source(&material, source, Tier::Portable)
            .err()
            .unwrap_or_default()
    }

    #[test]
    fn invalid_shaders_name_their_file_and_line() {
        let body = |body: &str| {
            format!("// Comment\nfn material(surface: Surface) -> vec4<f32> {{\n    {body}\n}}\n")
        };
        assert_eq!(
            check(&body("return vec4<f32>(params.tint, params.level);")),
            ""
        );
        for (source, start, part) in [
            (body("return absent;"), "shaders/a.wgsl:3:12: ", "absent"),
            (
                body("return vec4<f32>(params.tint)"),
                "shaders/a.wgsl:4:1: ",
                "expected",
            ),
            (body("return params.tint;"), "shaders/a.wgsl:", "return"),
            ("fn other() {}".into(), "shaders/a.wgsl: ", "must define"),
            (
                format!(
                    "@group(0) @binding(7) var extra: texture_2d<f32>;\n{}",
                    body("return vec4<f32>(1.);")
                ),
                "shaders/a.wgsl:1:",
                "bindings",
            ),
            (
                format!(
                    "@fragment fn mine() {{}}\n{}",
                    body("return vec4<f32>(1.);")
                ),
                "shaders/a.wgsl: ",
                "entry point mine",
            ),
            (
                body("return vec4<f32>(scene_color(surface.pixel), 1.);"),
                "shaders/a.wgsl: ",
                "reads_scene",
            ),
        ] {
            let error = check(&source);
            assert!(error.starts_with(start) && error.contains(part), "{error}");
        }
    }

    #[test]
    fn rejects_invalid_materials() {
        assert!(project(&[]).is_ok_and(|project| validate(&project).is_ok()));
        for (path, old, new) in [
            ("game.toml", "hue_shift = 0.0", "hue_shift = [1.0]"),
            ("game.toml", "hue_shift = 0.0", "\"Hue\" = 0.0"),
            ("game.toml", "shaders/glow.wgsl", "shaders/absent.wgsl"),
            ("outside.json", "\"tint\": [0.3, 0.8, 0.9]", "\"tint\": 1"),
            ("outside.json", "\"tint\"", "\"tone\""),
            ("outside.json", "\"id\": \"water\"", "\"id\": \"mud\""),
            (
                "outside.json",
                "\"custom_material\"",
                "\"material\": \"water\", \"custom_material\"",
            ),
        ] {
            let change = |text: String| {
                assert!(text.contains(old), "{old}");
                text.replace(old, new)
            };
            assert!(project(&[(path, &change)]).is_err(), "{new}");
        }
    }

    #[test]
    fn surfaces_outside_the_view_are_skipped() {
        let view = Mat4::look_to_rh(Vec3::ZERO, Vec3::NEG_Z, Vec3::Y);
        let matrix = Mat4::perspective_rh(1., 1., lod::NEAR, FAR) * view;
        let seen = |x: f32, z: f32| {
            let center = Vec3::new(x, 0., z);
            on_screen(matrix, center - Vec3::ONE, center + Vec3::ONE)
        };
        assert!(seen(0., -5.) && seen(0., 0.) && seen(3., -5.));
        assert!(!seen(0., 5.) && !seen(9., -5.));
    }
}
