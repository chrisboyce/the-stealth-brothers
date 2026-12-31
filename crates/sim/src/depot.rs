//! The fuel depot: the first roadside base (M4). A fenced yard beside a
//! highway, with a ridge to shoot from, a gully that leads under the road to a
//! hole in the fence, and a bank to jump the fence from.
//!
//! Places are given as on the paper plan: metres, `x` along the road and `y`
//! away from the ridge. There are many along the highway ([`crate::land`]),
//! each at its own [`Site`], all the same but for the ground and what grows on
//! it, which are as around them. Every device builds them from the
//! same numbers. Only what changes ([`Depot`]) is sent.

use crate::Layer;
use crate::biome::{BIOMES, Biome};
use crate::course::{Plant, Ramp, noise, random, smoothstep};
use avian3d::prelude::*;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// The land, on the plan: from here to there.
pub(crate) const FROM: Vec2 = Vec2::new(-60.0, -32.0);
pub(crate) const TO: Vec2 = Vec2::new(268.0, 212.0);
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

/// How a car looks. 0 and 1 are the green and the sand-coloured jeep.
pub const JEEP: u8 = 2;
pub const SPARE: u8 = 3;
pub const TRUCK: u8 = 4;
/// The cars here: their looks, places and headings.
pub const CARS: [(u8, Vec2, f32); 3] = [
    (JEEP, Vec2::new(75.0, 3.0), 0.0),
    (SPARE, Vec2::new(97.0, 137.6), PI),
    (TRUCK, Vec2::new(246.0, 71.5), FRAC_PI_2),
];

/// Where one of the depots is, from this device's zero. North on its plan is
/// -Z, or +Z if it is turned to the other side of the highway.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Site {
    /// The section of the highway it is in.
    pub section: i32,
    /// The plan's zero.
    pub x: f32,
    pub z: f32,
    pub turned: bool,
    /// The land around it.
    pub biome: Biome,
}

impl Site {
    fn sign(&self) -> f32 {
        if self.turned { -1.0 } else { 1.0 }
    }

    /// From the plan to the world.
    pub fn place(&self, at: Vec2, up: f32) -> Vec3 {
        let s = self.sign();
        Vec3::new(self.x + s * at.x, up, self.z - s * at.y)
    }

    /// And back.
    pub fn on_plan(&self, at: Vec3) -> Vec2 {
        Vec2::new(at.x - self.x, self.z - at.z) * self.sign()
    }

    pub fn on_ground(&self, at: Vec2) -> Vec3 {
        self.place(at, height(at))
    }

    /// For what is built around the plan's zero, such as [`solids`].
    pub fn transform(&self) -> Transform {
        Transform::from_xyz(self.x, 0.0, self.z).with_rotation(Quat::from_rotation_y(self.yaw(0.0)))
    }

    pub fn yaw(&self, on_plan: f32) -> f32 {
        on_plan + if self.turned { PI } else { 0.0 }
    }

    /// Metres to its land.
    pub fn distance(&self, at: Vec3) -> f32 {
        let at = self.on_plan(at);
        at.distance(at.clamp(FROM, TO))
    }

    /// Metres from the edge of its land: negative outside.
    pub fn inside(&self, at: Vec3) -> f32 {
        let plan = self.on_plan(at);
        let edge = (plan - FROM).min_element().min((TO - plan).min_element());
        if edge < 0.0 { -self.distance(at) } else { edge }
    }

    /// Close enough for the guards to care.
    pub fn is_near(&self, at: Vec3) -> bool {
        self.distance(at) < 100.0
    }

    /// Where player `id` starts, looking at the base: beside the jeep.
    pub fn start(&self, id: u8) -> Vec3 {
        self.on_ground(start(id))
    }
}

pub(crate) fn start(id: u8) -> Vec2 {
    let x = if id.is_multiple_of(2) { 71.5 } else { 78.5 };
    Vec2::new(x, 1.0)
}

/// Around the plan's zero.
pub fn place(at: Vec2, up: f32) -> Vec3 {
    Vec3::new(at.x, up, -at.y)
}

pub fn on_ground(at: Vec2) -> Vec3 {
    place(at, height(at))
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

/// How bare people and cars keep the ground, from 0 to 1.
pub fn trampled(at: Vec2) -> f32 {
    let near = |rect: Rect| at.distance(at.clamp(rect.min, rect.max));
    let drive = Rect::new(71.0, 80.0, 79.0, 98.0);
    let bare = 1.0 - (near(YARD) - 1.0) / 6.0;
    let worn = 1.0 - near(drive) / 3.0;
    bare.max(worn).max(in_gully(at) * 4.0).clamp(0.0, 1.0)
}

/// Whether grass may grow here. Not in front of somebody who lies on the ridge.
pub(crate) fn has_grass(at: Vec2) -> bool {
    trampled(at) < 0.3 && !Rect::new(40.0, 6.0, 64.0, 40.0).contains(at)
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
    // The road goes over a crest, which hides the truck.
    let along = 6.5 * smoothstep(172.0, 205.0, x) * smoothstep(236.0, 212.0, x);
    let off_road = smoothstep(9.0, 26.0, (y - 74.0).abs());
    let land = along + (ridge + (hills - along).max(0.0) * rough) * off_road;
    // Level where the generated land takes over.
    let edge = (at - FROM).min_element().min((TO - at).min_element());
    smoothstep(0.0, 26.0, edge) * (land + rock) - GULLY_DEEP * in_gully(at)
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
    let mut away = vec![FROM.y];
    away.extend((0..=32).map(|i| -30.0 + i as f32 * 3.0));
    away.extend([68.0, 71.0, 74.0, 77.0, 80.0]);
    away.extend(
        (0..)
            .map(|i| 83.0 + i as f32 * 3.0)
            .take_while(|y| *y <= TO.y),
    );
    (across, away)
}

/// Every triangle of the ground, facing up. Like [`solids`], [`bank`] and
/// [`plants`], for [`Site::transform`].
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
    /// A container like the blue and the red one.
    White,
    Crate,
    /// Sacks on a pallet.
    Pallet,
    /// One or more barrels, as many as fit.
    Barrels,
    /// Lying along the road.
    Pipes,
    Tyres,
    Sandbags,
    /// Parked for good, nose towards the road.
    Lorry,
    Tanker,
    Desk,
    Shelf,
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
    /// Its middle, around the plan's zero.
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

    // Things to hide behind. Nothing in the way of the guards' rounds, a car
    // through the gate, over the bank or round the tanks, or the ridge's view
    // of the yard.
    // Along the west fence, and by the hole in it.
    add(Kind::Lorry, (47.0, 49.4), (102.5, 110.0), (0.0, 2.6));
    add(Kind::White, (46.2, 49.0), (121.0, 127.0), (0.0, 2.7));
    add(Kind::Pallet, (50.6, 52.0), (115.4, 116.8), (0.0, 1.1));
    add(Kind::Crate, (47.0, 48.4), (140.0, 141.4), (0.0, 1.2));
    add(Kind::Barrels, (54.6, 56.4), (139.4, 140.6), (0.0, 0.95));
    // In the yard.
    add(Kind::Sandbags, (65.6, 69.2), (100.4, 101.2), (0.0, 1.0));
    add(Kind::Crate, (66.4, 67.8), (108.6, 110.0), (0.0, 1.5));
    add(Kind::Pipes, (65.6, 71.6), (116.0, 117.4), (0.0, 0.9));
    add(Kind::Pallet, (61.5, 63.0), (113.0, 114.5), (0.0, 1.1));
    add(Kind::Pallet, (63.4, 64.8), (113.3, 114.7), (0.0, 0.8));
    add(Kind::Crate, (66.6, 68.9), (120.8, 123.1), (0.0, 1.8));
    add(Kind::Barrels, (82.6, 84.4), (109.9, 111.1), (0.0, 0.95));
    // Between the office and the garage, and round the garage.
    add(Kind::Crate, (76.0, 78.0), (136.4, 138.4), (0.0, 1.8));
    add(Kind::Pallet, (78.6, 80.0), (138.6, 140.0), (0.0, 1.1));
    add(Kind::Barrels, (82.6, 84.4), (134.0, 135.2), (0.0, 0.95));
    add(Kind::Tyres, (85.4, 86.6), (134.4, 135.6), (0.0, 1.1));
    add(Kind::Desk, (86.0, 90.0), (141.0, 142.0), (0.0, 0.9));
    add(Kind::Crate, (99.4, 101.0), (139.6, 141.6), (0.0, 1.1));
    add(Kind::Pallet, (102.4, 103.8), (129.0, 130.4), (0.0, 1.1));
    // In the office.
    add(Kind::Desk, (69.0, 71.2), (136.4, 137.4), (0.0, 0.8));
    add(Kind::Shelf, (64.0, 68.0), (139.1, 139.6), (0.0, 1.9));
    // Outside, on either side of the way to the gate.
    add(Kind::Tanker, (93.0, 95.4), (88.6, 95.8), (0.0, 2.8));
    add(Kind::Concrete, (61.6, 64.6), (92.6, 93.1), (0.0, 0.9));
    add(Kind::Concrete, (83.6, 86.6), (91.0, 91.5), (0.0, 0.9));
    add(Kind::Concrete, (87.6, 90.6), (91.6, 92.1), (0.0, 0.9));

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

    // The road over the gully.
    add(Kind::Asphalt, (26.0, 33.5), (66.5, 81.5), (-0.35, 0.02));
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
/// or in the way of the guards' and the shooter's eyes. They stand at the same
/// places in every biome, so that there is as much to hide behind.
pub fn plants(biome: Biome) -> Vec<(Plant, Transform)> {
    // Up to which number it is a tree, and up to which a rock.
    let (tree, trees, rocks) = match biome {
        Biome::Desert => (Plant::Pine, 0.06, 0.4),
        Biome::Farm => (Plant::Oak, 0.13, 0.38),
        Biome::Mountain => (Plant::Pine, 0.4, 0.68),
        Biome::Coast => (Plant::Palm, 0.2, 0.5),
    };
    // Leaves stop no looks, but nobody could tell from the ridge.
    let no_trees = Rect::new(38.0, 8.0, 125.0, 100.0);
    let keep_out = [
        YARD.inflate(5.0),
        Rect::new(-60.0, 62.0, 268.0, 86.0),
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
                k if k < trees && (biome == Biome::Desert || !no_trees.contains(at)) => tree,
                k if (trees..rocks).contains(&k) => Plant::Rock,
                _ => Plant::Bush,
            };
            let clear = !keep_out.iter().any(|k| k.contains(at))
                && (at - FROM).min_element().min((TO - at).min_element()) > 1.5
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

/// What has happened to a base so far. The host decides.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Depot {
    /// The section of the highway it is in.
    pub section: i32,
    /// Its number among the bases that are awake. Never two the same.
    pub slot: u8,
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
#[derive(Component, Default)]
pub(crate) struct GateGone(pub bool);

/// On whatever solid belongs to the depot in a section.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Of(pub i32);

pub fn plugin(app: &mut App) {
    app.replicate::<Depot>()
        .init_resource::<Walls>()
        .add_systems(Update, make_way);
}

/// What is broken is no longer in the way.
fn make_way(
    mut commands: Commands,
    mut depots: Query<(&Depot, &mut GateGone)>,
    mut rounds: Local<HashMap<i32, u8>>,
    parts: Query<(Entity, &Kind, &Of, Has<ColliderDisabled>), With<Collider>>,
) {
    rounds.retain(|k, _| depots.iter().any(|d| d.0.section == *k));
    for (depot, mut gone) in &mut depots {
        if rounds.insert(depot.section, depot.round) != Some(depot.round) {
            gone.0 = false;
        }
    }
    for (entity, kind, of, off) in &parts {
        if !matches!(kind, Kind::Gate | Kind::Tank(_) | Kind::Tower) {
            continue;
        }
        let depot = depots.iter().find(|d| d.0.section == of.0);
        let stands =
            depot.is_none_or(|(d, gone)| d.stands(*kind) && !(*kind == Kind::Gate && gone.0));
        if stands && off {
            commands.entity(entity).remove::<ColliderDisabled>();
        } else if !stands && !off {
            commands.entity(entity).insert(ColliderDisabled);
        }
    }
}

/// The solid parts of a depot, ready to be put at any [`Site`].
#[derive(Resource)]
pub(crate) struct Walls {
    plain: Vec<(Collider, Transform)>,
    /// By biome.
    plants: [Vec<(Collider, Transform)>; BIOMES.len()],
    parts: Vec<(Kind, Collider, Transform)>,
}

impl Default for Walls {
    fn default() -> Self {
        let mut plain = vec![(solid_ground(triangles()), Transform::default())];
        let bank = bank();
        plain.extend(Collider::convex_hull(&bank.points()).map(|c| (c, bank.at)));
        let part = |solid: Solid| {
            let Vec3 { x, y, z } = solid.size;
            let shape = match solid.kind {
                Kind::Tank(_) => Collider::cylinder(TANK_RADIUS, y),
                _ => Collider::cuboid(x, y, z),
            };
            (solid.kind, shape, Transform::from_translation(solid.at))
        };
        let plants = BIOMES.map(|biome| {
            let all = plants(biome).into_iter();
            all.filter_map(|(plant, at)| plant.collider(at)).collect()
        });
        Self {
            plain,
            plants,
            parts: solids().into_iter().map(part).collect(),
        }
    }
}

impl Walls {
    pub fn spawn(&self, commands: &mut Commands, site: &Site) {
        let (to, of) = (site.transform(), Of(site.section));
        let layers = |layer| CollisionLayers::new(layer, LayerMask::ALL);
        for (shape, at) in self.plain.iter().chain(&self.plants[site.biome as usize]) {
            commands.spawn((
                of,
                RigidBody::Static,
                shape.clone(),
                layers(Layer::Ground),
                to * *at,
            ));
        }
        for (kind, shape, at) in &self.parts {
            let layer = match kind {
                Kind::Fence | Kind::Gate => Layer::Fence,
                _ => Layer::Ground,
            };
            commands.spawn((
                of,
                *kind,
                RigidBody::Static,
                shape.clone(),
                layers(layer),
                to * *at,
            ));
        }
    }
}

/// Ground to drive on, from triangles that face up.
pub(crate) fn solid_ground(triangles: impl IntoIterator<Item = [Vec3; 3]>) -> Collider {
    let points: Vec<Vec3> = triangles.into_iter().flatten().collect();
    let faces = (0..points.len() as u32 / 3)
        .map(|i| [3 * i, 3 * i + 1, 3 * i + 2])
        .collect();
    Collider::trimesh_with_config(
        points,
        faces,
        TrimeshFlags::MERGE_DUPLICATE_VERTICES | TrimeshFlags::FIX_INTERNAL_EDGES,
    )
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
        for turned in [false, true] {
            let site = Site {
                section: 0,
                x: 300.0,
                z: 2000.0,
                turned,
                biome: Biome::Desert,
            };
            let there = site.place(YARD.min, 0.0);
            assert!(site.on_plan(there).distance(YARD.min) < 0.001);
            assert!((site.transform() * place(YARD.min, 0.0)).distance(there) < 0.001);
        }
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
        let way = [start(0), Vec2::new(45.0, 0.0), GULLY[0]];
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
