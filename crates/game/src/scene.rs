//! The driving course as seen: ground, plants, ramps, targets, sun and sky.

use crate::detail::Detail;
use crate::model;
use crate::surface::{Paint, Surface};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{CascadeShadowConfigBuilder, NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use tsb_net::Origin;
use tsb_sim::biome::{Biome, Blend};
use tsb_sim::course::{self, Plant};
use tsb_sim::{Land, Targets, range::TargetPlaces};

pub fn plugin(app: &mut App) {
    app.insert_resource(ClearColor(model::paint(model::HORIZON)))
        .insert_resource(GlobalAmbientLight {
            color: model::paint("cfe0ea"),
            brightness: 1100.0,
            ..default()
        })
        .add_systems(Startup, setup)
        .add_systems(Update, (tip_targets, carry_sky, change_air));
}

/// The meshes of what grows and lies about.
struct Plants([Detail; 3]);

impl Plants {
    fn spawn(
        &self,
        commands: &mut Commands,
        paint: &MeshMaterial3d<Surface>,
        plant: Plant,
        at: Transform,
    ) {
        let mesh = match plant {
            Plant::Pine => &self.0[0],
            Plant::Rock => &self.0[1],
            _ => &self.0[2],
        };
        let mut entity = commands.spawn((mesh.mesh(), paint.clone(), at));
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
    let sky = materials.add(StandardMaterial {
        unlit: true,
        fog_enabled: false,
        cull_mode: None,
        ..default()
    });
    commands.spawn((
        Sky,
        Mesh3d(meshes.add(model::sky().build())),
        MeshMaterial3d(sky),
        NotShadowCaster,
        NotShadowReceiver,
        NoFrustumCulling,
    ));

    let paint = MeshMaterial3d(paint.plain.clone());
    commands.spawn((
        Mesh3d(meshes.add(model::ground().build())),
        paint.clone(),
        NotShadowCaster,
    ));
    for ramp in course::ramps() {
        commands.spawn((
            Mesh3d(meshes.add(model::ramp(&ramp).build())),
            paint.clone(),
            ramp.at,
        ));
    }
    let plants = Plants(
        [model::pine, model::rock, model::bush].map(|build| Detail::new(&mut meshes, build)),
    );
    for (plant, at) in course::plants() {
        plants.spawn(&mut commands, &paint, plant, at);
    }
    let target = Detail::new(&mut meshes, model::target);
    for (i, place) in places.0.iter().enumerate() {
        commands.spawn((Target(i, 0.0), target.mesh(), paint.clone(), *place));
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

/// The colour of the horizon and how thick the air is.
fn air(biome: Biome) -> (LinearRgba, f32) {
    let (colour, haze) = match biome {
        Biome::Desert => (model::HORIZON, 0.0042),
        Biome::Farm => ("d8e7dc", 0.0036),
        Biome::Mountain => ("c3d6dc", 0.0046),
        Biome::Coast => ("cbe5ef", 0.0032),
    };
    (model::paint(colour).to_linear(), haze)
}

/// Every biome has its own air, which changes as slowly as the land.
fn change_air(
    land: Res<Land>,
    origin: Res<Origin>,
    mut cameras: Query<(&Transform, &mut DistanceFog)>,
    sky: Query<&MeshMaterial3d<StandardMaterial>, With<Sky>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut clear: ResMut<ClearColor>,
    mut last: Local<Option<Blend>>,
) {
    let (Ok((at, mut fog)), Ok(sky)) = (cameras.single_mut(), sky.single()) else {
        return;
    };
    let mix = if course::is_here(at.translation) {
        let from = Biome::Desert;
        Blend {
            from,
            to: from,
            t: 0.0,
        }
    } else {
        land.mix(origin.along(at.translation.x))
    };
    if last.replace(mix) == Some(mix) {
        return;
    }
    let [from, to] = [mix.from, mix.to].map(air);
    let horizon = from.0.mix(&to.0, mix.t);
    fog.color = horizon.into();
    fog.falloff = FogFalloff::ExponentialSquared {
        density: mix.blend(|b| air(b).1),
    };
    clear.0 = horizon.into();
    if let Some(mut sky) = materials.get_mut(&sky.0) {
        // The sky's own colours are the desert's.
        let desert = air(Biome::Desert).0;
        sky.base_color = LinearRgba::rgb(
            horizon.red / desert.red,
            horizon.green / desert.green,
            horizon.blue / desert.blue,
        )
        .into();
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
