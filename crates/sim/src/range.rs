//! Practice targets and the car's gun. Whoever shoots decides what was hit;
//! the host keeps count of which targets are down.

use crate::depot::{Depot, Kind, Of};
use crate::fight::{Act, Gun};
use crate::fleet::{Car, MySeat, Seat};
use crate::guards::{Guard, Mood};
use crate::{Layer, course};
use avian3d::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};
use tsb_net::{Far, MyView, Net, Origin, Phase, Senders, Shift, Shifting};

pub const SHOTS_PER_SECOND: f32 = 9.0;
const RANGE: f32 = 220.0;
/// Middle and size of the board, above the foot of the target.
pub const BOARD: Vec3 = Vec3::new(0.0, 1.45, 0.0);
pub const BOARD_RADIUS: f32 = 0.85;
const DOWN_FOR: f32 = 8.0;
/// A car this close to a target runs it over.
const BUMPER: f32 = 2.2;

/// One bit for each of [`course::targets`]: set while it is down.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Targets(pub u32);

impl Targets {
    pub fn is_down(&self, i: usize) -> bool {
        self.0 & (1 << i) != 0
    }
}

/// On the host: when each target was knocked down.
#[derive(Component)]
struct DownSince([f32; 32]);

/// The places of the targets, in order.
#[derive(Resource)]
pub struct TargetPlaces(pub Vec<Transform>);

/// The local player fires a gun.
#[derive(Message, Clone, Copy, Debug)]
pub struct Fired {
    /// Whether something that counts was in the way, and where it ended.
    pub hit: bool,
    pub to: Vec3,
    pub gun: Gun,
}

#[derive(Message, Serialize, Deserialize, Clone, Copy, Debug)]
pub(crate) struct MyShot {
    pub to: Far,
    pub gun: Gun,
}

/// Another player's shot, to draw it.
#[derive(Message, Serialize, Deserialize, Clone, Copy, Debug)]
pub struct ShotSeen {
    pub by: u8,
    pub to: Far,
    pub gun: Gun,
}

#[derive(Message, Serialize, Deserialize, Clone, Copy, Debug)]
struct Knock {
    target: u8,
}

/// What a shot can hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Struck {
    Target(usize),
    Guard { id: u8, head: bool },
    Tank { base: u8, tank: u8 },
}

/// Whether the trigger is held.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct Trigger(pub bool);

/// Shooting, and what comes of it, in `Update`.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ShotSystems;

pub fn plugin(app: &mut App) {
    app.replicate::<Targets>()
        .add_client_message::<MyShot>(Channel::Unreliable)
        .add_client_message::<Knock>(Channel::Ordered)
        .add_server_message::<ShotSeen>(Channel::Unreliable)
        .add_message::<Fired>()
        .init_resource::<Trigger>()
        .insert_resource(TargetPlaces(course::targets()))
        .add_systems(
            Update,
            (
                set_up,
                (shoot, run_over).run_if(|net: Res<Net>| net.phase().in_game()),
                pass_on_shots,
                knock_down,
                stand_up,
            )
                .chain()
                .in_set(ShotSystems)
                .after(crate::fleet::CarSystems),
        )
        .add_systems(
            Shifting,
            |by: Res<Shift>, mut places: ResMut<TargetPlaces>| {
                for at in &mut places.0 {
                    at.translation += by.0;
                }
            },
        );
}

fn set_up(
    mut commands: Commands,
    net: Res<Net>,
    mut last: Local<Option<Phase>>,
    old: Query<Entity, With<Targets>>,
) {
    let phase = net.phase();
    if last.replace(phase) == Some(phase) || matches!(phase, Phase::Guest { .. }) {
        return;
    }
    for entity in &old {
        commands.entity(entity).despawn();
    }
    if phase == Phase::Hosting {
        commands.spawn((Replicated, Targets::default(), DownSince([0.0; 32])));
    }
}

/// What a shot from here would hit.
#[derive(SystemParam)]
pub struct Aim<'w, 's> {
    space: SpatialQuery<'w, 's>,
    places: Res<'w, TargetPlaces>,
    down: Query<'w, 's, &'static Targets>,
    parts: Query<'w, 's, (&'static Kind, &'static Of)>,
    depots: Query<'w, 's, &'static Depot>,
    guards: Query<'w, 's, (&'static Guard, &'static Transform)>,
}

impl Aim<'_, '_> {
    /// Where it ends, and what is in the way.
    pub fn trace(
        &self,
        from: Vec3,
        towards: Dir3,
        own_car: Option<Entity>,
    ) -> (Vec3, Option<Struck>) {
        let filter = SpatialQueryFilter::from_mask([Layer::Ground, Layer::Car])
            .with_excluded_entities(own_car);
        let wall = self.space.cast_ray(from, towards, RANGE, true, &filter);
        let tank = wall
            .and_then(|hit| self.parts.get(hit.entity).ok())
            .and_then(|(kind, of)| match kind {
                Kind::Tank(tank) => Some(Struck::Tank {
                    base: self.depots.iter().find(|d| d.section == of.0)?.slot,
                    tank: *tank,
                }),
                _ => None,
            });
        let wall = wall.map_or(RANGE, |hit| hit.distance);
        let down = self.down.single().copied().unwrap_or_default();
        let mut best = (wall, tank);
        for (i, place) in self.places.0.iter().enumerate() {
            if down.is_down(i) {
                continue;
            }
            let middle = *place * BOARD;
            let facing = place.forward();
            let slope = towards.dot(*facing);
            if slope.abs() < 0.05 {
                continue;
            }
            let distance = (middle - from).dot(*facing) / slope;
            let miss = (from + towards * distance).distance(middle);
            if distance > 0.0 && distance < best.0 && miss < BOARD_RADIUS {
                best = (distance, Some(Struck::Target(i)));
            }
        }
        for (guard, at) in &self.guards {
            if guard.mood == Mood::Dead {
                continue;
            }
            if let Some((distance, head)) = hits_person(from, towards, at.translation)
                && distance < best.0
            {
                best = (distance, Some(Struck::Guard { id: guard.id, head }));
            }
        }
        (from + towards * best.0, best.1)
    }
}

/// How far away a shot hits somebody standing there, and whether in the head.
fn hits_person(from: Vec3, towards: Dir3, feet: Vec3) -> Option<(f32, bool)> {
    let head = feet + Vec3::Y * 1.62 - from;
    let along = head.dot(*towards);
    if along > 0.0 && (head - towards * along).length() < 0.19 {
        return Some((along, true));
    }
    // The body, as an upright cylinder.
    let (flat, way) = ((feet - from).xz(), towards.xz());
    let long = way.length_squared().max(1e-6);
    let along = flat.dot(way) / long;
    let height = from.y + towards.y * along - feet.y;
    let beside = (flat - way * along).length() < 0.32;
    (along > 0.0 && beside && (0.0..1.5).contains(&height)).then_some((along, false))
}

fn shoot(
    time: Res<Time>,
    trigger: Res<Trigger>,
    seat: Res<MySeat>,
    view: Res<MyView>,
    origin: Res<Origin>,
    aim: Aim,
    mut wait: Local<f32>,
    mut fired: MessageWriter<Fired>,
    mut shots: MessageWriter<MyShot>,
    mut knocks: MessageWriter<Knock>,
    mut acts: MessageWriter<Act>,
) {
    *wait = (*wait - time.delta_secs()).max(0.0);
    let Some((entity, car, seat)) = seat.0 else {
        return;
    };
    let has_gun = car.ride().armed && (seat == Seat::Gunner || car.gunner.is_none());
    if !trigger.0 || !has_gun || *wait > 0.0 || time.delta_secs() == 0.0 {
        return;
    }
    *wait += 1.0 / SHOTS_PER_SECOND;
    let look = Quat::from_euler(EulerRot::YXZ, view.0.yaw, view.0.pitch, 0.0);
    let towards = Dir3::new(look * Vec3::NEG_Z).unwrap_or(Dir3::NEG_Z);
    let (to, struck) = aim.trace(view.0.position, towards, Some(entity));
    fired.write(Fired {
        hit: struck.is_some(),
        to,
        gun: Gun::Car,
    });
    shots.write(MyShot {
        to: origin.tell(to),
        gun: Gun::Car,
    });
    match struck {
        Some(Struck::Target(i)) => {
            knocks.write(Knock { target: i as u8 });
        }
        Some(struck) => {
            acts.write_batch(struck.act(Gun::Car));
        }
        None => {}
    }
}

/// The driver flattens targets with the car.
fn run_over(
    seat: Res<MySeat>,
    places: Res<TargetPlaces>,
    down: Query<&Targets>,
    cars: Query<&Transform, With<Car>>,
    mut knocks: MessageWriter<Knock>,
    mut told: Local<u32>,
) {
    let down = down.single().copied().unwrap_or_default().0;
    *told &= !down;
    let Some(at) = seat.drives().and_then(|car| cars.get(car).ok()) else {
        return;
    };
    for (i, place) in places.0.iter().enumerate() {
        let bit = 1 << i;
        if (down | *told) & bit == 0 && at.translation.distance(place.translation) < BUMPER {
            // Say it once. The host's answer takes a moment.
            *told |= bit;
            knocks.write(Knock { target: i as u8 });
        }
    }
}

fn pass_on_shots(
    mut shots: MessageReader<FromClient<MyShot>>,
    senders: Senders,
    mut seen: MessageWriter<ToClients<ShotSeen>>,
) {
    for shot in shots.read() {
        let Some(by) = senders.player(shot.client_id) else {
            continue;
        };
        if shot.message.to.is_finite() {
            seen.write(ToClients {
                targets: SendTargets::AllExcept(shot.client_id),
                message: ShotSeen {
                    by,
                    to: shot.message.to,
                    gun: shot.message.gun,
                },
            });
        }
    }
}

fn knock_down(
    time: Res<Time>,
    mut knocks: MessageReader<FromClient<Knock>>,
    mut targets: Query<(&mut Targets, &mut DownSince)>,
) {
    let Ok((mut targets, mut since)) = targets.single_mut() else {
        return;
    };
    for knock in knocks.read() {
        let i = usize::from(knock.message.target);
        if i < 32 && !targets.is_down(i) {
            targets.0 |= 1 << i;
            since.0[i] = time.elapsed_secs();
        }
    }
}

fn stand_up(
    time: Res<Time>,
    places: Res<TargetPlaces>,
    cars: Query<&Transform, With<Car>>,
    mut targets: Query<(&mut Targets, &DownSince)>,
) {
    for (mut targets, since) in &mut targets {
        for (i, place) in places.0.iter().enumerate() {
            // Not under a car.
            let free = |c: &Transform| c.translation.distance(place.translation) > 2.0 * BUMPER;
            if targets.is_down(i)
                && time.elapsed_secs() > since.0[i] + DOWN_FOR
                && cars.iter().all(free)
            {
                targets.0 &= !(1 << i);
            }
        }
    }
}
