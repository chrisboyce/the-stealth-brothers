//! The world goes on forever along X, but positions lose precision far from
//! zero. So each device keeps its own zero near its player, and moves it along
//! in big steps. Positions that go over the network say which zero they are
//! from.

use crate::motion::{Motion, View};
use crate::players::{MyView, Shown};
use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// Metres. Exact in any float, so that nothing moves by a hair in a step.
pub const STEP: f32 = 1024.0;

/// Where this device's zero is, in steps along X.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin(pub i32);

/// A place for the network.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Far {
    from: i32,
    at: Vec3,
}

impl Origin {
    pub fn tell(&self, at: Vec3) -> Far {
        Far { from: self.0, at }
    }

    pub fn hear(&self, far: Far) -> Vec3 {
        far.at + self.offset(far.from)
    }

    /// What to add to a position from another zero.
    pub fn offset(&self, from: i32) -> Vec3 {
        Vec3::X * (from.wrapping_sub(self.0) as f32 * STEP)
    }

    /// Metres from the beginning of the world.
    pub fn along(&self, x: f32) -> f64 {
        f64::from(self.0) * f64::from(STEP) + f64::from(x)
    }

    pub fn local(&self, along: f64) -> f32 {
        (along - f64::from(self.0) * f64::from(STEP)) as f32
    }
}

impl Far {
    pub fn is_finite(&self) -> bool {
        self.at.is_finite()
    }
}

/// Runs when the zero moves. Whatever remembers a position adds [`Shift`] to it.
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Shifting;

#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct Shift(pub Vec3);

/// Move this device's zero by this many steps.
pub fn move_origin(world: &mut World, steps: i32) {
    world.resource_mut::<Origin>().0 += steps;
    world.insert_resource(Shift(Vec3::X * (-steps as f32 * STEP)));
    world.run_schedule(Shifting);
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Origin>()
        .init_resource::<Shift>()
        .init_schedule(Shifting)
        .add_systems(Shifting, shift);
}

fn shift(
    by: Res<Shift>,
    mut mine: ResMut<MyView>,
    mut shown: Query<&mut Shown>,
    mut motions: Query<&mut Motion<View>>,
) {
    mine.0.position += by.0;
    for mut shown in &mut shown {
        shown.0.position += by.0;
    }
    for mut motion in &mut motions {
        motion.shift(by.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_devices_agree_on_a_place_far_away() {
        let (a, b) = (Origin(9_000), Origin(9_002));
        let at = Vec3::new(1500.25, 3.0, 2050.5);
        let there = b.hear(a.tell(at));
        assert_eq!(there, Vec3::new(1500.25 - 2.0 * STEP, 3.0, 2050.5));
        assert_eq!(a.along(at.x), b.along(there.x));
        assert_eq!(b.local(a.along(at.x)), there.x);
    }
}
