//! Gameplay rules; runs headless (PLAN.md section 8). So far: the test course
//! and the cars of M3.

// Bevy systems and queries are long by nature.
#![allow(clippy::type_complexity, clippy::too_many_arguments)]

pub mod autopilot;
pub mod car;
pub mod course;
pub mod fleet;
pub mod range;

pub use car::{Assist, Wheels};
pub use fleet::{Car, DriverInput, MySeat, Seat, SeatRequest, SendDelay};
pub use range::{Fired, ShotSeen, Targets};

use avian3d::prelude::*;
use bevy::prelude::*;

/// Metres per second squared. More than on Earth, so that jumps feel snappy.
pub const GRAVITY: f32 = 14.0;
/// Physics steps per second.
pub const STEPS: f64 = 60.0;

#[derive(PhysicsLayer, Clone, Copy, Debug, Default)]
pub enum Layer {
    #[default]
    Ground,
    Car,
}

/// Add it after `NetPlugin`, on every device: it registers what goes over the
/// network.
pub struct SimPlugin;

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(PhysicsPlugins::default())
            .insert_resource(Gravity(Vec3::NEG_Y * GRAVITY))
            .insert_resource(Time::<Fixed>::from_hz(STEPS))
            .add_systems(Startup, course::spawn_colliders)
            .add_plugins((fleet::plugin, range::plugin));
    }
}

/// What physics needs from Bevy in an app without `DefaultPlugins`.
pub fn add_headless_basics(app: &mut App) {
    app.add_plugins((
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
    ));
}

#[cfg(test)]
mod tests;
