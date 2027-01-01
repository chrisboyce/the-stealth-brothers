//! What players do on foot at a base: shoot, use the knife, use things,
//! get downed and get back up. Whoever shoots decides what was hit. The host
//! keeps count of the wounds and of what is broken.

use crate::autopilot;
use crate::base::{Alarm, Base, GateGone, Site};
use crate::car::{RIDE_HEIGHT, Wheels};
use crate::depot::{self, TANK_RADIUS};
use crate::fleet::{AutoPilot, Car, Home, Knocks, Mine, MySeat, ParkAgain, Seat};
use crate::guards::{Guard, Mood};
use crate::range::{Aim, Fired, MyShot, Struck, Trigger};
use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};
use tsb_net::{Far, LocalPlayer, MyView, Net, Origin, Phase, Player, Senders, Shown};

/// Reach of the knife, and of hands.
pub const KNIFE: f32 = 2.1;
pub const HANDS: f32 = 2.2;
/// From behind means that the guard looks away by at least this much.
const BEHIND: f32 = 0.25;
/// More than any guard can take.
const DEADLY: u8 = 200;
/// Seconds without a wound before it heals, and points healed in a second.
const HEAL_AFTER: f32 = 5.0;
const HEALING: f32 = 22.0;
/// A downed player goes back to the ridge after this many seconds.
pub const BLEED: f32 = 30.0;
/// Everybody is down: the base starts again after this many seconds.
const LOST_FOR: f32 = 4.0;
const BLAST: f32 = 10.0;
/// The fuel tanks can take this much.
const TANK_TOUGH: f32 = 90.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Gun {
    /// On the jeep.
    Car,
    #[default]
    Auto,
    Rifle,
    /// For whoever is down.
    Pistol,
}

impl Gun {
    pub fn rounds(self) -> u8 {
        match self {
            Gun::Car => 0,
            Gun::Auto => 30,
            Gun::Rifle => 5,
            Gun::Pistol => 8,
        }
    }

    /// Seconds.
    pub fn reload(self) -> f32 {
        match self {
            Gun::Car => 0.0,
            Gun::Auto => 1.7,
            Gun::Rifle => 2.4,
            Gun::Pistol => 1.5,
        }
    }

    fn between_shots(self) -> f32 {
        match self {
            Gun::Car => 1.0 / crate::range::SHOTS_PER_SECOND,
            Gun::Auto => 0.095,
            Gun::Rifle => 0.95,
            Gun::Pistol => 0.3,
        }
    }

    pub fn harm(self, head: bool) -> u8 {
        match (self, head) {
            (Gun::Auto, false) => 30,
            (Gun::Car, false) => 50,
            (Gun::Pistol, false) => 40,
            _ => DEADLY,
        }
    }

    /// Metres from which guards hear it. The rifle is a quiet one.
    pub fn loud(self) -> f32 {
        match self {
            Gun::Car => 120.0,
            Gun::Auto => 60.0,
            Gun::Rifle => 14.0,
            Gun::Pistol => 45.0,
        }
    }
}

/// The local player's guns, for use on foot.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Arms {
    pub held: Gun,
    pub auto: u8,
    pub rifle: u8,
    pub pistol: u8,
    /// What to hold once up again.
    before: Gun,
    /// Seconds left.
    pub reloading: f32,
    pub wait: f32,
    /// 0 to 1: how far the aim is off after firing or moving.
    pub shaky: f32,
}

impl Default for Arms {
    fn default() -> Self {
        Self {
            held: Gun::Auto,
            auto: Gun::Auto.rounds(),
            rifle: Gun::Rifle.rounds(),
            pistol: Gun::Pistol.rounds(),
            before: Gun::Auto,
            reloading: 0.0,
            wait: 0.0,
            shaky: 0.0,
        }
    }
}

impl Arms {
    pub fn left(&self) -> u8 {
        match self.held {
            Gun::Rifle => self.rifle,
            Gun::Pistol => self.pistol,
            _ => self.auto,
        }
    }

    fn left_mut(&mut self) -> &mut u8 {
        match self.held {
            Gun::Rifle => &mut self.rifle,
            Gun::Pistol => &mut self.pistol,
            _ => &mut self.auto,
        }
    }

    pub fn swap(&mut self) {
        self.held = match self.held {
            Gun::Rifle => Gun::Auto,
            _ => Gun::Rifle,
        };
        self.reloading = 0.0;
        self.wait = 0.35;
    }

    /// Only the pistol while down, and never while up.
    fn go_down(&mut self, down: bool) {
        if down == (self.held == Gun::Pistol) {
            return;
        }
        if down {
            self.before = std::mem::replace(&mut self.held, Gun::Pistol);
            self.pistol = Gun::Pistol.rounds();
        } else {
            self.held = self.before;
        }
        self.reloading = 0.0;
        self.wait = 0.6;
    }

    pub fn reload(&mut self) {
        if self.reloading <= 0.0 && self.left() < self.held.rounds() {
            self.reloading = self.held.reload();
        }
    }
}

/// What a player does to the world. The host makes it so. `base` is
/// [`Base::slot`].
#[derive(Message, Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Act {
    HitGuard {
        guard: u8,
        harm: u8,
        /// Nobody else hears it.
        quiet: bool,
    },
    HitTank {
        base: u8,
        tank: u8,
        harm: u8,
    },
    /// Drive through a gate or a barrier.
    SmashGate {
        base: u8,
        gate: u8,
    },
    CutAlarm {
        base: u8,
    },
    OpenStash {
        base: u8,
        stash: u8,
    },
    Revive(u8),
    /// Start the base here again. Only the host may.
    Restart,
}

/// The local player swings the knife.
#[derive(Message, Clone, Copy, Debug, Default)]
pub struct Slash;

/// Something blew up.
#[derive(Message, Serialize, Deserialize, Clone, Copy, Debug)]
pub struct Boom {
    pub at: Far,
}

/// On every player: how they are. The host decides.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Life {
    /// Up to 100. While down: the seconds left.
    pub points: u8,
    pub down: bool,
    /// Counts up whenever the player is put back at the start.
    pub again: u8,
}

impl Default for Life {
    fn default() -> Self {
        Self {
            points: 100,
            down: false,
            again: 0,
        }
    }
}

/// On the host, beside [`Life`]: the exact numbers.
#[derive(Component)]
pub(crate) struct Wounds {
    points: f32,
    /// Seconds since the last one.
    since: f32,
    down_for: f32,
}

impl Default for Wounds {
    fn default() -> Self {
        Self {
            points: 100.0,
            since: 99.0,
            down_for: 0.0,
        }
    }
}

impl Wounds {
    pub fn hurt(&mut self, harm: f32) {
        self.points -= harm;
        self.since = 0.0;
    }
}

/// Something the guards may hear. On the host.
#[derive(Message, Clone, Copy, Debug)]
pub struct Noise {
    pub at: Vec3,
    pub reach: f32,
}

/// A guard was hit. On the host.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct Hurt {
    pub guard: u8,
    pub harm: f32,
    pub quiet: bool,
    /// Where it came from.
    pub from: Vec3,
}

/// On the host, on a [`Base`]: everything that does not need sending.
#[derive(Component, Default)]
pub(crate) struct Raid {
    tanks: [f32; 2],
    /// Seconds until each tank goes up.
    fuses: [Option<f32>; 2],
    truck: Truck,
}

#[derive(Default)]
enum Truck {
    #[default]
    Waiting,
    Coming {
        stuck: f32,
        knocks: Option<u8>,
    },
    Done,
}

/// The truck's guards get in, or out. On the host.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) enum Help {
    GetsIn { base: Entity, truck: Entity },
    GetsOut { base: Entity, hurt: f32 },
}

#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct FightSystems;

pub fn plugin(app: &mut App) {
    app.replicate::<Life>()
        .add_client_message::<Act>(Channel::Ordered)
        .add_server_message::<Boom>(Channel::Ordered)
        .add_message::<Slash>()
        .add_message::<Noise>()
        .add_message::<Hurt>()
        .add_message::<Help>()
        .add_message::<StartAgain>()
        .init_resource::<Arms>()
        .add_systems(
            Update,
            (
                (shoot, stab, crash).run_if(|net: Res<Net>| net.phase().in_game()),
                feel_booms,
                (give_life, hear_acts, burn, live, start_again, call_truck)
                    .chain()
                    .run_if(|net: Res<Net>| net.phase() == Phase::Hosting),
            )
                .chain()
                .in_set(FightSystems)
                .after(crate::range::ShotSystems),
        );
}

fn is_up(me: &Query<Option<&Life>, With<LocalPlayer>>) -> bool {
    !me.single().ok().flatten().is_some_and(|l| l.down)
}

fn shoot(
    time: Res<Time>,
    trigger: Res<Trigger>,
    seat: Res<MySeat>,
    view: Res<MyView>,
    origin: Res<Origin>,
    me: Query<Option<&Life>, With<LocalPlayer>>,
    aim: Aim,
    mut arms: ResMut<Arms>,
    mut was: Local<Vec3>,
    mut count: Local<i32>,
    mut fired: MessageWriter<Fired>,
    mut shots: MessageWriter<MyShot>,
    mut acts: MessageWriter<Act>,
) {
    let dt = time.delta_secs();
    if dt == 0.0 {
        return;
    }
    let mut next = *arms;
    next.wait = (next.wait - dt).max(0.0);
    let speed = (view.0.position - std::mem::replace(&mut *was, view.0.position)).length() / dt;
    // Whoever rides along holds on well.
    let calm = match speed > 1.0 {
        true if seat.0.is_some() => 0.2,
        true => 0.45,
        false => 0.0,
    };
    next.shaky += (calm - next.shaky) * (1.0 - (-7.0 * dt).exp());
    next.go_down(!is_up(&me));
    if seat.0.is_some() && !seat.rides_along() {
        next.reloading = 0.0;
        arms.set_if_neq(next);
        return;
    }
    if next.reloading > 0.0 {
        next.reloading -= dt;
        if next.reloading <= 0.0 {
            *next.left_mut() = next.held.rounds();
        }
    } else if next.left() == 0 && next.wait <= 0.0 {
        next.reload();
    }
    if trigger.0 && next.wait <= 0.0 && next.reloading <= 0.0 && next.left() > 0 {
        *count += 1;
        let r = |salt| crate::course::random(*count, 0, salt) - 0.5;
        let off = match next.held {
            // Exact while standing still.
            Gun::Rifle => ((next.shaky - 0.05) * 0.03).max(0.0),
            Gun::Pistol => 0.006 + next.shaky * 0.02,
            _ => 0.004 + next.shaky * 0.03,
        };
        let look = Quat::from_euler(
            EulerRot::YXZ,
            view.0.yaw + r(1) * off * 2.0,
            view.0.pitch + r(2) * off * 2.0,
            0.0,
        );
        let towards = Dir3::new(look * Vec3::NEG_Z).unwrap_or(Dir3::NEG_Z);
        let (to, struck) = aim.trace(view.0.position, towards, seat.0.map(|s| s.0));
        let gun = next.held;
        fired.write(Fired {
            hit: struck.is_some(),
            to,
            gun,
        });
        shots.write(MyShot {
            to: origin.tell(to),
            gun,
        });
        if let Some(act) = struck.and_then(|s| s.act(gun)) {
            acts.write(act);
        }
        *next.left_mut() -= 1;
        next.wait = gun.between_shots();
        next.shaky = (next.shaky + 0.16).min(1.0);
    }
    arms.set_if_neq(next);
}

impl Struck {
    /// What to tell the host.
    pub(crate) fn act(self, gun: Gun) -> Option<Act> {
        match self {
            // `range` has its own message.
            Struck::Target(_) => None,
            Struck::Guard { id, head } => Some(Act::HitGuard {
                guard: id,
                harm: gun.harm(head),
                quiet: gun == Gun::Rifle,
            }),
            Struck::Tank { base, tank } => Some(Act::HitTank {
                base,
                tank,
                harm: match gun {
                    Gun::Auto | Gun::Pistol => 9,
                    Gun::Rifle => 50,
                    Gun::Car => 20,
                },
            }),
        }
    }
}

/// The guard within reach of the knife, and whether it would be from behind.
pub fn in_reach<'a>(
    feet: Vec3,
    yaw: f32,
    guards: impl Iterator<Item = (&'a Guard, &'a Transform)>,
) -> Option<(u8, bool)> {
    let ahead = Quat::from_rotation_y(yaw) * Vec3::NEG_Z;
    guards
        .filter(|(g, _)| !matches!(g.mood, Mood::Dead | Mood::Riding))
        .filter_map(|(guard, at)| {
            let to = at.translation - feet;
            let flat = to.with_y(0.0);
            let near = flat.length() < KNIFE && to.y.abs() < 1.5;
            let towards = flat.normalize_or(ahead);
            let facing = towards.dot(ahead) > 0.5 || flat.length() < 0.7;
            let behind = at.forward().dot(towards) > BEHIND && guard.mood != Mood::Fighting;
            (near && facing).then_some((flat.length(), guard.id, behind))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, id, behind)| (id, behind))
}

fn stab(
    mut slashes: MessageReader<Slash>,
    view: Res<MyView>,
    seat: Res<MySeat>,
    me: Query<Option<&Life>, With<LocalPlayer>>,
    guards: Query<(&Guard, &Transform)>,
    mut acts: MessageWriter<Act>,
) {
    if slashes.read().count() == 0 || seat.0.is_some() || !is_up(&me) {
        return;
    }
    let feet = view.0.position - Vec3::Y * 1.5;
    if let Some((guard, behind)) = in_reach(feet, view.0.yaw, guards.iter()) {
        acts.write(Act::HitGuard {
            guard,
            harm: if behind { DEADLY } else { 55 },
            quiet: behind,
        });
    }
}

/// What the car I drive runs into: guards, the gate and the tanks.
fn crash(
    time: Res<Time>,
    seat: Res<MySeat>,
    mut bases: Query<(&Base, &Site, &mut GateGone)>,
    cars: Query<(&Car, &Transform, &LinearVelocity)>,
    guards: Query<(&Guard, &Transform), Without<Car>>,
    mut acts: MessageWriter<Act>,
    mut told: Local<[f32; 2]>,
) {
    for t in &mut *told {
        *t -= time.delta_secs();
    }
    let Some((car, at, velocity)) = seat.drives().and_then(|c| cars.get(c).ok()) else {
        return;
    };
    let half = car.ride().half;
    let speed = velocity.length();
    if speed > 4.0 && told[0] <= 0.0 {
        for (guard, place) in &guards {
            let local = at.rotation.inverse() * (place.translation - at.translation);
            let under = local.x.abs() < half.x + 0.35
                && local.z.abs() < half.y + 0.45
                && local.y.abs() < 1.6;
            if under && !matches!(guard.mood, Mood::Dead | Mood::Riding) {
                acts.write(Act::HitGuard {
                    guard: guard.id,
                    harm: DEADLY,
                    quiet: false,
                });
                told[0] = 0.1;
            }
        }
    }
    let nose = at.translation + velocity.0.normalize_or_zero() * (half.y + 0.15 + speed * 0.1);
    let here = bases.iter_mut().find(|d| d.1.distance(nose) < 1.0);
    let Some((depot, site, mut gone)) = here else {
        return;
    };
    let base = depot.slot;
    let plan = site.plan();
    let nose = site.on_plan(nose);
    let middle = site.on_plan(at.translation);
    let low = at.translation.y - site.y < 2.5;
    // Its sides count too, not just its middle.
    let across = (nose - middle).normalize_or_zero().perp() * half.x;
    for (i, gate) in plan.gates.iter().enumerate() {
        let (i, bit) = (i as u8, 1 << i);
        let open = depot.is_smashed(i) || depot.is_lifted(i) || gone.0 & bit != 0;
        let hit = || {
            [0.0, -1.0, 1.0].into_iter().any(|s| {
                let side = across * s;
                gate.is_crossed(middle + side, nose + side)
            })
        };
        if !open && speed > 6.0 && low && hit() {
            gone.0 |= bit;
            let gate = i;
            acts.write(Act::SmashGate { base, gate });
        }
    }
    if speed > 9.0 && told[1] <= 0.0 && at.translation.y < depot::TANK_TALL {
        for (i, tank) in plan.tanks.iter().copied().enumerate() {
            if !depot.blown[i] && nose.distance(tank) < TANK_RADIUS + 0.8 {
                told[1] = 1.0;
                acts.write(Act::HitTank {
                    base,
                    tank: i as u8,
                    harm: DEADLY,
                });
            }
        }
    }
}

/// Throws the cars that this device moves.
fn feel_booms(
    origin: Res<Origin>,
    mut booms: MessageReader<Boom>,
    mut cars: Query<(&Position, &mut LinearVelocity, &mut AngularVelocity), With<Mine>>,
) {
    for boom in booms.read() {
        let from = origin.hear(boom.at);
        for (at, mut velocity, mut spin) in &mut cars {
            let away = at.0 - from;
            let push = 1.0 - away.length() / (BLAST * 1.6);
            if push > 0.0 {
                velocity.0 += (away.with_y(0.0).normalize_or_zero() * 9.0 + Vec3::Y * 7.0) * push;
                spin.0 += Vec3::new(away.z, 0.0, -away.x).normalize_or_zero() * 2.5 * push;
            }
        }
    }
}

fn give_life(mut commands: Commands, new: Query<Entity, (With<Player>, Without<Life>)>) {
    for player in &new {
        commands
            .entity(player)
            .insert((Life::default(), Wounds::default()));
    }
}

/// Where each player is, as the host knows it: the place of their eyes.
pub(crate) fn eyes(
    player: u8,
    local: bool,
    shown: Option<&Shown>,
    mine: &MyView,
    cars: &Query<(Entity, &Car, &Transform, &LinearVelocity)>,
) -> Option<(Vec3, Option<Entity>)> {
    let seat = cars
        .iter()
        .find_map(|(e, car, at, _)| Some((e, at, car, car.seat_of(player)?)));
    // In a car the camera may be somewhere behind it.
    if let Some((entity, at, car, seat)) = seat {
        let ride = car.ride();
        let eyes = match seat {
            _ if ride.armed => Vec3::new(0.0, if seat == Seat::Gunner { 1.5 } else { 1.0 }, 0.3),
            Seat::Driver => ride.driver - Vec3::Y * RIDE_HEIGHT,
            Seat::Gunner => ride.rider + Vec3::Y * (1.6 - RIDE_HEIGHT),
        };
        return Some((*at * eyes, Some(entity)));
    }
    let view = if local {
        Some(mine.0)
    } else {
        shown.map(|s| s.0)
    };
    view.map(|v| (v.position, None))
}

fn hear_acts(
    mut acts: MessageReader<FromClient<Act>>,
    mut shots: MessageReader<FromClient<MyShot>>,
    senders: Senders,
    view: Res<MyView>,
    origin: Res<Origin>,
    cars: Query<(Entity, &Car, &Transform, &LinearVelocity)>,
    mut bases: Query<(&mut Base, &mut Raid, &Site)>,
    mut players: Query<(
        &Player,
        &mut Life,
        &mut Wounds,
        Option<&Shown>,
        Has<LocalPlayer>,
    )>,
    mut hurt: MessageWriter<Hurt>,
    mut noise: MessageWriter<Noise>,
    mut again: MessageWriter<StartAgain>,
) {
    let place = |id: Option<u8>, players: &Query<_>| -> Option<Vec3> {
        let players: &Query<(
            &Player,
            &mut Life,
            &mut Wounds,
            Option<&Shown>,
            Has<LocalPlayer>,
        )> = players;
        let p = players.iter().find(|p| Some(p.0.id) == id)?;
        eyes(p.0.id, p.4, p.3, &view, &cars).map(|e| e.0)
    };
    for shot in shots.read() {
        if let Some(at) = place(senders.player(shot.client_id), &players) {
            let reach = shot.message.gun.loud();
            noise.write(Noise { at, reach });
        }
        noise.write(Noise {
            at: origin.hear(shot.message.to),
            reach: 7.0,
        });
    }
    for act in acts.read() {
        let by = senders.player(act.client_id);
        let from = place(by, &players).unwrap_or_default();
        match act.message {
            Act::HitGuard { guard, harm, quiet } => {
                hurt.write(Hurt {
                    guard,
                    harm: f32::from(harm),
                    quiet,
                    from,
                });
            }
            Act::HitTank { base, tank, harm } => {
                let i = usize::from(tank);
                if let Some((depot, mut raid, _)) = bases.iter_mut().find(|d| d.0.slot == base)
                    && i < 2
                    && !depot.blown[i]
                    && raid.fuses[i].is_none()
                {
                    raid.tanks[i] += f32::from(harm);
                    if raid.tanks[i] >= TANK_TOUGH {
                        raid.fuses[i] = Some(0.0);
                    }
                }
            }
            Act::SmashGate { base, gate } => {
                let i = usize::from(gate);
                if let Some((mut depot, _, site)) = bases.iter_mut().find(|d| d.0.slot == base)
                    && let Some(gate) = site.plan().gates.get(i)
                {
                    depot.smashed |= 1 << i;
                    noise.write(Noise {
                        at: site.place(gate.middle(), 1.0),
                        reach: 90.0,
                    });
                }
            }
            Act::CutAlarm { base } => {
                if let Some((mut depot, ..)) = bases.iter_mut().find(|d| d.0.slot == base)
                    && depot.alarm == Alarm::Ready
                {
                    depot.alarm = Alarm::Cut;
                }
            }
            Act::OpenStash { base, stash } => {
                if let Some((mut depot, ..)) = bases.iter_mut().find(|d| d.0.slot == base)
                    && let Some(open) = depot.opened.get_mut(usize::from(stash))
                {
                    *open = true;
                }
            }
            Act::Revive(id) => {
                if let Some(mut p) = players.iter_mut().find(|p| p.0.id == id && p.1.down) {
                    p.1.down = false;
                    *p.2 = Wounds {
                        points: 50.0,
                        ..default()
                    };
                }
            }
            Act::Restart => {
                if act.client_id == ClientId::Server {
                    again.write(StartAgain { lost: false });
                }
            }
        }
    }
}

/// The fuel tanks go up, one after the other.
fn burn(
    time: Res<Time>,
    origin: Res<Origin>,
    mut bases: Query<(&mut Base, &mut Raid, &Site)>,
    view: Res<MyView>,
    cars: Query<(Entity, &Car, &Transform, &LinearVelocity)>,
    guards: Query<(&Guard, &Transform)>,
    mut players: Query<(&Player, &mut Wounds, Option<&Shown>, Has<LocalPlayer>)>,
    mut hurt: MessageWriter<Hurt>,
    mut noise: MessageWriter<Noise>,
    mut booms: MessageWriter<ToClients<Boom>>,
) {
    for (mut depot, mut raid, site) in &mut bases {
        for (i, tank) in site.plan().tanks.iter().copied().enumerate() {
            let Some(left) = &mut raid.fuses[i] else {
                continue;
            };
            *left -= time.delta_secs();
            if *left > 0.0 {
                continue;
            }
            raid.fuses[i] = None;
            if std::mem::replace(&mut depot.blown[i], true) {
                continue;
            }
            if !depot.blown[1 - i] {
                raid.fuses[1 - i] = Some(0.45);
            }
            let at = site.place(tank, 1.5);
            booms.write(ToClients {
                targets: SendTargets::All,
                message: Boom {
                    at: origin.tell(at),
                },
            });
            noise.write(Noise { at, reach: 200.0 });
            for (guard, place) in &guards {
                // The tower comes down with its guard.
                let near = place.translation.distance(at) < BLAST;
                let up = site.plan().tower_falls
                    && guard.base() == depot.slot
                    && site.plan().is_up_there(guard.number());
                if (near || up) && guard.mood != Mood::Dead {
                    hurt.write(Hurt {
                        guard: guard.id,
                        harm: f32::from(DEADLY),
                        quiet: false,
                        from: at,
                    });
                }
            }
            for (player, mut wounds, shown, local) in &mut players {
                if let Some((eye, car)) = eyes(player.id, local, shown, &view, &cars) {
                    let share = 1.0 - eye.distance(at) / (BLAST * 1.2);
                    // A car is some protection.
                    let most = if car.is_some() { 80.0 } else { 160.0 };
                    if share > 0.0 {
                        wounds.hurt(share * most);
                    }
                }
            }
        }
    }
}

/// Wounds heal, players go down, and come back.
fn live(
    time: Res<Time>,
    mut lost_for: Local<f32>,
    mut players: Query<(&Player, &mut Life, &mut Wounds)>,
    mut cars: Query<&mut Car>,
    mut again: MessageWriter<StartAgain>,
) {
    let dt = time.delta_secs();
    for (player, mut life, mut wounds) in &mut players {
        let mut next = *life;
        if life.down {
            wounds.down_for += dt;
            if wounds.down_for > BLEED {
                *wounds = default();
                next.down = false;
                next.again = next.again.wrapping_add(1);
            }
        } else if wounds.points <= 0.0 {
            *wounds = default();
            next.down = true;
            for mut car in &mut cars {
                if car.seat_of(player.id).is_some() {
                    car.put_out(player.id);
                }
            }
        } else {
            wounds.since += dt;
            if wounds.since > HEAL_AFTER {
                wounds.points = (wounds.points + HEALING * dt).min(100.0);
            }
        }
        next.points = if next.down {
            (BLEED - wounds.down_for).ceil() as u8
        } else {
            wounds.points.ceil() as u8
        };
        life.set_if_neq(next);
    }
    let lost = !players.is_empty() && players.iter().all(|p| p.1.down);
    *lost_for = if lost { *lost_for + dt } else { 0.0 };
    if *lost_for > LOST_FOR {
        *lost_for = 0.0;
        again.write(StartAgain { lost: true });
    }
}

/// The alarm brings a truck with three more guards, once. It cannot come if
/// somebody has taken it.
fn call_truck(
    mut commands: Commands,
    time: Res<Time>,
    mut bases: Query<(Entity, &Base, &Site, &mut Raid)>,
    trucks: Query<(Entity, &Car, &Home, &Transform, &LinearVelocity, &Knocks), With<Wheels>>,
    mut help: MessageWriter<Help>,
) {
    for (base, depot, site, mut raid) in &mut bases {
        if depot.alarm != Alarm::Ringing || matches!(raid.truck, Truck::Done) {
            continue;
        }
        let truck = trucks
            .iter()
            .find(|t| t.2.0 == base && t.1.look == depot::TRUCK);
        if let Some(truck) = truck {
            drive_truck(
                &mut commands,
                &time,
                base,
                site,
                &mut raid,
                truck,
                &mut help,
            );
        }
    }
}

fn drive_truck(
    commands: &mut Commands,
    time: &Time,
    base: Entity,
    site: &Site,
    raid: &mut Raid,
    (entity, car, _, at, velocity, knocks): (
        Entity,
        &Car,
        &Home,
        &Transform,
        &LinearVelocity,
        &Knocks,
    ),
    help: &mut MessageWriter<Help>,
) {
    let Some(road) = site.plan().help else { return };
    let here = site.on_plan(at.translation);
    // How far past the place to stop it is.
    let past = (here.x - road.stop) * road.way();
    let gets_out = match &mut raid.truck {
        Truck::Waiting => {
            let home = here.distance(road.from) < 9.0;
            let ready = car.driver.is_none() && car.gunner.is_none() && home;
            raid.truck = if ready {
                help.write(Help::GetsIn {
                    base,
                    truck: entity,
                });
                Truck::Coming {
                    stuck: -2.0,
                    knocks: None,
                }
            } else {
                Truck::Done
            };
            return;
        }
        Truck::Coming { stuck, knocks: old } => {
            *stuck = if velocity.length() < 2.0 {
                *stuck + time.delta_secs()
            } else {
                stuck.min(0.0)
            };
            let hit = old.replace(knocks.count).is_some_and(|o| o != knocks.count);
            let hard = if hit { knocks.strength } else { 0.0 };
            let there = past > 0.0;
            (there || *stuck > 2.0 || hard > 5.0).then_some(hard)
        }
        Truck::Done => return,
    };
    if let Some(hard) = gets_out {
        raid.truck = Truck::Done;
        commands.entity(entity).remove::<AutoPilot>();
        help.write(Help::GetsOut {
            base,
            hurt: (hard * 9.0).min(90.0),
        });
        return;
    }
    let goal = road.stop + (past + 14.0).min(18.0) * road.way();
    let goal = site.place(Vec2::new(goal, road.y), 0.0);
    let speed = if past > -16.0 { 6.0 } else { 19.0 };
    let pedals = autopilot::drive_to(at, velocity.0, goal, speed);
    commands.entity(entity).insert(AutoPilot(pedals));
}

/// The base starts again, on the host: every one that has a player near it if
/// they are all down, and otherwise the one that the host is at.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct StartAgain {
    lost: bool,
}

fn start_again(
    mut requests: MessageReader<StartAgain>,
    mut bases: Query<(Entity, &mut Base, &Site, &mut Raid)>,
    view: Res<MyView>,
    cars: Query<(Entity, &Car, &Transform, &LinearVelocity)>,
    mut players: Query<(
        &Player,
        &mut Life,
        &mut Wounds,
        Option<&Shown>,
        Has<LocalPlayer>,
    )>,
    mut park: MessageWriter<ParkAgain>,
) {
    let Some(StartAgain { lost }) = requests.read().last().copied() else {
        return;
    };
    let places: Vec<(u8, bool, Vec3)> = players
        .iter()
        .filter_map(|p| Some((p.0.id, p.4, eyes(p.0.id, p.4, p.3, &view, &cars)?.0)))
        .collect();
    let mut back: Vec<u8> = Vec::new();
    for (base, mut depot, site, mut raid) in &mut bases {
        let near = |p: &&(u8, bool, Vec3)| site.is_near(p.2);
        if !places.iter().filter(near).any(|p| p.1 || lost) {
            continue;
        }
        back.extend(places.iter().filter(near).map(|p| p.0));
        *raid = default();
        *depot = Base {
            section: depot.section,
            slot: depot.slot,
            round: depot.round.wrapping_add(1),
            ..default()
        };
        park.write(ParkAgain(base));
    }
    for (player, mut life, mut wounds, ..) in &mut players {
        if !lost && !back.contains(&player.id) {
            continue;
        }
        *wounds = default();
        *life = Life {
            again: life.again.wrapping_add(1),
            ..default()
        };
    }
}
