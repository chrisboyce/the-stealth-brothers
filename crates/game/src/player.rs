//! The local player: walking, getting in and out of cars, driving, and the
//! camera. Gamepad only; the buttons are listed in `hud.rs`.

use crate::cars::Shake;
use crate::menu::Menu;
use crate::model;
use avian3d::prelude::*;
use bevy::prelude::*;
use tsb_net::{LocalPlayer, MyView, Net, Phase, Player, View};
use tsb_sim::car::{Pedals, RIDE_HEIGHT};
use tsb_sim::fleet::CarSystems;
use tsb_sim::range::Trigger;
use tsb_sim::{Assist, Car, DriverInput, Layer, MySeat, Seat, SeatRequest, Wheels};

const WALK_SPEED: f32 = 5.0;
const SPRINT_SPEED: f32 = 9.0;
/// Radians per second at full stick deflection.
const LOOK_SPEED: f32 = 2.6;
pub const EYE_HEIGHT: f32 = 1.7;
const RADIUS: f32 = 0.35;
const TALL: f32 = 1.8;
const DEADZONE: f32 = 0.12;
const FOV: f32 = 80.0;
const ZOOMED_FOV: f32 = 42.0;
/// Get in from this close to a seat.
const REACH: f32 = 2.6;
/// Looking around while driving goes back to straight ahead after this.
const LOOK_BACK_AFTER: f32 = 1.2;

/// The driver's eyes, above the ground under the car.
const DRIVER_EYE: Vec3 = Vec3::new(-0.4, 1.76, 0.24);
/// The gunner's eyes, from the gun, turning with it.
const GUNNER_EYE: Vec3 = Vec3::new(0.0, 0.3, 0.72);

pub fn plugin(app: &mut App) {
    app.init_resource::<Options>()
        .init_resource::<Prompt>()
        .add_systems(Startup, spawn)
        .add_systems(
            Update,
            (
                enter_game,
                change_seats,
                buttons,
                pedals,
                look,
                walk,
                place_camera,
                tell_others,
            )
                .chain()
                .after(CarSystems)
                .before(tsb_sim::range::ShotSystems),
        );
}

/// What the player chose for driving.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct Options {
    pub assist: Assist,
    /// See the car from behind instead of from the seat.
    pub chase: bool,
}

/// What X would do now, for the screen.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Prompt(pub Option<(u8, Seat)>);

/// The local player's body and view. Yaw and pitch are kept apart so that the
/// camera never rolls by itself.
#[derive(Component, Default)]
pub struct FirstPerson {
    /// Of the world; for a driver, away from straight ahead.
    yaw: f32,
    pitch: f32,
    feet: Vec3,
    falling: f32,
    zoom: f32,
    /// Seconds since the driver last looked around.
    idle: f32,
    /// Smoothed: where the chase camera looks from, and the height of the gun.
    chase_yaw: f32,
    height: Option<f32>,
}

fn spawn(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: FOV.to_radians(),
            far: 900.0,
            ..default()
        }),
        DistanceFog {
            color: model::paint(model::HORIZON),
            falloff: FogFalloff::ExponentialSquared { density: 0.0042 },
            ..default()
        },
        Transform::from_translation(start_position(0) + Vec3::Y * EYE_HEIGHT),
        FirstPerson {
            feet: start_position(0),
            ..default()
        },
    ));
}

/// Side by side behind the cars.
fn start_position(id: u8) -> Vec3 {
    Vec3::new(f32::from(id) * 2.5 - 1.2, 0.0, 4.0)
}

/// Nothing moves while a menu is open.
fn playing(net: &Net, menu: &Menu) -> bool {
    net.phase().in_game() && !menu.is_open()
}

/// Go to the start when a game begins, but not when it goes on after a lost
/// connection.
fn enter_game(
    net: Res<Net>,
    me: Query<&Player, Added<LocalPlayer>>,
    mut last: Local<Option<Phase>>,
    mut reconnected: Local<bool>,
    mut players: Query<&mut FirstPerson>,
) {
    let phase = net.phase();
    if last.replace(phase) != Some(phase) && !matches!(phase, Phase::Guest { .. }) {
        *reconnected = matches!(phase, Phase::Reconnecting { .. });
    }
    let Ok(me) = me.single() else {
        return;
    };
    if *reconnected {
        return;
    }
    for mut fp in &mut players {
        *fp = FirstPerson {
            feet: start_position(me.id),
            ..default()
        };
    }
}

/// Keep looking the same way when getting in and out.
fn change_seats(
    seat: Res<MySeat>,
    mut last: Local<Option<(Entity, Seat)>>,
    cars: Query<&Transform, With<Car>>,
    space: SpatialQuery,
    mut players: Query<(&mut FirstPerson, &Transform), Without<Car>>,
) {
    let now = seat.0.map(|(car, _, seat)| (car, seat));
    let before = std::mem::replace(&mut *last, now);
    if now == before {
        return;
    }
    let Ok((mut fp, camera)) = players.single_mut() else {
        return;
    };
    let (yaw, pitch, _) = camera.rotation.to_euler(EulerRot::YXZ);
    (fp.yaw, fp.pitch, fp.zoom, fp.height) = (yaw, pitch, 0.0, None);
    match now {
        Some((car, Seat::Driver)) => {
            (fp.yaw, fp.pitch) = (0.0, 0.0);
            if let Ok(car) = cars.get(car) {
                fp.chase_yaw = heading(car);
            }
        }
        Some((_, Seat::Gunner)) => {}
        None => {
            fp.pitch = fp.pitch.clamp(-0.6, 0.4);
            fp.falling = 0.0;
            // Out on the driver's side, on top of whatever is there. The car
            // may be gone already, together with the game.
            let Some(car) = before.and_then(|b| cars.get(b.0).ok()) else {
                fp.feet = camera.translation - Vec3::Y * EYE_HEIGHT;
                return;
            };
            let filter = SpatialQueryFilter::from_mask([Layer::Ground, Layer::Car]);
            let beside = [Vec3::X * -1.7, Vec3::X * 1.7, Vec3::Z * 3.2]
                .map(|side| car.translation + Quat::from_rotation_y(heading(car)) * side);
            let ground = |p: Vec3| {
                let hit = space.cast_ray(p + Vec3::Y * 2.0, Dir3::NEG_Y, 30.0, true, &filter)?;
                Some(p + Vec3::Y * (2.0 - hit.distance))
            };
            fp.feet = beside
                .into_iter()
                .filter_map(ground)
                // Not onto a rock or another car, if there is a choice.
                .min_by_key(|p| ((p.y - car.translation.y).max(0.0) * 4.0) as u32)
                .unwrap_or(beside[0]);
        }
    }
}

fn heading(car: &Transform) -> f32 {
    let ahead = car.forward();
    (-ahead.x).atan2(-ahead.z)
}

fn buttons(
    net: Res<Net>,
    menu: Res<Menu>,
    seat: Res<MySeat>,
    gamepads: Query<&Gamepad>,
    cars: Query<(&Car, &Transform)>,
    players: Query<&FirstPerson>,
    mut options: ResMut<Options>,
    mut prompt: ResMut<Prompt>,
    mut requests: MessageWriter<SeatRequest>,
    mut last_menu: Local<bool>,
) {
    let was_open = std::mem::replace(&mut *last_menu, menu.is_open());
    let pressed = |b| !was_open && gamepads.iter().any(|g| g.just_pressed(b));
    let mut offer = None;
    if playing(&net, &menu) {
        match seat.0 {
            Some((_, car, sitting)) => {
                if pressed(GamepadButton::West) {
                    requests.write(SeatRequest::Leave);
                } else if pressed(GamepadButton::North) {
                    let other = match sitting {
                        Seat::Driver => Seat::Gunner,
                        Seat::Gunner => Seat::Driver,
                    };
                    requests.write(SeatRequest::Take {
                        car: car.id,
                        seat: other,
                    });
                }
                if pressed(GamepadButton::DPadDown) {
                    requests.write(SeatRequest::SetUpright);
                }
                if pressed(GamepadButton::RightThumb) && sitting == Seat::Driver {
                    options.chase = !options.chase;
                }
            }
            None => {
                let feet = players.single().map_or(Vec3::ZERO, |fp| fp.feet);
                offer = nearest_seat(feet, &cars);
                if let Some((car, seat)) = offer
                    && pressed(GamepadButton::West)
                {
                    requests.write(SeatRequest::Take { car, seat });
                }
            }
        }
    }
    prompt.set_if_neq(Prompt(offer));
}

/// The free seat closest to where the player stands: the front half of a car
/// is for driving, the back for the gun.
fn nearest_seat(feet: Vec3, cars: &Query<(&Car, &Transform)>) -> Option<(u8, Seat)> {
    let mut best = (REACH, None);
    for (car, at) in cars {
        for (seat, z) in [(Seat::Driver, -0.3), (Seat::Gunner, 1.7)] {
            if car.seat(seat).is_some() {
                continue;
            }
            // From the side of the car, not from its middle.
            let local = at.rotation.inverse() * (feet - at.translation);
            let away = Vec3::new((local.x.abs() - 0.9).max(0.0), local.y / 2.0, local.z - z);
            let away = away.length() / if seat == Seat::Gunner { 1.0 } else { 1.15 };
            if away < best.0 {
                best = (away, Some((car.id, seat)));
            }
        }
    }
    best.1
}

pub fn deadzone(v: Vec2) -> Vec2 {
    let len = v.length();
    if len < DEADZONE {
        Vec2::ZERO
    } else {
        // Rescale so motion starts from zero at the edge of the deadzone.
        v / len * ((len - DEADZONE) / (1.0 - DEADZONE)).min(1.0)
    }
}

fn axis(gamepads: &Query<&Gamepad>, button: GamepadButton) -> f32 {
    gamepads
        .iter()
        .map(|g| g.get(button).unwrap_or(0.0))
        .fold(0.0, f32::max)
}

fn pedals(
    net: Res<Net>,
    menu: Res<Menu>,
    seat: Res<MySeat>,
    options: Res<Options>,
    gamepads: Query<&Gamepad>,
    mut input: ResMut<DriverInput>,
    mut trigger: ResMut<Trigger>,
) {
    let mut pedals = Pedals {
        assist: options.assist,
        ..default()
    };
    trigger.0 = false;
    if playing(&net, &menu) {
        let held = |b| gamepads.iter().any(|g| g.pressed(b));
        match seat.0.map(|s| s.2) {
            Some(Seat::Driver) => {
                let x: f32 = gamepads.iter().map(|g| deadzone(g.left_stick()).x).sum();
                pedals.gas = axis(&gamepads, GamepadButton::RightTrigger2);
                pedals.brake = axis(&gamepads, GamepadButton::LeftTrigger2);
                // Finer around the middle.
                pedals.steer = x.signum() * x.abs().min(1.0).powf(1.5);
                pedals.handbrake = held(GamepadButton::South);
                trigger.0 = held(GamepadButton::RightTrigger);
            }
            Some(Seat::Gunner) => {
                trigger.0 = axis(&gamepads, GamepadButton::RightTrigger2) > 0.3
                    || held(GamepadButton::RightTrigger);
            }
            None => {}
        }
    }
    input.0 = pedals;
}

fn look(
    time: Res<Time>,
    net: Res<Net>,
    menu: Res<Menu>,
    seat: Res<MySeat>,
    gamepads: Query<&Gamepad>,
    mut players: Query<&mut FirstPerson>,
) {
    let dt = time.delta_secs();
    for mut fp in &mut players {
        let playing = playing(&net, &menu);
        let mut stick: Vec2 = gamepads.iter().map(|g| deadzone(g.right_stick())).sum();
        if !playing {
            stick = Vec2::ZERO;
        }
        // Finer around the middle, to aim.
        stick *= 0.35 + 0.65 * stick.length().min(1.0);
        let seat = seat.0.map(|s| s.2);
        let zoom = match seat {
            Some(Seat::Gunner) if playing => axis(&gamepads, GamepadButton::LeftTrigger2),
            _ => 0.0,
        };
        fp.zoom += (zoom - fp.zoom) * (1.0 - (-14.0 * dt).exp());
        let speed = LOOK_SPEED * (1.0 - 0.6 * fp.zoom);
        fp.yaw -= stick.x * speed * dt;
        fp.pitch = (fp.pitch + stick.y * speed * dt).clamp(-1.5, 1.5);
        if seat == Some(Seat::Driver) {
            fp.pitch = fp.pitch.clamp(-0.7, 0.9);
            fp.idle = if stick == Vec2::ZERO {
                fp.idle + dt
            } else {
                0.0
            };
            if fp.idle > LOOK_BACK_AFTER {
                let ease = (-4.0 * dt).exp();
                fp.yaw = wrap(fp.yaw) * ease;
                fp.pitch *= ease;
            }
        }
    }
}

fn wrap(angle: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (angle + PI).rem_euclid(TAU) - PI
}

fn walk(
    time: Res<Time>,
    net: Res<Net>,
    menu: Res<Menu>,
    seat: Res<MySeat>,
    gamepads: Query<&Gamepad>,
    body: MoveAndSlide,
    mut players: Query<&mut FirstPerson>,
) {
    if seat.0.is_some() || !net.phase().in_game() || time.delta_secs() == 0.0 {
        return;
    }
    let mut stick: Vec2 = gamepads.iter().map(|g| deadzone(g.left_stick())).sum();
    if !playing(&net, &menu) {
        stick = Vec2::ZERO;
    }
    let sprint = axis(&gamepads, GamepadButton::RightTrigger2);
    let speed = WALK_SPEED + (SPRINT_SPEED - WALK_SPEED) * sprint;
    let shape = Collider::capsule(RADIUS, TALL - 2.0 * RADIUS);
    let filter = SpatialQueryFilter::from_mask([Layer::Ground, Layer::Car]);
    let middle = Vec3::Y * TALL / 2.0;
    for mut fp in &mut players {
        let turn = Quat::from_rotation_y(fp.yaw);
        let step = (turn * Vec3::new(stick.x, 0.0, -stick.y)).clamp_length_max(1.0) * speed;
        fp.falling = (fp.falling - tsb_sim::GRAVITY * time.delta_secs()).max(-40.0);
        let moved = body.move_and_slide(
            &shape,
            fp.feet + middle,
            Quat::IDENTITY,
            step + Vec3::Y * fp.falling,
            time.delta(),
            &MoveAndSlideConfig::default(),
            &filter,
            |_| MoveAndSlideHitResponse::Accept,
        );
        let mut feet = moved.position - middle;
        // Stay on the ground when walking downhill, and do not slide on slopes.
        let below = body
            .spatial_query
            .cast_ray(feet + Vec3::Y, Dir3::NEG_Y, 1.45, true, &filter);
        if let Some(hit) = below
            && fp.falling <= 0.0
            && hit.normal.y > 0.6
        {
            feet.y = feet.y.max(feet.y + 1.0 - hit.distance);
            if hit.distance > 1.0 {
                feet.y = feet.y + 1.0 - hit.distance;
            }
            if stick == Vec2::ZERO {
                (feet.x, feet.z) = (fp.feet.x, fp.feet.z);
                // Unless something pushes, such as a car.
                let pushed = moved.position - middle - fp.feet;
                if pushed.with_y(0.0).length() > 0.05 {
                    feet = moved.position - middle;
                }
            }
            fp.falling = 0.0;
        }
        if feet.y < -40.0 {
            feet = start_position(0) + Vec3::Y;
        }
        fp.feet = feet;
    }
}

fn place_camera(
    time: Res<Time>,
    seat: Res<MySeat>,
    options: Res<Options>,
    shake: Res<Shake>,
    space: SpatialQuery,
    cars: Query<(&Transform, &Wheels), With<Car>>,
    mut players: Query<(&mut FirstPerson, &mut Transform, &mut Projection), Without<Car>>,
) {
    let dt = time.delta_secs();
    let Ok((mut fp, mut camera, mut projection)) = players.single_mut() else {
        return;
    };
    let mut fov = FOV;
    let look = Quat::from_euler(EulerRot::YXZ, fp.yaw, fp.pitch, 0.0);
    let car = seat.0.and_then(|s| Some((s, cars.get(s.0).ok()?)));
    match car {
        None => {
            camera.rotation = look;
            camera.translation = fp.feet + Vec3::Y * EYE_HEIGHT;
        }
        Some(((_, _, Seat::Gunner), (car, _))) => {
            // The gun keeps pointing the same way however the car turns and
            // bounces; only the place moves, and that softly.
            let gun = *car * (model::GUN - Vec3::Y * RIDE_HEIGHT);
            let height = fp.height.unwrap_or(gun.y);
            let height = height + (gun.y - height) * (1.0 - (-14.0 * dt).exp());
            let height = height.clamp(gun.y - 0.3, gun.y + 0.3);
            fp.height = Some(height);
            camera.rotation = look;
            camera.translation = gun.with_y(height) + look * GUNNER_EYE;
            fov = FOV.lerp(ZOOMED_FOV, fp.zoom);
        }
        Some(((_, _, Seat::Driver), (car, wheels))) => {
            fov += 12.0 * (wheels.speed / 32.0).clamp(0.0, 1.0);
            let yaw = heading(car);
            if options.chase {
                let behind = 1.0 - (-6.0 * dt).exp();
                fp.chase_yaw += wrap(yaw - fp.chase_yaw) * behind;
                let turn = Quat::from_euler(
                    EulerRot::YXZ,
                    fp.chase_yaw + fp.yaw,
                    fp.pitch * 0.8 - 0.16,
                    0.0,
                );
                let middle = car.translation + Vec3::Y * 1.5;
                let back = turn * Vec3::Z;
                let filter = SpatialQueryFilter::from_mask(Layer::Ground);
                let room = Dir3::new(back)
                    .ok()
                    .and_then(|d| space.cast_ray(middle, d, 7.3, true, &filter))
                    .map_or(7.0, |hit| (hit.distance - 0.3).max(1.0));
                camera.translation = middle + back * room;
                camera.rotation = turn;
            } else {
                // Lean with the car, but less than it does.
                let level = Quat::from_rotation_y(yaw);
                camera.rotation = level.slerp(car.rotation, 0.55) * look;
                camera.translation = *car * (DRIVER_EYE - Vec3::Y * RIDE_HEIGHT);
            }
        }
    }
    let wobble = |f: f32| (time.elapsed_secs() * f).sin() * shake.0 * 0.02;
    camera.rotation *= Quat::from_euler(EulerRot::YXZ, wobble(47.0), wobble(61.0), 0.0);
    if let Projection::Perspective(p) = &mut *projection {
        let fov = fov.to_radians();
        if (p.fov - fov).abs() > 0.0005 {
            p.fov += (fov - p.fov) * (1.0 - (-10.0 * dt).exp());
        }
    }
}

fn tell_others(mut view: ResMut<MyView>, cams: Query<&Transform, With<FirstPerson>>) {
    if let Ok(camera) = cams.single() {
        let (yaw, pitch, _) = camera.rotation.to_euler(EulerRot::YXZ);
        view.0 = View {
            position: camera.translation,
            yaw,
            pitch,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadzone_zeroes_small_input() {
        assert_eq!(deadzone(Vec2::new(0.05, 0.05)), Vec2::ZERO);
    }

    #[test]
    fn deadzone_keeps_full_deflection() {
        let v = deadzone(Vec2::new(1.0, 0.0));
        assert!((v.x - 1.0).abs() < 1e-6);
    }

    #[test]
    fn heading_matches_yaw() {
        for yaw in [-3.0, -1.0, 0.0, 0.5, 2.0] {
            let car = Transform::from_rotation(Quat::from_rotation_y(yaw));
            assert!(wrap(heading(&car) - yaw).abs() < 1e-4);
        }
    }
}
