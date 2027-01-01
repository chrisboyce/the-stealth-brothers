//! Gameplay rules; runs headless (PLAN.md section 8): the driving course and
//! the cars of M3, the first base of M4, the endless highway of M5, and
//! its traffic, checkpoints and farms.

// Bevy systems and queries are long by nature.
#![allow(clippy::type_complexity, clippy::too_many_arguments)]

pub mod autopilot;
pub mod base;
pub mod biome;
pub mod car;
pub mod checkpoint;
pub mod course;
pub mod depot;
pub mod farm;
pub mod fight;
pub mod fleet;
pub mod ground;
pub mod guards;
pub mod land;
mod nav;
pub mod range;
pub mod ride;
pub mod traffic;

pub use car::{Assist, Wheels};
pub use fleet::{Car, DriverInput, MySeat, Seat, SeatRequest, SendDelay};
pub use ground::{Ground, Land};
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
    /// Fences: in the way of people and cars, but not of bullets and looks.
    Fence,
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
            .add_plugins((
                ground::plugin,
                fleet::plugin,
                range::plugin,
                base::plugin,
                checkpoint::plugin,
                fight::plugin,
                guards::plugin,
                traffic::plugin,
            ));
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
mod checkpoint_tests;
#[cfg(test)]
mod depot_tests;
#[cfg(test)]
mod farm_tests;
#[cfg(test)]
mod highway_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod traffic_tests;
