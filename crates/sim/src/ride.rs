//! What there is to drive: the jeeps, the guards' truck and everything that
//! belongs to the traffic, as numbers. How each one is drawn is the game's
//! business; [`crate::Car::look`] says which one a car is.
//!
//! All of them have their centre of mass at the same height above the ground,
//! [`crate::car::RIDE_HEIGHT`], and drive on four wheels, also those that are
//! drawn with more.

use crate::biome::{Biome, Blend};
use bevy::prelude::*;

pub const PICKUP: u8 = 5;
pub const SEDAN: u8 = 6;
pub const CAMPER: u8 = 7;
pub const TRACTOR: u8 = 8;
pub const LOGGER: u8 = 9;
pub const TANKER: u8 = 10;
pub const BUS: u8 = 11;
pub const ICE_CREAM: u8 = 12;
pub const RACER: u8 = 13;

/// Two wheels, one on each side.
#[derive(Clone, Copy, Debug)]
pub struct Axle {
    /// Half of the distance between them.
    pub x: f32,
    pub z: f32,
    pub radius: f32,
}

/// Lengths are in metres, and places above the ground under the car's middle.
#[derive(Debug)]
pub struct Ride {
    pub name: &'static str,
    /// Has a gun on a post for the second player. In the others they ride
    /// along, and use what they carry.
    pub armed: bool,
    pub front: Axle,
    pub rear: Axle,
    /// More wheels behind, only for show: where, on each side.
    pub extra: Option<f32>,
    /// Half of its width and length.
    pub half: Vec2,
    pub height: f32,
    pub mass: f32,
    pub top_speed: f32,
    /// Metres per second squared.
    pub push: f32,
    /// Compared to a jeep's.
    pub grip: f32,
    /// Solid: sizes and middles.
    pub boxes: &'static [(Vec3, Vec3)],
    /// The driver's eyes.
    pub driver: Vec3,
    /// The feet of whoever rides along.
    pub rider: Vec3,
    /// How far along the car to stand to get into each seat.
    pub doors: [f32; 2],
    /// How fast people drive it who are in no hurry.
    pub pace: f32,
    /// Of its engine and horn, compared to a jeep's.
    pub pitch: f32,
}

const fn axle(x: f32, z: f32, radius: f32) -> Axle {
    Axle { x, z, radius }
}

const fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

const JEEP: Ride = Ride {
    name: "jeep",
    armed: true,
    front: axle(0.84, -1.42, 0.47),
    rear: axle(0.84, 1.36, 0.47),
    extra: None,
    half: Vec2::new(0.9, 2.25),
    height: 2.0,
    mass: 1200.0,
    top_speed: 32.0,
    push: 10.5,
    grip: 1.0,
    // The body, and the roll bar over the seats.
    boxes: &[
        (v(1.8, 0.62, 4.5), v(0.0, 1.06, 0.0)),
        (v(1.4, 0.7, 0.9), v(0.0, 1.7, 0.35)),
    ],
    driver: v(-0.4, 1.76, 0.24),
    rider: v(0.0, 1.15, 1.4),
    doors: [-0.3, 1.7],
    pace: 20.0,
    pitch: 1.0,
};

/// In the order of their looks.
static RIDES: [Ride; 14] = [
    JEEP,
    JEEP,
    JEEP,
    JEEP,
    Ride {
        name: "truck",
        ..JEEP
    },
    Ride {
        name: "pickup",
        armed: false,
        front: axle(0.84, -1.5, 0.42),
        rear: axle(0.84, 1.5, 0.42),
        half: Vec2::new(0.95, 2.45),
        height: 1.85,
        mass: 1500.0,
        top_speed: 31.0,
        push: 9.5,
        boxes: &[
            (v(1.9, 0.6, 4.9), v(0.0, 0.85, 0.0)),
            (v(1.6, 0.7, 1.4), v(0.0, 1.5, -0.15)),
        ],
        driver: v(-0.4, 1.56, -0.02),
        rider: v(0.0, 0.82, 1.35),
        doors: [-0.4, 1.7],
        pitch: 0.95,
        ..JEEP
    },
    Ride {
        name: "car",
        armed: false,
        front: axle(0.8, -1.4, 0.37),
        rear: axle(0.8, 1.35, 0.37),
        half: Vec2::new(0.9, 2.3),
        height: 1.6,
        top_speed: 30.0,
        push: 9.5,
        grip: 0.95,
        boxes: &[
            (v(1.8, 0.55, 4.6), v(0.0, 0.75, 0.0)),
            (v(1.5, 0.6, 1.9), v(0.0, 1.3, 0.3)),
        ],
        driver: v(-0.38, 1.34, 0.12),
        rider: v(0.0, 1.6, 0.35),
        doors: [-0.3, 1.5],
        pace: 21.0,
        pitch: 1.08,
        ..JEEP
    },
    Ride {
        name: "camper van",
        armed: false,
        front: axle(0.92, -1.65, 0.42),
        rear: axle(0.92, 1.6, 0.42),
        half: Vec2::new(1.05, 2.7),
        height: 2.7,
        mass: 2200.0,
        top_speed: 26.0,
        push: 7.5,
        grip: 0.85,
        boxes: &[
            (v(2.1, 1.0, 5.4), v(0.0, 1.05, 0.0)),
            (v(2.0, 1.1, 4.4), v(0.0, 2.1, 0.45)),
        ],
        driver: v(-0.5, 1.95, -1.2),
        rider: v(0.0, 2.72, 1.3),
        doors: [-1.4, 1.9],
        pace: 17.0,
        pitch: 0.9,
        ..JEEP
    },
    Ride {
        name: "tractor",
        armed: false,
        front: axle(0.72, -1.45, 0.46),
        rear: axle(0.9, 0.95, 0.82),
        half: Vec2::new(1.1, 2.1),
        height: 2.65,
        mass: 2800.0,
        top_speed: 14.0,
        push: 8.0,
        grip: 1.1,
        boxes: &[
            (v(1.0, 0.9, 3.9), v(0.0, 1.2, -0.1)),
            (v(2.1, 0.9, 1.6), v(0.0, 1.25, 0.95)),
            (v(1.5, 0.9, 1.4), v(0.0, 2.15, 0.7)),
        ],
        driver: v(0.0, 2.15, 0.62),
        rider: v(0.0, 1.15, 1.85),
        doors: [0.2, 1.7],
        pace: 8.5,
        pitch: 0.7,
        ..JEEP
    },
    Ride {
        name: "logging truck",
        armed: false,
        front: axle(1.0, -3.0, 0.5),
        rear: axle(1.0, 2.1, 0.5),
        extra: Some(3.2),
        half: Vec2::new(1.15, 4.4),
        height: 2.9,
        mass: 5000.0,
        top_speed: 25.0,
        push: 6.5,
        grip: 0.88,
        boxes: &[
            (v(2.2, 0.6, 8.8), v(0.0, 1.05, 0.0)),
            (v(2.2, 1.4, 1.9), v(0.0, 2.05, -3.15)),
            (v(2.1, 1.3, 6.4), v(0.0, 2.0, 1.1)),
        ],
        driver: v(-0.55, 2.3, -3.0),
        rider: v(0.0, 2.68, 0.6),
        doors: [-3.2, 2.0],
        pace: 16.0,
        pitch: 0.55,
    },
    Ride {
        name: "fuel tanker",
        armed: false,
        front: axle(1.0, -3.1, 0.5),
        rear: axle(1.0, 2.2, 0.5),
        extra: Some(3.3),
        half: Vec2::new(1.15, 4.5),
        height: 3.2,
        mass: 5000.0,
        top_speed: 26.0,
        push: 6.5,
        grip: 0.85,
        boxes: &[
            (v(2.2, 0.6, 9.0), v(0.0, 1.05, 0.0)),
            (v(2.2, 1.4, 1.9), v(0.0, 2.05, -3.25)),
            (v(1.9, 1.75, 6.5), v(0.0, 2.2, 1.15)),
        ],
        driver: v(-0.55, 2.3, -3.1),
        rider: v(0.0, 3.15, 0.8),
        doors: [-3.3, 2.0],
        pace: 17.0,
        pitch: 0.58,
    },
    Ride {
        name: "tour bus",
        armed: false,
        front: axle(1.05, -2.75, 0.48),
        rear: axle(1.05, 2.65, 0.48),
        half: Vec2::new(1.18, 4.4),
        height: 3.15,
        mass: 4500.0,
        top_speed: 27.0,
        push: 7.0,
        grip: 0.85,
        boxes: &[
            (v(2.3, 1.0, 8.8), v(0.0, 1.25, 0.0)),
            (v(2.2, 1.4, 8.3), v(0.0, 2.4, 0.2)),
        ],
        driver: v(-0.65, 2.25, -3.55),
        rider: v(0.0, 3.15, 1.2),
        doors: [-3.4, 2.6],
        pace: 17.0,
        pitch: 0.62,
        ..JEEP
    },
    Ride {
        name: "ice cream van",
        armed: false,
        front: axle(0.88, -1.5, 0.39),
        rear: axle(0.88, 1.45, 0.39),
        half: Vec2::new(1.0, 2.4),
        height: 2.5,
        mass: 1700.0,
        top_speed: 25.0,
        push: 8.0,
        grip: 0.85,
        boxes: &[
            (v(2.0, 0.9, 4.8), v(0.0, 1.0, 0.0)),
            (v(1.9, 1.0, 3.6), v(0.0, 1.95, 0.6)),
        ],
        driver: v(-0.48, 1.85, -0.85),
        rider: v(0.0, 2.5, 1.7),
        doors: [-1.0, 1.7],
        pace: 12.0,
        pitch: 1.25,
        ..JEEP
    },
    Ride {
        name: "sports car",
        armed: false,
        front: axle(0.82, -1.4, 0.36),
        rear: axle(0.82, 1.35, 0.38),
        half: Vec2::new(0.93, 2.2),
        height: 1.45,
        mass: 1100.0,
        top_speed: 38.0,
        push: 14.0,
        grip: 1.15,
        boxes: &[
            (v(1.85, 0.5, 4.4), v(0.0, 0.7, 0.0)),
            (v(1.4, 0.5, 1.6), v(0.0, 1.18, 0.3)),
        ],
        driver: v(-0.38, 1.2, 0.2),
        rider: v(0.0, 1.45, 0.45),
        doors: [-0.2, 1.4],
        pace: 25.0,
        pitch: 1.3,
        ..JEEP
    },
];

/// The numbers of a car that looks like this.
pub fn ride(look: u8) -> &'static Ride {
    RIDES.get(usize::from(look)).unwrap_or(&RIDES[0])
}

/// How many there are.
pub const LOOKS: usize = RIDES.len();

impl Ride {
    /// Wheels in the order front left, front right, rear left, rear right.
    pub fn axle(&self, wheel: usize) -> &Axle {
        if wheel < 2 { &self.front } else { &self.rear }
    }

    pub(crate) fn wheelbase(&self) -> f32 {
        self.rear.z - self.front.z
    }
}

/// How many people drive around within sight in each kind of land.
fn crowd(biome: Biome) -> f32 {
    match biome {
        Biome::Desert => 5.0,
        Biome::Farm => 7.0,
        Biome::Mountain => 6.0,
        Biome::Coast => 8.0,
    }
}

/// And what they drive. Named twice is twice as many.
fn kinds(biome: Biome) -> &'static [u8] {
    match biome {
        Biome::Desert => &[TANKER, TANKER, PICKUP, SEDAN, RACER, CAMPER],
        Biome::Farm => &[TRACTOR, TRACTOR, TRACTOR, PICKUP, PICKUP, PICKUP, SEDAN],
        Biome::Mountain => &[LOGGER, LOGGER, LOGGER, CAMPER, CAMPER, PICKUP, SEDAN],
        Biome::Coast => &[ICE_CREAM, ICE_CREAM, BUS, CAMPER, RACER, RACER, SEDAN],
    }
}

pub(crate) fn crowds(mix: &Blend) -> f32 {
    mix.blend(crowd)
}

/// Something that fits here. Both numbers are by chance, from 0 up to 1.
pub(crate) fn any_kind(mix: &Blend, a: f32, b: f32) -> u8 {
    let kinds = kinds(if a < mix.t { mix.to } else { mix.from });
    kinds[(b * kinds.len() as f32) as usize % kinds.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::biome::BIOMES;

    #[test]
    fn every_ride_makes_sense() {
        for (look, r) in RIDES.iter().enumerate() {
            let on_top = r.boxes.iter().map(|b| b.0.y / 2.0 + b.1.y);
            assert!(on_top.fold(0.0, f32::max) <= r.height + 0.15, "{look}");
            for (size, middle) in r.boxes {
                assert!(size.x / 2.0 <= r.half.x + 0.01, "{look}");
                assert!(size.z / 2.0 + middle.z.abs() <= r.half.y + 0.1, "{look}");
            }
            assert!(r.pace < r.top_speed);
            // Two of them fit past each other on the highway.
            assert!(r.half.x < 1.3);
            assert!(r.front.z < -1.0 && r.wheelbase() > 2.3);
        }
    }

    #[test]
    fn every_biome_has_vehicles_of_its_own() {
        let own = [TANKER, TRACTOR, LOGGER, BUS];
        for (biome, own) in BIOMES.into_iter().zip(own) {
            for other in BIOMES {
                assert_eq!(kinds(other).contains(&own), other == biome);
            }
            assert!(kinds(biome).iter().all(|k| !ride(*k).armed));
        }
    }
}
