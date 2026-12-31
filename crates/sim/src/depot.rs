//! The fuel depot: the first roadside base (M4). A fenced yard beside a
//! highway, with a ridge to shoot from, a gully that leads under the road to a
//! hole in the fence, and a bank to jump the fence from.
//!
//! Places are given as on the paper plan: metres, `x` along the road and `y`
//! away from the ridge. It lies far from the driving course, in the same
//! world, and is built from the same numbers on every device. Only what
//! changes ([`Depot`]) is sent.

use crate::Layer;
use crate::course::{Plant, Ramp, noise, random, smoothstep};
use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use tsb_net::{Net, Phase};

/// The land, on the plan: from here to there.
const FROM: Vec2 = Vec2::new(-60.0, -30.0);
const TO: Vec2 = Vec2::new(270.0, 212.0);
/// The fence.
pub const YARD: Rect = Rect {
    min: Vec2::new(45.0, 98.0),
    max: Vec2::new(105.0, 146.0),
};
pub const ROAD: (f32, f32) = (68.0, 80.0);
const FENCE: f32 = 2.2;
const GATE: (f32, f32) = (70.5, 79.5);
const HOLE: (f32, f32) = (136.0, 138.0);
pub const TANKS: [Vec2; 2] = [Vec2::new(88.0, 107.0), Vec2::new(88.0, 114.0)];
pub const TANK_RADIUS: f32 = 2.5;
pub const TANK_TALL: f32 = 4.0;
pub const TOWER: Vec2 = Vec2::new(99.0, 104.0);
/// Where the tower's guard stands.
pub const TOWER_TALL: f32 = 5.0;
/// Where to stand at the alarm box.
pub const ALARM: Vec2 = Vec2::new(66.0, 141.4);
/// Where to stand at the stashes: in the office, and by the containers.
pub const STASHES: [Vec2; 2] = [Vec2::new(62.4, 136.6), Vec2::new(54.5, 118.6)];
/// The good place to shoot from.
pub const OVERWATCH: Vec2 = Vec2::new(48.0, 15.0);
pub const ROCK: Vec2 = Vec2::new(20.0, 172.0);
/// The bottom of the gully.
pub const GULLY: [Vec2; 6] = [
    Vec2::new(28.0, 3.0),
    Vec2::new(28.2, 14.0),
    Vec2::new(29.0, 52.0),
    Vec2::new(30.0, 92.0),
    Vec2::new(31.0, 122.0),
    Vec2::new(37.0, 134.0),
];
const GULLY_DEEP: f32 = 2.4;

/// The cars here, by number, with their places. 0 and 1 are on the course.
pub const JEEP: u8 = 2;
pub const SPARE: u8 = 3;
pub const TRUCK: u8 = 4;
pub const CARS: [(u8, Vec2, f32); 3] = [
    (JEEP, Vec2::new(75.0, 3.0), 0.0),
    (SPARE, Vec2::new(97.0, 137.6), PI),
    (TRUCK, Vec2::new(246.0, 71.5), FRAC_PI_2),
];

/// From the plan to the world. North on the plan is -Z.
pub fn place(at: Vec2, up: f32) -> Vec3 {
    Vec3::new(925.0 + at.x, up, 100.0 - at.y)
}

/// And back.
pub fn on_plan(at: Vec3) -> Vec2 {
    Vec2::new(at.x - 925.0, 100.0 - at.z)
}

pub fn on_ground(at: Vec2) -> Vec3 {
    place(at, height(at))
}

pub fn is_here(at: Vec3) -> bool {
    at.x > 500.0
}

/// Where player `id` starts, looking at the base: beside the jeep.
pub fn start(id: u8) -> Vec3 {
    on_ground(Vec2::new(
        if id.is_multiple_of(2) { 71.5 } else { 78.5 },
        1.0,
    ))
}

/// How far along the gully the nearest point is, from 0 to its length, how far
/// off it is, and the length.
fn along_gully(at: Vec2) -> (f32, f32, f32) {
    let (mut best, mut before) = ((0.0, f32::MAX), 0.0);
    for pair in GULLY.windows(2) {
        let way = pair[1] - pair[0];
        let long = way.length();
        let t = ((at - pair[0]).dot(way) / (long * long)).clamp(0.0, 1.0);
        let off = at.distance(pair[0] + way * t);
        if off < best.1 {
            best = (before + t * long, off);
        }
        before += long;
    }
    (best.0, best.1, before)
}

/// How deep the gully is here, from 0 to 1.
pub fn in_gully(at: Vec2) -> f32 {
    let (way, off, long) = along_gully(at);
    // Walk in and out at the ends.
    let ends = (way / 9.0).min((long - way) / 7.0).clamp(0.0, 1.0);
    ((2.6 - off) / 1.6).clamp(0.0, 1.0) * ends
}

/// Of the land, as drawn from the plan. The ground is made of flat triangles,
/// so it can be a little off this.
pub fn height(at: Vec2) -> f32 {
    let Vec2 { x, y } = at;
    let part = |v: f32| v.clamp(0.0, 1.0);
    let ridge = 11.0
        * part((66.0 - y) / 50.0)
        * part((x - 33.0) / 13.0)
        * part((178.0 - x) / 40.0)
        // Falls away behind the crest, to hide a jeep.
        * (1.0 - 0.45 * smoothstep(13.0, -8.0, y));
    let rock = 7.0 * part((16.0 - at.distance(ROCK)) / 8.0);
    // Hills all around, but not where the plan needs flat ground.
    let flat = Rect::new(14.0, -30.0, 160.0, 160.0);
    let away = at.distance(at.clamp(flat.min, flat.max));
    let rough = smoothstep(0.0, 30.0, away);
    let hills = 4.5 * noise(x, y, 47.0, 21) + 2.0 * noise(x, y, 19.0, 22) + 2.0;
    let edge = (at - FROM).min_element().min((TO - at).min_element());
    let rim = 12.0 * smoothstep(26.0, 2.0, edge);
    // The road goes over a crest, which hides the truck, and ends at a hill.
    let along = 6.5 * smoothstep(172.0, 205.0, x) * smoothstep(236.0, 212.0, x)
        + 5.0 * smoothstep(-28.0, -56.0, x);
    let off_road = smoothstep(9.0, 26.0, (y - 74.0).abs());
    let land = along + (ridge + (hills - along).max(0.0) * rough + rim) * off_road;
    land + rock - GULLY_DEEP * in_gully(at)
}

/// The lines the ground's corners lie on. Close together at the gully.
fn lines() -> (Vec<f32>, Vec<f32>) {
    let mut across: Vec<f32> = (0..20).map(|i| FROM.x + i as f32 * 4.0).collect();
    across.extend((20..44).map(|x| x as f32));
    across.extend(
        (0..)
            .map(|i| 44.0 + i as f32 * 4.0)
            .take_while(|x| *x < TO.x),
    );
    across.push(TO.x);
    let mut away: Vec<f32> = (0..=32).map(|i| FROM.y + i as f32 * 3.0).collect();
    away.extend([68.0, 71.0, 74.0, 77.0, 80.0]);
    away.extend(
        (0..)
            .map(|i| 83.0 + i as f32 * 3.0)
            .take_while(|y| *y <= TO.y),
    );
    (across, away)
}

/// Every triangle of the ground, facing up.
pub fn triangles() -> Vec<[Vec3; 3]> {
    let (across, away) = lines();
    let corner = |i: usize, j: usize| {
        let mut at = Vec2::new(across[i], away[j]);
        let inside = i > 0 && j > 0 && i + 1 < across.len() && j + 1 < away.len();
        if inside && !(18.0..=46.0).contains(&at.x) && (at.y - 74.0).abs() > 10.0 {
            let r = |salt| (random(i as i32, j as i32, salt) - 0.5) * 1.5;
            at += Vec2::new(r(31), r(32));
        }
        on_ground(at)
    };
    let mut out = Vec::new();
    for i in 0..across.len() - 1 {
        for j in 0..away.len() - 1 {
            let [a, b, c, d] = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(p, q)| corner(i + p, j + q));
            out.push([a, b, c]);
            out.push([a, c, d]);
        }
    }
    out
}

/// What something solid is, for its look and for what can happen to it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Office,
    Garage,
    Blue,
    Red,
    Crate,
    /// Stops people and cars. Not bullets, and not looks.
    Fence,
    Gate,
    Tank(u8),
    Tower,
    AlarmBox,
    Stash(u8),
    Concrete,
    Asphalt,
}

pub struct Solid {
    pub kind: Kind,
    /// Its middle, in the world.
    pub at: Vec3,
    /// Along the road, up, and away from it.
    pub size: Vec3,
}

/// Everything built, but not the bank.
pub fn solids() -> Vec<Solid> {
    let mut out = Vec::new();
    // From corner to corner on the plan, and from low to high.
    let mut add = |kind, x: (f32, f32), y: (f32, f32), up: (f32, f32)| {
        let middle = Vec2::new(x.0 + x.1, y.0 + y.1) / 2.0;
        out.push(Solid {
            kind,
            at: place(middle, (up.0 + up.1) / 2.0),
            size: Vec3::new(x.1 - x.0, up.1 - up.0, y.1 - y.0),
        });
    };

    // The office: a door to the yard, and a window beside it.
    let tall = (0.0, 3.2);
    add(Kind::Office, (59.5, 59.8), (132.0, 140.0), tall);
    add(Kind::Office, (72.2, 72.5), (132.0, 140.0), tall);
    add(Kind::Office, (59.8, 72.2), (139.7, 140.0), tall);
    add(Kind::Office, (59.8, 64.6), (132.0, 132.3), tall);
    add(Kind::Office, (66.4, 68.6), (132.0, 132.3), tall);
    add(Kind::Office, (68.6, 71.0), (132.0, 132.3), (0.0, 1.0));
    add(Kind::Office, (68.6, 71.0), (132.0, 132.3), (2.1, 3.2));
    add(Kind::Office, (71.0, 72.2), (132.0, 132.3), tall);
    add(Kind::Office, (64.6, 66.4), (132.0, 132.3), (2.3, 3.2));
    add(Kind::Office, (59.3, 72.7), (131.8, 140.2), (3.2, 3.45));

    // The garage, open to the yard.
    let tall = (0.0, 4.0);
    add(Kind::Garage, (84.5, 84.8), (133.5, 142.5), tall);
    add(Kind::Garage, (101.2, 101.5), (133.5, 142.5), tall);
    add(Kind::Garage, (84.8, 101.2), (142.2, 142.5), tall);
    add(Kind::Garage, (92.0, 92.5), (133.5, 134.0), tall);
    add(Kind::Garage, (84.3, 101.7), (133.2, 142.7), (4.0, 4.3));

    add(Kind::Blue, (50.5, 53.5), (119.0, 135.0), (0.0, 2.7));
    add(Kind::Red, (55.5, 58.5), (117.0, 123.0), (0.0, 2.7));
    add(Kind::Crate, (69.5, 72.5), (119.5, 122.5), (0.0, 1.4));
    add(Kind::Crate, (61.0, 65.0), (108.0, 110.0), (0.0, 1.2));

    let mut fence = |x, y| add(Kind::Fence, x, y, (-0.3, FENCE));
    let (low, high) = (YARD.min, YARD.max);
    let thin = |v: f32| (v - 0.08, v + 0.08);
    fence((low.x, GATE.0), thin(low.y));
    fence((GATE.1, high.x), thin(low.y));
    fence((low.x, high.x), thin(high.y));
    fence(thin(high.x), (low.y, high.y));
    fence(thin(low.x), (low.y, HOLE.0));
    fence(thin(low.x), (HOLE.1, high.y));
    add(Kind::Gate, GATE, (97.9, 98.1), (0.1, FENCE));

    for (i, at) in TANKS.into_iter().enumerate() {
        let r = TANK_RADIUS;
        let (x, y) = ((at.x - r, at.x + r), (at.y - r, at.y + r));
        add(Kind::Tank(i as u8), x, y, (0.0, TANK_TALL));
    }
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let leg = TOWER + Vec2::new(sx, sy) * 2.2;
        let up = (0.0, TOWER_TALL - 0.3);
        add(
            Kind::Tower,
            (leg.x - 0.15, leg.x + 0.15),
            (leg.y - 0.15, leg.y + 0.15),
            up,
        );
    }
    let (x, y) = (
        (TOWER.x - 2.5, TOWER.x + 2.5),
        (TOWER.y - 2.5, TOWER.y + 2.5),
    );
    add(Kind::Tower, x, y, (TOWER_TALL - 0.3, TOWER_TALL));

    add(Kind::AlarmBox, (65.4, 66.6), (140.0, 140.35), (0.8, 1.8));
    add(Kind::Stash(0), (60.2, 61.4), (136.0, 137.2), (0.0, 0.8));
    add(Kind::Stash(1), (54.0, 55.0), (120.0, 120.7), (0.0, 0.6));

    // The road over the gully, and what closes it at both ends.
    add(Kind::Asphalt, (26.0, 33.5), (66.5, 81.5), (-0.35, 0.02));
    for i in 0..5 {
        let y = 66.0 + i as f32 * 3.6;
        for x in [-42.0, 256.0] {
            let up = height(Vec2::new(x, y));
            add(
                Kind::Concrete,
                (x, x + 0.8),
                (y, y + 3.0),
                (up - 0.5, up + 1.1),
            );
        }
    }
    out
}

/// The dirt bank beside the fence.
pub fn bank() -> Ramp {
    Ramp {
        at: Transform::from_translation(place(Vec2::new(114.5, 119.0), -0.05))
            .looking_to(Vec3::NEG_X, Vec3::Y),
        size: Vec3::new(11.0, 2.7, 13.0),
    }
}

/// Rocks and bushes to hide behind, and a few trees. None where people drive,
/// or in the way of the guards' and the shooter's eyes.
pub fn plants() -> Vec<(Plant, Transform)> {
    let keep_out = [
        YARD.inflate(5.0),
        Rect::new(-60.0, 62.0, 270.0, 86.0),
        // The run down from the ridge, and up to the bank.
        Rect::new(62.0, -8.0, 90.0, 100.0),
        Rect::new(105.0, 104.0, 165.0, 134.0),
        Rect::new(118.0, 60.0, 135.0, 134.0),
        // In front of the overwatch.
        Rect::new(43.0, 10.0, 62.0, 40.0),
    ];
    (0..420)
        .filter_map(|i| {
            let r = |salt: u32| random(i, 7, 200 + salt);
            let at = FROM + (TO - FROM) * Vec2::new(r(0), r(1));
            let kind = match r(2) {
                k if k < 0.06 => Plant::Pine,
                k if k < 0.4 => Plant::Rock,
                _ => Plant::Bush,
            };
            let clear = !keep_out.iter().any(|k| k.contains(at))
                && along_gully(at).1 > 4.0
                && at.distance(ROCK) > 18.0;
            clear.then(|| {
                let bigger = if kind == Plant::Rock { 0.7 } else { 0.3 };
                let at = Transform::from_translation(on_ground(at) - Vec3::Y * 0.15)
                    .with_rotation(Quat::from_rotation_y(r(3) * TAU))
                    .with_scale(Vec3::splat(0.8 + r(4) * bigger));
                (kind, at)
            })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Alarm {
    #[default]
    Ready,
    Cut,
    Ringing,
}

/// What has happened to the base so far. The host decides.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Depot {
    /// Goes up when the base starts again.
    pub round: u8,
    pub gate_down: bool,
    /// The fuel tanks. The tower goes with them.
    pub blown: [bool; 2],
    pub alarm: Alarm,
    /// The stashes.
    pub opened: [bool; 2],
    /// The guards know that somebody is here.
    pub loud: bool,
    /// Every guard is down.
    pub cleared: bool,
}

impl Depot {
    pub fn stands(&self, kind: Kind) -> bool {
        match kind {
            Kind::Gate => !self.gate_down,
            Kind::Tank(i) => !self.blown[usize::from(i)],
            Kind::Tower => !self.blown.contains(&true),
            _ => true,
        }
    }
}

/// The driver's device opens the gate at once, before the host has heard.
#[derive(Resource, Default)]
pub(crate) struct GateGone(pub bool);

pub fn plugin(app: &mut App) {
    app.replicate::<Depot>()
        .init_resource::<GateGone>()
        .add_systems(Startup, spawn_colliders)
        .add_systems(Update, (set_up, make_way).chain());
}

fn set_up(
    mut commands: Commands,
    net: Res<Net>,
    mut last: Local<Option<Phase>>,
    old: Query<Entity, With<Depot>>,
) {
    let phase = net.phase();
    if last.replace(phase) == Some(phase) || matches!(phase, Phase::Guest { .. }) {
        return;
    }
    for entity in &old {
        commands.entity(entity).despawn();
    }
    if phase == Phase::Hosting {
        commands.spawn((Replicated, Depot::default()));
    }
}

/// What is broken is no longer in the way.
fn make_way(
    mut commands: Commands,
    depot: Query<&Depot>,
    mut round: Local<u8>,
    mut gone: ResMut<GateGone>,
    parts: Query<(Entity, &Kind, Has<ColliderDisabled>), With<Collider>>,
) {
    let depot = depot.single().copied().unwrap_or_default();
    if std::mem::replace(&mut *round, depot.round) != depot.round {
        gone.0 = false;
    }
    for (entity, kind, off) in &parts {
        let stands = depot.stands(*kind) && !(*kind == Kind::Gate && gone.0);
        if stands && off {
            commands.entity(entity).remove::<ColliderDisabled>();
        } else if !stands && !off {
            commands.entity(entity).insert(ColliderDisabled);
        }
    }
}

fn spawn_colliders(mut commands: Commands) {
    let points: Vec<Vec3> = triangles().into_iter().flatten().collect();
    let faces = (0..points.len() as u32 / 3)
        .map(|i| [3 * i, 3 * i + 1, 3 * i + 2])
        .collect();
    let layers = CollisionLayers::new(Layer::Ground, LayerMask::ALL);
    let ground = Collider::trimesh_with_config(
        points,
        faces,
        TrimeshFlags::MERGE_DUPLICATE_VERTICES | TrimeshFlags::FIX_INTERNAL_EDGES,
    );
    commands.spawn((RigidBody::Static, ground, layers));
    // Nobody leaves over the edge.
    let (middle, half) = ((FROM + TO) / 2.0, (TO - FROM) / 2.0);
    for side in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
        let at = middle + side * (half - 1.0);
        let long = half * 2.0 * side.yx().abs() + side.abs() * 2.0;
        commands.spawn((
            RigidBody::Static,
            Collider::cuboid(long.x, 90.0, long.y),
            layers,
            Transform::from_translation(place(at, 20.0)),
        ));
    }
    for solid in solids() {
        let Vec3 { x, y, z } = solid.size;
        let shape = match solid.kind {
            Kind::Tank(_) => Collider::cylinder(TANK_RADIUS, y),
            _ => Collider::cuboid(x, y, z),
        };
        let layer = match solid.kind {
            Kind::Fence | Kind::Gate => Layer::Fence,
            _ => Layer::Ground,
        };
        commands.spawn((
            solid.kind,
            RigidBody::Static,
            shape,
            CollisionLayers::new(layer, LayerMask::ALL),
            Transform::from_translation(solid.at),
        ));
    }
    let bank = bank();
    if let Some(shape) = Collider::convex_hull(&bank.points()) {
        commands.spawn((RigidBody::Static, shape, layers, bank.at));
    }
    for (plant, at) in plants() {
        if let Some((radius, tall)) = plant.solid() {
            commands.spawn((
                RigidBody::Static,
                Collider::cylinder(radius, tall),
                layers,
                at.with_translation(at.translation + Vec3::Y * tall / 2.0 * at.scale.y),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_yard_and_the_road_are_flat() {
        for (x, y) in [
            (46.0, 99.0),
            (104.0, 145.0),
            (75.0, 120.0),
            (120.0, 74.0),
            (0.0, 74.0),
        ] {
            assert!(height(Vec2::new(x, y)).abs() < 0.01, "at {x} {y}");
        }
        assert!(on_plan(place(YARD.min, 0.0)).distance(YARD.min) < 0.001);
    }

    #[test]
    fn the_ground_faces_up() {
        for [a, b, c] in triangles() {
            assert!((b - a).cross(c - a).y > 0.0);
        }
    }

    /// Too steep to walk is 53 degrees; the gully's sides may be.
    #[test]
    fn people_can_walk_down_from_the_ridge_and_into_the_gully() {
        let way = [
            start(0),
            on_ground(Vec2::new(45.0, 0.0)),
            on_ground(GULLY[0]),
        ]
        .map(on_plan);
        let way: Vec<Vec2> = way.into_iter().chain(GULLY).collect();
        for pair in way.windows(2) {
            for i in 0..40 {
                let at = |i: i32| pair[0].lerp(pair[1], i as f32 / 40.0);
                let (a, b) = (at(i), at(i + 1));
                let slope = (height(b) - height(a)).abs() / a.distance(b).max(0.01);
                assert!(slope < 1.0, "{slope} at {a}");
            }
        }
    }
}
