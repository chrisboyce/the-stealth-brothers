//! Engine, tyres, wind, shots and crashes. All made up in memory, so there are
//! no sound files.

use crate::cars::{Impact, Shot};
use crate::smash::Smash;
use bevy::audio::{AudioSource, PlaybackMode, Volume};
use bevy::prelude::*;
use std::f32::consts::TAU;
use tsb_net::Net;
use tsb_sim::base::{Alarm, Base, Site};
use tsb_sim::fight::{Boom, Gun, Slash};
use tsb_sim::fleet::Effort;
use tsb_sim::guards::{Guard, Shout};
use tsb_sim::traffic::{Honk, Horn};
use tsb_sim::{Car, MySeat, SeatRequest, Wheels, course};

const SAMPLE_RATE: u32 = 44_100;
/// Speeds at which the engine changes up.
const GEARS: [f32; 5] = [0.0, 8.0, 15.0, 22.5, 34.0];

/// Loops quieter than this rest.
const SILENT: f32 = 0.003;

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, make_sounds).add_systems(
        Update,
        (
            start_engines,
            run_engines,
            one_offs,
            horns,
            fight_sounds,
            ring,
        ),
    );
}

#[derive(Resource)]
struct Sounds {
    engine: Handle<AudioSource>,
    skid: Handle<AudioSource>,
    shot: Handle<AudioSource>,
    crash: Handle<AudioSource>,
    crunch: Handle<AudioSource>,
    click: Handle<AudioSource>,
    quiet_shot: Handle<AudioSource>,
    boom: Handle<AudioSource>,
    shout: Handle<AudioSource>,
    swish: Handle<AudioSource>,
    horn: Handle<AudioSource>,
}

#[derive(Component)]
struct Siren;

/// Seconds the alarm rings.
const RINGS: f32 = 24.0;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Engine,
    Skid,
}

/// A loop that belongs to a car.
#[derive(Component)]
struct CarLoop {
    car: Entity,
    kind: Kind,
    volume: f32,
    /// Turns of the engine, 0 to 1.
    revs: f32,
}

#[derive(Component)]
struct Wind;

fn noise(i: u32) -> f32 {
    course::random(i as i32, 0, 4242) * 2.0 - 1.0
}

fn make_sounds(mut commands: Commands, mut sources: ResMut<Assets<AudioSource>>) {
    let mut add = |seconds: f32, f: &mut dyn FnMut(u32, f32) -> f32| {
        let n = (SAMPLE_RATE as f32 * seconds) as u32;
        let samples: Vec<f32> = (0..n)
            .map(|i| f(i, i as f32 / SAMPLE_RATE as f32))
            .collect();
        sources.add(AudioSource {
            bytes: wav(&samples).into(),
        })
    };
    // Whole numbers of waves in a second, so that the loops have no seam.
    let engine = add(1.0, &mut |i, t| {
        let wave = |f: f32| (t * f * TAU).sin();
        let beat = 0.75 + 0.25 * wave(28.0);
        let growl = wave(56.0)
            + 0.7 * wave(84.0)
            + 0.55 * wave(112.0)
            + 0.35 * wave(168.0)
            + 0.22 * wave(224.0)
            + 0.14 * wave(336.0);
        (growl * beat * 0.3 + noise(i) * 0.03).tanh() * 0.8
    });
    let mut low = 0.0;
    let mut slow = 0.0;
    let skid = add(1.0, &mut |i, t| {
        low += (noise(i) - low) * 0.35;
        slow += (low - slow) * 0.05;
        (low - slow) * (0.7 + 0.3 * (t * 21.0 * TAU).sin()) * 0.7
    });
    let mut soft = 0.0;
    let wind = add(3.0, &mut |i, t| {
        soft += (noise(i) - soft) * 0.045;
        soft * (1.0 + 0.3 * (t / 3.0 * TAU).sin()) * 1.6
    });
    let mut body = 0.0;
    let shot = add(0.22, &mut |i, t| {
        body += (noise(i) - body) * 0.4;
        let thump = (TAU * (150.0 * t - 220.0 * t * t)).sin() * (-t * 26.0).exp();
        (body * (-t * 34.0).exp() * 1.1 + thump * 0.7).tanh() * 0.8
    });
    let mut dull = 0.0;
    let crash = add(0.5, &mut |i, t| {
        dull += (noise(i) - dull) * 0.16;
        let thump = (TAU * (70.0 * t - 40.0 * t * t)).sin() * (-t * 11.0).exp();
        (dull * (-t * 13.0).exp() * 1.8 + thump).tanh() * 0.9
    });
    // Wood and straw that break: a few snaps close together.
    let mut dry = 0.0;
    let crunch = add(0.3, &mut |i, t| {
        dry += (noise(i) - dry) * 0.55;
        let snaps: f32 = [0.0, 0.035, 0.08, 0.15]
            .into_iter()
            .filter(|s| t >= *s)
            .map(|s| (-(t - s) * 60.0).exp() * (1.0 - s * 4.0))
            .sum();
        (dry * snaps * 1.3).tanh() * 0.8
    });
    let click = add(0.09, &mut |i, t| {
        (noise(i) * 0.25 + (t * 320.0 * TAU).sin()) * (-t * 55.0).exp() * 0.6
    });
    let mut puff = 0.0;
    let quiet_shot = add(0.2, &mut |i, t| {
        puff += (noise(i) - puff) * 0.22;
        let clack = (t * 900.0 * TAU).sin() * (-(t - 0.07).abs() * 160.0).exp() * 0.18;
        (puff * (-t * 30.0).exp() * 1.7 + clack).tanh() * 0.7
    });
    let mut rumble = 0.0;
    let boom = add(2.2, &mut |i, t| {
        rumble += (noise(i) - rumble) * (0.02 + 0.3 * (-t * 5.0).exp());
        let thump = (TAU * (48.0 * t - 9.0 * t * t)).sin() * (-t * 2.6).exp();
        (rumble * (-t * 1.9).exp() * 3.2 + thump).tanh() * 0.95
    });
    // Somebody calls: a buzz through a mouth that opens.
    let shout = add(0.42, &mut |_, t| {
        let pitch = 210.0 - 90.0 * (t - 0.12).max(0.0);
        let buzz: f32 = (1..14)
            .map(|k| {
                let f = pitch * k as f32;
                let mouth = (-((f - 650.0 - 700.0 * t) / 420.0).powi(2)).exp();
                (t * f * TAU).sin() * (mouth + 0.08)
            })
            .sum();
        let shape = (t * 30.0).min(1.0) * ((0.42 - t) * 9.0).clamp(0.0, 1.0);
        (buzz * shape * 0.7).tanh() * 0.8
    });
    let mut air = 0.0;
    let swish = add(0.22, &mut |i, t| {
        let open = (t / 0.22 * std::f32::consts::PI).sin();
        air += (noise(i) - air) * (0.1 + 0.4 * open);
        air * open * 0.5
    });
    // Two notes that do not quite get along.
    let horn = add(0.5, &mut |_, t| {
        let note = |f: f32| {
            let wave = |k: f32| (t * f * k * TAU).sin() / k;
            wave(1.0) + wave(2.0) + 0.8 * wave(3.0) + 0.7 * wave(5.0)
        };
        let shape = (t * 60.0).min(1.0) * ((0.5 - t) * 14.0).clamp(0.0, 1.0);
        ((note(392.0) + note(494.0)) * 0.6).tanh() * shape * 0.5
    });
    let siren = add(2.0, &mut |_, t| {
        // Up and down once, ending on the wave it began with.
        let turn = t * 620.0 - (t * 0.5 * TAU).cos() * 190.0 / (0.5 * TAU);
        let wave = (turn * TAU).sin();
        (wave * 2.2).tanh() * 0.6
    });
    commands.spawn((
        Siren,
        AudioPlayer(siren),
        PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0)),
    ));
    commands.spawn((
        Wind,
        AudioPlayer(wind),
        PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0)),
    ));
    commands.insert_resource(Sounds {
        engine,
        skid,
        shot,
        crash,
        crunch,
        click,
        quiet_shot,
        boom,
        shout,
        swish,
        horn,
    });
}

fn start_engines(
    mut commands: Commands,
    sounds: Res<Sounds>,
    new: Query<Entity, Added<Wheels>>,
    loops: Query<(Entity, &CarLoop)>,
    cars: Query<(), With<Car>>,
) {
    for car in &new {
        for kind in [Kind::Engine, Kind::Skid] {
            let source = match kind {
                Kind::Engine => &sounds.engine,
                Kind::Skid => &sounds.skid,
            };
            commands.spawn((
                CarLoop {
                    car,
                    kind,
                    volume: 0.0,
                    revs: 0.0,
                },
                AudioPlayer(source.clone()),
                PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0)),
            ));
        }
    }
    for (entity, l) in &loops {
        if !cars.contains(l.car) {
            commands.entity(entity).despawn();
        }
    }
}

/// Quieter with distance.
fn near(at: Vec3, ear: Vec3) -> f32 {
    1.0 / (1.0 + (at.distance(ear) / 9.0).powi(2))
}

/// How fast the engine turns, 0 to 1, at a speed and with some gas.
fn revs(speed: f32, gas: f32) -> f32 {
    let speed = speed.abs();
    let gear = GEARS.windows(2).position(|g| speed < g[1]).unwrap_or(3);
    let through = (speed - GEARS[gear]) / (GEARS[gear + 1] - GEARS[gear]);
    let from = if gear == 0 { 0.0 } else { 0.4 };
    (from + (1.0 - from) * through.min(1.0)).max(gas * 0.25)
}

fn run_engines(
    time: Res<Time<Real>>,
    net: Res<Net>,
    paused: Res<Time<Virtual>>,
    ear: Query<&Transform, With<Camera3d>>,
    seat: Res<MySeat>,
    cars: Query<(&Car, &Wheels, &Effort, &Transform)>,
    mut loops: Query<(&mut CarLoop, &mut AudioSink), (Without<Wind>, Without<Siren>)>,
    mut wind: Query<&mut AudioSink, (With<Wind>, Without<Siren>)>,
) {
    let ease = |rate: f32| 1.0 - (-rate * time.delta_secs()).exp();
    let quiet = paused.is_paused() || !net.phase().in_game();
    let ear = ear.single().map_or(Vec3::ZERO, |t| t.translation);
    for (mut l, mut sink) in &mut loops {
        let Ok((car, wheels, effort, at)) = cars.get(l.car) else {
            continue;
        };
        let volume = match l.kind {
            _ if quiet => 0.0,
            // Off while nobody is at the wheel.
            // But not the truck that comes by itself.
            Kind::Engine if car.driver.is_none() && effort.gas < 0.02 && wheels.speed < 3.0 => 0.0,
            Kind::Engine => 0.22 + 0.3 * effort.gas,
            Kind::Skid => wheels.slip * 0.55,
        } * near(at.translation, ear);
        l.volume += (volume - l.volume) * ease(12.0);
        // Slow ones use all of their gears too.
        let ride = car.ride();
        let speed = wheels.speed * 32.0 / ride.top_speed;
        l.revs += (revs(speed, effort.gas) - l.revs) * ease(9.0);
        // With traffic there are many, and most cannot be heard.
        if l.volume < SILENT {
            if !sink.is_paused() {
                sink.pause();
            }
            continue;
        }
        if sink.is_paused() {
            sink.play();
        }
        sink.set_volume(Volume::Linear(l.volume));
        if l.kind == Kind::Engine {
            sink.set_speed((0.55 + 1.35 * l.revs) * ride.pitch);
        }
    }
    let speed = seat
        .0
        .and_then(|s| cars.get(s.0).ok())
        .map_or(0.0, |c| c.1.speed.abs());
    for mut sink in &mut wind {
        let volume = if quiet {
            0.0
        } else {
            (speed / 32.0).powi(2) * 0.5
        };
        sink.set_volume(Volume::Linear(volume));
    }
}

fn one_offs(
    mut commands: Commands,
    sounds: Res<Sounds>,
    ear: Query<&Transform, With<Camera3d>>,
    mut shots: MessageReader<Shot>,
    mut impacts: MessageReader<Impact>,
    mut seats: MessageReader<SeatRequest>,
    mut smashes: MessageReader<Smash>,
) {
    let ear = ear.single().map_or(Vec3::ZERO, |t| t.translation);
    let mut play = |source: &Handle<AudioSource>, volume: f32, speed: f32| {
        if volume > 0.01 {
            commands.spawn((
                AudioPlayer(source.clone()),
                PlaybackSettings {
                    mode: PlaybackMode::Despawn,
                    volume: Volume::Linear(volume),
                    speed,
                    ..default()
                },
            ));
        }
    };
    for shot in shots.read() {
        let volume = if shot.mine {
            0.45
        } else {
            0.5 * near(shot.from, ear).sqrt()
        };
        let wobble = course::random((shot.from.x * 997.0) as i32, 0, 5) * 0.1;
        match shot.gun {
            Gun::Rifle => play(&sounds.quiet_shot, volume * 0.8, 0.9 + wobble),
            // Lighter than the one on the car.
            Gun::Auto => play(&sounds.shot, volume * 0.75, 1.25 + wobble),
            Gun::Pistol => play(&sounds.shot, volume * 0.6, 1.5 + wobble),
            Gun::Car => play(&sounds.shot, volume, 0.95 + wobble),
        }
    }
    for impact in impacts.read() {
        let volume = (impact.strength / 12.0).min(1.0) * near(impact.at, ear);
        play(
            &sounds.crash,
            volume,
            1.25 - 0.4 * (impact.strength / 15.0).min(1.0),
        );
    }
    // Many things can break at once, but only so many can be heard.
    for smash in smashes.read().take(3) {
        let volume = smash.hard.sqrt() * 0.55 * near(smash.at, ear);
        let wobble = course::random((smash.at.x * 31.0) as i32, 1, 5) * 0.5;
        play(&sounds.crunch, volume, 0.8 + wobble);
    }
    for _ in seats.read() {
        play(&sounds.click, 0.5, 1.0);
    }
}

fn horns(
    mut commands: Commands,
    sounds: Res<Sounds>,
    ear: Query<&Transform, With<Camera3d>>,
    seat: Res<MySeat>,
    cars: Query<(&Car, &Transform)>,
    mut mine: MessageReader<Honk>,
    mut others: MessageReader<Horn>,
) {
    let ear = ear.single().map_or(Vec3::ZERO, |t| t.translation);
    let own = seat.0.map(|s| s.1.id).filter(|_| mine.read().count() > 0);
    let own = own.map(|id| (id, true));
    for (id, me) in own.into_iter().chain(others.read().map(|h| (h.car, false))) {
        let Some((car, at)) = cars.iter().find(|c| c.0.id == id) else {
            continue;
        };
        let volume = if me {
            0.4
        } else {
            0.6 * near(at.translation, ear).sqrt()
        };
        if volume < 0.02 {
            continue;
        }
        commands.spawn((
            AudioPlayer(sounds.horn.clone()),
            PlaybackSettings {
                mode: PlaybackMode::Despawn,
                volume: Volume::Linear(volume),
                speed: car.ride().pitch,
                ..default()
            },
        ));
    }
}

fn fight_sounds(
    mut commands: Commands,
    sounds: Res<Sounds>,
    ear: Query<&Transform, With<Camera3d>>,
    guards: Query<(&Guard, &Transform)>,
    origin: Res<tsb_net::Origin>,
    mut booms: MessageReader<Boom>,
    mut shouts: MessageReader<Shout>,
    mut slashes: MessageReader<Slash>,
) {
    let ear = ear.single().map_or(Vec3::ZERO, |t| t.translation);
    let mut play = |source: &Handle<AudioSource>, volume: f32, speed: f32| {
        commands.spawn((
            AudioPlayer(source.clone()),
            PlaybackSettings {
                mode: PlaybackMode::Despawn,
                volume: Volume::Linear(volume),
                speed,
                ..default()
            },
        ));
    };
    for boom in booms.read() {
        play(
            &sounds.boom,
            near(origin.hear(boom.at), ear).powf(0.25),
            1.0,
        );
    }
    for shout in shouts.read() {
        if let Some((guard, at)) = guards.iter().find(|g| g.0.id == shout.guard) {
            let voice = 0.9 + f32::from(guard.id % 4) * 0.07;
            play(&sounds.shout, near(at.translation, ear).powf(0.35), voice);
        }
    }
    for _ in slashes.read() {
        play(&sounds.swish, 0.5, 1.0);
    }
}

fn ring(
    time: Res<Time>,
    net: Res<Net>,
    paused: Res<Time<Virtual>>,
    bases: Query<(&Base, &Site)>,
    ear: Query<&Transform, With<Camera3d>>,
    mut rung: Local<f32>,
    mut siren: Query<&mut AudioSink, With<Siren>>,
) {
    let ear = ear.single().map_or(Vec3::ZERO, |t| t.translation);
    // The closest one, if there are two.
    let ringing = bases.iter().filter(|d| d.0.alarm == Alarm::Ringing);
    let bell = ringing
        .filter_map(|b| Some(b.1.place(b.1.plan().alarm?, 2.0)))
        .min_by(|a, b| a.distance(ear).total_cmp(&b.distance(ear)));
    *rung = if bell.is_some() {
        *rung + time.delta_secs()
    } else {
        0.0
    };
    let quiet = paused.is_paused() || !net.phase().in_game();
    let volume = match bell {
        Some(bell) if !quiet && *rung < RINGS => 0.4 * near(bell, ear).powf(0.3),
        _ => 0.0,
    };
    for mut sink in &mut siren {
        sink.set_volume(Volume::Linear(volume));
    }
}

/// A mono 16-bit PCM WAV.
fn wav(samples: &[f32]) -> Vec<u8> {
    let data_len = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_matches_length() {
        let wav = wav(&[0.0; 4410]);
        assert_eq!(&wav[0..4], b"RIFF");
        let riff_len = u32::from_le_bytes(wav[4..8].try_into().unwrap());
        assert_eq!(riff_len as usize + 8, wav.len());
    }

    #[test]
    fn the_engine_changes_gear() {
        assert!(revs(7.9, 1.0) > 0.9);
        assert!(revs(8.1, 1.0) < 0.5);
        assert!(revs(40.0, 1.0) <= 1.0);
    }
}
