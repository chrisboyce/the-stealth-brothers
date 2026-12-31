//! `tsb --bot host|join`: a player with no screen, for trying out multiplayer
//! with one Deck. It logs what it sees. Its keys come from the folder in
//! `TSB_HOME`.
//!
//! What it does in a game:
//! - nothing said: walks in circles;
//! - `--drive`: waits at the wheel of the green car until someone is at its
//!   gun, then drives round the track at full speed;
//! - `--road`: the same on the highway, on and on;
//! - `--cover`: lies on the ridge at the closest fuel depot, and shoots every guard that
//!   knows somebody is there, and those near its friend;
//! - `--gun`: gets on the gun of a car that someone drives, and shoots targets;
//! - `--ram`: takes a free car and runs into the car someone else drives.
//!
//! Options: `--relay-only`, `--same-network` to do without the internet,
//! `--delay MS` to hold back what it says about its car, as a slow connection
//! would, and `--protocol N` to pretend to be another version.

use bevy::app::ScheduleRunnerPlugin;
use bevy::log::LogPlugin;
use bevy::prelude::*;
use std::time::Duration;
use tsb_net::{
    LocalPlayer, MyView, Net, NetCommand, NetPlugin, Options, Origin, PeerStatus, Phase, Player,
    Reach, Shown, View, WorldTime, route,
};
use tsb_sim::base::{Base, BaseKind, Site};
use tsb_sim::car::{Pedals, RIDE_HEIGHT};
use tsb_sim::depot;
use tsb_sim::fight::{Arms, Gun, Life};
use tsb_sim::guards::{Guard, Mood};
use tsb_sim::range::{Aim, BOARD, Struck, TargetPlaces, Trigger};
use tsb_sim::traffic::Honk;
use tsb_sim::{
    Car, DriverInput, Land, MySeat, Seat, SeatRequest, SendDelay, SimPlugin, Targets, autopilot,
    fleet,
};

#[derive(Resource, Clone, Copy, PartialEq)]
enum Job {
    Host,
    Join,
}

#[derive(Resource, Clone, Copy, Debug, PartialEq)]
enum Habit {
    Walk,
    Drive,
    Race,
    Road,
    Gun,
    Ram,
    Cover,
}

const USAGE: &str = "usage: tsb --bot host|join [--drive|--race|--road|--gun|--ram|--cover] [--delay MS] \
     [--relay-only|--same-network] [--protocol N]";

pub fn run(args: &[String]) -> Result<AppExit, String> {
    let job = match args.first().map(String::as_str) {
        Some("host") => Job::Host,
        Some("join") => Job::Join,
        _ => return Err(USAGE.into()),
    };
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let number = |flag: &str| match args.iter().position(|a| a == flag) {
        None => Ok(None),
        Some(i) => args
            .get(i + 1)
            .and_then(|v| v.parse::<u32>().ok())
            .map(Some)
            .ok_or(format!("{flag} needs a number")),
    };
    let habit = match () {
        _ if has("--drive") => Habit::Drive,
        _ if has("--race") => Habit::Race,
        _ if has("--road") => Habit::Road,
        _ if has("--gun") => Habit::Gun,
        _ if has("--ram") => Habit::Ram,
        _ if has("--cover") => Habit::Cover,
        _ => Habit::Walk,
    };
    let home = tsb_launcher::Install::from_env().ok_or("set TSB_HOME to a folder with keys")?;
    let identity = tsb_net::Identity::load(&home.home)?.ok_or("no keys in TSB_HOME")?;
    let mut options = Options::new(Some(identity));
    options.reach = if has("--same-network") {
        Reach::SameNetwork
    } else {
        Reach::Internet {
            relay_only: has("--relay-only"),
        }
    };
    if let Some(protocol) = number("--protocol")? {
        options.protocol = protocol;
    }
    let delay = number("--delay")?.unwrap_or(0);
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(16))),
        LogPlugin {
            filter: crate::LOG_FILTER.into(),
            ..default()
        },
    ));
    tsb_sim::add_headless_basics(&mut app);
    app.add_plugins((NetPlugin(options), SimPlugin))
        .insert_resource(job)
        .insert_resource(habit)
        .insert_resource(SendDelay {
            base: Duration::from_millis(delay.into()),
            jitter: Duration::from_millis(u64::from(delay) / 5),
        })
        .add_systems(
            Update,
            (
                work,
                (walk, take_seat, drive, shoot, cover)
                    .chain()
                    .after(fleet::CarSystems)
                    .before(tsb_sim::range::ShotSystems),
                report,
            ),
        );
    Ok(app.run())
}

fn work(job: Res<Job>, net: Res<Net>, mut requests: MessageWriter<NetCommand>) {
    if net.phase() != Phase::Menu {
        return;
    }
    if *job == Job::Host {
        requests.write(NetCommand::Host);
    } else if let Some((peer, ..)) = net.peers().find(|p| p.2 == PeerStatus::CanJoin) {
        requests.write(NetCommand::Join(peer));
    }
}

fn walk(
    time: Res<Time<Real>>,
    habit: Res<Habit>,
    seat: Res<MySeat>,
    land: Res<Land>,
    origin: Res<Origin>,
    mut view: ResMut<MyView>,
) {
    const RADIUS: f32 = 2.0;
    const SPEED: f32 = 2.0;
    if seat.0.is_some() || *habit == Habit::Cover {
        return;
    }
    if *habit == Habit::Road {
        view.0.position = land.start(1, &origin) + Vec3::Y * crate::player::EYE_HEIGHT;
        return;
    }
    let angle = time.elapsed_secs() * SPEED / RADIUS;
    let out = Vec3::new(angle.cos(), 0.0, -angle.sin());
    view.0 = View {
        position: out * RADIUS + Vec3::new(origin.local(9.0), crate::player::EYE_HEIGHT, 9.0),
        yaw: angle,
        pitch: 0.0,
    };
}

fn take_seat(
    time: Res<Time<Real>>,
    net: Res<Net>,
    habit: Res<Habit>,
    seat: Res<MySeat>,
    me: Query<&Player, With<LocalPlayer>>,
    cars: Query<&Car>,
    mut next: Local<f32>,
    mut requests: MessageWriter<SeatRequest>,
) {
    let Ok(me) = me.single() else { return };
    if !net.phase().in_game() || time.elapsed_secs() < *next {
        return;
    }
    // Ask, then wait for the answer.
    *next = time.elapsed_secs() + 1.0;
    let take = |car: &Car, seat| SeatRequest::Take { car: car.id, seat };
    let wish = match (*habit, seat.0) {
        (Habit::Drive | Habit::Race, None) => cars
            .iter()
            .find(|c| c.id == 0 && c.driver.is_none())
            .map(|c| take(c, Seat::Driver)),
        (Habit::Road, None) => cars
            .iter()
            .find(|c| c.id > 1 && c.look == 0 && c.driver.is_none())
            .map(|c| take(c, Seat::Driver)),
        (Habit::Ram, None) => cars
            .iter()
            .filter(|c| c.driver.is_none() && c.gunner.is_none())
            .max_by_key(|c| c.id)
            .map(|c| take(c, Seat::Driver)),
        (Habit::Gun, None) => cars
            .iter()
            .find(|c| c.driver.is_some_and(|d| d != me.id) && c.gunner.is_none())
            .map(|c| take(c, Seat::Gunner)),
        // Left alone in the car.
        (Habit::Gun, Some((_, car, _))) if car.driver.is_none() => Some(SeatRequest::Leave),
        _ => None,
    };
    if let Some(wish) = wish {
        requests.write(wish);
    }
}

fn drive(
    time: Res<Time<Real>>,
    habit: Res<Habit>,
    seat: Res<MySeat>,
    land: Res<Land>,
    origin: Res<Origin>,
    cars: Query<(Entity, &Car, &Transform, &avian3d::prelude::LinearVelocity)>,
    mut back_off: Local<f32>,
    mut honked: Local<f32>,
    mut honks: MessageWriter<Honk>,
    mut input: ResMut<DriverInput>,
) {
    input.0 = Pedals::default();
    let Some((me, car, at, velocity)) = seat.drives().and_then(|c| cars.get(c).ok()) else {
        return;
    };
    match *habit {
        Habit::Drive if car.gunner.is_some() => {
            input.0 = autopilot::follow_track(at, velocity.0);
        }
        Habit::Race if car.gunner.is_some() => {
            input.0 = autopilot::race_track(at, velocity.0);
        }
        Habit::Road if car.gunner.is_some() => {
            input.0 = autopilot::follow_highway(&land, &origin, at, velocity.0, true, 45.0);
            // It does not overtake, but everybody makes way.
            if time.elapsed_secs() > *honked {
                *honked = time.elapsed_secs() + 0.8;
                honks.write(Honk);
            }
        }
        Habit::Ram => {
            let Some((_, _, other, speed)) =
                cars.iter().find(|c| c.0 != me && c.1.driver.is_some())
            else {
                return;
            };
            let now = time.elapsed_secs();
            let gap = other.translation - at.translation;
            if gap.length() < 5.0 && now > *back_off {
                *back_off = now + 4.0;
            }
            if now < *back_off {
                // Reverse a moment, then turn away.
                if now < *back_off - 2.5 {
                    input.0.brake = 0.8;
                } else {
                    let away = at.translation - gap;
                    input.0 = autopilot::drive_to(at, velocity.0, away, 9.0);
                }
            } else {
                let meet = other.translation + speed.0 * (gap.length() / 18.0).min(1.5);
                input.0 = autopilot::drive_to(at, velocity.0, meet, 14.0);
            }
        }
        _ => {}
    }
}

fn shoot(
    time: Res<Time>,
    seat: Res<MySeat>,
    places: Res<TargetPlaces>,
    down: Query<&Targets>,
    aim: Aim,
    cars: Query<&Transform, With<Car>>,
    mut view: ResMut<MyView>,
    mut trigger: ResMut<Trigger>,
) {
    trigger.0 = false;
    let Some((entity, _, sitting)) = seat.0 else {
        return;
    };
    let Ok(car) = cars.get(entity) else { return };
    let up = if sitting == Seat::Gunner { 2.4 } else { 1.7 };
    let from = *car * Vec3::new(0.0, up - RIDE_HEIGHT, 0.0);
    view.0.position = from;
    if sitting == Seat::Driver {
        let (yaw, pitch, _) = car.rotation.to_euler(EulerRot::YXZ);
        (view.0.yaw, view.0.pitch) = (yaw, pitch);
        return;
    }
    let down = down.single().copied().unwrap_or_default();
    let goal = places
        .0
        .iter()
        .enumerate()
        .filter(|(i, _)| !down.is_down(*i))
        .map(|(_, place)| *place * BOARD)
        .min_by(|a, b| a.distance(from).total_cmp(&b.distance(from)));
    let Some(goal) = goal.filter(|g| g.distance(from) < 80.0) else {
        return;
    };
    let wanted = Transform::from_translation(from)
        .looking_at(goal, Vec3::Y)
        .rotation;
    let now = Quat::from_euler(EulerRot::YXZ, view.0.yaw, view.0.pitch, 0.0);
    // Turns like a person with a stick.
    let turned = now.rotate_towards(wanted, 2.6 * time.delta_secs());
    let (yaw, pitch, _) = turned.to_euler(EulerRot::YXZ);
    (view.0.yaw, view.0.pitch) = (yaw, pitch);
    let towards = Dir3::new(turned * Vec3::NEG_Z).unwrap_or(Dir3::NEG_Z);
    trigger.0 = aim.trace(from, towards, Some(entity)).1.is_some();
}

/// Lies on the ridge with the rifle.
fn cover(
    time: Res<Time>,
    habit: Res<Habit>,
    aim: Aim,
    guards: Query<(&Guard, &Transform)>,
    others: Query<&Shown>,
    sites: Query<&Site>,
    land: Res<Land>,
    origin: Res<Origin>,
    mut arms: ResMut<Arms>,
    mut view: ResMut<MyView>,
    mut trigger: ResMut<Trigger>,
    mut steady: Local<f32>,
) {
    if *habit != Habit::Cover {
        return;
    }
    if arms.held != Gun::Rifle {
        arms.swap();
    }
    trigger.0 = false;
    let friend = |at: Vec3| {
        others
            .iter()
            .map(|s| s.0.position.distance(at))
            .fold(f32::MAX, f32::min)
    };
    let site = sites
        .iter()
        .copied()
        .filter(|s| s.kind == BaseKind::Depot)
        .min_by(|a, b| {
            friend(a.on_ground(depot::GULLY[0])).total_cmp(&friend(b.on_ground(depot::GULLY[0])))
        })
        .or_else(|| land.site(land.next_depot(0), &origin));
    let Some(site) = site else { return };
    let from = site.on_ground(depot::OVERWATCH) + Vec3::Y * 1.1;
    view.0.position = from;
    let look = |to: Vec3| {
        Transform::from_translation(from)
            .looking_at(to, Vec3::Y)
            .rotation
    };
    let goal = guards
        .iter()
        .filter(|(g, at)| match g.mood {
            Mood::Dead | Mood::Riding => false,
            Mood::Calm => friend(at.translation) < 14.0,
            _ => true,
        })
        .map(|(_, at)| at.translation + Vec3::Y * 1.2)
        .filter(|to| {
            let towards = Dir3::new(*to - from).unwrap_or(Dir3::NEG_Z);
            matches!(aim.trace(from, towards, None).1, Some(Struck::Guard { .. }))
        })
        .min_by(|a, b| friend(*a).total_cmp(&friend(*b)));
    let Some(goal) = goal else {
        *steady = 0.0;
        return;
    };
    let now = Quat::from_euler(EulerRot::YXZ, view.0.yaw, view.0.pitch, 0.0);
    let turned = now.rotate_towards(look(goal), 0.6 * time.delta_secs());
    let (yaw, pitch, _) = turned.to_euler(EulerRot::YXZ);
    (view.0.yaw, view.0.pitch) = (yaw, pitch);
    // Takes aim for a moment, as a person would.
    *steady = if turned.angle_between(look(goal)) < 0.004 {
        *steady + time.delta_secs()
    } else {
        0.0
    };
    trigger.0 = *steady > 0.5;
}

fn report(
    time: Res<Time<Real>>,
    net: Res<Net>,
    world: Res<WorldTime>,
    others: Query<&Shown>,
    seat: Res<MySeat>,
    cars: Query<(&Car, &Transform, &avian3d::prelude::LinearVelocity)>,
    targets: Query<&Targets>,
    bases: Query<&Base>,
    guards: Query<&Guard>,
    lives: Query<(&Player, &Life)>,
    mut next: Local<f32>,
    mut before: Local<Option<Vec<PeerStatus>>>,
    mut sat: Local<Option<Seat>>,
) {
    let statuses: Vec<_> = net.peers().map(|p| p.2).collect();
    if before.as_ref() != Some(&statuses) {
        for (_, name, status) in net.peers() {
            info!("bot: {name} is {status:?}");
        }
        *before = Some(statuses);
    }
    let sitting = seat.0.map(|s| s.2);
    if std::mem::replace(&mut *sat, sitting) != sitting {
        info!("bot: my seat: {sitting:?}");
    }
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 5.0;
    for link in &net.links {
        info!(
            "bot: {} ping {:.0} ms, loss {:.1}%, {:.1} kB/s in {:.0} packets, {}; game clock {:.0} s; sees {:.1?}",
            link.name,
            link.ping_ms,
            link.loss_percent,
            link.sent_kb,
            link.sent_packets,
            route(link.relayed),
            world.0,
            others.iter().map(|s| s.0.position).collect::<Vec<_>>(),
        );
    }
    for base in &bases {
        let guards = || guards.iter().filter(|g| g.base() == base.slot);
        let up = guards().filter(|g| g.mood != Mood::Dead).count();
        let lives: Vec<_> = lives
            .iter()
            .map(|l| (l.0.id, l.1.points, l.1.down))
            .collect();
        info!(
            "bot: {up} of {} guards up; {base:?}; players {lives:?}",
            guards().count()
        );
    }
    for (car, at, velocity) in &cars {
        if car.driver.is_some() || car.gunner.is_some() {
            info!(
                "bot: car {} (driver {:?}, gunner {:?}) at {:.1} doing {:.0} m/s; {} targets down",
                car.id,
                car.driver,
                car.gunner,
                at.translation,
                velocity.length(),
                targets.iter().map(|t| t.0.count_ones()).sum::<u32>(),
            );
        }
    }
}
