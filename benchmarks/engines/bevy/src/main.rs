//! The shared workloads in Bevy. Usage: bench-bevy SCENE COUNT WARMUP FRAMES [--render] [--shot FILE]
use bevy::{
    app::SubApps,
    asset::RenderAssetUsages,
    camera::RenderTarget,
    diagnostic::DiagnosticsStore,
    prelude::*,
    render::{
        RenderPlugin,
        diagnostic::RenderDiagnosticsPlugin,
        render_resource::{PollType, TextureFormat},
        renderer::RenderDevice,
        view::screenshot::{Screenshot, save_to_disk},
    },
    time::TimeUpdateStrategy,
    window::ExitCondition,
};
use bevy_rapier3d::prelude::*;
use std::time::{Duration, Instant};

#[derive(Component)]
struct Marker(u32);

#[derive(Resource)]
struct Workload {
    scene: String,
    count: u32,
    render: bool,
    tick: u32,
}

/// Ground, then `count` boxes on a square grid.
fn spawn(
    mut commands: Commands,
    work: Res<Workload>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
) {
    let assets = meshes.zip(materials).filter(|_| work.render).map(|(mut meshes, mut materials)| {
        let size = if work.scene == "physics" { Vec3::ONE } else { Vec3::new(0.62, 1.1, 0.62) };
        let material = |color| StandardMaterial { base_color: color, perceptual_roughness: 1., reflectance: 0., ..default() };
        (
            meshes.add(Cuboid::from_size(size)),
            materials.add(material(Color::srgb(0.38, 0.81, 0.65))),
            meshes.add(Cuboid::new(200., 1., 200.)),
            materials.add(material(Color::srgb_u8(34, 51, 59))),
        )
    });
    let mut ground = commands.spawn(Transform::from_xyz(0., -1.1, 0.));
    if let Some((_, _, mesh, material)) = &assets {
        ground.insert((Mesh3d(mesh.clone()), MeshMaterial3d(material.clone())));
    }
    if work.scene == "physics" {
        ground.insert((RigidBody::Fixed, Collider::cuboid(100., 0.5, 100.)));
    }
    if work.scene == "empty" {
        return;
    }
    for index in 0..work.count {
        let position = if work.scene == "physics" { drop_position(index) } else { Vec3::ZERO };
        let mut entity = commands.spawn((Marker(index), Transform::from_translation(position)));
        if let Some((mesh, material, ..)) = &assets {
            entity.insert((Mesh3d(mesh.clone()), MeshMaterial3d(material.clone())));
        }
        if work.scene == "physics" {
            entity.insert((RigidBody::Dynamic, Collider::cuboid(0.5, 0.5, 0.5)));
        }
    }
}

/// Median milliseconds of all render passes, without the passes nested in them.
fn gpu_ms(world: &World) -> Option<f64> {
    let store = world.get_resource::<DiagnosticsStore>()?;
    let passes: Vec<_> = store
        .iter()
        .filter_map(|entry| Some((entry.path().as_str().strip_suffix("/elapsed_gpu")?, entry)))
        .collect();
    let nested = |path: &str| {
        passes.iter().any(|(other, _)| path.strip_prefix(other).is_some_and(|rest| rest.starts_with('/')))
    };
    let medians = passes.iter().filter(|(path, _)| !nested(path)).filter_map(|(_, entry)| {
        let mut values: Vec<_> = entry.values().copied().collect();
        values.sort_by(f64::total_cmp);
        values.get(values.len() / 2).copied()
    });
    let total: f64 = medians.sum();
    (total > 0.).then_some(total)
}

/// Layers of 16 by 16 boxes, each layer a little off the one below.
fn drop_position(index: u32) -> Vec3 {
    let (layer, cell) = (index / 256, index % 256);
    let shift = (layer % 3) as f32 * 0.2;
    Vec3::new((cell % 16) as f32 * 1.3 - 9.75 + shift, 1. + layer as f32 * 1.5, (cell / 16) as f32 * 1.3 - 9.75 + shift)
}

fn animate(mut work: ResMut<Workload>, mut markers: Query<(&Marker, &mut Transform)>) {
    work.tick += 1;
    if work.scene != "moving" {
        return;
    }
    let columns = (work.count as f32).sqrt().ceil() as u32;
    for (Marker(index), mut transform) in &mut markers {
        let (column, row) = (index % columns, index / columns);
        let half = (columns - 1) as f32 * 0.55;
        let bob = (work.tick as f32 * 0.035 + *index as f32 * 0.13).sin() * 0.12;
        let yaw = (work.tick * 2 + index * 17) % 360;
        transform.translation = Vec3::new(column as f32 * 1.1 - half, bob, half - row as f32 * 1.1);
        transform.rotation = Quat::from_rotation_y((yaw as f32).to_radians());
    }
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let number = |index: usize| args[index].parse::<u32>().expect("a number");
    let (count, warmup, frames) = (number(1), number(2), number(3));
    let render = args.iter().any(|arg| arg == "--render");
    let shot = args.iter().position(|arg| arg == "--shot").map(|index| args[index + 1].clone());
    let work = Workload { scene: args[0].clone(), count, render, tick: 0 };

    let mut app = App::new();
    if render {
        app.add_plugins(
            DefaultPlugins
                .set(WindowPlugin { primary_window: None, exit_condition: ExitCondition::DontExit, ..default() })
                .set(RenderPlugin { synchronous_pipeline_compilation: true, ..default() }),
        );
        app.add_plugins(RenderDiagnosticsPlugin).insert_resource(ClearColor(Color::BLACK));
    } else {
        app.add_plugins((MinimalPlugins, TransformPlugin, AssetPlugin::default()));
        app.init_asset::<Mesh>();
    }
    // One update is one tick of 1/60 s, however fast the loop runs.
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1. / 60.)));
    if work.scene == "physics" {
        app.insert_resource(TimestepMode::Fixed { dt: 1. / 60., substeps: 1 });
        app.add_plugins(RapierPhysicsPlugin::<NoUserData>::default());
    }
    app.insert_resource(work).add_systems(Startup, spawn).add_systems(Update, animate);
    app.finish();
    app.cleanup();
    let mut apps: SubApps = std::mem::take(app.sub_apps_mut());

    let mut target = None;
    if render {
        let world = apps.main.world_mut();
        let mut image = Image::new_target_texture(1280, 720, TextureFormat::Rgba8UnormSrgb, None);
        image.asset_usage = RenderAssetUsages::RENDER_WORLD;
        let image: RenderTarget = world.resource_mut::<Assets<Image>>().add(image).into();
        world.spawn((
            Camera3d::default(),
            Projection::from(PerspectiveProjection { fov: 50f32.to_radians(), ..default() }),
            Msaa::Off,
            bevy::core_pipeline::tonemapping::Tonemapping::None,
            image.clone(),
            Transform::from_xyz(0., 30., 45.).looking_at(Vec3::ZERO, Vec3::Y),
            AmbientLight { brightness: 300., ..default() },
        ));
        world.spawn((DirectionalLight { illuminance: 3000., ..default() }, Transform::from_xyz(3., 9., 4.).looking_at(Vec3::ZERO, Vec3::Y)));
        target = Some(image);
    }
    let step = |apps: &mut SubApps| {
        let start = Instant::now();
        apps.update();
        if render {
            let device = apps.main.world().resource::<RenderDevice>();
            device.wgpu_device().poll(PollType::Wait { submission_index: None, timeout: None }).expect("GPU");
        }
        start.elapsed().as_secs_f64() * 1e6
    };
    for _ in 0..warmup {
        step(&mut apps);
    }
    let mut times: Vec<_> = (0..frames).map(|_| step(&mut apps)).collect();
    times.sort_by(f64::total_cmp);
    let gpu = gpu_ms(apps.main.world()).map_or("null".into(), |ms| format!("{ms:.4}"));
    let world = apps.main.world_mut();
    let heights: Vec<_> = world.query::<(&Marker, &Transform)>().iter(world).map(|(_, t)| t.translation.y).collect();
    let mean = heights.iter().sum::<f32>() / heights.len().max(1) as f32;
    println!(
        "{{\"frameUs\":{{\"median\":{:.1},\"p95\":{:.1}}},\"gpuMs\":{gpu},\"objects\":{},\"meanHeight\":{mean:.3}}}",
        times[times.len() / 2], times[times.len() * 95 / 100], heights.len()
    );
    if let (Some(path), Some(target)) = (shot, target) {
        let image = target.as_image().expect("an image").clone();
        world.spawn(Screenshot::image(image)).observe(save_to_disk(path));
        for _ in 0..10 {
            step(&mut apps);
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
