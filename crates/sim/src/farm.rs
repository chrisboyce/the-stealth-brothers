//! A farm among its corn: the base of the farmland.
//!
//! The corn grows nearly up to the fence and hides whoever walks in it, but not
//! close to the silos, where a guard looks down from above. Across the highway
//! there is a hill to shoot from. Cars get in through the gate, or break
//! through the wooden fence wherever they like, and leave through the back of
//! the barn. If the alarm rings, help comes up a track through the corn.

use crate::base::{Gate, HelpRoad, Kind, Plan, Post, Solid};
use crate::biome::BIOMES;
use crate::course::Plant;
use crate::depot::{JEEP, TANK_RADIUS, TANK_TALL, TRUCK};
use crate::land::{PATCH, distance};
use crate::nav::Nav;
use crate::ride::RACER;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI};

/// The land it keeps clear, on the plan. The highway runs along `x`, its middle
/// at 0, and the farm is on the `+y` side.
pub const LAND: Rect = Rect {
    min: Vec2::new(-76.0, -10.0),
    max: Vec2::new(76.0, 126.0),
};
/// The fence.
pub const YARD: Rect = Rect {
    min: Vec2::new(-38.0, 39.0),
    max: Vec2::new(37.0, 99.0),
};
/// Up to where whole squares of corn stand around it.
const CORN: [Rect; 4] = [
    Rect {
        min: Vec2::new(-72.0, 14.0),
        max: Vec2::new(-40.0, 60.0),
    },
    Rect {
        min: Vec2::new(-72.0, 68.0),
        max: Vec2::new(-40.0, 126.0),
    },
    Rect {
        min: Vec2::new(-40.0, 101.0),
        max: Vec2::new(72.0, 126.0),
    },
    Rect {
        min: Vec2::new(40.0, 14.0),
        max: Vec2::new(72.0, 101.0),
    },
];
/// The good place to shoot from, on top of a hill this high and wide.
pub const HILL: Vec2 = Vec2::new(55.0, -42.0);
const HILL_TALL: f32 = 13.0;
const HILL_TOP: f32 = 5.0;
pub(crate) const HILL_FOOT: f32 = 42.0;
/// How far away the track to the farm runs, and where it ends.
pub const TRACK: f32 = 64.0;
pub(crate) const TRACK_END: f32 = -40.0;
/// Where the walkway on the silo is, and how high.
pub const LOOKOUT: Vec2 = Vec2::new(11.3, 78.0);
pub const LOOKOUT_TALL: f32 = 9.0;
/// Number of the guard up there.
pub const ON_SILO: u8 = 1;
pub const TANK: Vec2 = Vec2::new(30.0, 46.0);
/// Where to stand at the alarm box.
pub const ALARM: Vec2 = Vec2::new(4.0, 88.4);
pub const STASHES: [Vec2; 3] = [
    Vec2::new(-22.0, 58.3),
    Vec2::new(4.6, 74.0),
    Vec2::new(31.0, 67.9),
];
/// The numbers of some of its [`Plan::gates`].
pub const GATE: u8 = 0;
pub const WEST_GATE: u8 = 1;
/// At the back of the barn.
pub const BOARDS: u8 = 2;
/// The way in from the corn, where a piece of the fence is missing.
pub const GAP: Vec2 = Vec2::new(-38.0, 94.5);

const CARS: [(u8, Vec2, f32); 3] = [
    (JEEP, Vec2::new(55.0, -68.0), FRAC_PI_2),
    (RACER, Vec2::new(25.7, 61.0), PI),
    (TRUCK, Vec2::new(-128.0, TRACK), -FRAC_PI_2),
];

/// Big trees and a few things to hide behind on the hill. Nothing in the way of
/// its view.
pub(crate) const PLANTS: [(Plant, Vec2, f32); 8] = [
    (Plant::Oak, Vec2::new(59.5, -47.0), 1.25),
    (Plant::Rock, Vec2::new(51.0, -38.5), 0.9),
    (Plant::Bush, Vec2::new(60.0, -37.0), 1.1),
    (Plant::Bush, Vec2::new(47.0, -44.0), 1.0),
    (Plant::Oak, Vec2::new(-30.0, 60.5), 1.2),
    (Plant::Oak, Vec2::new(31.0, 88.0), 1.35),
    (Plant::Bush, Vec2::new(-29.6, 49.0), 0.9),
    (Plant::Bush, Vec2::new(-22.0, 44.0), 0.8),
];

/// How high the hill is here, and how much of the ground is hill instead of
/// whatever would be there.
pub(crate) fn hill(at: Vec2) -> (f32, f32) {
    let far = at.distance(HILL);
    let up = ((HILL_FOOT - far) / (HILL_FOOT - HILL_TOP)).clamp(0.0, 1.0);
    let there = ((HILL_FOOT + 24.0 - far) / 24.0).clamp(0.0, 1.0);
    (HILL_TALL * up * up * (3.0 - 2.0 * up), there)
}

/// The top of the hill, and what is in front of it. Nothing tall grows there.
pub(crate) fn is_lookout(at: Vec2) -> bool {
    at.distance(HILL) < HILL_FOOT + 4.0
        || Rect::new(-60.0, HILL.y - 10.0, 90.0, LAND.min.y).contains(at)
}

/// Whether corn stands in a square around here.
pub(crate) fn has_corn(middle: Vec2) -> bool {
    let fits = |r: &Rect| {
        let inside = r.inflate(0.1 - PATCH / 2.0);
        inside.contains(middle)
    };
    CORN.iter().any(fits)
}

/// Metres to where people and cars keep the ground bare.
pub(crate) fn worn(at: Vec2) -> f32 {
    let bare = [
        // From the highway to the gate, and the yard.
        Rect::new(-2.6, 5.0, 2.6, 42.0),
        Rect::new(-13.0, 44.0, 32.0, 68.0),
        Rect::new(TRACK_END, TRACK - 2.4, -12.0, TRACK + 2.4),
        // Through the barn, and around the silos.
        Rect::new(-6.0, 68.0, 20.0, 92.0),
        Rect::new(-2.6, 90.0, 2.6, 97.0),
    ];
    bare.into_iter()
        .map(|r| distance(r, at))
        .fold(f32::MAX, f32::min)
}

pub(crate) fn has_grass(at: Vec2) -> bool {
    let built = [
        Rect::new(-28.0, 46.0, -16.0, 56.0),
        Rect::new(21.0, 56.0, 33.0, 66.0),
    ];
    worn(at) > 1.2 && !built.iter().any(|r| r.contains(at))
}

/// From corner to corner: pieces of the fence, each about as long as a car.
fn rails() -> Vec<Gate> {
    let (low, high) = (YARD.min, YARD.max);
    let side = |from: (f32, f32), to: (f32, f32), n: i32| {
        let (from, to) = (Vec2::from(from), Vec2::from(to));
        (0..n).map(move |i| Gate {
            from: from.lerp(to, i as f32 / n as f32),
            to: from.lerp(to, (i + 1) as f32 / n as f32),
        })
    };
    side((low.x, low.y), (-3.0, low.y), 4)
        .chain(side((3.0, low.y), (high.x, low.y), 4))
        .chain(side((high.x, low.y), (high.x, high.y), 7))
        .chain(side((low.x, high.y), (high.x, high.y), 8))
        .chain(side((low.x, low.y), (low.x, TRACK - 3.0), 3))
        .chain(side((low.x, TRACK + 3.0), (low.x, 93.3), 3))
        .chain(side((low.x, 95.7), (low.x, high.y), 1))
        .collect()
}

pub(crate) fn plan() -> Plan {
    let mut solids = Vec::new();
    let mut add = |kind, x, y, up| solids.push(Solid::new(kind, x, y, up));

    add(Kind::House, (-28.0, -16.0), (46.0, 56.0), (0.0, 4.4));
    add(Kind::Porch, (-16.0, -13.6), (48.0, 54.0), (2.7, 2.9));

    // The barn: open to the yard, boards to break through at the back, and a
    // small door beside them.
    let wall = (0.0, 5.0);
    add(Kind::Barn, (-7.0, -6.7), (70.0, 90.0), wall);
    add(Kind::Barn, (6.7, 7.0), (70.0, 90.0), wall);
    add(Kind::Barn, (-6.7, -3.2), (70.0, 70.3), wall);
    add(Kind::Barn, (3.2, 6.7), (70.0, 70.3), wall);
    add(Kind::Barn, (-3.2, 3.2), (70.0, 70.3), (4.0, 5.0));
    add(Kind::Barn, (-6.7, -5.5), (89.7, 90.0), wall);
    add(Kind::Barn, (-5.5, -3.5), (89.7, 90.0), (2.3, 5.0));
    add(Kind::Barn, (-3.5, -2.5), (89.7, 90.0), wall);
    add(Kind::Barn, (2.5, 6.7), (89.7, 90.0), wall);
    add(Kind::Barn, (-2.5, 2.5), (89.7, 90.0), (3.2, 5.0));
    add(Kind::BarnRoof, (-7.6, 7.6), (69.4, 90.6), (5.0, 9.0));
    add(Kind::Hay, (3.0, 6.4), (79.0, 82.4), (0.0, 2.2));
    add(Kind::Hay, (4.6, 6.4), (82.6, 86.4), (0.0, 1.2));
    add(Kind::Crate, (-6.4, -5.0), (72.0, 73.4), (0.0, 1.3));
    add(Kind::Shelf, (-6.6, -6.1), (76.0, 80.0), (0.0, 1.9));

    // The shed, open to the yard.
    let wall = (0.0, 3.4);
    add(Kind::Shed, (21.0, 21.25), (56.0, 66.0), wall);
    add(Kind::Shed, (32.75, 33.0), (56.0, 66.0), wall);
    add(Kind::Shed, (21.25, 32.75), (65.75, 66.0), wall);
    add(Kind::Shed, (20.6, 33.4), (55.4, 66.4), (3.4, 3.65));
    add(Kind::Desk, (29.4, 32.4), (64.6, 65.6), (0.0, 0.9));
    add(Kind::Barrels, (31.0, 32.6), (60.0, 62.4), (0.0, 0.95));

    for y in [78.0, 86.0] {
        add(Kind::Silo, (12.0, 18.0), (y - 3.0, y + 3.0), (0.0, 11.0));
    }
    let (x, y) = (LOOKOUT.x, LOOKOUT.y);
    add(
        Kind::Walkway,
        (x - 1.1, x + 1.3),
        (y - 1.8, y + 1.8),
        (LOOKOUT_TALL - 0.2, LOOKOUT_TALL),
    );

    // Things to hide behind.
    add(Kind::Hay, (-35.0, -32.0), (48.5, 51.5), (0.0, 1.5));
    add(Kind::Hay, (5.6, 9.0), (43.0, 44.6), (0.0, 1.5));
    add(Kind::Hay, (-12.0, -8.6), (80.0, 83.4), (0.0, 1.5));
    add(Kind::Hay, (21.0, 24.4), (75.0, 78.0), (0.0, 1.5));
    add(Kind::Hay, (-26.0, -22.0), (76.0, 77.8), (0.0, 1.5));
    add(Kind::Hay, (-27.0, -23.6), (86.0, 89.0), (0.0, 1.5));
    add(Kind::Tyres, (19.0, 20.2), (62.0, 63.2), (0.0, 1.1));
    add(Kind::Pallet, (22.0, 23.4), (68.6, 70.0), (0.0, 1.1));
    add(Kind::Crate, (-10.6, -9.0), (71.0, 72.6), (0.0, 1.3));

    let r = TANK_RADIUS;
    add(
        Kind::Tank(0),
        (TANK.x - r, TANK.x + r),
        (TANK.y - r, TANK.y + r),
        (0.0, TANK_TALL),
    );
    add(Kind::AlarmBox, (3.4, 4.6), (89.35, 89.7), (0.8, 1.8));
    add(Kind::Stash(0), (-22.6, -21.4), (56.4, 57.2), (0.0, 0.6));
    add(Kind::Stash(1), (5.6, 6.5), (73.4, 74.6), (0.0, 0.6));
    add(Kind::Stash(2), (30.4, 31.6), (66.4, 67.0), (0.0, 0.6));

    // What cars can break.
    let mut gates = vec![
        Gate {
            from: Vec2::new(-3.0, YARD.min.y),
            to: Vec2::new(3.0, YARD.min.y),
        },
        Gate {
            from: Vec2::new(YARD.min.x, TRACK - 3.0),
            to: Vec2::new(YARD.min.x, TRACK + 3.0),
        },
        Gate {
            from: Vec2::new(-2.5, 89.85),
            to: Vec2::new(2.5, 89.85),
        },
    ];
    gates.extend(rails());
    for (i, gate) in gates.iter().enumerate() {
        let i = i as u8;
        let (kind, thick, up) = match i {
            GATE | WEST_GATE => (Kind::FieldGate(i), 0.06, (0.15, 1.15)),
            BOARDS => (Kind::Boards(i), 0.06, (0.0, 3.2)),
            _ => (Kind::Rail(i), 0.07, (-0.2, 1.05)),
        };
        let wide = |a: f32, b: f32| {
            if a == b {
                (a - thick, b + thick)
            } else {
                (a, b)
            }
        };
        let (from, to) = (gate.from, gate.to);
        add(kind, wide(from.x, to.x), wide(from.y, to.y), up);
    }

    let post = |walk: &[(f32, f32)], yaw| Post {
        walk: walk.iter().copied().map(Vec2::from).collect(),
        yaw,
    };
    let trunks: Vec<Rect> = PLANTS
        .iter()
        .filter(|p| p.0 == Plant::Oak)
        .map(|p| Rect::from_center_half_size(p.1, Vec2::splat(1.1)))
        .collect();
    let nav = Nav::new(
        Rect::new(-90.0, -60.0, 90.0, 126.0),
        &solids,
        &trunks,
        |_| true,
    );
    Plan {
        land: LAND,
        own_ground: false,
        height: |_| 0.0,
        start: |id| HILL + Vec2::new(f32::from(id) * 5.0 - 2.5, -22.0),
        posts: vec![
            post(&[(-5.0, 37.3)], PI),
            post(&[LOOKOUT.into()], PI),
            post(
                &[(-11.5, 58.0), (13.0, 58.0), (13.0, 67.5), (-11.5, 67.5)],
                0.0,
            ),
            post(&[(-15.0, 94.5), (27.0, 94.5)], 0.0),
            post(&[(-14.6, 51.0)], -FRAC_PI_2),
            post(&[(24.0, 53.5)], PI),
            post(&[(-34.0, 43.0), (-34.0, 91.0)], 0.0),
        ],
        late: post(&[(-20.0, 72.0)], 0.0),
        tower: Some((ON_SILO, LOOKOUT_TALL)),
        tower_falls: false,
        heart: Vec2::new(0.0, 66.0),
        gates,
        alarm: Some(ALARM),
        stashes: STASHES.to_vec(),
        tanks: vec![TANK],
        cars: CARS.to_vec(),
        help: Some(HelpRoad {
            from: CARS[2].1,
            stop: -50.0,
            y: TRACK,
        }),
        plain: Vec::new(),
        plants: BIOMES.map(|_| Vec::new()),
        solids,
        nav,
    }
}
