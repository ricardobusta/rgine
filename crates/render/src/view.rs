//! What each camera of a scene owns on the GPU, and the passes that draw it.
use super::*;
use compositor::Target;
use rgine_runtime::{PixelLock, Presentation, Scene, SceneView, Viewport};
use std::{cell::Cell, ops::Range};

pub(super) const CAMERA_BYTES: u64 = 192;
type Uniforms = [[f32; 4]; 12];

pub(super) struct View {
    camera: wgpu::Buffer,
    // Bindings exist for the pipelines that the scene uses.
    material: Option<wgpu::BindGroup>,
    sky: Option<wgpu::BindGroup>,
    water: Option<wgpu::BindGroup>,
    patterned_water: Option<wgpu::BindGroup>,
    materials: Option<wgpu::BindGroup>,
    /// What game shaders see behind a surface, from the first one that asks.
    behind: Option<materials::Behind>,
    depth: Option<(wgpu::Extent3d, wgpu::TextureView)>,
    /// The image to compose. A camera that fills the output draws straight to it.
    target: Option<Target>,
    reflection: Option<Reflection>,
    effect: Option<view_effect::ViewEffect>,
    outline: Option<outline::Mask>,
    /// The highlighted entities in this frame.
    highlight: Option<outline::Highlight>,
    // Each camera picks its own levels of detail, so it has its own instances.
    pub poses: Option<wgpu::Buffer>,
    pub instances: Vec<Range<u32>>,
    levels: Vec<usize>,
    transforms: Vec<[f32; 5]>,
    next_transforms: Vec<[f32; 5]>,
    /// Entity, batch and transform of each active actor.
    selected: Vec<(Option<usize>, usize, [f32; 5])>,
}

/// A camera in one frame.
struct Shot {
    layout: Presentation,
    eye: Vec3,
    matrix: Mat4,
    uniforms: Uniforms,
}

/// Marks the start of the first pass and the end of the last one.
struct Clock {
    queries: Option<(wgpu::QuerySet, Range<u32>)>,
    started: Cell<bool>,
}

impl Clock {
    fn pass(&self, last: bool) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        let first = !self.started.replace(true);
        let (query_set, range) = self.queries.as_ref()?;
        (first || last).then(|| wgpu::RenderPassTimestampWrites {
            query_set,
            beginning_of_pass_write_index: first.then_some(range.start),
            end_of_pass_write_index: last.then_some(range.end - 1),
        })
    }
}

pub(super) fn depth(device: &wgpu::Device, size: wgpu::Extent3d) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth24Plus,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

fn color<'a>(
    view: &'a wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> Option<wgpu::RenderPassColorAttachment<'a>> {
    Some(wgpu::RenderPassColorAttachment {
        view,
        resolve_target: None,
        depth_slice: None,
        ops: wgpu::Operations {
            load,
            store: wgpu::StoreOp::Store,
        },
    })
}

impl View {
    pub fn new(renderer: &Renderer) -> Self {
        let device = &renderer.device;
        let camera = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera"),
            size: CAMERA_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let textured = |pipeline| {
            let material = &renderer.material;
            MaterialTexture::bindings(device, pipeline, &camera, &material.view, &material.sampler)
        };
        let sky = if let Some(image) = &renderer.sky_image {
            Some(image.bindings(device, &camera))
        } else {
            renderer.sky.as_ref().map(|pipeline| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("sky uniforms"),
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: camera.as_entire_binding(),
                    }],
                })
            })
        };
        let patterned_water = renderer.patterned_water.as_ref();
        Self {
            material: renderer.solid.as_ref().map(|s| textured(&s.pipeline)),
            water: renderer.water.as_ref().map(textured),
            patterned_water: patterned_water.map(|water| water.bindings(device, &camera)),
            materials: None,
            behind: None,
            sky,
            camera,
            depth: None,
            target: None,
            reflection: None,
            effect: None,
            outline: None,
            highlight: None,
            poses: None,
            instances: Vec::new(),
            levels: Vec::new(),
            transforms: Vec::new(),
            next_transforms: Vec::new(),
            selected: Vec::new(),
        }
    }

    /// Start over with the actors of rebuilt scene geometry.
    /// `crowded` is the number of figures in the crowds of the scene.
    pub fn reset(&mut self, renderer: &Renderer, crowded: usize) {
        // Existing views retain their screen-space hysteresis when a distance
        // LOD swap rebuilds buffers without changing the scene's actor order.
        self.levels.resize(renderer.actor_plans.len(), 0);
        let actors = renderer.actor_plans.len() + crowded;
        self.instances = vec![0..0; renderer.actors.len()];
        self.selected = Vec::with_capacity(actors);
        self.transforms = vec![[0., 0., 0., 0., 1.]; actors + 1];
        self.next_transforms = Vec::with_capacity(actors + 1);
        self.poses = renderer.vertices.as_ref().map(|_| {
            renderer
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("poses"),
                    contents: bytemuck::cast_slice(&self.transforms),
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                })
        });
        let materials = renderer.materials.as_ref();
        self.materials =
            materials.and_then(|m| m.bindings(&renderer.device, &self.camera, &renderer.material));
        if renderer.water_count == 0 {
            self.reflection = None;
        }
    }

    pub fn pose_bytes(&self) -> u64 {
        self.poses.as_ref().map_or(0, wgpu::Buffer::size)
    }

    pub fn target_bytes(&self) -> u64 {
        let texels = |size: wgpu::Extent3d| u64::from(size.width) * u64::from(size.height);
        // Color and depth texels both take four bytes.
        4 * (self.depth.as_ref().map_or(0, |(size, _)| texels(*size))
            + self.target.as_ref().map_or(0, |target| texels(target.size))
            + self.behind.as_ref().map_or(0, |behind| texels(behind.size))
            + 2 * self.reflection.as_ref().map_or(0, |r| texels(r.size))
            + 2 * self.effect.as_ref().map_or(0, |e| texels(e.size)))
            + self.outline.as_ref().map_or(0, outline::Mask::bytes)
    }

    /// Choose the level of each actor for this camera. Returns uploaded bytes.
    fn prepare_instances(
        &mut self,
        renderer: &Renderer,
        game: &Session,
        eye: Vec3,
        view: Mat4,
        projection_y: f32,
    ) -> u64 {
        self.next_transforms.clear();
        self.next_transforms.push([0., 0., 0., 0., 1.]);
        let scene = &game.project.scenes[&game.frame.scene];
        self.selected.clear();
        self.instances.fill(0..0);
        for (plan, screen_level) in renderer.actor_plans.iter().zip(&mut self.levels) {
            let entity = &scene.entities[plan.entity];
            if !game.frame.entity_active(&entity.id) {
                continue;
            }
            let ([x, y, z], yaw) = game.shown_actor(entity);
            let (sin, cos) = yaw.to_radians().sin_cos();
            let position = Vec3::new(x, y, z);
            let level = if let Some(bounds) = &plan.screen_bounds {
                let height = bounds.projected_height(view, projection_y, position, sin, cos);
                *screen_level = lod::screen_level(&plan.meshes.alternatives, height, *screen_level);
                *screen_level
            } else {
                plan.meshes.by_distance(position.distance_squared(eye))
            };
            let frame = game.frame.frames.get(&entity.id).map_or(0, |f| *f as usize);
            let batch = plan.meshes.batch(level, frame);
            self.instances[batch].end += 1;
            self.selected
                .push((Some(plan.entity), batch, [x, y, z, sin, cos]));
        }
        for plan in &renderer.crowd_plans {
            let crowd = &scene.crowds[&plan.id];
            let (count, tick) = game.shown_crowd(&plan.id, crowd);
            for index in 0..count {
                let pose = crowd.pose(index, tick);
                let meshes = &plan.members[pose.member];
                let level = meshes.by_distance(Vec3::from(pose.position).distance_squared(eye));
                let frames = meshes.base.len();
                let frame = ((pose.cycle * frames as f32) as usize).min(frames - 1);
                let batch = meshes.batch(level, frame);
                let ([x, y, z], [east, south]) = (pose.position, pose.facing);
                self.instances[batch].end += 1;
                // Meshes face negative Z, and a yaw of 90 degrees faces positive X.
                self.selected.push((None, batch, [x, y, z, east, -south]));
            }
        }
        let mut offset = 1;
        for instances in &mut self.instances {
            let count = instances.end;
            *instances = offset..offset;
            offset += count;
        }
        self.next_transforms.resize(offset as usize, [0.; 5]);
        for &(entity, batch, transform) in &self.selected {
            let range = &mut self.instances[batch];
            if let (Some(highlight), Some(entity)) = (&mut self.highlight, entity) {
                highlight.place_actor(renderer, game, entity, batch, range.end, transform);
            }
            self.next_transforms[range.end as usize] = transform;
            range.end += 1;
        }
        let mut dirty_start = None;
        let mut uploaded = 0_u64;
        for index in 1..=self.next_transforms.len() {
            let dirty = index < self.next_transforms.len()
                && self.transforms.get(index) != Some(&self.next_transforms[index]);
            if dirty {
                dirty_start.get_or_insert(index);
            } else if let Some(start) = dirty_start.take()
                && let Some(buffer) = &self.poses
            {
                renderer.queue.write_buffer(
                    buffer,
                    (start * 20) as u64,
                    bytemuck::cast_slice(&self.next_transforms[start..index]),
                );
                uploaded += ((index - start) * 20) as u64;
            }
        }
        std::mem::swap(&mut self.transforms, &mut self.next_transforms);
        uploaded
    }

    /// Place the camera and size its images for this frame.
    fn prepare(
        &mut self,
        renderer: &Renderer,
        game: &Session,
        camera: &SceneView,
        surface: Viewport,
    ) -> Result<(Shot, u64)> {
        let frame = &game.frame;
        let scene = &game.project.scenes[&frame.scene];
        let layout = camera.layout(surface);
        let size = wgpu::Extent3d {
            width: layout.viewport.width,
            height: layout.viewport.height,
            depth_or_array_layers: 1,
        };
        let limit = renderer.device.limits().max_texture_dimension_2d;
        if size.width > limit || size.height > limit {
            let message = format!(
                "Camera {} needs a {} by {} image. The graphics device supports {limit} per side",
                camera.id, size.width, size.height
            );
            return Err(
                rgine_runtime::Defect::new(rgine_runtime::Defect::GRAPHICS, message).into(),
            );
        }
        if self.depth.as_ref().is_none_or(|(old, _)| *old != size) {
            self.depth = Some((size, depth(&renderer.device, size)));
        }
        let covers = size.width == surface.width && size.height == surface.height;
        if camera.grid.is_none() && camera.world && covers {
            self.target = None;
        } else if self.target.as_ref().is_none_or(|t| t.size != size) {
            let compositor = renderer.compositor.as_ref().expect("prepared compositor");
            self.target = Some(compositor.target(&renderer.device, renderer.format, size));
        }

        let (eye, direction) = game.shown_camera(camera);
        let aspect = size.width as f32 / size.height as f32;
        let baseline = camera
            .vertical_fov
            .or(scene.vertical_fov)
            .unwrap_or(65.)
            .to_radians();
        let desired = match camera.grid {
            Some(grid) if matches!(grid.lock, PixelLock::Width) => {
                let base_aspect = grid.width as f32 / grid.height as f32;
                2. * ((baseline * 0.5).tan() * base_aspect / aspect).atan()
            }
            _ => baseline,
        };
        // The scene's minimum keeps gameplay visible on portrait displays.
        let minimum = if camera.main {
            scene.min_horizontal_fov.to_radians()
        } else {
            0.
        };
        let required = 2. * ((minimum * 0.5).tan() / aspect).atan();
        let vertical_fov = desired.max(required).min(150_f32.to_radians());
        let projection = Mat4::perspective_rh(vertical_fov, aspect, lod::NEAR, FAR);
        let view_matrix = Mat4::look_to_rh(eye, direction, Vec3::Y);
        let matrix = projection * view_matrix;
        self.highlight = camera
            .world
            .then(|| outline::Highlight::new(renderer, game, matrix))
            .flatten();
        let uploaded = if camera.world {
            self.prepare_instances(renderer, game, eye, view_matrix, projection.y_axis.y)
        } else {
            0
        };
        let uniforms = renderer.uniforms(scene, frame.tick, matrix, eye, size.height);
        renderer
            .queue
            .write_buffer(&self.camera, 0, bytemuck::cast_slice(&uniforms));

        let volume = scene
            .view_volumes
            .iter()
            .find(|volume| camera.world && volume.contains(eye.to_array()));
        if let Some(volume) = volume {
            if self
                .effect
                .as_ref()
                .is_none_or(|effect| effect.size != size)
            {
                let project = &game.project;
                let shader = shaders::module(&renderer.device, project, shaders::VIEW_EFFECT)?;
                self.effect = Some(view_effect::ViewEffect::new(
                    &renderer.device,
                    renderer.format,
                    &shader,
                    size,
                ));
            }
            let effect = self.effect.as_ref().expect("view effect");
            effect.prepare(&renderer.queue, volume, !renderer.srgb_attachment);
        } else {
            self.effect = None;
        }
        if let Some(highlight) = &mut self.highlight {
            let look = scene.outline.unwrap_or_default();
            if highlight.frame(&look, size, camera.grid.is_some()) {
                let outliner = renderer.outliner.as_ref().expect("prepared outliner");
                if self.outline.as_ref().is_none_or(|mask| mask.size != size) {
                    self.outline = Some(outliner.mask(renderer, &self.camera, size));
                }
                let mask = self.outline.as_ref().expect("outline mask");
                mask.prepare(&renderer.queue, highlight, &look, !renderer.srgb_attachment);
            } else {
                self.highlight = None;
            }
        }
        Ok((
            Shot {
                layout,
                eye,
                matrix,
                uniforms,
            },
            uploaded,
        ))
    }
}

impl Renderer {
    fn uniforms(&self, scene: &Scene, tick: u64, matrix: Mat4, eye: Vec3, height: u32) -> Uniforms {
        let light = &scene.lighting;
        let mut uniforms = [[0_f32; 4]; 12];
        uniforms[..4].copy_from_slice(&matrix.to_cols_array_2d());
        uniforms[4] = eye.extend(1.).to_array();
        uniforms[5][..3].copy_from_slice(&light.ambient);
        uniforms[6][..3].copy_from_slice(&light.sunlight);
        uniforms[7] = Vec3::from_array(light.direction)
            .normalize()
            .extend(f32::from(scene.sky.is_some()))
            .to_array();
        let sky = scene.sky.unwrap_or([scene.ambient; 2]);
        uniforms[8][..3].copy_from_slice(&sky[0]);
        uniforms[9][..3].copy_from_slice(&sky[1]);
        if let Some(atmosphere) = scene.atmosphere {
            uniforms[8][3] = atmosphere.scattering;
            uniforms[9][3] = atmosphere.clouds;
        }
        let fog = scene.fog.unwrap_or([1.0e6, 1.0e6 + 1.]);
        uniforms[10] = [
            fog[0],
            fog[1],
            tick as f32 / rgine_runtime::TICK_RATE as f32,
            f32::from(!self.srgb_attachment),
        ];
        let plane = self.reflection_plane(scene);
        uniforms[11] = [
            scene.foliage_wind,
            plane.unwrap_or_default(),
            f32::from(plane.is_some()),
            height as f32,
        ];
        uniforms
    }

    fn reflection_plane(&self, scene: &Scene) -> Option<f32> {
        scene.water_reflection_y.filter(|_| self.water_count > 0)
    }

    /// Draw the cameras from back to front. The first one clears the output.
    pub(super) fn draw_views(
        &mut self,
        game: &Session,
        output: &wgpu::TextureView,
        surface: Viewport,
        views: &mut [View],
        timestamp_range: Option<Range<u32>>,
    ) -> Result<wgpu::CommandEncoder> {
        let scene = &game.project.scenes[&game.frame.scene];
        let direct = |camera: &SceneView| {
            let size = camera.layout(surface).viewport;
            camera.grid.is_none()
                && camera.world
                && size.width == surface.width
                && size.height == surface.height
        };
        if self.compositor.is_none() && !scene.views.iter().all(direct) {
            self.compositor = Some(Compositor::new(&self.device, self.format));
        }
        if !game.frame.highlight.is_empty() {
            self.prepare_outliner(&game.project, scene)?;
        }
        let mut shots = Vec::with_capacity(views.len());
        self.instance_upload_bytes = 0;
        for (view, camera) in views.iter_mut().zip(&scene.views) {
            let (shot, uploaded) = view.prepare(self, game, camera, surface)?;
            self.instance_upload_bytes += uploaded;
            shots.push(shot);
        }
        self.prepare_skinned_vertices(game, views);

        let mut encoder = self.device.create_command_encoder(&Default::default());
        let clock = Clock {
            queries: self.timestamps.clone().zip(timestamp_range),
            started: Cell::new(false),
        };
        // Shadows keep the detail of the main camera, so that adding a camera
        // does not change them. Without a world there, the first other one counts.
        let main = scene.views.iter().position(|v| v.main && v.world);
        let caster = main.or_else(|| scene.views.iter().position(|v| v.world));
        let mut submitted = 0;
        if let Some(index) = caster.filter(|_| self.caster.is_some()) {
            let uniforms = shots[index].uniforms;
            submitted += self
                .cast_shadows(&mut encoder, &views[index], uniforms, clock.pass(false))
                .vertices;
        }
        self.mesh_draw_calls = 0;
        self.mesh_instances = 0;
        for (index, (view, shot)) in views.iter_mut().zip(&shots).enumerate() {
            let camera = &scene.views[index];
            let last = index + 1 == scene.views.len();
            let image = view.target.as_ref().map(|target| target.color.clone());
            let image = image.as_ref().unwrap_or(output);
            submitted +=
                self.draw_view(&mut encoder, scene, camera, view, shot, image, last, &clock);
            if let (Some(target), Some(compositor)) = (&view.target, &self.compositor) {
                compositor.place(
                    &mut encoder,
                    target,
                    output,
                    shot.layout,
                    index == 0,
                    camera.world,
                );
            }
        }
        self.submitted_vertices = submitted;
        Ok(encoder)
    }

    #[allow(clippy::too_many_arguments, reason = "one frame of one camera")]
    fn draw_view(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        camera: &SceneView,
        view: &mut View,
        shot: &Shot,
        image: &wgpu::TextureView,
        last: bool,
        clock: &Clock,
    ) -> u32 {
        let mut submitted = 0;
        let sprites = self.sprites.as_ref().filter(|_| camera.main);
        let size = view.depth.as_ref().expect("prepared camera").0;
        let plane = self.reflection_plane(scene).filter(|_| camera.world);
        let solid = self.solid.as_ref().zip(self.shadows.solid.as_ref());
        let water = self.water.as_ref().zip(self.shadows.water.as_ref());
        if let (Some(y), Some((solid, shadows)), Some((water, _))) = (plane, solid, water) {
            let half = wgpu::Extent3d {
                width: size.width.div_ceil(2),
                height: size.height.div_ceil(2),
                depth_or_array_layers: 1,
            };
            if view.reflection.as_ref().is_none_or(|r| r.size != half) {
                view.reflection = Some(Reflection::new(
                    self,
                    &solid.pipeline,
                    water,
                    &view.camera,
                    half,
                ));
            }
            let r = view.reflection.as_ref().expect("reflection");
            let mirror = Mat4::from_translation(Vec3::Y * (2. * y))
                * Mat4::from_scale(Vec3::new(1., -1., 1.));
            let mut uniforms = shot.uniforms;
            uniforms[..4].copy_from_slice(&(shot.matrix * mirror).to_cols_array_2d());
            uniforms[4] = mirror.transform_point3(shot.eye).extend(1.).to_array();
            uniforms[11][2] = -1.;
            self.queue
                .write_buffer(&r.camera, 0, bytemuck::cast_slice(&uniforms));
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("planar reflection"),
                timestamp_writes: clock.pass(false),
                color_attachments: &[color(
                    &r.color,
                    wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                )],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &r.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&solid.pipeline);
            pass.set_bind_group(1, shadows, &[]);
            pass.set_bind_group(2, &solid.local_lights.bindings, &[]);
            submitted += self
                .geometry(&mut pass, view, &r.geometry, Some(&solid.smooth))
                .vertices;
        }

        let materials = self.materials.as_ref().filter(|_| camera.world);
        let materials = materials.zip(view.materials.as_ref());
        let visible = materials.map_or_else(Default::default, |(materials, _)| {
            materials.visible(shot.matrix, shot.eye)
        });
        // The world draws into its own image first when a surface reads it.
        let mut behind = None;
        if let (Some(_), Some((materials, _))) = (visible.copy_at, materials) {
            if view.behind.as_ref().is_none_or(|old| old.size != size) {
                view.behind = Some(materials.behind(&self.device, size));
            }
            behind = view.behind.as_ref();
        }
        let copied = behind.is_some();
        let effect = view.effect.as_ref();
        let outline = view.outline.as_ref().zip(view.highlight.as_ref());
        let world = effect.map_or(image, |effect| &effect.color);
        let first = behind.map_or(world, |behind| &behind.color);
        let depth = effect.map_or(&view.depth.as_ref().expect("prepared camera").1, |effect| {
            &effect.depth
        });
        let [r, g, b] = scene.ambient.map(|linear| {
            let c = f64::from(linear);
            if self.srgb_attachment {
                c
            } else if c <= 0.0031308 {
                12.92 * c
            } else {
                1.055 * c.powf(1. / 2.4) - 0.055
            }
        });
        let mut background = wgpu::LoadOp::Clear(if camera.world {
            wgpu::Color { r, g, b, a: 1. }
        } else {
            wgpu::Color::TRANSPARENT
        });
        if scene.sky.is_some() && camera.world {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sky gradient"),
                timestamp_writes: clock.pass(false),
                color_attachments: &[color(first, background)],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            let bindings = view.sky.as_ref().expect("prepared sky");
            if let Some(panorama) = &self.sky_image {
                panorama.bind(&mut pass, bindings);
            } else {
                pass.set_pipeline(self.sky.as_ref().expect("prepared sky"));
                pass.set_bind_group(0, bindings, &[]);
            }
            pass.draw(0..3, 0..1);
            background = wgpu::LoadOp::Load;
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                timestamp_writes: clock
                    .pass(last && !copied && effect.is_none() && outline.is_none()),
                color_attachments: &[color(first, background)],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.),
                        store: if copied || effect.is_some() || outline.is_some() {
                            wgpu::StoreOp::Store
                        } else {
                            wgpu::StoreOp::Discard
                        },
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            if camera.world {
                if let (Some((solid, shadows)), Some(material)) = (solid, &view.material) {
                    pass.set_pipeline(&solid.pipeline);
                    pass.set_bind_group(1, shadows, &[]);
                    pass.set_bind_group(2, &solid.local_lights.bindings, &[]);
                    let stats = self.geometry(&mut pass, view, material, Some(&solid.smooth));
                    submitted += stats.vertices;
                    self.mesh_draw_calls += stats.draws;
                    self.mesh_instances += stats.instances;
                }
                let reflected = view.reflection.as_ref().map(|r| &r.water);
                let surface = reflected.or(view.water.as_ref());
                if let (Some(vertices), Some((water, shadows)), Some(surface)) =
                    (&self.water_vertices, water, surface)
                {
                    pass.set_pipeline(water);
                    pass.set_bind_group(1, shadows, &[]);
                    pass.set_bind_group(0, surface, &[]);
                    pass.set_vertex_buffer(0, vertices.slice(..));
                    pass.draw(0..self.water_count, 0..1);
                    submitted += self.water_count;
                }
                if let (Some(water), Some(bindings)) =
                    (&self.patterned_water, &view.patterned_water)
                {
                    water.draw(&mut pass, bindings, shot.eye);
                    submitted += water.count();
                }
                if let Some((materials, inputs)) = materials {
                    let part = 0..visible.copy_at.unwrap_or(visible.len());
                    submitted += materials.draw(&mut pass, inputs, None, &visible, part);
                }
            }
            if let Some(batch) = sprites.filter(|_| !copied) {
                batch.draw(&mut pass);
            }
        }
        if let (Some(behind), Some((materials, inputs))) = (behind, materials) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("surfaces over a scene copy"),
                timestamp_writes: clock.pass(last && effect.is_none() && outline.is_none()),
                color_attachments: &[color(world, wgpu::LoadOp::Clear(wgpu::Color::BLACK))],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: if effect.is_some() || outline.is_some() {
                            wgpu::StoreOp::Store
                        } else {
                            wgpu::StoreOp::Discard
                        },
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            materials.restore(&mut pass, behind);
            let part = visible.copy_at.unwrap_or_default()..visible.len();
            submitted += materials.draw(&mut pass, inputs, Some(behind), &visible, part);
            if let Some(batch) = sprites {
                batch.draw(&mut pass);
            }
        }
        if let Some(effect) = effect {
            effect.apply(encoder, image, clock.pass(last && outline.is_none()));
        }
        if let (Some((mask, highlight)), Some(outliner), Some(vertices), Some(poses)) =
            (outline, &self.outliner, &self.vertices, &view.poses)
        {
            submitted += outliner.draw_mask(encoder, mask, highlight, depth, [vertices, poses]);
            outliner.compose(encoder, mask, highlight, image, clock.pass(last));
        }
        submitted
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use crate::{Offscreen, capture};
    use anyhow::Result;
    use rgine_runtime::{Input, Project, Session, Viewport};
    use serde_json::{Value, json};

    const SIZE: [u32; 2] = [320, 240];

    fn wall() -> Vec<u8> {
        let mut data = b"RGM1".to_vec();
        for [x, y] in [
            [-1., -1.],
            [1., -1.],
            [1., 1.],
            [-1., -1.],
            [1., 1.],
            [-1., 1_f32],
        ] {
            // A slanted edge crosses the grid, so filtering would show.
            for v in [x + y * 0.3, y, 0., 1., 1. - x.abs() * 0.5, 0.2] {
                data.extend(v.to_le_bytes());
            }
        }
        data
    }

    /// Scene `a` with the given cameras and a scene `b` at full resolution.
    fn start(cameras: Value) -> Result<Session> {
        let mut atlas = Vec::new();
        let mut encoder = png::Encoder::new(&mut atlas, 8, 8);
        encoder.set_color(png::ColorType::Rgba);
        let texels: Vec<u8> = (0..64)
            .flat_map(|i| [0, 0, 255, if i % 8 < 4 { 255 } else { 128 }])
            .collect();
        encoder.write_header()?.write_image_data(&texels)?;
        let scene = |id: &str, cameras: &Value| {
            json!({"id":id, "version":1, "script":"room.rhai", "atlas":"atlas", "fixed_camera":true,
                "spawn":[0,0,0], "ambient":[0,1,0], "sky":[[0,1,0],[0,0.2,0]],
                "lighting":{"ambient":[1,1,1],"sunlight":[0,0,0]}, "cameras":cameras,
                "entities":[{"id":"wall","movable":true,"position":[0,0.55,-3],"components":{"asset":"wall"}}]})
        };
        let scenes = [scene("a", &cameras), scene("b", &json!([]))];
        let project = Project::read(|path| {
            Ok(match path {
                "game.toml" => br#"version=1
name="Camera probe"
description="Engine-owned camera composition fixture"
entry="a"
actions=["a","b"]
[scenes]
a="a.json"
b="b.json"
[assets]
wall={path="wall.rgm"}
atlas={path="atlas.png"}
"#
                .to_vec(),
                "a.json" => serde_json::to_vec(&scenes[0])?,
                "b.json" => serde_json::to_vec(&scenes[1])?,
                "room.rhai" => br#"fn update(s,e) {
                    for id in ["a","b"] { if id in e.input.actions { return #{state:s, scene:id}; } }
                    #{state:s, sprites:[[0,0,8,8,4,4]]}
                }"#
                .to_vec(),
                "wall.rgm" => wall(),
                "atlas.png" => atlas.clone(),
                _ => anyhow::bail!("unexpected fixture file {path}"),
            })
        })?;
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

    fn pixels(cameras: Value) -> Result<Vec<[u8; 4]>> {
        let image = capture(&start(cameras)?)?;
        let mut reader = png::Decoder::new(std::io::Cursor::new(image.png)).read_info()?;
        let mut data = vec![0; reader.output_buffer_size().expect("fixture size")];
        reader.next_frame(&mut data)?;
        Ok(data.as_chunks::<4>().0.to_vec())
    }

    fn at(image: &[[u8; 4]], x: usize, y: usize) -> [u8; 4] {
        image[y * SIZE[0] as usize + x]
    }

    fn grid(width: u32, height: u32) -> Value {
        json!({"kind":"pixel","width":width,"height":height,"lock":"fit"})
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn another_camera_leaves_a_pixel_camera_unchanged() -> Result<()> {
        // The grid is 80 by 60 at 4x. The other camera covers one corner.
        let alone = pixels(json!([{"id":"main","view_style":grid(80, 60)}]))?;
        let both = pixels(json!([
            {"id":"main","view_style":grid(80, 60)},
            {"id":"inset","area":[0.75,0.75,0.25,0.25],"pose":[0,0.55,0,0,0]},
        ]))?;
        let mut inside = 0;
        for y in 0..SIZE[1] as usize {
            for x in 0..SIZE[0] as usize {
                let texel = at(&alone, x - x % 4, y - y % 4);
                assert_eq!(at(&alone, x, y), texel, "texel at {x},{y}");
                if x >= 240 && y >= 180 {
                    inside += usize::from(at(&both, x, y) != at(&alone, x, y));
                } else {
                    assert_eq!(at(&both, x, y), at(&alone, x, y), "pixel at {x},{y}");
                }
            }
        }
        assert!(inside > 100, "the other camera drew {inside} pixels");
        Ok(())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn pixel_sprites_show_the_realistic_camera_behind_them() -> Result<()> {
        let backdrop = pixels(json!([{"id":"back","main":true}]))?;
        let both = pixels(json!([
            {"id":"back","pose":[0,0.55,0,0,0]},
            {"id":"front","main":true,"world":false,"view_style":grid(80, 60)},
        ]))?;
        // The sprite covers 16 to 48 on both axes. Its right half is translucent.
        assert_eq!(at(&both, 17, 17), [0, 0, 255, 255]);
        assert_eq!(at(&both, 15, 17), at(&backdrop, 15, 17));
        let mixed = at(&both, 40, 17);
        let behind = at(&backdrop, 60, 17);
        assert!(
            mixed[1] > 60 && mixed[1] < behind[1] && mixed[2] > 150,
            "{mixed:?} {behind:?}"
        );
        // The wall keeps the full resolution of the display.
        let row = |image: &[[u8; 4]]| (60..320).map(|x| at(image, x, 120)).collect::<Vec<_>>();
        assert_eq!(row(&both), row(&backdrop));
        Ok(())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn memory_returns_to_its_baseline_after_scene_switches() -> Result<()> {
        let mut game = start(json!([
            {"id":"main","view_style":grid(80, 60)},
            {"id":"inset","area":[0.5,0.5,0.5,0.5]},
        ]))?;
        let mut target = Offscreen::with_size(1, SIZE)?;
        let mut measure = |game: &Session| -> Result<_> {
            target.draw(game, None)?;
            let renderer = &target.renderer;
            Ok((
                renderer.gpu_assets().bytes(),
                renderer.target_bytes(),
                renderer.views.len(),
                renderer.compositor.is_some(),
            ))
        };
        let mixed = measure(&game)?;
        // Depth and color for both cameras, and the one-texel shadow map.
        assert_eq!(mixed.1, 8 * (80 * 60 + 160 * 120) + 4);
        let go = |game: &mut Session, scene: &str| {
            game.step(&Input {
                actions: vec![scene.into()],
                ..Default::default()
            })
        };
        go(&mut game, "b")?;
        let full = measure(&game)?;
        // One camera that fills the output needs only its depth.
        assert_eq!((full.1, full.2, full.3), (4 * 320 * 240 + 4, 1, false));
        for _ in 0..20 {
            go(&mut game, "a")?;
            assert_eq!(measure(&game)?, mixed);
            go(&mut game, "b")?;
            assert_eq!(measure(&game)?, full);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn a_scene_creates_only_the_pipelines_it_draws_with() -> Result<()> {
        let mut game = start(json!([
            {"id":"main","world":false,"view_style":grid(80, 60)},
        ]))?;
        let mut target = Offscreen::with_size(1, SIZE)?;
        let mut created = |game: &Session| -> Result<_> {
            target.draw(game, None)?;
            let renderer = &target.renderer;
            Ok((
                renderer.solid.is_some(),
                renderer.sky.is_some(),
                renderer.water.is_some() || renderer.patterned_water.is_some(),
            ))
        };
        assert_eq!(created(&game)?, (false, false, false));
        // Scene `b` has a sky and a wall. Its pipelines stay for the next visit.
        for scene in ["b", "a"] {
            game.step(&Input {
                actions: vec![scene.into()],
                ..Default::default()
            })?;
            assert_eq!(created(&game)?, (true, true, false));
        }
        Ok(())
    }
}
