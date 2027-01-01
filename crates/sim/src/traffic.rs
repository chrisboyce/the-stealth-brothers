//! Other people on the road. The host drives for them, and everyone else sees
//! their cars like any other car. They come in out of sight, keep to their
//! side of the highway, overtake, stop for whoever stands in the way, swerve,
//! pull over for a horn, and panic when shot at or rammed.
//!
//! There is solid ground only around the players. Further off, a car glides
//! along the road without physics, and takes up driving where the ground
//! begins.

use crate::autopilot;
use crate::base::{Base, BaseKind, Site};
use crate::car::{Pedals, RIDE_HEIGHT, Wheels};
use crate::checkpoint;
use crate::course::{self, random};
use crate::fight::Noise;
use crate::fleet::{self, AutoPilot, Car, CarSystems, CarView, Knocks, MoveCars};
use crate::ground::{Around, Land, Map};
use crate::ride::{self, Ride};
use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tsb_net::{Net, Origin, Phase, Senders};

/// Cars come in this far from every player, in the haze, or a little further.
const ENTER: f64 = 430.0;
/// At the start of a game they may already be this close.
const ENTER_AT_ONCE: f64 = 130.0;
/// Those within this distance count.
const AROUND: f64 = 520.0;
/// Seconds between two new ones.
const NEXT: f32 = 0.9;
/// Off the middle of the lane: on one half of a split highway, on the verge,
/// and to overtake, on a whole highway and on a half.
const ON_HALF: f32 = 1.4;
const VERGE: f32 = 4.8;
const PASS: f32 = -6.0;
const PASS_ON_HALF: f32 = -1.8;
/// Metres per second sideways: calmly, and in a hurry.
const CHANGE: f32 = 2.6;
const DODGE: f32 = 6.0;
/// How far a horn makes people in front let the driver by.
const HEED: f32 = 70.0;
/// Shots and bangs further off than this are none of their business.
const SCARE: f32 = 60.0;
/// The sudden change of speed that frightens a driver, and the one after
/// which some leave their car behind.
const BUMP: f32 = 3.5;
const WRECK: f32 = 10.0;
/// The road lies this much above the ground.
const ROAD: f32 = 0.11;

/// How much traffic there is: 1 is normal, 0 is none.
#[derive(Resource, Clone, Copy, Debug)]
pub struct Traffic(pub f32);

impl Default for Traffic {
    fn default() -> Self {
        Self(1.0)
    }
}

/// The driver sounds the horn.
#[derive(Message, Serialize, Deserialize, Clone, Copy, Debug)]
pub struct Honk;

/// Another car's horn, for the ears.
#[derive(Message, Serialize, Deserialize, Clone, Copy, Debug)]
pub struct Horn {
    pub car: u8,
}

/// On the host, on a car with a stranger in it.
#[derive(Component, Debug)]
pub(crate) struct Civ {
    /// Towards +X.
    forwards: bool,
    pace: f32,
    /// 0 to 1. The bold ones flee, the others stop.
    mood: f32,
    /// Where on the road it is steered to, off its lane.
    line: f32,
    /// Seconds left of each.
    pull: f32,
    panic: f32,
    pass: f32,
    hoot: f32,
    /// Lets somebody by, and does not have to stop for that.
    polite: bool,
    /// Seconds spent behind something that does not move, or against it.
    waits: f32,
    stuck: f32,
    back: f32,
    tries: u8,
    knocks: Option<u8>,
    /// What the driver has decided: the speed, the place on the road, and to
    /// stand still on purpose.
    top: f32,
    aim: f32,
    hold: bool,
    think: f32,
    clock: f32,
}

impl Civ {
    fn new(forwards: bool, pace: f32, mood: f32) -> Self {
        Self {
            forwards,
            pace,
            mood,
            line: 0.0,
            pull: 0.0,
            panic: 0.0,
            pass: 0.0,
            hoot: 0.0,
            polite: false,
            waits: 0.0,
            stuck: 0.0,
            back: 0.0,
            tries: 0,
            knocks: None,
            top: pace,
            aim: 0.0,
            hold: false,
            think: mood * THINK,
            clock: 0.0,
        }
    }

    #[cfg(test)]
    pub(crate) fn set_mood(&mut self, mood: f32) {
        self.mood = mood;
    }

    fn way(&self) -> f32 {
        if self.forwards { 1.0 } else { -1.0 }
    }

    fn flees(&self) -> bool {
        self.panic > 0.0 && self.mood > 0.45
    }
}

/// This far before a checkpoint, people get in line, and drive slowly through
/// the last part.
const QUEUE: f32 = 160.0;
const CREEP: f32 = 45.0;
const CREEP_SPEED: f32 = 9.0;

/// Seconds between two decisions.
const THINK: f32 = 0.1;

pub fn plugin(app: &mut App) {
    app.add_client_message::<Honk>(Channel::Unordered)
        .add_server_message::<Horn>(Channel::Unordered)
        .init_resource::<Traffic>()
        .add_systems(
            Update,
            (come_in, let_go, hear, decide)
                .chain()
                .run_if(|net: Res<Net>| net.phase() == Phase::Hosting)
                .after(CarSystems),
        )
        .add_systems(
            FixedUpdate,
            (glide, steer)
                .run_if(|net: Res<Net>| net.phase() == Phase::Hosting)
                .before(MoveCars)
                .after(crate::ground::hold_cars),
        );
}

/// How fast a road can be driven from here on, for this much sideways push.
pub(crate) fn safe_speed(land: &Land, along: f64, forwards: bool, push: f32) -> f32 {
    let way = if forwards { 1.0 } else { -1.0 };
    let points: [Vec2; 12] = std::array::from_fn(|i| {
        let metres = way * (6.0 + i as f32 * 12.0);
        Vec2::new(metres, land.lane(along + f64::from(metres), forwards))
    });
    let safe = points.windows(3).enumerate().map(|(i, p)| {
        let bend = (p[1] - p[0]).angle_to(p[2] - p[1]).abs() / p[0].distance(p[1]);
        (push / bend.max(0.001) + 12.0 * (6.0 + i as f32 * 12.0)).sqrt()
    });
    safe.fold(f32::MAX, f32::min)
}

/// A new car now and then, out of sight, and several when a game starts or
/// somebody has gone far away at once.
fn come_in(
    mut commands: Commands,
    time: Res<Time>,
    busy: Res<Traffic>,
    around: Around,
    land: Res<Land>,
    origin: Res<Origin>,
    maps: Query<&Map>,
    cars: Query<(&Car, &Transform)>,
    mut before: Local<HashMap<usize, (f64, f32)>>,
    mut wait: Local<f32>,
    mut count: Local<i32>,
) {
    let dt = time.delta_secs();
    if busy.0 <= 0.0 || dt == 0.0 || !maps.single().is_ok_and(|m| m.0 == land.seed) {
        return;
    }
    let places = around.places();
    let players: Vec<f64> = places
        .iter()
        .filter(|p| !course::is_here(**p))
        .map(|p| origin.along(p.x))
        .collect();
    before.retain(|i, _| *i < players.len());
    *wait -= dt;
    let due = *wait <= 0.0;
    if due {
        *wait = NEXT;
    }
    let mut others: Vec<(f64, f32, bool)> = cars
        .iter()
        .filter(|c| !course::is_here(c.1.translation))
        .map(|(c, at)| (origin.along(at.translation.x), at.translation.z, c.stranger))
        .collect();
    let mut ids = fleet::free_ids(cars.iter().map(|c| c.0.id));
    for (i, here) in players.iter().enumerate() {
        let (old, speed) = before.get(&i).copied().unwrap_or((f64::MAX, 0.0));
        let at_once = (here - old).abs() > 200.0;
        let speed = if at_once {
            0.0
        } else {
            let now = (here - old) as f32 / dt;
            speed + (now - speed) * (1.0 - (-2.0 * dt).exp())
        };
        before.insert(i, (*here, speed));
        if !at_once && !due {
            continue;
        }
        let wanted = (ride::crowds(&land.mix(*here)) * busy.0).round() as usize;
        let near = |c: &&(f64, f32, bool)| c.2 && (c.0 - here).abs() < AROUND;
        let missing = wanted.saturating_sub(others.iter().filter(near).count());
        for n in 0..if at_once { missing } else { missing.min(1) } {
            *count += 1;
            let r = |salt: u32| random(*count, land.seed as i32, 300 + salt);
            let heading = if speed < -2.0 { -1.0 } else { 1.0 };
            let ahead = r(0) < if speed.abs() > 8.0 { 0.75 } else { 0.5 };
            let side: f64 = if ahead { heading } else { -heading };
            let far = if at_once {
                let step = (ENTER - ENTER_AT_ONCE) / missing as f64;
                ENTER_AT_ONCE + (n as f64 + f64::from(r(1))) * step
            } else {
                ENTER + 40.0 * f64::from(r(1))
            };
            let along = here + side * far;
            let look = ride::any_kind(&land.mix(along), r(2), r(3));
            let spec = ride::ride(look);
            let pace = spec.pace * (0.88 + 0.24 * r(4));
            // Whoever comes in must be on the way to the player, not gone
            // again at once. The slow ones ahead are there to be caught up with.
            let same_way = match () {
                _ if !ahead => pace > speed.abs() + 2.0,
                _ => pace < speed.abs() - 3.0 && r(5) < 0.45,
            };
            if !ahead && !same_way {
                continue;
            }
            let forwards = (heading > 0.0) == same_way;
            let z = land.lane(along, forwards);
            let clear = others
                .iter()
                .all(|o| (o.0 - along).abs() > 32.0 || (o.1 - z).abs() > 3.5);
            let hidden = players.iter().all(|p| {
                let least = if at_once { ENTER_AT_ONCE } else { ENTER };
                (p - along).abs() > least - 1.0
            });
            let (true, true, Some(id)) = (clear, hidden, ids.next()) else {
                continue;
            };
            let civ = Civ::new(forwards, pace, r(6));
            enter(&mut commands, &land, &origin, id, look, along, civ);
            others.push((along, z, true));
        }
    }
}

fn enter(
    commands: &mut Commands,
    land: &Land,
    origin: &Origin,
    id: u8,
    look: u8,
    along: f64,
    civ: Civ,
) -> Entity {
    let speed = civ.pace.min(safe_speed(land, along, civ.forwards, CALM));
    let (at, turn) = on_road(land, origin, along, civ.forwards, 0.0);
    let view = CarView {
        position: at,
        rotation: turn,
        velocity: turn * Vec3::NEG_Z * speed,
        ..default()
    };
    let car = fleet::put(commands, origin, id, look, true, view);
    commands.entity(car).insert((civ, AutoPilot::default()));
    car
}

/// Puts one there, for tests and pictures. On the host.
pub fn put_one(
    commands: &mut Commands,
    land: &Land,
    origin: &Origin,
    id: u8,
    look: u8,
    along: f64,
    forwards: bool,
) -> Entity {
    let civ = Civ::new(forwards, ride::ride(look).pace, 0.5);
    enter(commands, land, origin, id, look, along, civ)
}

/// Sideways push that nobody minds, in metres per second squared.
const CALM: f32 = 6.0;

/// Where a car stands on the road, and how it is turned.
fn on_road(land: &Land, origin: &Origin, along: f64, forwards: bool, line: f32) -> (Vec3, Quat) {
    let way = if forwards { 1.0 } else { -1.0 };
    let place = |metres: f32, aside: f32| {
        let there = along + f64::from(way * metres);
        let z = land.lane(there, forwards) + way * (line + aside);
        land.on_ground(there, z, origin)
    };
    let (front, back) = (place(1.6, 0.0), place(-1.6, 0.0));
    let (left, right) = (place(0.0, -0.9), place(0.0, 0.9));
    let ahead = (front - back).normalize();
    let up = (right - left).cross(ahead).normalize();
    let at = (front + back + left + right) / 4.0 + Vec3::Y * ROAD + up * RIDE_HEIGHT;
    // On a slope the middle of the car is not straight above its wheels.
    let at = at - ahead * ((at.x - origin.local(along)) / ahead.x);
    (at, Transform::default().looking_to(ahead, up).rotation)
}

/// A stranger's car that now belongs to somebody else.
fn let_go(mut commands: Commands, cars: Query<(Entity, &Car), With<Civ>>) {
    for (entity, car) in &cars {
        if !car.stranger {
            commands.entity(entity).remove::<(Civ, AutoPilot)>();
        }
    }
}

/// Horns, shots, bangs and bumps.
fn hear(
    mut honks: MessageReader<FromClient<Honk>>,
    mut noises: MessageReader<Noise>,
    senders: Senders,
    mut cars: Query<(&mut Car, &Transform, &Knocks, Option<&mut Civ>)>,
    mut horns: MessageWriter<ToClients<Horn>>,
) {
    let mut horn_of: Vec<Transform> = Vec::new();
    for honk in honks.read() {
        let by = senders.player(honk.client_id);
        let car = cars.iter().find(|c| by.is_some() && c.0.driver == by);
        if let Some((car, at, ..)) = car {
            horn_of.push(*at);
            horns.write(ToClients {
                targets: SendTargets::AllExcept(honk.client_id),
                message: Horn { car: car.id },
            });
        }
    }
    let noises: Vec<Noise> = noises.read().copied().collect();
    if horn_of.is_empty() && noises.is_empty() && cars.iter().all(|c| c.3.is_none()) {
        return;
    }
    for (mut car, at, knocks, civ) in &mut cars {
        let Some(mut civ) = civ else { continue };
        for from in &horn_of {
            let to = from.rotation.inverse() * (at.translation - from.translation);
            let same_way = at.forward().dot(*from.forward()) > 0.3;
            if (-HEED..4.0).contains(&to.z) && to.x.abs() < 8.0 && same_way {
                civ.pull = 4.0 + 1.5 * civ.mood;
                civ.polite = true;
            }
        }
        for noise in &noises {
            // Guards hear footsteps. People in cars only hear what is loud,
            // or what hits them.
            let reach = match noise.reach {
                ..7.0 => 0.0,
                7.0 => 6.0,
                ..40.0 => 0.0,
                loud => loud.min(SCARE),
            };
            if noise.at.distance(at.translation) < reach {
                civ.panic = civ.panic.max(6.0 + 4.0 * civ.mood);
            }
        }
        let last = civ.knocks.replace(knocks.count);
        if last.is_some_and(|last| last != knocks.count) && knocks.strength > BUMP {
            civ.panic = civ.panic.max(5.0 + 4.0 * civ.mood);
            if knocks.strength > WRECK && civ.mood < 0.6 {
                car.stranger = false;
            }
        }
    }
}

/// Something on the road, as others see it.
struct Thing {
    car: Option<Entity>,
    along: f64,
    z: f32,
    velocity: Vec3,
    half: Vec2,
}

/// What each driver does next.
fn decide(
    time: Res<Time>,
    around: Around,
    land: Res<Land>,
    origin: Res<Origin>,
    all: Query<(Entity, &Car, &Transform, &LinearVelocity)>,
    bases: Query<(&Base, &Site)>,
    mut civs: Query<(Entity, &Car, &Transform, &LinearVelocity, &mut Civ)>,
    mut horns: MessageWriter<ToClients<Horn>>,
) {
    let dt = time.delta_secs();
    if dt == 0.0 {
        return;
    }
    let mut things: Vec<Thing> = Vec::new();
    let mut seats: Vec<Vec3> = Vec::new();
    for (entity, car, at, velocity) in &all {
        if course::is_here(at.translation) {
            continue;
        }
        if car.driver.is_some() || car.gunner.is_some() {
            seats.push(at.translation);
        }
        things.push(Thing {
            car: Some(entity),
            along: origin.along(at.translation.x),
            z: at.translation.z,
            velocity: velocity.0,
            half: car.ride().half,
        });
    }
    // Players on foot. One in a car is close to it, or a little behind.
    for place in around.places() {
        let in_car = seats.iter().any(|s| s.distance(place) < 11.0);
        if !course::is_here(place) && !in_car {
            things.push(Thing {
                car: None,
                along: origin.along(place.x),
                z: place.z,
                velocity: Vec3::ZERO,
                half: Vec2::splat(0.4),
            });
        }
    }
    for (entity, car, at, velocity, mut civ) in &mut civs {
        let civ = &mut *civ;
        civ.think -= dt;
        if civ.think > 0.0 {
            continue;
        }
        civ.think += THINK;
        let passed = THINK.max(dt);
        civ.clock += passed;
        for left in [&mut civ.pull, &mut civ.panic, &mut civ.pass, &mut civ.hoot] {
            *left = (*left - passed).max(0.0);
        }
        let along = origin.along(at.translation.x);
        let speed = velocity.length();
        // Metres from the nose to the barrier ahead, and whether it is shut.
        let bar = bases.iter().find_map(|(base, site)| {
            if site.kind != BaseKind::Checkpoint {
                return None;
            }
            let (far, i) = checkpoint::to_barrier(site, at.translation, civ.forwards);
            let shut = !base.is_smashed(i as u8) && !base.is_lifted(i as u8);
            (-15.0..QUEUE)
                .contains(&far)
                .then_some((far - car.ride().half.y, shut))
        });
        let hoots = think(
            civ,
            car.ride(),
            &land,
            entity,
            along,
            at,
            speed,
            &things,
            bar,
        );
        if hoots && civ.hoot == 0.0 {
            civ.hoot = 2.5 + 3.0 * civ.mood;
            horns.write(ToClients {
                targets: SendTargets::All,
                message: Horn { car: car.id },
            });
        }
    }
}

/// Sets the speed and the place on the road to aim for. Gives whether the
/// driver uses the horn.
fn think(
    civ: &mut Civ,
    ride: &Ride,
    land: &Land,
    me: Entity,
    along: f64,
    at: &Transform,
    speed: f32,
    things: &[Thing],
    bar: Option<(f32, bool)>,
) -> bool {
    // Nobody lets others by or overtakes in line for a checkpoint.
    if bar.is_some() {
        (civ.pull, civ.pass) = (0.0, 0.0);
    }
    let way = civ.way();
    let lane = |along: f64| land.lane(along, civ.forwards);
    let off = way * (at.translation.z - lane(along));
    let halves = land.highway_splits(along + f64::from(way * 8.0));
    let keep = if halves { ON_HALF } else { 0.0 };
    let other_side = if halves { PASS_ON_HALF } else { PASS };
    let push = CALM * if civ.flees() { 1.6 } else { 1.0 };
    let bend = safe_speed(land, along, civ.forwards, push);

    let mut hoots = false;
    let mut top = civ.pace.min(bend);
    let mut line = if civ.pass > 0.0 { other_side } else { keep };
    if civ.flees() {
        top = (civ.pace * 1.6).min(ride.top_speed * 0.95).min(bend);
        line += (civ.clock * 3.0 + civ.mood * 9.0).sin() * 0.9;
        hoots = true;
    } else if civ.panic > 0.0 {
        if bar.is_none() {
            civ.pull = civ.pull.max(0.5);
        }
        civ.polite = false;
        hoots = civ.panic > 5.0;
    }
    if civ.pull > 0.0 && !civ.flees() {
        line = VERGE;
        civ.pass = 0.0;
        let there = off > VERGE - 1.3;
        top = top.min(match (civ.polite, there) {
            (true, _) => 7.0,
            (false, true) => 0.0,
            (false, false) => 6.0,
        });
    } else {
        civ.polite = false;
    }

    civ.hold = false;
    let mut patient = true;
    let ahead_of = |t: &Thing| (t.along - along) as f32 * way;
    let off_of = |t: &Thing| way * (t.z - lane(t.along));
    let tangent = at.forward().with_y(0.0).normalize_or(Vec3::X * way);
    let speed_of = |t: &Thing| t.velocity.dot(tangent);
    let (mut from, mut to) = (off.min(line), off.max(line));
    for thing in things {
        if thing.car == Some(me) {
            continue;
        }
        let f = ahead_of(thing);
        let gap = f - ride.half.y - thing.half.y;
        if f < 1.0 || gap > 170.0 {
            continue;
        }
        let theirs = speed_of(thing);
        let oncoming = theirs < -4.0;
        let look = match oncoming {
            true => 14.0 + 1.8 * (speed - theirs),
            false => 9.0 + 1.6 * speed,
        };
        if gap > look {
            continue;
        }
        let room = ride.half.x + thing.half.x + 0.35;
        let where_to = off_of(thing);
        if where_to < from - room || where_to > to + room {
            continue;
        }
        if oncoming {
            hoots = true;
            top = top.min(bend * 0.55).min(speed * 0.8);
            // Back behind the one being overtaken, or off the road.
            line = if std::mem::take(&mut civ.pass) > 0.0 {
                keep
            } else if where_to > off + 1.5 {
                // They are on the verge themselves.
                keep - 1.5
            } else {
                VERGE
            };
            (from, to) = (off.min(line), off.max(line));
            continue;
        }
        // Fast enough to stay this far behind.
        let limit = (theirs + (gap - 3.0) * 0.55).max(0.0);
        top = top.min(limit);
        let on_foot = thing.car.is_none();
        if theirs < 1.0 && gap < 7.0 {
            civ.hold = true;
            patient = bar.is_some();
        }
        let slow = theirs < civ.pace - 3.0;
        if bar.is_none() && slow && !on_foot && civ.pass == 0.0 && civ.pull == 0.0 && gap < 32.0 {
            let clear = things.iter().all(|o| {
                let (f, theirs) = (ahead_of(o), speed_of(o));
                let beside = (off_of(o) - other_side).abs() < 3.0;
                let far = 45.0 + 7.0 * (speed.max(8.0) - theirs).max(0.0);
                o.car == Some(me) || !beside || !(-25.0..far).contains(&f)
            });
            // Not around a bend.
            if clear && bend > 17.0 {
                civ.pass = 3.0;
            }
        }
    }
    if let Some((far, shut)) = bar {
        if far < CREEP {
            top = top.min(CREEP_SPEED);
        }
        let left = far - checkpoint::STOP;
        // Too late for whoever is already under it.
        if shut && far > -1.0 {
            top = top.min((5.0 * left.max(0.0)).sqrt());
            if left < 1.0 {
                top = 0.0;
                civ.hold = true;
            }
        }
    }
    // Stay out there until past them.
    if civ.pass > 0.0 {
        let beside = |t: &Thing| {
            let f = ahead_of(t);
            let long = ride.half.y + t.half.y;
            let there = (off_of(t) - keep).abs() < 3.0 && speed_of(t) > -4.0;
            t.car != Some(me) && there && (-long - 5.0..long + 20.0).contains(&f)
        };
        if things.iter().any(beside) {
            civ.pass = civ.pass.max(0.5);
        }
    }
    civ.waits = if patient { 0.0 } else { civ.waits + THINK };
    hoots |= civ.waits > 2.0;
    civ.top = top;
    civ.aim = line;
    hoots
}

impl Civ {
    /// Moves over to where the driver wants to be.
    fn change_lane(&mut self, dt: f32) {
        let hurry = self.panic > 0.0 || (self.aim == VERGE && self.pull == 0.0);
        let most = if hurry { DODGE } else { CHANGE } * dt;
        self.line += (self.aim - self.line).clamp(-most, most);
    }
}

/// Where there is no solid ground: along the road, without physics.
fn glide(
    time: Res<Time<Fixed>>,
    land: Res<Land>,
    origin: Res<Origin>,
    mut cars: Query<
        (
            &mut Position,
            &mut Rotation,
            &mut LinearVelocity,
            &mut AngularVelocity,
            &mut Wheels,
            &mut Civ,
        ),
        With<RigidBodyDisabled>,
    >,
) {
    let dt = time.delta_secs();
    for (mut at, mut turn, mut velocity, mut spin, mut wheels, mut civ) in &mut cars {
        let speed = velocity.length();
        let speed = speed + (civ.top - speed).clamp(-7.0 * dt, 3.0 * dt);
        civ.change_lane(dt);
        let ahead = turn.0 * Vec3::NEG_Z;
        // Along the road, not along X.
        let flat = (ahead.x * civ.way()).max(0.3);
        let along = origin.along(at.0.x) + f64::from(civ.way() * flat * speed * dt);
        let (place, way) = on_road(&land, &origin, along, civ.forwards, civ.line);
        at.0 = place;
        turn.0 = turn.0.slerp(way, 1.0 - (-8.0 * dt).exp());
        velocity.0 = way * Vec3::NEG_Z * speed;
        spin.0 = Vec3::ZERO;
        wheels.speed = speed;
        wheels.steer = 0.0;
        wheels.slip = 0.0;
    }
}

/// On solid ground: with the wheel and the pedals.
fn steer(
    time: Res<Time<Fixed>>,
    land: Res<Land>,
    origin: Res<Origin>,
    mut cars: Query<
        (
            &mut Car,
            &Position,
            &Rotation,
            &LinearVelocity,
            &mut Civ,
            &mut AutoPilot,
        ),
        Without<RigidBodyDisabled>,
    >,
) {
    let dt = time.delta_secs();
    for (mut car, at, turn, velocity, mut civ, mut pilot) in &mut cars {
        let civ = &mut *civ;
        let ride = car.ride();
        let at = Transform::from_translation(at.0).with_rotation(turn.0);
        let speed = velocity.dot(*at.forward());
        let along = origin.along(at.translation.x);
        let way = civ.way();
        let off = way * (at.translation.z - land.lane(along, civ.forwards));
        // After a crash, back from where it ended up.
        if (civ.line - off).abs() > 4.0 {
            civ.line = off;
        }
        civ.change_lane(dt);
        if civ.back > 0.0 {
            civ.back -= dt;
            pilot.0 = Pedals {
                brake: 0.7,
                steer: if off > 0.0 { 0.8 } else { -0.8 },
                ..default()
            };
            continue;
        }
        let far = 5.0 + ride.half.y + speed.max(0.0) * 0.5;
        let there = along + f64::from(way * far);
        let goal = Vec3::new(
            origin.local(there),
            at.translation.y,
            land.lane(there, civ.forwards) + way * civ.line,
        );
        let wheel = autopilot::drive_to(&at, velocity.0, goal, civ.top);
        // It turns more gently than somebody in a hurry would.
        let to = at.rotation.inverse() * (goal - at.translation);
        let top = if to.x.atan2(-to.z).abs() > 0.7 {
            civ.top.min(5.0)
        } else {
            civ.top
        };
        pilot.0 = Pedals {
            gas: if speed < top {
                ((top - speed) * 0.5).clamp(0.0, 1.0)
            } else {
                0.0
            },
            brake: if speed > 1.2 && speed > top + 0.4 {
                ((speed - top) * 0.16).clamp(0.05, 1.0)
            } else {
                0.0
            },
            steer: wheel.steer,
            ..default()
        };
        // Against a rock or a fence: back a little, and after a few tries on foot.
        let trying = top > 2.0 && speed.abs() < 0.7 && !civ.hold;
        civ.stuck = if trying { civ.stuck + dt } else { 0.0 };
        if speed > 5.0 {
            civ.tries = 0;
        }
        if civ.stuck > 2.0 {
            (civ.stuck, civ.back) = (0.0, 1.3);
            civ.tries += 1;
            if civ.tries > 3 {
                car.stranger = false;
            }
        }
    }
}
