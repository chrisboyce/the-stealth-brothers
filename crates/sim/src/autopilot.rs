//! Drives a car without a person, for the bot and the tests.

use crate::car::Pedals;
use crate::course;
use bevy::prelude::*;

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
