//! The local player: walking, shooting, using things, getting in and out of
//! cars, driving, and the camera. Gamepad only; the buttons are listed in `hud.rs`.

use crate::cars::Shake;
use crate::menu::Menu;
use crate::model;
use avian3d::prelude::*;
use bevy::prelude::*;
use tsb_net::{LocalPlayer, MyView, Net, Origin, Phase, Player, Shift, Shifting, Shown, View};
use tsb_sim::base::{Alarm, Base, BaseKind, Site};
use tsb_sim::car::{Pedals, RIDE_HEIGHT};
use tsb_sim::fight::{self, Act, Arms, Gun, Life, Slash};
use tsb_sim::fleet::{CarSystems, SLOW};
use tsb_sim::ground::Map;
use tsb_sim::guards::{Guard, Mood};
use tsb_sim::range::Trigger;
use tsb_sim::ride::Ride;
use tsb_sim::traffic::Honk;
use tsb_sim::{
    Assist, Car, DriverInput, Fired, Ground, Land, Layer, MySeat, Seat, SeatRequest, Wheels,
    course, land,
};

/// Along the road, towards +X.
const AHEAD: f32 = -std::f32::consts::FRAC_PI_2;
/// A guest who cannot find the host after this long starts alone.
const GIVE_UP: f32 = 6.0;

const WALK_SPEED: f32 = 5.0;
const CROUCH_SPEED: f32 = 2.4;
/// Metres per second upwards: a good metre high.
const JUMP: f32 = 5.6;
const SPRINT_SPEED: f32 = 9.0;
/// Radians per second at full stick deflection.
const LOOK_SPEED: f32 = 2.6;
pub const EYE_HEIGHT: f32 = 1.7;
const RADIUS: f32 = 0.35;
const TALL: f32 = 1.8;
/// Crouching: the eyes, and the whole body. Lying: the eyes.
const LOW_EYES: f32 = 1.05;
const LOW: f32 = 1.2;
const LYING_EYES: f32 = 0.4;
const DEADZONE: f32 = 0.12;
const FOV: f32 = 80.0;
const ZOOMED_FOV: f32 = 42.0;
const AIMED_FOV: f32 = 55.0;
const SCOPE_FOV: f32 = 13.0;
/// Get in from this close to a seat.
const REACH: f32 = 2.6;
/// Looking around while driving goes back to straight ahead after this.
const LOOK_BACK_AFTER: f32 = 1.2;

/// The eyes of whoever stands on a car, above their feet.
const RIDER_EYES: f32 = 1.6;
/// The gunner's eyes, from the gun, turning with it.
const GUNNER_EYE: Vec3 = Vec3::new(0.0, 0.3, 0.72);

pub fn plugin(app: &mut App) {
    app.init_resource::<Options>()
        .init_resource::<Prompt>()
        .add_message::<GoTo>()
        .add_systems(Startup, spawn)
        .add_systems(
            Shifting,
            |by: Res<Shift>, mut all: Query<&mut FirstPerson>| {
                for mut fp in &mut all {
                    fp.feet += by.0;
                    if let Some((feet, _)) = &mut fp.waiting {
                        *feet += by.0;
                    }
                }
            },
        )
        .add_systems(
            Update,
            (
                enter_game,
                change_seats,
                go_to,
                find_friend,
                buttons,
                fight_buttons,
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

/// What X would do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    Seat(u8, Seat),
    /// With the number of the base.
    CutAlarm(u8),
    Stash(u8, u8),
    Revive(u8),
}

impl Offer {
    /// Seconds to hold X.
    fn takes(self) -> f32 {
        match self {
            Offer::Seat(..) => 0.0,
            Offer::CutAlarm(_) => 1.3,
            Offer::Stash(..) => 0.9,
            Offer::Revive(_) => 2.5,
        }
    }
}

/// What the buttons would do now, for the screen.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Prompt {
    pub offer: Option<Offer>,
    /// How far along X is, 0 to 1.
    pub held: f32,
    /// A guard is within reach of the knife, and does not know.
    pub stab: bool,
}

/// Take the local player somewhere at once.
#[derive(Message, Clone, Copy, Debug)]
pub struct GoTo(pub Place);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Where the highway begins.
    Highway,
    Course,
    Friend,
}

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
    /// Height of the eyes above the feet. 0 before the first frame.
    eyes: f32,
    pub crouched: bool,
    running: bool,
    grounded: bool,
    /// Metres walked, for the swing of the hands.
    walked: f32,
    /// Put here, looking this way, as soon as out of the car.
    waiting: Option<(Vec3, f32)>,
    /// On the way to the other player, for this many seconds.
    seeks: Option<f32>,
    /// For pictures: as if the zoom button was held.
    pub force_zoom: bool,
}

impl FirstPerson {
    fn at(feet: Vec3, yaw: f32) -> Self {
        Self {
            feet,
            yaw,
            eyes: EYE_HEIGHT,
            ..default()
        }
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    pub fn stride(&self) -> f32 {
        self.walked * 2.2
    }

    /// For pictures.
    pub fn put(&mut self, feet: Vec3, look_at: Vec3) {
        self.feet = feet;
        let eyes = feet + Vec3::Y * self.eyes;
        let look = Transform::from_translation(eyes).looking_at(look_at, Vec3::Y);
        (self.yaw, self.pitch, _) = look.rotation.to_euler(EulerRot::YXZ);
    }
}

fn spawn(mut commands: Commands, land: Res<Land>, origin: Res<Origin>) {
    let start = land.start(0, &origin);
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
        Transform::from_translation(start + Vec3::Y * EYE_HEIGHT),
        FirstPerson::at(start, AHEAD),
    ));
}

/// On the driving course: side by side behind the cars.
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
    land: Res<Land>,
    origin: Res<Origin>,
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
        *fp = FirstPerson::at(land.start(me.id, &origin), AHEAD);
        // A guest starts where the host is.
        fp.seeks = (me.id != 0).then_some(0.0);
    }
}

/// From the menu, or when the host puts the player back at the start.
fn go_to(
    mut wishes: MessageReader<GoTo>,
    me: Query<(&Player, &Life), With<LocalPlayer>>,
    seat: Res<MySeat>,
    mut last: Local<Option<u8>>,
    mut arms: ResMut<Arms>,
    mut requests: MessageWriter<SeatRequest>,
    land: Res<Land>,
    origin: Res<Origin>,
    sites: Query<&Site>,
    mut players: Query<&mut FirstPerson>,
) {
    let wish = wishes.read().last().copied();
    let Ok((me, life)) = me.single() else {
        *last = None;
        return;
    };
    let Ok(mut fp) = players.single_mut() else {
        return;
    };
    let again = last.replace(life.again).is_some_and(|l| l != life.again);
    let place = match wish {
        _ if again => {
            let here = fp.feet;
            let base = sites.iter().find(|s| s.is_near(here));
            Some(match base {
                Some(site) => {
                    let facing = match site.kind {
                        BaseKind::Depot | BaseKind::Farm => 0.0,
                        BaseKind::Checkpoint => std::f32::consts::PI,
                    };
                    (land.start_at(site, me.id, &origin), site.yaw(facing))
                }
                None => (land.beside_road(origin.along(here.x), &origin), AHEAD),
            })
        }
        Some(GoTo(Place::Highway)) => Some((land.start(me.id, &origin), AHEAD)),
        Some(GoTo(Place::Course)) => {
            Some((start_position(me.id) + Vec3::X * origin.local(0.0), 0.0))
        }
        Some(GoTo(Place::Friend)) => {
            fp.seeks = Some(0.0);
            if seat.0.is_some() {
                requests.write(SeatRequest::Leave);
            }
            None
        }
        None => None,
    };
    if let Some(place) = place {
        fp.waiting = Some(place);
        if seat.0.is_some() {
            requests.write(SeatRequest::Leave);
        }
    }
    if again {
        *arms = default();
    }
    if seat.0.is_none()
        && let Some((place, yaw)) = fp.waiting.take()
    {
        *fp = FirstPerson::at(place, yaw);
    }
}

/// Go to the other player: into their car, or beside them.
fn find_friend(
    time: Res<Time<Real>>,
    land: Res<Land>,
    origin: Res<Origin>,
    maps: Query<&Map>,
    seat: Res<MySeat>,
    friends: Query<(&Player, &Shown), Without<LocalPlayer>>,
    cars: Query<&Car>,
    mut requests: MessageWriter<SeatRequest>,
    mut players: Query<&mut FirstPerson>,
) {
    let Ok(mut fp) = players.single_mut() else {
        return;
    };
    let Some(waited) = fp.seeks else { return };
    let same_land = maps.single().is_ok_and(|m| m.0 == land.seed);
    if seat.0.is_some() || !same_land {
        return;
    }
    fp.seeks = Some(waited + time.delta_secs()).filter(|t| *t < GIVE_UP);
    let Some((friend, shown)) = friends.iter().next() else {
        return;
    };
    let at = shown.0.position;
    // Close already, so that the ground there gets ready.
    let ground = land.height(origin.along(at.x), at.z);
    let height = if course::is_here(at) {
        at.y - EYE_HEIGHT
    } else {
        ground
    };
    let feet = at.with_y(height.max(at.y - EYE_HEIGHT) + 0.05);
    let car = cars.iter().find(|c| c.seat_of(friend.id).is_some());
    if let Some(car) = car {
        fp.feet = feet;
        let free = [Seat::Gunner, Seat::Driver]
            .into_iter()
            .find(|s| car.seat(*s).is_none() && (*s == Seat::Gunner || !car.stranger));
        // Ask now and then, until the host has heard.
        let ask = |t: f32| (t * 3.0) as i32;
        if let Some(free) = free
            && (waited == 0.0 || ask(waited) != ask(waited + time.delta_secs()))
        {
            requests.write(SeatRequest::Take {
                car: car.id,
                seat: free,
            });
        }
        return;
    }
    *fp = FirstPerson::at(feet, shown.0.yaw);
}

/// Keep looking the same way when getting in and out.
fn change_seats(
    seat: Res<MySeat>,
    mut last: Local<Option<(Entity, Seat)>>,
    cars: Query<(&Transform, &Car)>,
    space: SpatialQuery,
    mut players: Query<(&mut FirstPerson, &Transform), Without<Car>>,
) {
    let now = seat.0.map(|(car, _, seat)| (car, seat));
    if now.is_some()
        && let Ok((mut fp, _)) = players.single_mut()
        && fp.seeks.is_some()
    {
        fp.seeks = None;
    }
    let before = std::mem::replace(&mut *last, now);
    if now == before {
        return;
    }
    let Ok((mut fp, camera)) = players.single_mut() else {
        return;
    };
    let (yaw, pitch, _) = camera.rotation.to_euler(EulerRot::YXZ);
    (fp.yaw, fp.pitch, fp.zoom, fp.height) = (yaw, pitch, 0.0, None);
    (fp.crouched, fp.running) = (false, false);
    match now {
        Some((car, Seat::Driver)) => {
            (fp.yaw, fp.pitch) = (0.0, 0.0);
            if let Ok((car, _)) = cars.get(car) {
                fp.chase_yaw = heading(car);
            }
        }
        Some((_, Seat::Gunner)) => {}
        None => {
            fp.pitch = fp.pitch.clamp(-0.6, 0.4);
            fp.falling = 0.0;
            // Out on the driver's side, on top of whatever is there. The car
            // may be gone already, together with the game.
            let Some((car, kind)) = before.and_then(|b| cars.get(b.0).ok()) else {
                fp.feet = camera.translation - Vec3::Y * EYE_HEIGHT;
                return;
            };
            let filter = SpatialQueryFilter::from_mask([Layer::Ground, Layer::Car, Layer::Fence]);
            let Ride { half, doors, .. } = kind.ride();
            let side = |x: f32| Vec3::new(x * (half.x + 0.8), 0.0, doors[0] + 0.3);
            let beside = [side(-1.0), side(1.0), Vec3::Z * (half.y + 0.95)]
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
    cars: Query<(&Car, &Transform, &Wheels)>,
    bases: Query<(&Base, &Site)>,
    lives: Query<(&Player, &Life, Option<&Shown>, Has<LocalPlayer>)>,
    players: Query<&FirstPerson>,
    time: Res<Time>,
    mut arms: ResMut<Arms>,
    mut acts: MessageWriter<Act>,
    mut held: Local<(Option<Offer>, f32)>,
    mut options: ResMut<Options>,
    mut prompt: ResMut<Prompt>,
    (mut requests, mut honks): (MessageWriter<SeatRequest>, MessageWriter<Honk>),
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
                if pressed(GamepadButton::East) && sitting == Seat::Driver {
                    honks.write(Honk);
                }
                if seat.rides_along() {
                    if pressed(GamepadButton::East) {
                        arms.reload();
                    }
                    if pressed(GamepadButton::RightTrigger) {
                        arms.swap();
                    }
                }
            }
            None => {
                let feet = players.single().map_or(Vec3::ZERO, |fp| fp.feet);
                if !lives.iter().any(|l| l.3 && l.1.down) {
                    offer = nearest_use(feet, &bases, &lives)
                        .or_else(|| nearest_seat(feet, &cars).map(|(c, s)| Offer::Seat(c, s)));
                }
                if pressed(GamepadButton::West) {
                    match offer {
                        Some(Offer::Seat(car, seat)) => {
                            requests.write(SeatRequest::Take { car, seat });
                        }
                        Some(_) => *held = (offer, 0.0),
                        None => arms.reload(),
                    }
                }
            }
        }
    }
    // Things that take a while.
    let holding = gamepads.iter().any(|g| g.pressed(GamepadButton::West));
    if offer.is_none() || held.0 != offer || !holding {
        *held = (None, 0.0);
    }
    if let Some(what) = held.0 {
        held.1 += time.delta_secs() / what.takes();
        if held.1 >= 1.0 {
            *held = (None, 0.0);
            match what {
                Offer::CutAlarm(base) => acts.write(Act::CutAlarm { base }),
                Offer::Stash(base, stash) => acts.write(Act::OpenStash { base, stash }),
                Offer::Revive(id) => acts.write(Act::Revive(id)),
                Offer::Seat(..) => unreachable!("takes no time"),
            };
        }
    }
    let next = Prompt {
        offer,
        held: held.1,
        ..*prompt
    };
    prompt.set_if_neq(next);
}

/// What can be used from here, the most urgent first.
fn nearest_use(
    feet: Vec3,
    bases: &Query<(&Base, &Site)>,
    lives: &Query<(&Player, &Life, Option<&Shown>, Has<LocalPlayer>)>,
) -> Option<Offer> {
    let near = |at: Vec3| {
        let away = at - feet;
        away.with_y(0.0).length() < fight::HANDS && away.y.abs() < 2.0
    };
    let friend = lives
        .iter()
        .find(|(_, life, shown, me)| !me && life.down && shown.is_some_and(|s| near(s.0.position)));
    if let Some((friend, ..)) = friend {
        return Some(Offer::Revive(friend.id));
    }
    let (base, site) = bases.iter().find(|d| d.1.distance(feet) < 1.0)?;
    let plan = site.plan();
    let alarm = plan.alarm.filter(|_| base.alarm == Alarm::Ready);
    if alarm.is_some_and(|at| near(site.place(at, 0.0))) {
        return Some(Offer::CutAlarm(base.slot));
    }
    let mut stashes = plan.stashes.iter().enumerate();
    stashes
        .find(|(i, at)| !base.opened[*i] && near(site.place(**at, 0.0)))
        .map(|(i, _)| Offer::Stash(base.slot, i as u8))
}

/// Swap guns, the knife, crouch, jump and run.
fn fight_buttons(
    net: Res<Net>,
    menu: Res<Menu>,
    seat: Res<MySeat>,
    gamepads: Query<&Gamepad>,
    space: SpatialQuery,
    life: Query<&Life, With<LocalPlayer>>,
    guards: Query<(&Guard, &Transform)>,
    mut arms: ResMut<Arms>,
    mut slashes: MessageWriter<Slash>,
    mut players: Query<&mut FirstPerson>,
    mut prompt: ResMut<Prompt>,
    mut last_menu: Local<bool>,
) {
    let was_open = std::mem::replace(&mut *last_menu, menu.is_open());
    let Ok(mut fp) = players.single_mut() else {
        return;
    };
    let down = life.single().is_ok_and(|l| l.down);
    if !playing(&net, &menu) || seat.0.is_some() || down || was_open {
        prompt.set_if_neq(Prompt {
            stab: false,
            ..*prompt
        });
        return;
    }
    let pressed = |b| gamepads.iter().any(|g| g.just_pressed(b));
    let stab = fight::in_reach(fp.feet, fp.yaw, guards.iter()).is_some_and(|g| g.1);
    prompt.set_if_neq(Prompt { stab, ..*prompt });
    if pressed(GamepadButton::RightTrigger) {
        slashes.write(Slash);
        arms.wait = arms.wait.max(0.35);
    }
    if pressed(GamepadButton::North) {
        arms.swap();
    }
    if pressed(GamepadButton::LeftThumb) {
        fp.running = !fp.running;
    }
    let jump = pressed(GamepadButton::South);
    let duck = pressed(GamepadButton::East);
    if fp.crouched && (duck || jump || fp.running) {
        // Only where there is room to stand.
        let filter = SpatialQueryFilter::from_mask([Layer::Ground, Layer::Car]);
        let from = fp.feet + Vec3::Y * 0.6;
        let above = space.cast_ray(from, Dir3::Y, TALL - 0.55, true, &filter);
        if above.is_none() {
            fp.crouched = false;
        } else {
            fp.running = false;
        }
    } else if duck {
        fp.crouched = true;
        fp.running = false;
    } else if jump && fp.grounded {
        fp.falling = JUMP;
        fp.grounded = false;
    }
}

/// The free seat closest to where the player stands: the front half of a car
/// is for driving, the back for the gun or to climb on. A stranger's door
/// only opens when the car is slow.
fn nearest_seat(feet: Vec3, cars: &Query<(&Car, &Transform, &Wheels)>) -> Option<(u8, Seat)> {
    let mut best = (REACH, None);
    for (car, at, wheels) in cars {
        let Ride { half, doors, .. } = car.ride();
        for (seat, z) in [(Seat::Driver, doors[0]), (Seat::Gunner, doors[1])] {
            let shut = seat == Seat::Driver && car.stranger && wheels.speed.abs() > SLOW * 0.9;
            if car.seat(seat).is_some() || shut {
                continue;
            }
            // From the side of the car, not from its middle.
            let local = at.rotation.inverse() * (feet - at.translation);
            let away = Vec3::new(
                (local.x.abs() - half.x).max(0.0),
                local.y / 2.0,
                local.z - z,
            );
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
                    || (held(GamepadButton::RightTrigger) && !seat.rides_along());
            }
            None => trigger.0 = axis(&gamepads, GamepadButton::RightTrigger2) > 0.3,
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
    arms: Res<Arms>,
    mut fired: MessageReader<Fired>,
    guards: Query<(&Guard, &Transform)>,
    mut players: Query<(&mut FirstPerson, &Transform), Without<Guard>>,
) {
    let dt = time.delta_secs();
    let kick: f32 = fired
        .read()
        .map(|f| match f.gun {
            Gun::Car => 0.0,
            Gun::Auto => 0.005,
            Gun::Rifle => 0.02,
            Gun::Pistol => 0.01,
        })
        .sum();
    for (mut fp, camera) in &mut players {
        let playing = playing(&net, &menu);
        let mut stick: Vec2 = gamepads.iter().map(|g| deadzone(g.right_stick())).sum();
        if !playing {
            stick = Vec2::ZERO;
        }
        // Finer around the middle, to aim.
        stick *= 0.35 + 0.65 * stick.length().min(1.0);
        // On foot, or riding along.
        let armed = seat.0.is_none() || seat.rides_along();
        let seat = seat.0.map(|s| s.2);
        let zoom = match seat {
            Some(Seat::Driver) => 0.0,
            _ if fp.force_zoom => 1.0,
            _ if armed && arms.reloading > 0.0 => 0.0,
            _ if playing => axis(&gamepads, GamepadButton::LeftTrigger2),
            _ => 0.0,
        };
        fp.zoom += (zoom - fp.zoom) * (1.0 - (-14.0 * dt).exp());
        let slower = match (armed, arms.held) {
            (true, Gun::Rifle) => 0.87,
            (true, _) => 0.4,
            _ => 0.6,
        };
        let mut speed = LOOK_SPEED * (1.0 - slower * fp.zoom);
        // Easier to stay on a guard than to get there: sticks are not mice.
        if armed {
            let look = Quat::from_euler(EulerRot::YXZ, fp.yaw, fp.pitch, 0.0) * Vec3::NEG_Z;
            let eyes = camera.translation;
            let on_one = guards
                .iter()
                .filter(|g| g.0.mood != Mood::Dead)
                .any(|(_, at)| {
                    let to = at.translation + Vec3::Y * 1.2 - eyes;
                    let along = to.dot(look);
                    (1.5..140.0).contains(&along) && (to - look * along).length() < 0.8
                });
            if on_one {
                speed *= 0.55;
            }
        }
        fp.pitch += kick;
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
    ground: Ground,
    land: Res<Land>,
    origin: Res<Origin>,
    life: Query<&Life, With<LocalPlayer>>,
    mut players: Query<&mut FirstPerson>,
) {
    if seat.0.is_some() || !net.phase().in_game() || time.delta_secs() == 0.0 {
        return;
    }
    let mut stick: Vec2 = gamepads.iter().map(|g| deadzone(g.left_stick())).sum();
    let down = life.single().is_ok_and(|l| l.down);
    if !playing(&net, &menu) || down {
        stick = Vec2::ZERO;
    }
    let filter = SpatialQueryFilter::from_mask([Layer::Ground, Layer::Car, Layer::Fence]);
    for mut fp in &mut players {
        // Nothing to stand on yet, just after going somewhere.
        if !ground.is_ready(fp.feet) {
            fp.falling = 0.0;
            continue;
        }
        // Running ends when the stick is let go, or with a shot.
        let shooting = axis(&gamepads, GamepadButton::RightTrigger2) > 0.3 || fp.zoom > 0.3;
        if stick.y < 0.3 || shooting {
            fp.running = false;
        }
        let speed = match () {
            _ if fp.running => SPRINT_SPEED,
            _ if fp.crouched => CROUCH_SPEED,
            _ => WALK_SPEED * (1.0 - 0.45 * fp.zoom),
        };
        let tall = if fp.crouched || down { LOW } else { TALL };
        let shape = Collider::capsule(RADIUS, tall - 2.0 * RADIUS);
        let middle = Vec3::Y * tall / 2.0;
        let eyes = match () {
            _ if down => LYING_EYES,
            _ if fp.crouched => LOW_EYES,
            _ => EYE_HEIGHT,
        };
        fp.eyes += (eyes - fp.eyes) * (1.0 - (-12.0 * time.delta_secs()).exp());
        let was_grounded = std::mem::replace(&mut fp.grounded, false);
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
        let below = body.spatial_query.cast_ray(
            feet + Vec3::Y,
            Dir3::NEG_Y,
            // Down to where it lands, not down a step it jumped off.
            if was_grounded { 1.45 } else { 1.05 },
            true,
            &filter,
        );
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
            fp.grounded = true;
        }
        // Waves carry back whoever wades out too far.
        let deep = land::WATER - feet.y;
        if deep > 1.1 && !course::is_here(feet) {
            let sea = land.sea(origin.along(feet.x));
            feet.z -= sea * 10.0 * (deep - 1.1).min(1.0) * time.delta_secs();
        }
        if feet.y < land::ABYSS {
            feet = if course::is_here(feet) {
                start_position(0)
            } else {
                land.beside_road(origin.along(feet.x), &origin) + Vec3::Y
            };
        }
        if fp.grounded {
            fp.walked += (feet - fp.feet).with_y(0.0).length();
        }
        fp.feet = feet;
    }
}

fn place_camera(
    time: Res<Time>,
    seat: Res<MySeat>,
    options: Res<Options>,
    shake: Res<Shake>,
    arms: Res<Arms>,
    space: SpatialQuery,
    cars: Query<(&Transform, &Wheels, &Car)>,
    mut players: Query<(&mut FirstPerson, &mut Transform, &mut Projection), Without<Car>>,
) {
    let dt = time.delta_secs();
    let Ok((mut fp, mut camera, mut projection)) = players.single_mut() else {
        return;
    };
    let mut fov = FOV;
    let look = Quat::from_euler(EulerRot::YXZ, fp.yaw, fp.pitch, 0.0);
    let car = seat.0.and_then(|s| Some((s, cars.get(s.0).ok()?)));
    let aimed = match arms.held {
        Gun::Rifle => SCOPE_FOV,
        _ => AIMED_FOV,
    };
    match car {
        None => {
            camera.rotation = look;
            camera.translation = fp.feet + Vec3::Y * fp.eyes;
            fov = FOV.lerp(aimed, fp.zoom);
        }
        Some(((_, _, Seat::Gunner), (car, _, kind))) => {
            // The gun keeps pointing the same way however the car turns and
            // bounces; only the place moves, and that softly.
            let ride = kind.ride();
            let (gun, eye, close) = match ride.armed {
                true => (model::GUN, look * GUNNER_EYE, ZOOMED_FOV),
                false => (ride.rider + Vec3::Y * RIDER_EYES, Vec3::ZERO, aimed),
            };
            let gun = *car * (gun - Vec3::Y * RIDE_HEIGHT);
            let height = fp.height.unwrap_or(gun.y);
            let height = height + (gun.y - height) * (1.0 - (-14.0 * dt).exp());
            let height = height.clamp(gun.y - 0.3, gun.y + 0.3);
            fp.height = Some(height);
            camera.rotation = look;
            camera.translation = gun.with_y(height) + eye;
            fov = FOV.lerp(close, fp.zoom);
        }
        Some(((_, _, Seat::Driver), (car, wheels, kind))) => {
            let ride = kind.ride();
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
                // Over the roof, and further back behind a longer one.
                let middle = car.translation + Vec3::Y * (ride.height - 0.5).max(1.3);
                let far = 4.75 + ride.half.y;
                let back = turn * Vec3::Z;
                let filter = SpatialQueryFilter::from_mask(Layer::Ground);
                let room = Dir3::new(back)
                    .ok()
                    .and_then(|d| space.cast_ray(middle, d, far + 0.3, true, &filter))
                    .map_or(far, |hit| (hit.distance - 0.3).max(1.0));
                camera.translation = middle + back * room;
                camera.rotation = turn;
            } else {
                // Lean with the car, but less than it does.
                let level = Quat::from_rotation_y(yaw);
                camera.rotation = level.slerp(car.rotation, 0.55) * look;
                camera.translation = *car * (ride.driver - Vec3::Y * RIDE_HEIGHT);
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
