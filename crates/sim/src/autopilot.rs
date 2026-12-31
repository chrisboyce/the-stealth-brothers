//! Drives a car without a person, for the bot and the tests.

use crate::car::Pedals;
use crate::course;
use crate::ground::Land;
use bevy::prelude::*;
use tsb_net::Origin;

/// Keeps going round the track, in the direction of growing angles.
pub fn follow_track(at: &Transform, velocity: Vec3) -> Pedals {
    let speed = velocity.length();
    let (x, z) = (at.translation.x, at.translation.z);
    let ahead = (6.0 + speed * 0.5) / x.hypot(z).max(40.0);
    let goal = course::track_point(z.atan2(x) + ahead);
    let further = course::track_point(z.atan2(x) + ahead * 2.2);
    // Slower where the track bends.
    let bend = (goal - at.translation)
        .with_y(0.0)
        .angle_between((further - goal).with_y(0.0));
    drive_to(at, velocity, goal, (28.0 - bend * 26.0).max(11.0))
}

/// Like `follow_track`, but as fast as the car can take it.
pub fn race_track(at: &Transform, velocity: Vec3) -> Pedals {
    const STEP: f32 = 8.0;
    const CORNERING: f32 = 13.0;
    const BRAKING: f32 = 7.0;
    let speed = velocity.length();
    let (x, z) = (at.translation.x, at.translation.z);
    let (angle, round) = (z.atan2(x), x.hypot(z).max(40.0));
    let point = |metres: f32| course::track_point(angle + metres / round).with_y(0.0);
    // The bend that needs the most braking, near or far.
    let safe = (0..9)
        .map(|i| {
            let metres = i as f32 * STEP;
            let [a, b, c] = [0.0, 1.0, 2.0].map(|n| point(metres + n * STEP));
            let bend = (b - a).angle_between(c - b) / a.distance(b);
            (CORNERING / bend.max(0.001) + 2.0 * BRAKING * metres).sqrt()
        })
        .fold(f32::MAX, f32::min);
    let goal = course::track_point(angle + (6.0 + speed * 0.5) / round);
    // Asks for more than the car can do, to keep the gas down on straights.
    drive_to(at, velocity, goal, safe.min(40.0))
}

/// Heads for a point at about this speed.
pub fn drive_to(at: &Transform, velocity: Vec3, goal: Vec3, speed: f32) -> Pedals {
    let to = at.rotation.inverse() * (goal - at.translation);
    let angle = to.x.atan2(-to.z);
    let now = velocity.dot(*at.forward());
    let speed = if angle.abs() > 1.2 {
        speed.min(7.0)
    } else {
        speed
    };
    Pedals {
        gas: ((speed - now) * 0.3).clamp(0.0, 1.0),
        brake: if now > 2.0 {
            ((now - speed - 2.0) * 0.2).clamp(0.0, 1.0)
        } else {
            0.0
        },
        steer: (angle * 2.5).clamp(-1.0, 1.0),
        ..default()
    }
}

/// Keeps to the right half of the highway, towards +X or -X.
pub fn follow_highway(
    land: &Land,
    origin: &Origin,
    at: &Transform,
    velocity: Vec3,
    forwards: bool,
    speed: f32,
) -> Pedals {
    let way = if forwards { 1.0 } else { -1.0 };
    let now = velocity.length();
    let along = origin.along(at.translation.x);
    let point = |metres: f32| {
        let there = along + f64::from(way * metres);
        Vec3::new(origin.local(there), 0.0, land.lane(there, forwards))
    };
    // Slower for a bend that is coming.
    let safe = (0..10)
        .map(|i| {
            let metres = 6.0 + i as f32 * 12.0;
            let [a, b, c] = [0.0, 12.0, 24.0].map(|n| point(metres + n));
            let bend = (b - a).angle_between(c - b) / a.distance(b);
            (11.0 / bend.max(0.001) + 12.0 * metres).sqrt()
        })
        .fold(f32::MAX, f32::min);
    let goal = point(8.0 + now * 0.45).with_y(at.translation.y);
    drive_to(at, velocity, goal, safe.min(speed))
}
