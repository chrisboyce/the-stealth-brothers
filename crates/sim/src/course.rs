//! The M3 driving course: a flat yard in the middle, a dirt track around it
//! with jumps, rough hills everywhere else, and a rim that turns cars back.
//! Built from the same numbers on every device, so none of it is sent.

use crate::Layer;
use crate::biome::Biome;
use avian3d::prelude::*;
use bevy::prelude::*;
use std::f32::consts::TAU;

/// The ground reaches this far from the middle, both ways.
pub const HALF_SIZE: f32 = 164.0;
const CELL: f32 = 4.0;
const CELLS: i32 = (2.0 * HALF_SIZE / CELL) as i32;
const YARD: f32 = 24.0;
const RIM: f32 = 138.0;
pub const TRACK_HALF_WIDTH: f32 = 6.0;

/// Whether a place is on the course. The highway is far away along Z.
pub fn is_here(at: Vec3) -> bool {
    at.z < 1000.0
}

/// Where the cars wait.
pub const PARKING: [(Vec3, f32); 2] = [
    (Vec3::new(-5.0, 0.0, -6.0), 0.0),
    (Vec3::new(5.0, 0.0, -6.0), 0.0),
];

/// From 0 up to 1, always the same for the same numbers.
pub fn random(x: i32, z: i32, salt: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (z as u32).wrapping_mul(0xd816_3841)
        ^ salt.wrapping_mul(0xcb1a_b31f);
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    (h ^ (h >> 15)) as f32 / (u32::MAX as f32 + 1.0)
}

/// Smooth hills between -1 and 1, about `size` metres across.
pub(crate) fn noise(x: f32, z: f32, size: f32, salt: u32) -> f32 {
    let (x, z) = (x / size, z / size);
    let (cx, cz) = (x.floor(), z.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (tx, tz) = (ease(x - cx), ease(z - cz));
    let at = |i: i32, j: i32| random(cx as i32 + i, cz as i32 + j, salt) * 2.0 - 1.0;
    let near = at(0, 0).lerp(at(1, 0), tx);
    let far = at(0, 1).lerp(at(1, 1), tx);
    near.lerp(far, tz)
}

pub(crate) fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn track_radius(angle: f32) -> f32 {
    88.0 + 15.0 * (3.0 * angle).sin() + 9.0 * (2.0 * angle + 1.0).cos()
}

/// A point on the middle of the track. `angle` grows in driving direction.
pub fn track_point(angle: f32) -> Vec3 {
    let r = track_radius(angle);
    let (x, z) = (r * angle.cos(), r * angle.sin());
    Vec3::new(x, height(x, z), z)
}

/// Metres to the middle of the track, near enough.
pub fn track_distance(x: f32, z: f32) -> f32 {
    let (r, a) = (x.hypot(z), z.atan2(x));
    let here = track_radius(a);
    let slope = (track_radius(a + 0.01) - here) / 0.01 / here;
    (r - here).abs() / (1.0 + slope * slope).sqrt()
}

/// The shape the ground is cut from. The ground itself is made of flat
/// triangles, so it can be a little off this.
pub fn height(x: f32, z: f32) -> f32 {
    let r = x.hypot(z);
    let rolling = 7.0 * noise(x, z, 75.0, 1);
    let rough = 3.2 * noise(x, z, 32.0, 2) + 0.8 * noise(x, z, 13.0, 3);
    let off_track = smoothstep(TRACK_HALF_WIDTH + 1.0, 20.0, track_distance(x, z));
    let outside = smoothstep(YARD, YARD + 26.0, r);
    let rim = 15.0 * smoothstep(RIM, HALF_SIZE - 2.0, r);
    (rolling + rough * off_track) * outside + rim
}

fn corner(i: i32, j: i32) -> Vec3 {
    let (x, z) = (i as f32 * CELL - HALF_SIZE, j as f32 * CELL - HALF_SIZE);
    // Uneven triangles look less like a chessboard.
    let x = x + (random(i, j, 8) - 0.5) * CELL * 0.45;
    let z = z + (random(i, j, 9) - 0.5) * CELL * 0.45;
    Vec3::new(x, height(x, z), z)
}

/// Every triangle of the ground, facing up.
pub fn triangles() -> impl Iterator<Item = [Vec3; 3]> {
    (0..CELLS * CELLS).flat_map(|n| {
        let (i, j) = (n % CELLS, n / CELLS);
        let [a, b, c, d] = [(0, 0), (0, 1), (1, 1), (1, 0)].map(|(p, q)| corner(i + p, j + q));
        [[a, b, c], [a, c, d]]
    })
}

pub struct Ramp {
    pub at: Transform,
    /// Width, height and length.
    pub size: Vec3,
}

impl Ramp {
    /// Corners before `at` is applied: up towards -Z.
    pub fn points(&self) -> [Vec3; 6] {
        let (w, h, l) = (self.size.x / 2.0, self.size.y, self.size.z / 2.0);
        [
            Vec3::new(-w, 0.0, l),
            Vec3::new(w, 0.0, l),
            Vec3::new(-w, h, -l),
            Vec3::new(w, h, -l),
            Vec3::new(-w, -1.0, -l),
            Vec3::new(w, -1.0, -l),
        ]
    }
}

pub fn ramps() -> Vec<Ramp> {
    let ramp = |from: Vec3, towards: Vec3, size: Vec3| {
        // Lie along the ground, a little sunk in, so that there is no step.
        let ahead = (towards - from).with_y(0.0).normalize() * size.z / 2.0;
        let on_ground = |p: Vec3| p.with_y(height(p.x, p.z));
        let (back, front) = (on_ground(from - ahead), on_ground(from + ahead));
        let middle = (back + front) / 2.0 - Vec3::Y * 0.12;
        Ramp {
            at: Transform::from_translation(middle).looking_to(front - back, Vec3::Y),
            size,
        }
    };
    let on_track =
        |angle: f32, size: Vec3| ramp(track_point(angle), track_point(angle + 0.03), size);
    vec![
        // Where the track runs straight.
        on_track(1.2, Vec3::new(7.0, 1.9, 11.0)),
        on_track(3.47, Vec3::new(7.0, 2.4, 13.0)),
        on_track(5.6, Vec3::new(7.0, 1.9, 11.0)),
        // One in the yard, to play with right away.
        ramp(
            Vec3::new(0.0, 0.0, -26.0),
            Vec3::new(0.0, 0.0, -40.0),
            Vec3::new(7.0, 1.9, 11.0),
        ),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plant {
    Pine,
    Rock,
    Bush,
    Oak,
    Palm,
}

impl Plant {
    /// In the order of their numbers.
    pub const ALL: [Plant; 5] = [
        Plant::Pine,
        Plant::Rock,
        Plant::Bush,
        Plant::Oak,
        Plant::Palm,
    ];

    /// What grows in a biome, for a random number from 0 to 1. Not always
    /// anything.
    pub(crate) fn of(biome: Biome, p: f32) -> Option<Self> {
        let (kinds, last): (&[(f32, Plant)], _) = match biome {
            Biome::Desert => (
                &[(0.05, Plant::Pine), (0.36, Plant::Rock)],
                Some(Plant::Bush),
            ),
            Biome::Farm => (&[(0.6, Plant::Oak), (0.9, Plant::Bush)], None),
            Biome::Mountain => (
                &[(0.86, Plant::Pine), (0.95, Plant::Rock)],
                Some(Plant::Bush),
            ),
            Biome::Coast => (
                &[(0.46, Plant::Palm), (0.6, Plant::Rock), (0.95, Plant::Bush)],
                None,
            ),
        };
        kinds.iter().find(|k| p < k.0).map(|k| k.1).or(last)
    }

    pub fn is_tree(self) -> bool {
        matches!(self, Plant::Pine | Plant::Oak | Plant::Palm)
    }

    /// Radius and height of what a car bumps into. Bushes give way.
    fn solid(self) -> Option<(f32, f32)> {
        match self {
            Plant::Pine => Some((0.25, 4.0)),
            Plant::Oak => Some((0.45, 3.5)),
            Plant::Palm => Some((0.28, 4.0)),
            Plant::Rock => Some((0.95, 1.2)),
            Plant::Bush => None,
        }
    }

    /// The same for a part of a bigger collider, which cannot be stretched.
    pub(crate) fn solid_at(self, at: Transform) -> Option<(Vec3, Quat, Collider)> {
        let (radius, tall) = self.solid()?;
        let size = at.scale.y;
        let middle = at.translation + Vec3::Y * tall / 2.0 * size;
        Some((
            middle,
            at.rotation,
            Collider::cylinder(radius * size, tall * size),
        ))
    }

    pub(crate) fn collider(self, at: Transform) -> Option<(Collider, Transform)> {
        let (radius, tall) = self.solid()?;
        let up = Vec3::Y * tall / 2.0 * at.scale.y;
        let at = at.with_translation(at.translation + up);
        Some((Collider::cylinder(radius, tall), at))
    }
}

/// What grows and lies about, with its place, turn and size. Nothing on the
/// track or in the yard.
pub fn plants() -> Vec<(Plant, Transform)> {
    let spread = HALF_SIZE - 6.0;
    (0..520)
        .filter_map(|i| {
            let r = |salt: u32| random(i, 0, 100 + salt);
            let (x, z) = ((r(0) - 0.5) * 2.0 * spread, (r(1) - 0.5) * 2.0 * spread);
            let clear = track_distance(x, z) > TRACK_HALF_WIDTH + 4.0
                && x.hypot(z) > YARD + 8.0
                && (x.abs() > 8.0 || !(-90.0..=0.0).contains(&z));
            let plant = match r(2) {
                k if k < 0.36 => Plant::Pine,
                k if k < 0.5 => Plant::Rock,
                _ => Plant::Bush,
            };
            clear.then(|| {
                let at = Transform::from_xyz(x, height(x, z) - 0.15, z)
                    .with_rotation(Quat::from_rotation_y(r(3) * TAU))
                    .with_scale(Vec3::splat(0.75 + r(4) * 0.6));
                (plant, at)
            })
        })
        .collect()
}

/// Where the practice targets stand, facing the track.
pub fn targets() -> Vec<Transform> {
    let mut out: Vec<Transform> = (0..20)
        .map(|i| {
            let angle = (i as f32 + 0.5) / 20.0 * TAU;
            let on_track = track_point(angle);
            let side = if i % 2 == 0 { 1.0 } else { -1.0 };
            let out = (on_track.with_y(0.0).normalize()) * side * (11.0 + (i % 3) as f32 * 5.0);
            let (x, z) = (on_track.x + out.x, on_track.z + out.z);
            let at = Vec3::new(x, height(x, z), z);
            Transform::from_translation(at).looking_at(on_track.with_y(at.y), Vec3::Y)
        })
        .collect();
    // And a row in the yard.
    out.extend((0..4).map(|i| {
        Transform::from_xyz(i as f32 * 5.0 - 7.5, 0.0, 19.0).looking_to(Vec3::NEG_Z, Vec3::Y)
    }));
    out
}

pub(crate) fn spawn_colliders(mut commands: Commands) {
    let layers = CollisionLayers::new(Layer::Ground, LayerMask::ALL);
    let ground = crate::depot::solid_ground(triangles());
    commands.spawn((RigidBody::Static, ground, layers));
    // Nobody drives off the edge.
    for (x, z) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        let long = 2.0 * HALF_SIZE;
        let size = Vec3::new(
            if x == 0.0 { long } else { 2.0 },
            80.0,
            if z == 0.0 { long } else { 2.0 },
        );
        commands.spawn((
            RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
            layers,
            Transform::from_xyz(x * (HALF_SIZE - 2.0), 20.0, z * (HALF_SIZE - 2.0)),
        ));
    }
    for ramp in ramps() {
        if let Some(shape) = Collider::convex_hull(&ramp.points()) {
            commands.spawn((RigidBody::Static, shape, layers, ramp.at));
        }
    }
    for (plant, at) in plants() {
        if let Some((shape, at)) = plant.collider(at) {
            commands.spawn((RigidBody::Static, shape, layers, at));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_yard_is_flat_and_the_track_is_clear() {
        for (at, _) in PARKING {
            assert!(height(at.x, at.z).abs() < 0.01);
        }
        for (_, at) in plants() {
            let p = at.translation;
            assert!(track_distance(p.x, p.z) > TRACK_HALF_WIDTH);
        }
        assert!(targets().len() <= 32, "they are sent as 32 bits");
    }

    /// Ground that is too steep would stop a car on the track.
    #[test]
    fn the_track_is_never_steep() {
        for i in 0..720 {
            let at = |i: i32| track_point(i as f32 / 720.0 * TAU);
            let step = at(i + 1) - at(i);
            let slope = step.y / step.with_y(0.0).length();
            assert!(slope.abs() < 0.45, "{slope} at {i}");
        }
    }
}
