//! How a car drives. An arcade model: a box on four springs that push along
//! rays, tyres with a limited grip, and helping hands that keep it upright and
//! pointing where the driver steers.

use crate::ride::Ride;
use crate::{GRAVITY, Layer};
use avian3d::prelude::*;
use bevy::prelude::*;

// The car's origin is its centre of mass, this far above the ground at rest.
pub const RIDE_HEIGHT: f32 = 0.7;
/// A jeep's. The other rides have their own numbers, in [`crate::ride`].
const MASS: f32 = 1200.0;
/// Around the X (nose up), Y (turn) and Z (roll) axes.
const INERTIA: Vec3 = Vec3::new(2100.0, 2300.0, 900.0);

/// The same for any ride: a jeep's, for something longer, wider or heavier.
fn inertia(ride: &Ride) -> Vec3 {
    let share = |a: f32, b: f32| (a * a + b * b) / (0.9 * 0.9 + 2.25 * 2.25);
    let long = share(ride.half.x, ride.half.y);
    let wide = (ride.half.x / 0.9).powi(2);
    INERTIA * Vec3::new(long, long, wide) * (ride.mass / MASS)
}

const SPRING: f32 = 36_000.0;
const DAMPER: f32 = 3_400.0;
/// How far the springs give at rest.
const SAG: f32 = MASS * GRAVITY / 4.0 / SPRING;
/// Past this much, they get four times as stiff.
const SOFT_TRAVEL: f32 = 0.34;
/// The rays start this far above the wheel's middle.
const RAY_ABOVE: f32 = 0.6;

const REVERSE_SPEED: f32 = 11.0;
const BRAKES: f32 = 17.0;
const COASTING: f32 = 1.6;
/// Slowing down of a car that nobody drives, until it stands.
const NOBODY_BRAKES: f32 = 5.0;
const GRIP_FRONT: f32 = 1.5;
const GRIP_REAR: f32 = 1.45;
const GRIP_HANDBRAKE: f32 = 0.55;
/// Sideways push acts mostly at the height of the centre of mass, or the car
/// would roll over in every corner.
const ROLL_INFLUENCE: f32 = 0.25;
const MAX_STEER: f32 = 0.58;
/// Full steering asks for no more than this much sideways acceleration.
const CORNERING: f32 = 17.0;
/// Radians per second that the wheels turn.
const STEER_SPEED: f32 = 3.2;

/// What the driver's hands and feet do.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pedals {
    /// 0 to 1.
    pub gas: f32,
    /// 0 to 1. Drives backwards once the car stands.
    pub brake: f32,
    /// -1 (left) to 1 (right).
    pub steer: f32,
    pub handbrake: bool,
    pub assist: Assist,
}

/// "Driving help" in the menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Assist {
    #[default]
    Full,
    Light,
}

/// What the wheels are doing, for the physics and for drawing.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Wheels {
    /// How far each spring is pushed in from its rest, upwards.
    pub lift: [f32; 4],
    pub grounded: [bool; 4],
    /// Where each wheel touches.
    pub contact: [Vec3; 4],
    /// Radians, positive to the right.
    pub steer: f32,
    /// 0 to 1, how much the tyres slide.
    pub slip: f32,
    /// Forward speed in metres per second.
    pub speed: f32,
    /// Seconds spent on the roof or the side.
    rolled: f32,
}

impl Wheels {
    /// Lying on the roof or the side long enough to be helped.
    pub fn needs_help(&self) -> bool {
        self.rolled > 1.0
    }

    pub fn on_ground(&self) -> usize {
        self.grounded.iter().filter(|g| **g).count()
    }
}

pub fn body(ride: &Ride) -> impl Bundle {
    let boxes = ride.boxes.iter().map(|(size, middle)| {
        let middle = *middle - Vec3::Y * RIDE_HEIGHT;
        let shape = Collider::cuboid(size.x, size.y, size.z);
        (middle, Quat::IDENTITY, shape)
    });
    (
        RigidBody::Dynamic,
        Collider::compound(boxes.collect::<Vec<_>>()),
        Mass(ride.mass),
        AngularInertia::new(inertia(ride)),
        CenterOfMass(Vec3::ZERO),
        (NoAutoMass, NoAutoAngularInertia, NoAutoCenterOfMass),
        Friction::new(0.25),
        Restitution::new(0.0),
        SleepingDisabled,
        TransformInterpolation,
        Wheels::default(),
    )
}

/// One spring's ray, and what it found.
struct Touch {
    /// From the centre of mass to where the wheel touches.
    arm: Vec3,
    normal: Vec3,
    /// How far the spring is pushed in, 0 when hanging free.
    squeeze: f32,
}

/// Looks for the ground under each wheel. Also for cars that others drive.
fn feel_ground(
    space: &SpatialQuery,
    ride: &Ride,
    me: Entity,
    at: Vec3,
    turn: Quat,
    wheels: &mut Wheels,
) -> [Option<Touch>; 4] {
    let filter =
        SpatialQueryFilter::from_mask([Layer::Ground, Layer::Car]).with_excluded_entities([me]);
    let down = turn * Vec3::NEG_Y;
    std::array::from_fn(|i| {
        let axle = ride.axle(i);
        let reach = RAY_ABOVE + SAG + axle.radius;
        let side = if i % 2 == 0 { -axle.x } else { axle.x };
        let wheel = Vec3::new(side, axle.radius - RIDE_HEIGHT, axle.z);
        let from = turn * (wheel + Vec3::Y * RAY_ABOVE);
        let hit = Dir3::new(down)
            .ok()
            .and_then(|d| space.cast_ray(at + from, d, reach, true, &filter))
            // A wall beside the wheel is not ground.
            .filter(|hit| hit.normal.dot(down) < -0.2);
        wheels.grounded[i] = hit.is_some();
        let squeeze = hit.map_or(0.0, |hit| reach - hit.distance);
        wheels.lift[i] = squeeze - SAG;
        let hit = hit?;
        let arm = from + down * hit.distance;
        wheels.contact[i] = at + arm;
        Some(Touch {
            arm,
            normal: hit.normal,
            squeeze,
        })
    })
}

/// Only what is needed to draw a car that another device drives.
pub fn follow_ground(
    space: &SpatialQuery,
    ride: &Ride,
    me: Entity,
    at: Vec3,
    turn: Quat,
    wheels: &mut Wheels,
) {
    feel_ground(space, ride, me, at, turn, wheels);
}

/// One physics step for a car that this device decides about. `driver` is
/// `None` when nobody holds the wheel.
pub fn drive(
    space: &SpatialQuery,
    ride: &Ride,
    me: Entity,
    dt: f32,
    driver: Option<Pedals>,
    at: Vec3,
    rotation: Quat,
    velocity: &mut LinearVelocity,
    spin: &mut AngularVelocity,
    wheels: &mut Wheels,
) {
    let pedals = driver.unwrap_or_default();
    let help = match pedals.assist {
        Assist::Full => 1.0,
        Assist::Light => 0.0,
    };
    let (up, ahead, right) = (
        rotation * Vec3::Y,
        rotation * Vec3::NEG_Z,
        rotation * Vec3::X,
    );
    let speed = velocity.0.dot(ahead);
    // The same springs and brakes for everything, by its weight.
    let heavy = ride.mass / MASS;
    wheels.speed = speed;

    // Steering: less at speed, and into the slide when the tail comes out.
    let limit = (CORNERING * ride.grip * (1.6 - 0.6 * help) * ride.wheelbase()
        / (speed * speed).max(1.0))
    .atan()
    .min(MAX_STEER);
    let mut steer = pedals.steer.clamp(-1.0, 1.0) * limit;
    if speed > 5.0 {
        let slide = velocity.0.dot(right).atan2(speed);
        steer += slide * (0.35 + 0.35 * help);
    }
    let steer = steer.clamp(-MAX_STEER, MAX_STEER);
    let most = STEER_SPEED * dt;
    wheels.steer += (steer - wheels.steer).clamp(-most, most);

    let touches = feel_ground(space, ride, me, at, rotation, wheels);
    let standing = pedals.gas < 0.05 && pedals.brake < 0.05 && velocity.0.length() < 1.5;
    let share = ride.mass / 4.0;
    let (mut force, mut torque, mut slip) = (Vec3::ZERO, Vec3::ZERO, 0.0f32);
    for (i, touch) in touches.iter().enumerate() {
        let Some(touch) = touch else { continue };
        let front = i < 2;
        // Gravity acts after this, so allow for it: a parked car must not creep.
        let moving = velocity.0 + spin.0.cross(touch.arm) + Vec3::NEG_Y * GRAVITY * dt;

        let bump = (touch.squeeze - SAG - SOFT_TRAVEL).max(0.0);
        let load = SPRING * (touch.squeeze + 3.0 * bump) - DAMPER * moving.dot(touch.normal);
        let load = load * heavy;
        let load = load.clamp(0.0, share * GRAVITY * 6.0);

        let heading = if front {
            Quat::from_axis_angle(up, -wheels.steer) * ahead
        } else {
            ahead
        };
        let along = heading.reject_from(touch.normal).normalize_or_zero();
        let across = along.cross(touch.normal);
        let (rolling, sliding) = (moving.dot(along), moving.dot(across));

        // What would stop the wheel dead in this step.
        let stop = |v: f32| -v * share / dt;
        let brake = |strength: f32| stop(rolling).clamp(-strength * share, strength * share);
        let mut push = if driver.is_none() {
            brake(if standing { BRAKES } else { NOBODY_BRAKES })
        } else if standing {
            brake(BRAKES)
        } else if pedals.brake > 0.05 {
            if speed > 1.0 {
                brake(BRAKES * pedals.brake)
            } else {
                let fade = (1.0 + speed / REVERSE_SPEED).clamp(0.0, 1.0);
                -ride.push * pedals.brake * share * fade.sqrt()
            }
        } else if pedals.gas > 0.05 {
            if speed < -1.0 {
                brake(BRAKES * pedals.gas)
            } else {
                let fade = (1.0 - speed / ride.top_speed).clamp(0.0, 1.0);
                ride.push * pedals.gas * share * fade.sqrt()
            }
        } else {
            brake(COASTING)
        };
        let mut grip = if front { GRIP_FRONT } else { GRIP_REAR };
        if pedals.handbrake && !front {
            grip = GRIP_HANDBRAKE;
            push = brake(BRAKES);
        }
        let mut side = stop(sliding) * 0.7;
        // The springs of a light car hopping over bumps must not cost all grip.
        let most = ride.grip * grip * load.max(share * GRAVITY * 0.35);
        let wanted = push.hypot(side);
        if wanted > most {
            slip = slip.max(((wanted / most - 1.0) * sliding.abs() / 6.0).min(1.0));
            // Keep the sideways grip as long as possible: turning matters more.
            side = side.clamp(-most, most);
            let left = (most * most - side * side).sqrt();
            push = push.clamp(-left.max(most * 0.3), left.max(most * 0.3));
        }

        let spring = touch.normal * load;
        force += spring + along * push + across * side;
        torque += touch.arm.cross(spring);
        let low = touch.arm - up * touch.arm.dot(up) * (1.0 - ROLL_INFLUENCE);
        torque += low.cross(along * push + across * side);
    }
    wheels.slip = slip;

    velocity.0 += force / ride.mass * dt;
    let local = rotation.inverse() * torque / inertia(ride);
    spin.0 += rotation * local * dt;

    let on_ground = wheels.on_ground();
    let level = up.cross(Vec3::Y);
    let turning = up * spin.0.dot(up);
    let tumbling = spin.0 - turning;
    if on_ground == 0 {
        // In the air: land on the wheels.
        spin.0 += (level * (4.0 + 5.0 * help) - tumbling * (1.0 + 1.5 * help)) * dt;
    } else if on_ground <= 2 {
        // Up on two wheels: come back down, instead of driving on like that.
        let roll = ahead * level.dot(ahead);
        spin.0 += (roll * (14.0 + 14.0 * help) - tumbling * 2.0) * dt;
    }
    if on_ground >= 2 {
        // Turn as fast as the front wheels point, no faster.
        let wanted = -speed * wheels.steer.tan() / ride.wheelbase();
        let off = wanted - spin.0.dot(up);
        let hold = if pedals.handbrake {
            0.0
        } else {
            2.0 + 5.0 * help
        };
        spin.0 += up * off * (hold * dt).min(1.0);
    }

    let stuck = up.y < 0.4 && velocity.0.length() < 3.0;
    wheels.rolled = if stuck { wheels.rolled + dt } else { 0.0 };
}

/// In the sea, with the wheels this deep: slower and slower, and then the
/// waves carry the car back to the beach. `sea` is the way to the sea along Z.
pub fn wade(dt: f32, deep: f32, sea: f32, velocity: &mut LinearVelocity) {
    velocity.0 *= (-1.5 * deep.min(2.0) * dt).exp();
    velocity.0.z -= sea * 16.0 * (deep - 0.8).clamp(0.0, 1.5) * dt;
}

pub fn set_upright(
    at: &mut Position,
    turn: &mut Rotation,
    velocity: &mut LinearVelocity,
    spin: &mut AngularVelocity,
) {
    let ahead = (turn.0 * Vec3::NEG_Z).with_y(0.0);
    let ahead = Dir3::new(ahead).unwrap_or(Dir3::NEG_Z);
    turn.0 = Transform::default().looking_to(ahead, Vec3::Y).rotation;
    at.0.y += 1.1;
    velocity.0 = Vec3::ZERO;
    spin.0 = Vec3::ZERO;
}
