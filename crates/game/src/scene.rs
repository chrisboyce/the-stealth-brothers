//! Test scene: a floor, some walls, 50 moving cubes and one shadowed light. The
//! cubes follow the game clock, so everyone in a game sees them in the same place.

use bevy::light::CascadeShadowConfigBuilder;
use bevy::prelude::*;
use tsb_net::WorldTime;

/// How many moving objects the M0 performance check asks for.
pub const MOVING_OBJECTS: usize = 50;

pub fn plugin(app: &mut App) {
    app.insert_resource(ClearColor(Color::srgb(0.55, 0.65, 0.8)))
        .add_systems(Startup, setup)
        .add_systems(Update, move_objects);
}

/// A cube that circles a centre point and bobs up and down.
#[derive(Component)]
struct Mover {
    centre: Vec3,
    radius: f32,
    speed: f32,
    phase: f32,
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        DirectionalLight {
            illuminance: 10_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(30.0, 50.0, 20.0).looking_at(Vec3::ZERO, Vec3::Y),
        CascadeShadowConfigBuilder {
            maximum_distance: 80.0,
            first_cascade_far_bound: 12.0,
            ..default()
        }
        .build(),
    ));

    let floor = materials.add(Color::srgb(0.35, 0.4, 0.35));
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(120.0, 120.0))),
        MeshMaterial3d(floor),
    ));

    // A few static blocks to give a sense of scale and something to hide behind.
    let wall = materials.add(Color::srgb(0.6, 0.55, 0.5));
    let block = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    for (x, z, w, h, d) in [
        (-12.0, -8.0, 8.0, 3.0, 1.0),
        (10.0, -14.0, 1.0, 4.0, 10.0),
        (0.0, 18.0, 14.0, 2.0, 1.0),
        (-20.0, 10.0, 3.0, 6.0, 3.0),
    ] {
        commands.spawn((
            Mesh3d(block.clone()),
            MeshMaterial3d(wall.clone()),
            Transform::from_xyz(x, h / 2.0, z).with_scale(Vec3::new(w, h, d)),
        ));
    }

    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    for i in 0..MOVING_OBJECTS {
        let t = i as f32 / MOVING_OBJECTS as f32;
        let material = materials.add(Color::hsl(t * 360.0, 0.7, 0.55));
        let ring = (i % 5) as f32;
        commands.spawn((
            Mesh3d(cube.clone()),
            MeshMaterial3d(material),
            Transform::default(),
            Mover {
                centre: Vec3::new(0.0, 1.5 + ring * 0.6, 0.0),
                radius: 6.0 + ring * 4.0,
                speed: 0.3 + 0.1 * ring,
                phase: t * std::f32::consts::TAU * 7.0,
            },
        ));
    }
}

fn move_objects(time: Res<WorldTime>, mut movers: Query<(&Mover, &mut Transform)>) {
    let t = time.0;
    for (m, mut transform) in &mut movers {
        let a = m.phase + t * m.speed;
        transform.translation = m.centre
            + Vec3::new(
                a.cos() * m.radius,
                (t * 2.0 + m.phase).sin() * 0.5,
                a.sin() * m.radius,
            );
        transform.rotation = Quat::from_rotation_y(t + m.phase) * Quat::from_rotation_x(t * 0.7);
    }
}
