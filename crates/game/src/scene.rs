//! The driving course as seen: ground, plants, ramps, targets, sun and sky.

use crate::model;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{CascadeShadowConfigBuilder, NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use tsb_sim::course::{self, Plant};
use tsb_sim::{Targets, range::TargetPlaces};

pub fn plugin(app: &mut App) {
    app.insert_resource(ClearColor(model::paint(model::HORIZON)))
        .insert_resource(GlobalAmbientLight {
            color: model::paint("cfe0ea"),
            brightness: 1100.0,
            ..default()
        })
        .add_systems(PreStartup, make_paint)
        .add_systems(Startup, setup.in_set(Built))
        .add_systems(Update, (tip_targets, carry_sky));
}

/// The one material that takes its colours from the models.
#[derive(Resource, Clone)]
pub struct Paint(pub Handle<StandardMaterial>);

/// The course has been built, and what the depot shares with it.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Built;

/// The meshes of what grows and lies about.
#[derive(Resource)]
pub struct Plants([Mesh3d; 3]);

impl Plants {
    pub fn spawn(
        &self,
        commands: &mut Commands,
        paint: &MeshMaterial3d<StandardMaterial>,
        plant: Plant,
        at: Transform,
    ) {
        let mesh = match plant {
            Plant::Pine => &self.0[0],
            Plant::Rock => &self.0[1],
            Plant::Bush => &self.0[2],
        };
        let mut entity = commands.spawn((mesh.clone(), paint.clone(), at));
        if plant == Plant::Bush {
            entity.insert(NotShadowCaster);
        }
    }
}

/// Its number, and how far it has tipped over, from 0 to 1.
#[derive(Component)]
struct Target(usize, f32);

#[derive(Component)]
struct Sky;

fn make_paint(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>) {
    commands.insert_resource(Paint(materials.add(StandardMaterial {
        perceptual_roughness: 0.88,
        reflectance: 0.25,
        ..default()
    })));
}

fn setup(
    mut commands: Commands,
    paint: Res<Paint>,
    places: Res<TargetPlaces>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        DirectionalLight {
            color: model::paint("ffeccb"),
            illuminance: 9_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-62.0, 66.0, 55.0).looking_at(Vec3::ZERO, Vec3::Y),
        CascadeShadowConfigBuilder {
            num_cascades: 2,
            maximum_distance: 70.0,
            first_cascade_far_bound: 16.0,
            ..default()
        }
        .build(),
    ));
    commands.spawn((
        Sky,
        Mesh3d(meshes.add(model::sky())),
        MeshMaterial3d(materials.add(StandardMaterial {
            unlit: true,
            fog_enabled: false,
            cull_mode: None,
            ..default()
        })),
        NotShadowCaster,
        NotShadowReceiver,
        NoFrustumCulling,
    ));

    let paint = MeshMaterial3d(paint.0.clone());
    commands.spawn((
        Mesh3d(meshes.add(model::ground())),
        paint.clone(),
        NotShadowCaster,
    ));
    for ramp in course::ramps() {
        commands.spawn((
            Mesh3d(meshes.add(model::ramp(&ramp))),
            paint.clone(),
            ramp.at,
        ));
    }
    let plants =
        Plants([model::pine(), model::rock(), model::bush()].map(|m| Mesh3d(meshes.add(m))));
    for (plant, at) in course::plants() {
        plants.spawn(&mut commands, &paint, plant, at);
    }
    commands.insert_resource(plants);
    let target = Mesh3d(meshes.add(model::target()));
    for (i, place) in places.0.iter().enumerate() {
        commands.spawn((Target(i, 0.0), target.clone(), paint.clone(), *place));
    }
}

fn tip_targets(
    time: Res<Time>,
    down: Query<&Targets>,
    places: Res<TargetPlaces>,
    mut targets: Query<(&mut Target, &mut Transform)>,
) {
    let down = down.single().copied().unwrap_or_default();
    for (mut target, mut at) in &mut targets {
        // Down quickly, up slowly.
        let (goal, speed) = if down.is_down(target.0) {
            (1.0, 6.0)
        } else {
            (0.0, 1.5)
        };
        if target.1 != goal {
            let step = speed * time.delta_secs();
            target.1 += (goal - target.1).clamp(-step, step);
            let tip = Quat::from_rotation_x(target.1 * target.1 * 1.5);
            at.rotation = places.0[target.0].rotation * tip;
        }
    }
}

/// The sky is always the same distance away.
fn carry_sky(
    camera: Query<&Transform, (With<Camera3d>, Without<Sky>)>,
    mut sky: Query<&mut Transform, With<Sky>>,
) {
    if let (Ok(camera), Ok(mut sky)) = (camera.single(), sky.single_mut()) {
        sky.translation = camera.translation;
    }
}
