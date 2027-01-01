//! A checkpoint: guards with a barrier across each lane of the highway. They
//! let strangers through one after the other, but not the players.
//!
//! The loud way is straight through the barriers. For the quiet ways there is
//! a ridge to look down from on one side, with a dirt track around behind it
//! ([`crate::land`]), and whoever drives slowly in a stranger's car, with
//! nobody riding on it, is taken for a stranger.

use crate::base::{Base, BaseKind, Gate, Kind, Plan, Post, Site, Solid};
use crate::biome::BIOMES;
use crate::course;
use crate::fleet::{self, Car};
use crate::guards::{Guard, Mood};
use crate::nav::Nav;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI};
use tsb_net::{Net, Phase};

/// The land it keeps clear, on the plan: half of it along the road, and across.
/// The road runs along the plan's `x`, and the ridge is on the `+y` side.
pub const HALF: Vec2 = Vec2::new(40.0, 20.0);
/// Where the barriers are: this far before and behind the middle. Those who
/// drive towards +X come to the first one.
pub const BAR: f32 = 8.0;
/// A car's nose stops this far before a barrier.
pub const STOP: f32 = 3.5;
/// How far away the ridge is highest, and how far the track runs.
pub const RIDGE: f32 = 74.0;
pub const TRACK: f32 = 112.0;
/// The good place to look down from.
pub const OVERWATCH: Vec2 = Vec2::new(6.0, 64.0);
/// Whoever drives faster than this is no stranger.
pub const CALM_SPEED: f32 = 14.0;
/// How long the guards look at a car, and how long a barrier stays up. Room
/// for a few cars.
const CHECK: f32 = 3.5;
const OPEN: f32 = 5.0;

pub(crate) fn plan() -> Plan {
    let mut solids = Vec::new();
    let mut add = |kind, x, y, up| solids.push(Solid::new(kind, x, y, up));
    let thin = |v: f32| (v - 0.1, v + 0.1);
    let bar = (0.25, 1.15);
    add(Kind::Bar(0), thin(-BAR), (-6.2, -0.35), bar);
    add(Kind::Bar(1), thin(BAR), (0.35, 6.2), bar);
    // Nobody gets past one of them on the other lane.
    for x in [-6.0, -2.0, 2.0] {
        add(Kind::Concrete, (x, x + 4.0), (-0.3, 0.3), (0.0, 0.9));
    }
    let fence = (-0.3, 2.2);
    add(Kind::Fence, thin(-BAR), (-HALF.y, -8.4), fence);
    add(Kind::Fence, thin(BAR), (8.4, HALF.y), fence);
    add(Kind::Sandbags, (-13.6, -10.0), (-9.6, -8.8), (0.0, 1.0));
    add(Kind::Sandbags, (10.0, 13.6), (8.8, 9.6), (0.0, 1.0));
    // The hut, and what the guards have around it.
    add(Kind::Booth, (-2.0, 2.0), (8.4, 11.2), (0.0, 2.7));
    add(Kind::Barrels, (-4.6, -2.8), (9.0, 10.2), (0.0, 0.95));
    add(Kind::Pallet, (-12.6, -11.2), (14.6, 16.0), (0.0, 1.1));
    add(Kind::Crate, (12.0, 13.8), (14.2, 16.0), (0.0, 1.4));
    // Across the road.
    add(Kind::White, (4.0, 10.0), (-17.4, -14.6), (0.0, 2.7));
    add(Kind::Stash(0), (11.0, 12.0), (-16.4, -15.6), (0.0, 0.6));
    add(Kind::Crate, (-1.0, 0.6), (-9.6, -8.0), (0.0, 1.4));
    add(Kind::Tyres, (1.4, 2.6), (-9.4, -8.2), (0.0, 1.1));
    add(Kind::Lorry, (-25.0, -22.6), (-18.0, -10.5), (0.0, 2.6));

    let post = |walk: &[(f32, f32)], yaw| Post {
        walk: walk.iter().copied().map(Vec2::from).collect(),
        yaw,
    };
    let nav = Nav::new(Rect::new(-70.0, -50.0, 70.0, 90.0), &solids, &[], |_| true);
    Plan {
        land: Rect::from_center_half_size(Vec2::ZERO, HALF),
        own_ground: false,
        height: |_| 0.0,
        start: |id| Vec2::new(f32::from(id) * 4.0 - 2.0, TRACK - 11.0),
        posts: vec![
            post(&[(-10.8, -7.6)], FRAC_PI_2),
            post(&[(10.8, 7.6)], -FRAC_PI_2),
            post(&[(-15.0, 12.6), (15.0, 12.6)], 0.0),
            post(&[(-17.0, -12.4), (15.0, -12.4)], 0.0),
            post(&[(3.6, 7.6)], PI),
        ],
        late: post(&[(0.0, 7.4)], PI),
        tower: None,
        tower_falls: false,
        heart: Vec2::ZERO,
        gates: [-1.0, 1.0]
            .map(|s| Gate {
                from: Vec2::new(s * BAR, s * 6.2),
                to: Vec2::new(s * BAR, 0.0),
            })
            .to_vec(),
        alarm: None,
        stashes: vec![Vec2::new(11.5, -14.8)],
        tanks: Vec::new(),
        cars: vec![(crate::depot::JEEP, Vec2::new(21.0, -13.0), FRAC_PI_2)],
        help: None,
        plain: Vec::new(),
        plants: BIOMES.map(|_| Vec::new()),
        solids,
        nav,
    }
}

/// How far it is from a place to the barrier for whoever drives from there
/// this way along the highway, and the barrier's number. Negative past it.
pub(crate) fn to_barrier(site: &Site, at: Vec3, forwards: bool) -> (f32, usize) {
    let x = site.on_plan(at).x;
    if forwards != site.turned {
        (-BAR - x, 0)
    } else {
        (x - BAR, 1)
    }
}

/// Whether the guards take whoever is in this car for a stranger. Speed is
/// another matter.
pub fn is_disguise(car: &Car) -> bool {
    !car.ride().armed && car.look != crate::depot::TRUCK && car.gunner.is_none()
}

/// On the host, on a [`Base`] with barriers.
#[derive(Component, Default)]
pub(crate) struct Watch {
    /// Seconds that somebody has been waiting in front of each of them, and
    /// for how many more it is up.
    waits: [f32; 2],
    open: [f32; 2],
}

pub(crate) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        wave_through
            .run_if(|net: Res<Net>| net.phase() == Phase::Hosting)
            .after(fleet::CarSystems),
    );
}

/// The guards lift the barriers for strangers, unless there is trouble. Once
/// nobody is left, they stay up.
fn wave_through(
    time: Res<Time>,
    mut bases: Query<(&mut Base, &Site, &mut Watch)>,
    guards: Query<&Guard>,
    cars: Query<(&Car, &Transform, &avian3d::prelude::LinearVelocity)>,
) {
    let dt = time.delta_secs();
    for (mut base, site, mut watch) in &mut bases {
        if site.kind != BaseKind::Checkpoint {
            continue;
        }
        let watch = &mut *watch;
        let busy = guards
            .iter()
            .any(|g| g.base() == base.slot && !matches!(g.mood, Mood::Calm | Mood::Dead));
        let mut lifted = base.lifted;
        for (i, lifted) in lifted.iter_mut().enumerate() {
            let s = if i == 0 { 1.0 } else { -1.0 };
            // Metres before the barrier, for each car on this lane.
            let lane = cars.iter().filter_map(|(car, at, velocity)| {
                if course::is_here(at.translation) || site.distance(at.translation) > 0.0 {
                    return None;
                }
                let plan = site.on_plan(at.translation) * s;
                let long = car.ride().half.y;
                (-6.5..-0.0).contains(&plan.y).then_some((
                    -BAR - plan.x,
                    long,
                    car,
                    velocity.length(),
                ))
            });
            let (mut wants, mut under) = (false, false);
            for (before, long, car, speed) in lane {
                under |= before.abs() < long + 1.0;
                let there = (0.0..STOP + 6.0).contains(&(before - long));
                let lets = car.stranger || (car.driver.is_some() && is_disguise(car));
                wants |= there && speed < 2.0 && lets;
            }
            watch.open[i] = (watch.open[i] - dt).max(0.0);
            watch.waits[i] = if wants && !busy && !base.loud {
                watch.waits[i] + dt
            } else {
                0.0
            };
            if watch.waits[i] > CHECK && !*lifted {
                watch.open[i] = OPEN;
            }
            *lifted = base.cleared || watch.open[i] > 0.0 || (*lifted && under);
        }
        if base.lifted != lifted {
            base.lifted = lifted;
        }
    }
}
