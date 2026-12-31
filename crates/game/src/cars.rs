//! Cars, the people in and around them, and what flies off them: dust, shots
//! and sparks.

use crate::detail::Detail;
use crate::model;
use crate::part::Part;
use crate::player::{EYE_HEIGHT, Options};
use crate::surface::Paint;
use crate::vehicles::{self, CLOTHES, HIP, Hands, PAINTS};
use bevy::input::gamepad::{GamepadRumbleIntensity, GamepadRumbleRequest};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use std::time::Duration;
use tsb_net::{LocalPlayer, MyView, Origin, Player, Shift, Shifting, Shown, View};
use tsb_sim::car::RIDE_HEIGHT;
use tsb_sim::depot::{self, Depot, Site};
use tsb_sim::fight::{Boom, Gun, Life};
use tsb_sim::fleet::{Knocks, Mine};
use tsb_sim::guards::{Guard, GuardShot};
use tsb_sim::range::ShotSystems;
use tsb_sim::ride::{LOOKS, PICKUP};
use tsb_sim::{Car, Fired, Land, MySeat, Seat, ShotSeen, Wheels, course, land};

const MAX_PUFFS: usize = 140;
/// News of a crash between two cars comes back within this many seconds.
const ECHO: f32 = 1.2;
const TRACER_SPEED: f32 = 260.0;
const TRACER_LENGTH: f32 = 5.0;
/// Nobody sees dust further away than this.
const DUSTY: f32 = 150.0;
/// The driver's eyes are this far above where their feet would be.
const SITS: f32 = 1.54;
/// How fast a stranger runs who has lost their car, and for how long.
const RUNS: f32 = 5.2;
const RUNS_FOR: f32 = 14.0;
/// Then they stand there until nobody is near, or for this long.
const STAYS: f32 = 70.0;

pub fn plugin(app: &mut App) {
    app.init_resource::<Shake>()
        .add_message::<Shot>()
        .add_message::<Impact>()
        .add_systems(Startup, load)
        .add_systems(
            Shifting,
            |by: Res<Shift>, mut tracers: Query<&mut Tracer>| {
                for mut tracer in &mut tracers {
                    tracer.to += by.0;
                }
            },
        )
        .add_systems(
            Update,
            (
                (dress_cars, dress_players),
                (
                    turn_wheels,
                    aim_guns,
                    seat_players,
                    seat_strangers,
                    run_away,
                ),
                (see_shots, see_guard_shots, see_booms, feel_impacts),
                (throw_dust, smoulder, fly, drift, calm_down),
            )
                .chain()
                .after(ShotSystems),
        );
}

/// How much the camera shakes, from 0 to about 1.
#[derive(Resource, Default)]
pub struct Shake(pub f32);

/// A shot, whoever fired it, for the eyes and ears.
#[derive(Message, Clone, Copy)]
pub struct Shot {
    pub from: Vec3,
    pub mine: bool,
    pub gun: Gun,
}

/// A car hit something.
#[derive(Message, Clone, Copy)]
pub struct Impact {
    pub at: Vec3,
    /// The sudden change of speed, in metres per second.
    pub strength: f32,
}

#[derive(Resource)]
struct Look {
    /// Each in its colours.
    cars: Vec<Vec<Detail>>,
    /// Of strangers: at the wheel, on the run, and a leg.
    strangers: Vec<[Detail; 3]>,
    wheel: Detail,
    gun: Detail,
    puff: Handle<Mesh>,
    tracer: Handle<Mesh>,
    dust: [Handle<StandardMaterial>; 3],
    glow: Handle<StandardMaterial>,
}

/// Which one, and how far it has turned. The fifth and sixth are only for show.
#[derive(Component)]
struct Wheel(usize, f32);

/// The stranger at the wheel, in a car that may have one.
#[derive(Component)]
struct AtTheWheel;

/// A stranger on foot, only for show: every device has its own.
#[derive(Component)]
struct Runner {
    way: f32,
    age: f32,
}

#[derive(Component)]
struct Leg(f32);

#[derive(Component)]
struct Mounted;

/// The two bodies of a player: on foot and in a car.
#[derive(Component)]
struct Figure {
    seated: bool,
}

#[derive(Component)]
struct Puff {
    velocity: Vec3,
    age: f32,
    life: f32,
    size: f32,
}

#[derive(Component)]
struct Tracer {
    to: Vec3,
}

fn load(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut rough = |hex| {
        materials.add(StandardMaterial {
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            ..StandardMaterial::from(model::paint(hex))
        })
    };
    let dust = [rough("c4b28c"), rough("9a9a6a"), rough("3b3835")];
    commands.insert_resource(Look {
        cars: (0..LOOKS as u8)
            .map(|look| {
                let mut paints = |n: usize, build: &dyn Fn(usize, bool) -> Part| {
                    let paints = (0..n).map(|i| Detail::new(&mut meshes, |f| build(i, f)));
                    paints.collect::<Vec<_>>()
                };
                match look {
                    1 => paints(1, &|_, f| model::car(model::SAND, model::SAND_DARK, f)),
                    3 => paints(1, &|_, f| model::car("c07a35", "8d5626", f)),
                    4 => paints(1, &|_, f| model::truck(f)),
                    PICKUP.. => paints(PAINTS, &|i, f| vehicles::vehicle(look, i, f)),
                    _ => paints(1, &|_, f| model::car(model::OLIVE, model::OLIVE_DARK, f)),
                }
            })
            .collect(),
        strangers: CLOTHES
            .iter()
            .map(|wears| {
                [
                    Detail::new(&mut meshes, |f| vehicles::stranger(*wears, Hands::Wheel, f)),
                    Detail::new(&mut meshes, |f| vehicles::stranger(*wears, Hands::Up, f)),
                    Detail::new(&mut meshes, |f| vehicles::leg(wears[1], f)),
                ]
            })
            .collect(),
        wheel: Detail::new(&mut meshes, model::wheel),
        gun: Detail::new(&mut meshes, model::gun),
        puff: meshes.add(Sphere::new(1.0).mesh().ico(0).expect("few enough faces")),
        tracer: meshes.add(Cuboid::new(0.05, 0.05, 1.0)),
        dust,
        glow: materials.add(StandardMaterial {
            unlit: true,
            ..StandardMaterial::from(model::paint("ffd27a"))
        }),
    });
}

fn dress_cars(
    mut commands: Commands,
    look: Res<Look>,
    paint: Res<Paint>,
    new: Query<(Entity, &Car), Added<Wheels>>,
) {
    let paint = MeshMaterial3d(paint.plain.clone());
    let ground = Vec3::NEG_Y * RIDE_HEIGHT;
    for (entity, car) in &new {
        let ride = car.ride();
        let paints = &look.cars[usize::from(car.look) % LOOKS];
        let body = &paints[usize::from(car.id) % paints.len()];
        commands.entity(entity).with_children(|c| {
            c.spawn((
                body.mesh(),
                paint.clone(),
                Transform::from_translation(ground),
            ));
            if ride.armed {
                c.spawn((
                    Mounted,
                    look.gun.mesh(),
                    paint.clone(),
                    Transform::from_translation(ground + model::GUN),
                ));
            }
            if car.stranger {
                let figure = &look.strangers[usize::from(car.id) % CLOTHES.len()][0];
                c.spawn((
                    AtTheWheel,
                    figure.mesh(),
                    paint.clone(),
                    Transform::from_translation(ground + ride.driver - Vec3::Y * SITS),
                ));
            }
            for i in 0..if ride.extra.is_some() { 6 } else { 4 } {
                let axle = ride.axle(i);
                let z = ride.extra.filter(|_| i > 3).unwrap_or(axle.z);
                let side = if i % 2 == 0 { -1.0 } else { 1.0 };
                let at = Vec3::new(side * axle.x, axle.radius - RIDE_HEIGHT, z);
                c.spawn((
                    Wheel(i, 0.0),
                    look.wheel.mesh(),
                    paint.clone(),
                    Transform::from_translation(at)
                        .with_scale(Vec3::splat(axle.radius / model::WHEEL)),
                ));
            }
        });
    }
}

fn turn_wheels(
    time: Res<Time>,
    cars: Query<(&Car, &Wheels, &Children)>,
    mut wheels: Query<(&mut Wheel, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (look, car, children) in &cars {
        for child in children {
            let Ok((mut wheel, mut at)) = wheels.get_mut(*child) else {
                continue;
            };
            let i = wheel.0;
            let radius = look.ride().axle(i).radius;
            wheel.1 = (wheel.1 - car.speed / radius * dt) % std::f32::consts::TAU;
            // Those only for show go up and down with the ones before them.
            let spring = if i > 3 { i - 2 } else { i };
            let lift = radius - RIDE_HEIGHT + car.lift[spring].clamp(-0.12, 0.4);
            at.translation.y += (lift - at.translation.y) * (1.0 - (-30.0 * dt).exp());
            let steer = if i < 2 { car.steer } else { 0.0 };
            at.rotation = Quat::from_rotation_y(-steer) * Quat::from_rotation_x(wheel.1);
        }
    }
}

/// Where a player looks: their own view here, or what the network says.
fn view_of(
    id: u8,
    players: &Query<(&Player, Option<&Shown>, Has<LocalPlayer>)>,
    mine: &MyView,
) -> Option<View> {
    players.iter().find(|p| p.0.id == id).and_then(|p| match p {
        (_, _, true) => Some(mine.0),
        (_, shown, false) => shown.map(|s| s.0),
    })
}

fn aim_guns(
    time: Res<Time>,
    view: Res<MyView>,
    cars: Query<(&Car, &Transform, &Children)>,
    players: Query<(&Player, Option<&Shown>, Has<LocalPlayer>)>,
    mut guns: Query<&mut Transform, (With<Mounted>, Without<Car>)>,
) {
    for (car, at, children) in &cars {
        let view = car.shooter().and_then(|id| view_of(id, &players, &view));
        let aim = view
            .map(|v| at.rotation.inverse() * Quat::from_euler(EulerRot::YXZ, v.yaw, v.pitch, 0.0));
        for child in children {
            if let Ok(mut gun) = guns.get_mut(*child) {
                gun.rotation = match aim {
                    Some(aim) => aim,
                    // At rest, straight ahead.
                    None => gun
                        .rotation
                        .slerp(Quat::IDENTITY, 1.0 - (-3.0 * time.delta_secs()).exp()),
                };
            }
        }
    }
}

fn dress_players(
    mut commands: Commands,
    paint: Res<Paint>,
    mut meshes: ResMut<Assets<Mesh>>,
    new: Query<(Entity, &Player), Without<Dressed>>,
) {
    for (entity, player) in &new {
        let vest = ["b5532e", "3f6f94", "8a6fae", "4d8a5b"][usize::from(player.id) % 4];
        commands
            .entity(entity)
            .insert((Dressed, Transform::default(), Visibility::Hidden))
            .with_children(|c| {
                for seated in [false, true] {
                    c.spawn((
                        Figure { seated },
                        Detail::new(&mut meshes, |f| model::person(vest, seated, f)).mesh(),
                        MeshMaterial3d(paint.plain.clone()),
                        Visibility::Hidden,
                    ));
                }
            });
    }
}

#[derive(Component)]
struct Dressed;

fn seat_players(
    options: Res<Options>,
    mine: Res<MyView>,
    cars: Query<(&Car, &Transform), Without<Player>>,
    mut players: Query<
        (
            &Player,
            Option<&Shown>,
            Has<LocalPlayer>,
            Option<&Life>,
            &mut Transform,
            &mut Visibility,
            &Children,
        ),
        With<Dressed>,
    >,
    mut figures: Query<(&Figure, &mut Visibility), Without<Player>>,
) {
    for (player, shown, me, life, mut at, mut visible, children) in &mut players {
        let view = if me { Some(mine.0) } else { shown.map(|s| s.0) };
        let car = cars
            .iter()
            .find_map(|(car, at)| Some((at, car.seat_of(player.id)?, car.ride())));
        // Your own body is only in the way, except from behind.
        let seen =
            view.is_some() && (!me || (options.chase && car.is_some_and(|c| c.1 == Seat::Driver)));
        visible.set_if_neq(if seen {
            Visibility::Visible
        } else {
            Visibility::Hidden
        });
        for child in children {
            if let Ok((figure, mut visible)) = figures.get_mut(*child) {
                visible.set_if_neq(
                    if figure.seated == car.is_some_and(|c| c.1 == Seat::Driver) {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    },
                );
            }
        }
        let Some(view) = view else { continue };
        *at = match car {
            None if life.is_some_and(|l| l.down) => crate::depot::lying(view.position, view.yaw),
            None => Transform::from_translation(view.position - Vec3::Y * EYE_HEIGHT)
                .with_rotation(Quat::from_rotation_y(view.yaw)),
            Some((car, Seat::Driver, ride)) => {
                let feet = ride.driver - Vec3::Y * (SITS + RIDE_HEIGHT);
                *car * Transform::from_translation(feet)
            }
            Some((car, Seat::Gunner, ride)) if !ride.armed => {
                let feet = *car * (ride.rider - Vec3::Y * RIDE_HEIGHT);
                Transform::from_translation(feet).with_rotation(Quat::from_rotation_y(view.yaw))
            }
            Some((car, Seat::Gunner, _)) => {
                // Standing in the back, behind the gun.
                let turn = Quat::from_rotation_y(view.yaw);
                let gun = *car * (model::GUN - Vec3::Y * RIDE_HEIGHT);
                let down = *car.up() * -(model::GUN.y - 1.15);
                Transform::from_translation(gun + down + turn * Vec3::Z * 0.62).with_rotation(turn)
            }
        };
    }
}

/// Strangers sit at the wheel until somebody takes their car, or they leave
/// it. Then they get out and run.
fn seat_strangers(
    mut commands: Commands,
    look: Res<Look>,
    paint: Res<Paint>,
    land: Res<Land>,
    origin: Res<Origin>,
    cars: Query<(&Car, &Transform, &Children), Changed<Car>>,
    mut figures: Query<&mut Visibility, With<AtTheWheel>>,
) {
    for (car, at, children) in &cars {
        if car.stranger {
            continue;
        }
        for child in children {
            let Ok(mut visible) = figures.get_mut(*child) else {
                continue;
            };
            if *visible == Visibility::Hidden {
                continue;
            }
            *visible = Visibility::Hidden;
            let ride = car.ride();
            // Out on the side of the verge, and away from the road.
            let along = origin.along(at.translation.x);
            let middle = (land.lane(along, true) + land.lane(along, false)) / 2.0;
            let doors =
                [-1.0, 1.0].map(|s| *at * Vec3::new(s * (ride.half.x + 0.7), 0.0, ride.doors[0]));
            let off = |p: &Vec3| (p.z - middle).abs();
            let door = doors[usize::from(off(&doors[1]) > off(&doors[0]))];
            let (along, z) = (origin.along(door.x), door.z);
            let feet = land.on_ground(along, z, &origin);
            let paint = MeshMaterial3d(paint.plain.clone());
            let [_, body, leg] = &look.strangers[usize::from(car.id) % CLOTHES.len()];
            commands
                .spawn((
                    Runner {
                        way: if z < middle { -1.0 } else { 1.0 },
                        age: 0.0,
                    },
                    Transform::from_translation(feet),
                    Visibility::default(),
                ))
                .with_children(|c| {
                    c.spawn((body.mesh(), paint.clone()));
                    for s in [-1.0, 1.0] {
                        c.spawn((
                            Leg(s),
                            leg.mesh(),
                            paint.clone(),
                            Transform::from_xyz(s * 0.1, HIP, 0.0),
                        ));
                    }
                });
        }
    }
}

fn run_away(
    mut commands: Commands,
    time: Res<Time>,
    land: Res<Land>,
    origin: Res<Origin>,
    view: Res<MyView>,
    mut runners: Query<(Entity, &mut Runner, &mut Transform, &Children)>,
    mut legs: Query<(&Leg, &mut Transform), Without<Runner>>,
) {
    let dt = time.delta_secs();
    for (entity, mut runner, mut at, children) in &mut runners {
        runner.age += dt;
        let far = at.translation.distance(view.0.position);
        if far > 160.0 || runner.age > STAYS {
            commands.entity(entity).despawn();
            continue;
        }
        // Not all of them straight away from it, and not into the sea.
        let slant = (at.translation.z * 7.0).sin() * 0.002 + 0.35;
        let way = Vec3::new(slant, 0.0, runner.way).normalize();
        let step = at.translation + way * RUNS * dt;
        let ahead = step + way * 3.0;
        let height = |p: Vec3| land.height(origin.along(p.x), p.z);
        let rise = height(ahead) - height(step);
        let runs = runner.age < RUNS_FOR && height(ahead) > land::WATER + 0.4 && rise.abs() < 3.0;
        if runs {
            at.translation = step.with_y(height(step));
            at.look_to(way, Vec3::Y);
        } else if runner.age < RUNS_FOR {
            runner.age = RUNS_FOR;
        }
        for child in children {
            if let Ok((leg, mut at)) = legs.get_mut(*child) {
                let swing = if runs { (runner.age * 11.0).sin() } else { 0.0 };
                at.rotation = Quat::from_rotation_x(leg.0 * swing * 0.85);
            }
        }
    }
}

/// Turn shots, mine and others', into flashes and streaks.
fn see_shots(
    mut commands: Commands,
    look: Res<Look>,
    seat: Res<MySeat>,
    view: Res<MyView>,
    origin: Res<Origin>,
    mut fired: MessageReader<Fired>,
    mut seen: MessageReader<ShotSeen>,
    cars: Query<(&Car, &Transform)>,
    players: Query<(&Player, Option<&Shown>, Has<LocalPlayer>)>,
    mut shots: MessageWriter<Shot>,
    mut shake: ResMut<Shake>,
    gamepads: Query<Entity, With<Gamepad>>,
    mut rumble: MessageWriter<GamepadRumbleRequest>,
) {
    let mine = fired
        .read()
        .map(|f| (seat.0.map(|s| s.1.id), None, f.to, f.hit, true, f.gun));
    let others = seen.read().map(|s| {
        let car = cars.iter().find(|c| c.0.shooter() == Some(s.by));
        let car = car.filter(|_| s.gun == Gun::Car).map(|c| c.0.id);
        (car, Some(s.by), origin.hear(s.to), false, false, s.gun)
    });
    for (car, by, to, hit, mine, gun) in mine.chain(others).collect::<Vec<_>>() {
        let car = car.and_then(|id| cars.iter().find(|c| c.0.id == id));
        let from = match (gun, car) {
            (Gun::Car, Some((car, at))) => {
                let shooter = car.shooter().and_then(|id| view_of(id, &players, &view));
                let Some(v) = shooter else { continue };
                let aim = Quat::from_euler(EulerRot::YXZ, v.yaw, v.pitch, 0.0);
                *at * (model::GUN - Vec3::Y * RIDE_HEIGHT) + aim * model::MUZZLE
            }
            (Gun::Car, None) => continue,
            _ => {
                let shooter = match by {
                    Some(id) => view_of(id, &players, &view),
                    None => Some(view.0),
                };
                let Some(v) = shooter else { continue };
                let aim = Quat::from_euler(EulerRot::YXZ, v.yaw, v.pitch, 0.0);
                v.position + aim * Vec3::new(0.14, -0.16, -1.0)
            }
        };
        shots.write(Shot { from, mine, gun });
        draw_shot(&mut commands, &look, from, to, hit);
        if mine && gun == Gun::Car {
            shake.0 = shake.0.max(0.16);
            for gamepad in &gamepads {
                rumble.write(GamepadRumbleRequest::Add {
                    duration: Duration::from_millis(50),
                    intensity: GamepadRumbleIntensity::weak_motor(0.35),
                    gamepad,
                });
            }
        }
    }
}

/// A flash at one end, a streak, and dust or sparks at the other.
fn draw_shot(commands: &mut Commands, look: &Look, from: Vec3, to: Vec3, hit: bool) {
    draw_streak(commands, look, from, to);
    for i in 0..3 {
        let r = |salt| course::random((to.x * 100.0) as i32 + i, (to.z * 100.0) as i32, salt) - 0.5;
        let fling = Vec3::new(r(1) * 5.0, 2.0 + r(2) * 2.0, r(3) * 5.0);
        spawn_puff(commands, look, hit, to, fling, 0.35, 0.12);
    }
}

fn draw_streak(commands: &mut Commands, look: &Look, from: Vec3, to: Vec3) {
    commands.spawn((
        Tracer { to },
        Mesh3d(look.tracer.clone()),
        MeshMaterial3d(look.glow.clone()),
        NotShadowCaster,
        NotShadowReceiver,
        Transform::from_translation(from)
            .looking_at(to, Vec3::Y)
            .with_scale(Vec3::new(1.0, 1.0, 0.01)),
    ));
    let ahead = (to - from).normalize_or_zero() * 2.0;
    spawn_puff(commands, look, true, from, ahead, 0.05, 0.1);
}

fn see_guard_shots(
    mut commands: Commands,
    look: Res<Look>,
    land: Res<Land>,
    origin: Res<Origin>,
    mut seen: MessageReader<GuardShot>,
    guards: Query<(&Guard, &Transform)>,
    me: Query<&Player, With<LocalPlayer>>,
    mut shots: MessageWriter<Shot>,
    mut shake: ResMut<Shake>,
    gamepads: Query<Entity, With<Gamepad>>,
    mut rumble: MessageWriter<GamepadRumbleRequest>,
) {
    for shot in seen.read() {
        let Some((_, at)) = guards.iter().find(|g| g.0.id == shot.guard) else {
            continue;
        };
        let from = *at * Vec3::new(0.1, 1.2, -1.05);
        // Those that miss go on, into the ground behind.
        let end = origin.hear(shot.to);
        let way = (end - from).normalize_or_zero();
        let ground = (1..30)
            .map(|i| end + way * i as f32)
            .find(|p| p.y < land.height(origin.along(p.x), p.z));
        shots.write(Shot {
            from,
            mine: false,
            gun: Gun::Auto,
        });
        // No dust in the face of whoever is hit.
        match (shot.hit, ground) {
            (Some(_), _) => draw_streak(&mut commands, &look, from, end),
            (_, Some(to)) => draw_shot(&mut commands, &look, from, to, false),
            (_, None) => draw_streak(&mut commands, &look, from, end + way * 30.0),
        }
        if shot.hit.is_some() && shot.hit == me.single().ok().map(|p| p.id) {
            shake.0 = shake.0.max(0.45);
            for gamepad in &gamepads {
                rumble.write(GamepadRumbleRequest::Add {
                    duration: Duration::from_millis(110),
                    intensity: GamepadRumbleIntensity::strong_motor(0.5),
                    gamepad,
                });
            }
        }
    }
}

fn see_booms(
    mut commands: Commands,
    look: Res<Look>,
    view: Res<MyView>,
    origin: Res<Origin>,
    mut booms: MessageReader<Boom>,
    mut shake: ResMut<Shake>,
) {
    for boom in booms.read() {
        let middle = origin.hear(boom.at);
        let near = 1.0 - middle.distance(view.0.position) / 140.0;
        shake.0 = shake.0.max(near.max(0.0) * 1.2);
        for i in 0..46 {
            let r = |salt| course::random(i, middle.z as i32, salt);
            let out = Quat::from_rotation_y(r(1) * std::f32::consts::TAU) * Vec3::X;
            let fling = out * (3.0 + 14.0 * r(2)) + Vec3::Y * (3.0 + 13.0 * r(3));
            let glow = i % 3 != 0;
            let life = if glow {
                0.4 + 0.5 * r(4)
            } else {
                1.6 + 1.5 * r(4)
            };
            let size = 0.6 + 1.6 * r(5);
            let at = middle + out * r(6);
            spawn_cloud(&mut commands, &look, glow, at, fling, life, size);
        }
    }
}

/// Smoke over what is left of the fuel tanks.
fn smoulder(
    mut commands: Commands,
    time: Res<Time>,
    look: Res<Look>,
    depots: Query<(&Depot, &Site)>,
    mut due: Local<f32>,
    mut count: Local<i32>,
) {
    *due += time.delta_secs();
    if *due < 0.22 {
        return;
    }
    *due = 0.0;
    for (depot, site) in &depots {
        for (i, tank) in depot::TANKS.into_iter().enumerate() {
            if !depot.blown[i] {
                continue;
            }
            *count += 1;
            let r = |salt| course::random(*count, i as i32, salt);
            let from = site.place(tank, 0.5) + Vec3::new(r(1) - 0.5, 0.0, r(2) - 0.5) * 2.5;
            let up = Vec3::new(0.8, 4.5 + r(3) * 2.0, 0.3);
            spawn_cloud(&mut commands, &look, false, from, up, 3.0, 0.9 + r(4));
            spawn_cloud(&mut commands, &look, true, from, up * 0.4, 0.5, 0.45);
        }
    }
}

/// Fire or black smoke.
fn spawn_cloud(
    commands: &mut Commands,
    look: &Look,
    glow: bool,
    at: Vec3,
    velocity: Vec3,
    life: f32,
    size: f32,
) {
    let material = if glow { &look.glow } else { &look.dust[2] };
    commands.spawn((
        Puff {
            velocity,
            age: 0.0,
            life,
            size,
        },
        Mesh3d(look.puff.clone()),
        MeshMaterial3d(material.clone()),
        NotShadowCaster,
        Transform::from_translation(at).with_scale(Vec3::splat(size * 0.5)),
    ));
}

fn spawn_puff(
    commands: &mut Commands,
    look: &Look,
    glow: bool,
    at: Vec3,
    velocity: Vec3,
    life: f32,
    size: f32,
) {
    let on_track = course::track_distance(at.x, at.z) < course::TRACK_HALF_WIDTH + 1.0
        || at.x.hypot(at.z) < 25.0
        || !course::is_here(at);
    let material = if glow {
        &look.glow
    } else {
        &look.dust[usize::from(!on_track)]
    };
    commands.spawn((
        Puff {
            velocity,
            age: 0.0,
            life,
            size,
        },
        Mesh3d(look.puff.clone()),
        MeshMaterial3d(material.clone()),
        NotShadowCaster,
        Transform::from_translation(at).with_scale(Vec3::splat(size * 0.5)),
    ));
}

fn throw_dust(
    mut commands: Commands,
    time: Res<Time>,
    look: Res<Look>,
    view: Res<MyView>,
    cars: Query<(&Wheels, &Transform)>,
    puffs: Query<(), With<Puff>>,
    mut due: Local<f32>,
    mut count: Local<i32>,
) {
    *due += time.delta_secs();
    if *due < 1.0 / 30.0 {
        return;
    }
    *due = 0.0;
    let mut room = MAX_PUFFS.saturating_sub(puffs.iter().len());
    for (wheels, at) in &cars {
        if at.translation.distance(view.0.position) > DUSTY {
            continue;
        }
        for i in 2..4 {
            *count += 1;
            let r = |salt| course::random(*count, i, salt);
            let amount = ((wheels.speed.abs() - 6.0) / 26.0).max(0.0) + wheels.slip * 0.9;
            if !wheels.grounded[i as usize] || r(0) > amount || room == 0 {
                continue;
            }
            room -= 1;
            let fling = Vec3::new(r(1) - 0.5, 0.7 + r(2) * 0.9, r(3) - 0.5) * 1.6;
            let push = at.back() * wheels.speed * 0.08;
            let from = wheels.contact[i as usize] + Vec3::Y * 0.1;
            let size = 0.14 + 0.26 * r(4);
            spawn_puff(
                &mut commands,
                &look,
                false,
                from,
                fling + push,
                0.7 + r(5) * 0.6,
                size,
            );
        }
    }
}

fn drift(
    mut commands: Commands,
    time: Res<Time>,
    mut puffs: Query<(Entity, &mut Puff, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (entity, mut puff, mut at) in &mut puffs {
        puff.age += dt;
        let t = puff.age / puff.life;
        if t >= 1.0 {
            commands.entity(entity).despawn();
            continue;
        }
        at.translation += puff.velocity * dt;
        puff.velocity *= (-1.8 * dt).exp();
        // Grows quickly, then shrinks away.
        let size = if t < 0.3 {
            0.5 + t / 0.6
        } else {
            1.0 - ((t - 0.3) / 0.7).powi(2)
        };
        at.scale = Vec3::splat((puff.size * size).max(0.001));
        at.rotate_y(dt);
    }
}

fn fly(
    mut commands: Commands,
    time: Res<Time>,
    mut tracers: Query<(Entity, &Tracer, &mut Transform)>,
) {
    let step = TRACER_SPEED * time.delta_secs();
    for (entity, tracer, mut at) in &mut tracers {
        let left = tracer.to - at.translation;
        if left.length() <= step {
            commands.entity(entity).despawn();
            continue;
        }
        at.translation += left.normalize() * step;
        at.scale.z = TRACER_LENGTH.min(left.length());
    }
}

/// Bumps and crashes, as told by the device that moves the car.
fn feel_impacts(
    time: Res<Time<Real>>,
    seat: Res<MySeat>,
    cars: Query<(Entity, &Knocks, &Transform, Has<Mine>), With<Car>>,
    mut before: Local<bevy::platform::collections::HashMap<Entity, u8>>,
    // When and where a car that this device moves hit something.
    mut felt: Local<Option<(f32, Vec3)>>,
    mut impacts: MessageWriter<Impact>,
    mut shake: ResMut<Shake>,
    gamepads: Query<Entity, With<Gamepad>>,
    mut rumble: MessageWriter<GamepadRumbleRequest>,
) {
    before.retain(|e, _| cars.contains(*e));
    let now = time.elapsed_secs();
    for (entity, knocks, at, mine) in &cars {
        let last = before.insert(entity, knocks.count);
        if last.is_none_or(|last| last == knocks.count) {
            continue;
        }
        let strength = knocks.strength;
        if mine {
            *felt = Some((now, at.translation));
        } else if felt.is_some_and(|(t, p)| now - t < ECHO && p.distance(at.translation) < 8.0) {
            // The other half of a crash that was heard when it happened here.
            continue;
        }
        impacts.write(Impact {
            at: at.translation,
            strength,
        });
        if seat.0.is_some_and(|s| s.0 == entity) {
            let hard = (strength / 12.0).min(1.0);
            shake.0 = shake.0.max(hard);
            for gamepad in &gamepads {
                rumble.write(GamepadRumbleRequest::Add {
                    duration: Duration::from_millis(120 + (hard * 200.0) as u64),
                    intensity: GamepadRumbleIntensity::strong_motor(0.3 + 0.7 * hard),
                    gamepad,
                });
            }
        }
    }
}

fn calm_down(time: Res<Time>, mut shake: ResMut<Shake>) {
    shake.0 *= (-7.0 * time.delta_secs()).exp();
}
