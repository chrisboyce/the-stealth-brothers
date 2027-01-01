//! The cars in a game: who sits where, and who decides how each one moves.
//!
//! The host hands out the seats. A car is moved by its driver's device, or by
//! the host while nobody drives. Everyone else sees it a moment in the past.
//! There it is still a solid body, held to its place by a spring, so that it
//! gives way when rammed until the news of the crash has gone round.

use crate::base::{Base, Site};
use crate::car::{self, Pedals, Wheels};
use crate::ground::Land;
use crate::ride::{Ride, ride};
use crate::{Layer, course, land};
use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::time::common_conditions::on_real_timer;
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::time::Duration;
use tsb_net::{
    LocalPlayer, Motion, Moving, Net, Origin, Phase, Player, PlayerSystems, SEND_EVERY, Senders,
    Shift, Shifting, Shown,
};

/// How quickly a car that was pushed off its place returns there.
const RETURN: f32 = 2.5;
/// A change of speed in one physics step that counts as a crash.
const KNOCK: f32 = 2.2;
/// Further off than this, it is put in its place at once.
const LOST: f32 = 9.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Seat {
    Driver,
    Gunner,
}

/// A car, and the players in it. The host decides.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Car {
    /// Never two the same at one time.
    pub id: u8,
    /// 0 and 1 are jeeps, some are in [`crate::base::Plan::cars`], and the rest in
    /// [`crate::ride`].
    pub look: u8,
    pub driver: Option<u8>,
    pub gunner: Option<u8>,
    /// Somebody who lives here is at the wheel. The host drives for them.
    pub stranger: bool,
}

impl Car {
    pub fn ride(&self) -> &'static Ride {
        ride(self.look)
    }

    pub fn seat(&self, seat: Seat) -> Option<u8> {
        match seat {
            Seat::Driver => self.driver,
            Seat::Gunner => self.gunner,
        }
    }

    fn seat_mut(&mut self, seat: Seat) -> &mut Option<u8> {
        match seat {
            Seat::Driver => &mut self.driver,
            Seat::Gunner => &mut self.gunner,
        }
    }

    pub fn seat_of(&self, player: u8) -> Option<Seat> {
        [Seat::Driver, Seat::Gunner]
            .into_iter()
            .find(|s| self.seat(*s) == Some(player))
    }

    pub(crate) fn put_out(&mut self, player: u8) {
        if let Some(seat) = self.seat_of(player) {
            *self.seat_mut(seat) = None;
        }
    }

    /// Whoever aims the gun, if it has one: the driver has it while nobody
    /// stands at it.
    pub fn shooter(&self) -> Option<u8> {
        self.gunner.or(self.driver).filter(|_| self.ride().armed)
    }
}

/// How a car moves, as told by the device that decides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(into = "Packed", from = "Packed")]
pub struct CarView {
    pub position: Vec3,
    pub rotation: Quat,
    pub velocity: Vec3,
    pub spin: Vec3,
    pub steer: f32,
    pub gas: f32,
    pub slip: f32,
    pub knocks: Knocks,
}

/// Crashes and hard landings, as counted by the device that moves the car.
/// Others cannot tell them from a bad connection by looking.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Knocks {
    /// Wraps around.
    pub count: u8,
    /// The sudden change of speed in the last one, in metres per second.
    pub strength: f32,
}

/// A [`CarView`] for the network, in whole numbers: with traffic there are many
/// of them. Exact to a millimetre, and to a sixtieth of one at arm's length.
#[derive(Serialize, Deserialize)]
struct Packed {
    position: [i32; 3],
    rotation: [i16; 4],
    velocity: [i16; 3],
    spin: [i16; 3],
    /// Steering, gas and slip.
    hands: [i8; 3],
    knocks: (u8, u8),
}

const PLACE: f32 = 1024.0;
const TURN: f32 = 32_000.0;
const SPEED: f32 = 256.0;
const SPIN: f32 = 512.0;
const HANDS: f32 = 120.0;
const STRENGTH: f32 = 4.0;

impl From<CarView> for Packed {
    fn from(view: CarView) -> Self {
        // Too large, or not a number, becomes something that is one.
        let small = |v: Vec3, by: f32| (v * by).to_array().map(|v| v.round() as i16);
        let hands = [view.steer, view.gas, view.slip];
        Self {
            position: (view.position * PLACE).to_array().map(|v| v.round() as i32),
            rotation: (view.rotation * TURN).to_array().map(|v| v.round() as i16),
            velocity: small(view.velocity, SPEED),
            spin: small(view.spin, SPIN),
            hands: hands.map(|v| (v * HANDS).round() as i8),
            knocks: (
                view.knocks.count,
                (view.knocks.strength * STRENGTH).round() as u8,
            ),
        }
    }
}

impl From<Packed> for CarView {
    fn from(packed: Packed) -> Self {
        let small = |v: [i16; 3], by: f32| Vec3::from(v.map(f32::from)) / by;
        let turn = Vec4::from(packed.rotation.map(f32::from));
        let [steer, gas, slip] = packed.hands.map(|v| f32::from(v) / HANDS);
        Self {
            position: Vec3::from(packed.position.map(|v| v as f32)) / PLACE,
            rotation: Quat::from_vec4(turn.normalize_or(Vec4::W)),
            velocity: small(packed.velocity, SPEED),
            spin: small(packed.spin, SPIN),
            steer,
            gas,
            slip,
            knocks: Knocks {
                count: packed.knocks.0,
                strength: f32::from(packed.knocks.1) / STRENGTH,
            },
        }
    }
}

impl CarView {
    fn is_sane(&self) -> bool {
        self.position.is_finite()
            && self.rotation.is_normalized()
            && self.velocity.is_finite()
            && self.spin.is_finite()
            && (self.steer + self.gas + self.slip + self.knocks.strength).is_finite()
    }
}

impl Moving for CarView {
    fn position(&self) -> Vec3 {
        self.position
    }

    fn position_mut(&mut self) -> &mut Vec3 {
        &mut self.position
    }

    fn blend(&self, to: &Self, t: f32, seconds: f32) -> Self {
        let position = if t <= 1.0 {
            // The curve that starts and ends with the right speed.
            let (t2, t3) = (t * t, t * t * t);
            self.position * (2.0 * t3 - 3.0 * t2 + 1.0)
                + self.velocity * seconds * (t3 - 2.0 * t2 + t)
                + to.position * (3.0 * t2 - 2.0 * t3)
                + to.velocity * seconds * (t3 - t2)
        } else {
            to.position + to.velocity * seconds * (t - 1.0)
        };
        let rotation = if t <= 1.0 {
            self.rotation.slerp(to.rotation, t)
        } else {
            (Quat::from_scaled_axis(to.spin * seconds * (t - 1.0)) * to.rotation).normalize()
        };
        let t = t.min(1.0);
        Self {
            position,
            rotation,
            velocity: self.velocity.lerp(to.velocity, t),
            spin: self.spin.lerp(to.spin, t),
            steer: self.steer.lerp(to.steer, t),
            gas: self.gas.lerp(to.gas, t),
            slip: self.slip.lerp(to.slip, t),
            knocks: if t < 1.0 { self.knocks } else { to.knocks },
        }
    }
}

/// The newest [`CarView`] of a car. `driver` says whose clock `time_ms` is.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct CarNews {
    driver: Option<u8>,
    pub(crate) time_ms: u32,
    /// The zero that the view is from.
    origin: Origin,
    view: CarView,
}

impl CarNews {
    fn view(&self, here: &Origin) -> CarView {
        CarView {
            position: self.view.position + here.offset(self.origin.0),
            ..self.view
        }
    }
}

/// A guest who drives tells the host about their car.
#[derive(Message, Serialize, Deserialize, Clone, Copy, Debug)]
struct MyCar {
    car: u8,
    news: CarNews,
}

/// Ask the host for a seat.
#[derive(Message, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatRequest {
    /// Also changes seats when already in a car.
    Take {
        car: u8,
        seat: Seat,
    },
    Leave,
    /// Put the car I am in back on its wheels.
    SetUpright,
}

/// From the host to the driver, whose device has to do it.
#[derive(Message, Serialize, Deserialize, Clone, Copy, Debug)]
struct PleaseSetUpright {
    car: u8,
}

/// What the local player does with the car, when at the wheel.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct DriverInput(pub Pedals);

/// The car the local player is in.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MySeat(pub Option<(Entity, Car, Seat)>);

impl MySeat {
    /// Riding along where there is no gun, with both hands free.
    pub fn rides_along(&self) -> bool {
        self.0
            .is_some_and(|s| s.2 == Seat::Gunner && !s.1.ride().armed)
    }

    pub fn drives(&self) -> Option<Entity> {
        self.0.filter(|s| s.2 == Seat::Driver).map(|s| s.0)
    }
}

/// Hold back what this device says about its car, to try out a slow connection
/// on a quick one.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct SendDelay {
    pub base: Duration,
    /// Up to this much more, different every time.
    pub jitter: Duration,
}

/// How often to tell about a car that stands still. Any slower, and others
/// would see it start to move late.
const RESTING: Duration = Duration::from_millis(95);

/// The same, when no other player is near it.
const FAR_RESTING: Duration = Duration::from_millis(900);
const FAR: f32 = 160.0;

/// How often to tell about a car with a stranger in it, by how far it is from
/// the closest other player. There are several, and they drive evenly.
fn strangers(far: f32) -> Duration {
    Duration::from_millis(match far {
        ..45.0 => 60,
        ..140.0 => 120,
        ..300.0 => 240,
        _ => 400,
    })
}

/// Slow enough to pull a stranger's door open.
pub const SLOW: f32 = 4.0;

/// On the host: a car that drives itself. Nobody can get in meanwhile, unless
/// it is a stranger's.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct AutoPilot(pub Pedals);

/// Put the cars of a depot back where they started. On the host.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct ParkAgain(pub Entity);

/// On the host, on a car that belongs to a depot.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Home(pub Entity);

/// On a car that this device moves.
#[derive(Component)]
pub struct Mine;

/// On a car that another device moves.
#[derive(Component, Default)]
struct Follows {
    /// Where the news puts it now, and the velocities that led there.
    target: Option<CarView>,
    /// Speed in the last step, while this device moves the car.
    was: Option<Vec3>,
    moved: Vec3,
    turned: Vec3,
}

/// Gas and slip of a car, for its sound and dust.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Effort {
    pub gas: f32,
    pub slip: f32,
}

#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct CarSystems;

/// Moves the cars, in `FixedUpdate`.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct MoveCars;

pub fn plugin(app: &mut App) {
    app.replicate::<Car>()
        .replicate::<CarNews>()
        .add_client_message::<MyCar>(Channel::Unreliable)
        .add_client_message::<SeatRequest>(Channel::Ordered)
        .add_server_message::<PleaseSetUpright>(Channel::Ordered)
        .add_message::<ParkAgain>()
        .init_resource::<DriverInput>()
        .init_resource::<MySeat>()
        .init_resource::<SendDelay>()
        .add_systems(Update, clear_up.after(PlayerSystems))
        .add_systems(
            Update,
            (
                park_at_bases,
                empty_seats,
                hand_out_seats,
                hear_drivers,
                build_bodies,
                find_my_seat,
                share_out,
                hear_news,
                set_upright_if_asked,
            )
                .chain()
                .in_set(CarSystems)
                .after(PlayerSystems),
        )
        .add_systems(
            FixedUpdate,
            (drive_mine, help_up, follow_news, roll_others)
                .chain()
                .in_set(MoveCars),
        )
        .add_systems(Shifting, shift)
        .add_systems(
            PostUpdate,
            tell_news
                .before(ClientSystems::Send)
                .before(ServerSystems::Send)
                .run_if(on_real_timer(SEND_EVERY)),
        );
}

/// The cars belong to one game.
pub(crate) fn clear_up(
    mut commands: Commands,
    net: Res<Net>,
    mut last: Local<Option<Phase>>,
    old: Query<Entity, With<Car>>,
) {
    let phase = net.phase();
    if last.replace(phase) == Some(phase) || matches!(phase, Phase::Guest { .. }) {
        return;
    }
    for car in &old {
        commands.entity(car).despawn();
    }
}

fn shift(by: Res<Shift>, mut cars: Query<(&mut Motion<CarView>, &mut Follows)>) {
    for (mut motion, mut follows) in &mut cars {
        motion.shift(by.0);
        if let Some(view) = &mut follows.target {
            view.position += by.0;
        }
    }
}

/// Numbers for new cars. The first two are for those on the course.
pub(crate) fn free_ids(taken: impl Iterator<Item = u8>) -> impl Iterator<Item = u8> {
    let taken: Vec<u8> = taken.collect();
    (2..=u8::MAX).filter(move |id| !taken.contains(id))
}

pub(crate) fn park(
    commands: &mut Commands,
    origin: &Origin,
    id: u8,
    look: u8,
    at: Vec3,
    heading: f32,
) -> Entity {
    let view = CarView {
        position: at + Vec3::Y * (car::RIDE_HEIGHT + 0.05),
        rotation: Quat::from_rotation_y(heading),
        ..default()
    };
    put(commands, origin, id, look, false, view)
}

pub(crate) fn put(
    commands: &mut Commands,
    origin: &Origin,
    id: u8,
    look: u8,
    stranger: bool,
    view: CarView,
) -> Entity {
    let car = Car {
        id,
        look,
        driver: None,
        gunner: None,
        stranger,
    };
    let news = CarNews {
        view,
        origin: *origin,
        ..default()
    };
    commands.spawn((Replicated, car, news)).id()
}

/// When a base wakes up or starts again.
fn park_at_bases(
    mut commands: Commands,
    origin: Res<Origin>,
    land: Res<Land>,
    mut requests: MessageReader<ParkAgain>,
    new: Query<Entity, Added<Base>>,
    sites: Query<&Site, With<Base>>,
    old: Query<(Entity, &Car, Option<&Home>)>,
    net: Res<Net>,
) {
    if net.phase() != Phase::Hosting {
        return;
    }
    let again: Vec<Entity> = requests.read().map(|r| r.0).collect();
    let taken: Vec<u8> = old.iter().map(|c| c.1.id).collect();
    let mut ids = free_ids(taken.into_iter());
    for base in new.iter().chain(again) {
        let Ok(site) = sites.get(base) else { continue };
        for (entity, ..) in old.iter().filter(|c| c.2.is_some_and(|h| h.0 == base)) {
            commands.entity(entity).despawn();
        }
        for (look, at, heading) in site.plan().cars.iter().copied() {
            // Not exactly on the ground, which may slope.
            let at = land.on_site(site, at, &origin) + Vec3::Y * 0.2;
            if let Some(id) = ids.next() {
                let car = park(&mut commands, &origin, id, look, at, site.yaw(heading));
                commands.entity(car).insert(Home(base));
            }
        }
    }
}

/// Players who left the game are no longer in a car.
fn empty_seats(net: Res<Net>, players: Query<&Player>, mut cars: Query<&mut Car>) {
    if net.phase() != Phase::Hosting {
        return;
    }
    for mut car in &mut cars {
        for seat in [Seat::Driver, Seat::Gunner] {
            if let Some(id) = car.seat(seat)
                && !players.iter().any(|p| p.id == id)
            {
                *car.seat_mut(seat) = None;
            }
        }
    }
}

fn hand_out_seats(
    mut requests: MessageReader<FromClient<SeatRequest>>,
    senders: Senders,
    mut cars: Query<&mut Car>,
    busy: Query<(Entity, &LinearVelocity), With<AutoPilot>>,
    mut upright: MessageWriter<ToClients<PleaseSetUpright>>,
) {
    let busy = busy.iter().filter_map(|(e, velocity)| {
        let car = cars.get(e).ok()?;
        Some((car.id, car.stranger, velocity.length() < SLOW))
    });
    let busy: Vec<(u8, bool, bool)> = busy.collect();
    for request in requests.read() {
        let Some(me) = senders.player(request.client_id) else {
            continue;
        };
        match request.message {
            SeatRequest::Take { car, seat } => {
                let free = |c: &Car| c.id == car && c.seat(seat).is_none();
                let Some(wanted) = cars.iter().find(|c| free(c)) else {
                    continue;
                };
                // Strangers let people ride along, and give up their seat to
                // whoever does, or gets to the door.
                let aboard = wanted.seat_of(me).is_some() || seat == Seat::Gunner;
                let refuses = |b: &(u8, bool, bool)| b.0 == car && !(b.1 && (aboard || b.2));
                if busy.iter().any(refuses) {
                    continue;
                }
                for mut c in &mut cars {
                    if let Some(old) = c.seat_of(me) {
                        *c.seat_mut(old) = None;
                    }
                    if c.id == car {
                        *c.seat_mut(seat) = Some(me);
                        c.stranger &= seat != Seat::Driver;
                    }
                }
            }
            SeatRequest::Leave => {
                for mut c in &mut cars {
                    if let Some(old) = c.seat_of(me) {
                        *c.seat_mut(old) = None;
                    }
                }
            }
            SeatRequest::SetUpright => {
                for c in cars.iter().filter(|c| c.seat_of(me).is_some()) {
                    upright.write(ToClients {
                        targets: SendTargets::All,
                        message: PleaseSetUpright { car: c.id },
                    });
                }
            }
        }
    }
}

/// On the host: what guests say about the cars they drive.
fn hear_drivers(
    mut messages: MessageReader<FromClient<MyCar>>,
    senders: Senders,
    mut cars: Query<(&Car, &mut CarNews)>,
) {
    for message in messages.read() {
        // The host's own car goes straight into `CarNews`.
        if message.client_id == ClientId::Server {
            continue;
        }
        let sender = senders.player(message.client_id);
        let MyCar { car, mut news } = message.message;
        for (c, mut known) in &mut cars {
            let newer = known.driver != sender || news.time_ms > known.time_ms;
            if c.id == car && sender.is_some() && c.driver == sender && newer && news.view.is_sane()
            {
                news.driver = sender;
                *known = news;
            }
        }
    }
}

fn build_bodies(
    mut commands: Commands,
    origin: Res<Origin>,
    new: Query<(Entity, &Car, &CarNews), Added<Car>>,
) {
    for (entity, car, news) in &new {
        let view = news.view(&origin);
        let at = Transform::from_translation(view.position).with_rotation(view.rotation);
        commands.entity(entity).insert((
            car::body(car.ride()),
            at,
            Position(at.translation),
            Rotation(at.rotation),
            LinearVelocity(view.velocity),
            AngularVelocity(view.spin),
            CollisionLayers::new(Layer::Car, LayerMask::ALL),
            Motion::<CarView>::sparse(car.stranger),
            Follows::default(),
            Effort::default(),
            Knocks::default(),
            Visibility::default(),
        ));
    }
}

fn find_my_seat(
    cars: Query<(Entity, &Car)>,
    me: Query<&Player, With<LocalPlayer>>,
    mut mine: ResMut<MySeat>,
) {
    let seat = me.single().ok().and_then(|me| {
        cars.iter()
            .find_map(|(entity, car)| Some((entity, *car, car.seat_of(me.id)?)))
    });
    if mine.0 != seat {
        mine.0 = seat;
    }
}

/// Which cars this device moves.
fn share_out(
    mut commands: Commands,
    net: Res<Net>,
    seat: Res<MySeat>,
    mut cars: Query<(Entity, &Car, &mut Motion<CarView>, &mut Follows, Has<Mine>)>,
) {
    for (entity, car, mut motion, mut follows, was_mine) in &mut cars {
        let host = net.phase() == Phase::Hosting;
        let mine = seat.drives() == Some(entity) || (host && car.driver.is_none());
        if mine == was_mine {
            continue;
        }
        let mut entity = commands.entity(entity);
        *motion = Motion::sparse(car.stranger);
        *follows = default();
        if mine {
            // Goes on from where it is drawn, at the speed it has.
            entity.insert((
                Mine,
                GravityScale(1.0),
                CollisionLayers::new(Layer::Car, LayerMask::ALL),
            ));
        } else {
            entity.remove::<Mine>();
        }
    }
}

fn hear_news(
    time: Res<Time<Virtual>>,
    origin: Res<Origin>,
    mut cars: Query<(&Car, Ref<CarNews>, &mut Motion<CarView>), Without<Mine>>,
    mut from: Local<bevy::platform::collections::HashMap<u8, Option<u8>>>,
) {
    for (car, news, mut motion) in &mut cars {
        // News from before the driver changed runs on another clock.
        if news.time_ms == 0 || news.driver != car.driver {
            continue;
        }
        if from.insert(car.id, news.driver) != Some(news.driver) {
            *motion = Motion::sparse(car.stranger);
        } else if !news.is_changed() && !motion.is_added() {
            continue;
        }
        motion.push(news.time_ms, time.elapsed_secs_f64(), news.view(&origin));
    }
}

fn set_upright_if_asked(
    mut messages: MessageReader<PleaseSetUpright>,
    mut cars: Query<
        (
            &Car,
            &mut Position,
            &mut Rotation,
            &mut LinearVelocity,
            &mut AngularVelocity,
        ),
        With<Mine>,
    >,
) {
    for message in messages.read() {
        for (c, mut at, mut turn, mut velocity, mut spin) in &mut cars {
            if c.id == message.car {
                car::set_upright(&mut at, &mut turn, &mut velocity, &mut spin);
            }
        }
    }
}

fn drive_mine(
    time: Res<Time<Fixed>>,
    space: SpatialQuery,
    seat: Res<MySeat>,
    input: Res<DriverInput>,
    land: Res<Land>,
    origin: Res<Origin>,
    mut cars: Query<
        (
            Entity,
            &Car,
            &Position,
            &Rotation,
            &mut LinearVelocity,
            &mut AngularVelocity,
            &mut Wheels,
            &mut Effort,
            &mut Knocks,
            &mut Follows,
            Option<&AutoPilot>,
        ),
        Without<RigidBodyDisabled>,
    >,
    mut held: Query<&mut Follows, With<RigidBodyDisabled>>,
) {
    // Its speed may be another one when it goes on.
    for mut follows in &mut held {
        follows.was = None;
    }
    for (
        entity,
        look,
        at,
        turn,
        mut velocity,
        mut spin,
        mut wheels,
        mut effort,
        mut knocks,
        mut follows,
        pilot,
    ) in &mut cars
    {
        // Another device moves it, and has said so.
        if follows.target.is_some() {
            continue;
        }
        if let Some(was) = follows.was.replace(velocity.0)
            && was.distance(velocity.0) > KNOCK
        {
            *knocks = Knocks {
                count: knocks.count.wrapping_add(1),
                strength: was.distance(velocity.0),
            };
        }
        let driver = (seat.drives() == Some(entity))
            .then_some(input.0)
            .or(pilot.map(|p| p.0));
        car::drive(
            &space,
            look.ride(),
            entity,
            time.delta_secs(),
            driver,
            at.0,
            turn.0,
            &mut velocity,
            &mut spin,
            &mut wheels,
        );
        let deep = land::WATER - (at.0.y - car::RIDE_HEIGHT);
        if deep > 0.0 && !course::is_here(at.0) {
            let sea = land.sea(origin.along(at.0.x));
            if sea != 0.0 {
                car::wade(time.delta_secs(), deep, sea, &mut velocity);
            }
        }
        *effort = Effort {
            gas: driver.map_or(0.0, |p| p.gas.max(p.brake * f32::from(wheels.speed < 1.0))),
            slip: wheels.slip,
        };
    }
}

/// Cars that rolled over get back on their wheels, and cars that fell out of
/// the world come back to the road.
fn help_up(
    land: Res<Land>,
    origin: Res<Origin>,
    mut cars: Query<
        (
            &Wheels,
            &mut Position,
            &mut Rotation,
            &mut LinearVelocity,
            &mut AngularVelocity,
        ),
        With<Mine>,
    >,
) {
    for (wheels, mut at, mut turn, mut velocity, mut spin) in &mut cars {
        let fell = at.0.y < land::ABYSS;
        if fell {
            at.0 = if course::is_here(at.0) {
                course::PARKING[0].0
            } else {
                let along = origin.along(at.0.x);
                land.on_ground(along, land.lane(along, true), &origin)
            };
        }
        if fell || wheels.needs_help() {
            car::set_upright(&mut at, &mut turn, &mut velocity, &mut spin);
        }
    }
}

fn roll_others(
    space: SpatialQuery,
    mut cars: Query<
        (
            Entity,
            &Car,
            &Position,
            &Rotation,
            &Follows,
            &mut Wheels,
            &mut Effort,
            &mut Knocks,
        ),
        Without<Mine>,
    >,
) {
    for (entity, look, at, turn, follows, mut wheels, mut effort, mut knocks) in &mut cars {
        if let Some(view) = follows.target {
            *effort = Effort {
                gas: view.gas,
                slip: view.slip,
            };
            knocks.set_if_neq(view.knocks);
            car::follow_ground(&space, look.ride(), entity, at.0, turn.0, &mut wheels);
            wheels.steer = view.steer;
            wheels.slip = view.slip;
            wheels.speed = view.velocity.dot(view.rotation * Vec3::NEG_Z);
        }
    }
}

/// Move the others' cars along their recent past.
fn follow_news(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut cars: Query<
        (
            Entity,
            &mut Position,
            &mut Rotation,
            &mut LinearVelocity,
            &mut AngularVelocity,
            &mut Motion<CarView>,
            &mut Follows,
            Has<RigidBodyDisabled>,
        ),
        Without<Mine>,
    >,
) {
    let dt = time.delta_secs();
    for (entity, mut at, mut turn, mut velocity, mut spin, mut motion, mut follows, held) in
        &mut cars
    {
        let Some(next) = motion.sample(time.elapsed_secs_f64()) else {
            // Nothing heard yet. `drive_mine` lets it roll meanwhile.
            continue;
        };
        let Some(now) = follows.target.replace(next) else {
            // The first news. Glide there from wherever it is.
            commands.entity(entity).insert((
                GravityScale(0.0),
                CollisionLayers::new(Layer::Car, Layer::Car),
            ));
            follows.moved = velocity.0;
            follows.turned = spin.0;
            continue;
        };
        let off = at.0 - now.position;
        // Where there is no ground it cannot move by itself.
        if held || off.length() > LOST || now.position.distance(next.position) > 3.0 {
            at.0 = next.position;
            turn.0 = next.rotation;
            velocity.0 = next.velocity;
            spin.0 = next.spin;
            follows.moved = next.velocity;
            follows.turned = next.spin;
            continue;
        }
        let shortest = |q: Quat| if q.w < 0.0 { -q } else { q }.to_scaled_axis();
        let twist = shortest(turn.0 * now.rotation.inverse());

        // Whatever speed it has beyond what the news asked for came from a crash.
        let settle =
            |extra: Vec3, off: Vec3| extra - (off * RETURN * RETURN + extra * 2.0 * RETURN) * dt;
        let mut moved = (next.position - now.position) / dt;
        // News that arrives late can correct what was guessed meanwhile. Leave
        // that to the spring, and keep the speed that the car really had, as far
        // as the playback is not slowed down.
        let known = (now.velocity + next.velocity) / 2.0;
        let played = (moved.dot(known) / known.length_squared().max(0.01)).clamp(0.0, 1.3);
        if (moved - known * played).length() * dt > 0.03 {
            moved = known * played;
        }
        let turned = shortest(next.rotation * now.rotation.inverse()) / dt;
        velocity.0 = moved + settle(velocity.0 - follows.moved, off);
        spin.0 = turned + settle(spin.0 - follows.turned, twist);
        follows.moved = moved;
        follows.turned = turned;
    }
}

fn tell_news(
    net: Res<Net>,
    time: Res<Time<Virtual>>,
    delay: Res<SendDelay>,
    origin: Res<Origin>,
    others: Query<&Shown>,
    mut cars: Query<
        (
            &Car,
            &mut CarNews,
            &Transform,
            &LinearVelocity,
            &AngularVelocity,
            &Wheels,
            &Effort,
            &Knocks,
        ),
        With<Mine>,
    >,
    mut messages: MessageWriter<MyCar>,
    mut held: Local<VecDeque<(Duration, MyCar)>>,
    mut told: Local<HashMap<u8, Duration>>,
) {
    if !net.phase().in_game() {
        held.clear();
        told.clear();
        return;
    }
    let now = time.elapsed();
    let host = net.phase() == Phase::Hosting;
    for (car, _, at, velocity, spin, wheels, effort, knocks) in &cars {
        // Free relays do not like much traffic, and most cars just stand there.
        // On its springs it always has one step's worth of falling left, 0.1 m/s.
        let rests = car.driver.is_none() && velocity.length() < 0.15 && spin.length() < 0.05;
        let last = told.entry(car.id).or_default();
        let far = |o: &Shown| o.0.position.distance(at.translation);
        let far = others.iter().map(far).fold(f32::MAX, f32::min);
        let often = match rests {
            true if far < FAR => RESTING,
            true => FAR_RESTING,
            false if car.stranger => strangers(far),
            false => Duration::ZERO,
        };
        if now.saturating_sub(*last) < often {
            continue;
        }
        *last = now;
        let news = CarNews {
            driver: car.driver,
            // Never 0, which is a car nobody has spoken about yet.
            time_ms: now.as_millis() as u32 + 1,
            origin: *origin,
            // As drawn, which is smooth, and not where physics is by now.
            view: CarView {
                position: at.translation,
                rotation: at.rotation,
                velocity: velocity.0,
                spin: spin.0,
                steer: wheels.steer,
                gas: effort.gas,
                slip: effort.slip,
                knocks: *knocks,
            },
        };
        // Any even spread will do, as long as it differs from one to the next.
        let wobble = course::random(news.time_ms as i32, i32::from(car.id), 77);
        let due = now + delay.base + delay.jitter.mul_f32(wobble);
        held.push_back((due, MyCar { car: car.id, news }));
    }
    held.retain(|(due, message)| {
        if *due > now {
            return true;
        }
        if host {
            for (car, mut news, ..) in &mut cars {
                let stale =
                    news.driver == message.news.driver && news.time_ms >= message.news.time_ms;
                if car.id == message.car && car.driver == message.news.driver && !stale {
                    *news = message.news;
                }
            }
        } else {
            messages.write(*message);
        }
        false
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_over_the_network_is_nearly_exact() {
        let view = CarView {
            position: Vec3::new(-1433.777, 12.345, 2050.123),
            rotation: Quat::from_euler(EulerRot::YXZ, 2.1, -0.2, 0.1),
            velocity: Vec3::new(-31.3, 4.0, 11.7),
            spin: Vec3::new(0.3, -2.9, 0.01),
            steer: -0.58,
            gas: 1.0,
            slip: 0.33,
            knocks: Knocks {
                count: 255,
                strength: 11.25,
            },
        };
        let there = CarView::from(Packed::from(view));
        assert!(there.is_sane());
        assert!(there.position.distance(view.position) < 0.001);
        assert!(there.rotation.angle_between(view.rotation) < 0.0005);
        assert!(there.velocity.distance(view.velocity) < 0.005);
        assert!(there.spin.distance(view.spin) < 0.003);
        assert!((there.steer - view.steer).abs() < 0.005);
        assert_eq!(there.knocks, view.knocks);
        // Nonsense becomes something harmless.
        let nonsense = CarView {
            position: Vec3::NAN,
            rotation: Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
            velocity: Vec3::INFINITY,
            ..view
        };
        assert!(CarView::from(Packed::from(nonsense)).is_sane());
    }
}
