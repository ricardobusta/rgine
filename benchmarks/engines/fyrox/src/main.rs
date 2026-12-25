//! The shared workloads in Fyrox. Usage: bench-fyrox SCENE COUNT WARMUP FRAMES [--render]
use fyrox::{
    asset::{io::FsResourceIo, manager::ResourceManager, untyped::ResourceKind},
    core::{
        algebra::{Matrix4, UnitQuaternion, Vector3},
        color::Color,
        math::Matrix4Ext,
        pool::Handle,
        task::TaskPool,
    },
    dpi::PhysicalSize,
    engine::{
        ApplicationLoopController, Engine, EngineInitParams, GraphicsContextParams,
        SerializationContext,
    },
    event::Event,
    event_loop::EventLoop,
    gui::constructor::new_widget_constructor_container,
    scene::{
        EnvironmentLightingSource, Scene,
        base::BaseBuilder,
        camera::{CameraBuilder, PerspectiveProjection, Projection},
        collider::{ColliderBuilder, ColliderShape},
        light::{BaseLightBuilder, directional::DirectionalLightBuilder},
        mesh::{
            MeshBuilder,
            surface::{SurfaceBuilder, SurfaceData, SurfaceResource},
        },
        node::Node,
        rigidbody::{RigidBodyBuilder, RigidBodyType},
        transform::TransformBuilder,
    },
    window::WindowAttributes,
};
use std::{cell::Cell, sync::Arc, time::Instant};

struct Workload {
    name: String,
    count: u32,
    warmup: u32,
    frames: u32,
}

/// Layers of 16 by 16 boxes, each layer a little off the one below.
fn drop_position(index: u32) -> Vector3<f32> {
    let (layer, cell) = (index / 256, index % 256);
    let shift = (layer % 3) as f32 * 0.2;
    Vector3::new(
        (cell % 16) as f32 * 1.3 - 9.75 + shift,
        1. + layer as f32 * 1.5,
        (cell / 16) as f32 * 1.3 - 9.75 + shift,
    )
}

fn at(position: Vector3<f32>) -> BaseBuilder {
    BaseBuilder::new()
        .with_local_transform(TransformBuilder::new().with_local_position(position).build())
}

fn cube(size: Vector3<f32>) -> SurfaceResource {
    let data = SurfaceData::make_cube(Matrix4::new_nonuniform_scaling(&size));
    SurfaceResource::new_ok(fyrox::core::uuid::Uuid::new_v4(), ResourceKind::Embedded, data)
}

fn build(work: &Workload) -> (Scene, Vec<Handle<Node>>) {
    let mut scene = Scene::new();
    scene.rendering_options.ambient_lighting_color = Color::opaque(60, 60, 60);
    scene.rendering_options.environment_lighting_source = EnvironmentLightingSource::AmbientColor;
    scene.set_skybox(None);
    let graph = &mut scene.graph;
    let physics = work.name == "physics";
    let mesh = |surface: &SurfaceResource, base: BaseBuilder| {
        MeshBuilder::new(base).with_surfaces(vec![SurfaceBuilder::new(surface.clone()).build()])
    };
    let floor = mesh(&cube(Vector3::new(200., 1., 200.)), BaseBuilder::new()).build(graph);
    let ground = at(Vector3::new(0., -1.1, 0.)).with_child(floor);
    if physics {
        let shape = ColliderShape::cuboid(100., 0.5, 100.);
        let collider = ColliderBuilder::new(BaseBuilder::new()).with_shape(shape).with_friction(0.5).build(graph);
        RigidBodyBuilder::new(ground.with_child(collider))
            .with_body_type(RigidBodyType::Static)
            .build(graph);
    } else {
        fyrox::scene::pivot::PivotBuilder::new(ground).build(graph);
    }
    let surface =
        cube(if physics { Vector3::repeat(1.) } else { Vector3::new(0.62, 1.1, 0.62) });
    let count = if work.name == "empty" { 0 } else { work.count };
    let markers = (0..count)
        .map(|index| {
            if !physics {
                return mesh(&surface, BaseBuilder::new()).build(graph).to_base();
            }
            let model = mesh(&surface, BaseBuilder::new()).build(graph);
            let shape = ColliderShape::cuboid(0.5, 0.5, 0.5);
            let collider = ColliderBuilder::new(BaseBuilder::new()).with_shape(shape).with_friction(0.5).build(graph);
            RigidBodyBuilder::new(at(drop_position(index)).with_child(collider).with_child(model))
                .with_body_type(RigidBodyType::Dynamic)
                .build(graph)
                .to_base()
        })
        .collect();
    let look = |from: Vector3<f32>| {
        let rotation = UnitQuaternion::face_towards(&-from, &Vector3::y());
        let transform = TransformBuilder::new().with_local_position(from).with_local_rotation(rotation);
        BaseBuilder::new().with_local_transform(transform.build())
    };
    let lens = PerspectiveProjection { fov: 50f32.to_radians(), z_near: 0.1, z_far: 1000. };
    CameraBuilder::new(look(Vector3::new(0., 30., 45.)))
        .with_projection(Projection::Perspective(lens))
        .build(graph);
    // A directional light shines along its negative Y axis.
    let direction = Vector3::new(3., 9., 4.);
    let rotation = UnitQuaternion::rotation_between(&Vector3::y(), &direction).expect("a rotation");
    let sun = BaseBuilder::new()
        .with_cast_shadows(false)
        .with_local_transform(TransformBuilder::new().with_local_rotation(rotation).build());
    DirectionalLightBuilder::new(BaseLightBuilder::new(sun)).build(graph);
    (scene, markers)
}

fn animate(scene: &mut Scene, markers: &[Handle<Node>], tick: u32) {
    let columns = (markers.len() as f32).sqrt().ceil() as u32;
    for (index, marker) in (0u32..).zip(markers) {
        let (column, row) = (index % columns, index / columns);
        let half = (columns - 1) as f32 * 0.55;
        let bob = (tick as f32 * 0.035 + index as f32 * 0.13).sin() * 0.12;
        let yaw = ((tick * 2 + index * 17) % 360) as f32;
        let position = Vector3::new(column as f32 * 1.1 - half, bob, half - row as f32 * 1.1);
        let rotation = UnitQuaternion::from_axis_angle(&Vector3::y_axis(), yaw.to_radians());
        let transform = scene.graph[*marker].local_transform_mut();
        transform.set_position(position).set_rotation(rotation);
    }
}

fn play(engine: &mut Engine, work: &Workload, controller: ApplicationLoopController, render: bool) {
    let (scene, markers) = build(work);
    let scene = engine.scenes.add(scene);
    let mut times = Vec::new();
    for tick in 1..=work.warmup + work.frames {
        let start = Instant::now();
        if work.name == "moving" {
            animate(&mut engine.scenes[scene], &markers, tick);
        }
        engine.update(1. / 60., controller, &mut 0., Default::default());
        if render {
            engine.render().expect("a rendered frame");
        }
        if tick > work.warmup {
            times.push(start.elapsed().as_secs_f64() * 1e6);
        }
    }
    times.sort_by(f64::total_cmp);
    let graph = &engine.scenes[scene].graph;
    let heights = markers.iter().map(|marker| graph[*marker].global_position().y);
    let mean = heights.sum::<f32>() / markers.len().max(1) as f32;
    println!(
        "{{\"frameUs\":{{\"median\":{:.1},\"p95\":{:.1}}},\"objects\":{},\"meanHeight\":{mean:.3}}}",
        times[times.len() / 2], times[times.len() * 95 / 100], markers.len()
    );
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let number = |index: usize| args[index].parse::<u32>().expect("a number");
    let work =
        Workload { name: args[0].clone(), count: number(1), warmup: number(2), frames: number(3) };
    let render = args.iter().any(|arg| arg == "--render");
    let mut window_attributes = WindowAttributes::default();
    window_attributes.inner_size = Some(PhysicalSize::new(1280, 720).into());
    let task_pool = Arc::new(TaskPool::new());
    let mut engine = Engine::new(EngineInitParams {
        graphics_context_params: GraphicsContextParams {
            window_attributes,
            vsync: false,
            msaa_sample_count: None,
            graphics_server_constructor: Default::default(),
            named_objects: false,
        },
        resource_manager: ResourceManager::new(Arc::new(FsResourceIo), task_pool.clone()),
        serialization_context: Arc::new(SerializationContext::new()),
        task_pool,
        widget_constructors: Arc::new(new_widget_constructor_container()),
        dyn_type_constructors: Default::default(),
    })
    .expect("an engine");
    if !render {
        let running = Cell::new(true);
        play(&mut engine, &work, ApplicationLoopController::Headless { running: &running }, false);
        return;
    }
    #[allow(deprecated)]
    EventLoop::new()
        .expect("an event loop")
        .run(move |event, target| {
            if let Event::Resumed = event {
                engine.initialize_graphics_context(target).expect("a graphics context");
                // The other engines draw this scene without these effects.
                let renderer = &mut engine.graphics_context.as_initialized_mut().renderer;
                let mut quality = renderer.get_quality_settings();
                quality.use_ssao = false;
                quality.fxaa = false;
                quality.light_scatter_enabled = false;
                quality.hdr_settings.bloom_settings.use_bloom = false;
                renderer.set_quality_settings(&quality).expect("quality settings");
                play(&mut engine, &work, ApplicationLoopController::ActiveEventLoop(target), true);
                std::process::exit(0);
            }
        })
        .expect("a finished loop");
}
