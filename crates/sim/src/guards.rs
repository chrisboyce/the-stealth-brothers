//! The guards of a base. The host thinks for them and says where they are;
//! the others draw them a moment in the past, like players.

use crate::Layer;
use crate::base::{Alarm, Base, BaseKind, Site};
use crate::car::Wheels;
use crate::checkpoint;
use crate::course::random;
use crate::fight::{self, Help, Hurt, Life, Noise, Wounds};
use crate::fleet::{Car, Effort};
use crate::ground::Land;
use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::time::Duration;
use tsb_net::{
    Far, LocalPlayer, Motion, MyView, Net, Origin, Phase, Player, Shift, Shifting, Shown, View,
};

/// Enough to look smooth. Guards that stand still say nothing.
const TELL_EVERY: Duration = Duration::from_millis(66);
const EYES: f32 = 1.65;
const TOUGH: f32 = 100.0;
const WALK: f32 = 1.4;
const SEARCH: f32 = 2.6;
const RUN: f32 = 4.4;
/// How often each one looks around.
const LOOK_EVERY: f32 = 0.1;
/// Half the angle a calm guard sees, and one who knows somebody is here.
const CALM_CONE: f32 = 0.96;
const WARY_CONE: f32 = 1.5;
/// Metres at which a calm guard can just make somebody out.
const SIGHT: f32 = 75.0;
const SIGHT_LOUD: f32 = 135.0;
/// From noticing somebody to shouting: time to stop them.
const SHOUT_AFTER: f32 = 0.9;
/// Nobody seen for this long: back to their posts.
const FORGET: f32 = 25.0;
/// Points off for one bullet.
const BULLET: f32 = 8.0;

/// At the depot: the one in the tower, and how many there are. And how many
/// come later, on the truck, to any base.
pub const TOWER: u8 = 1;
pub const POSTED: u8 = 6;
pub const ON_TRUCK: u8 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mood {
    #[default]
    Calm,
    /// Heard or saw something, and is looking for it.
    Curious,
    Fighting,
    /// Running for the alarm box.
    Alarm,
    Riding,
    Dead,
}

#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Guard {
    /// Never two the same: 16 for each [`Base::slot`].
    pub id: u8,
    pub mood: Mood,
    /// How sure a calm one is of having seen somebody, 0 to 10.
    pub notice: u8,
}

impl Guard {
    /// The [`Base::slot`] of their base.
    pub fn base(&self) -> u8 {
        self.id / 16
    }

    /// Among the guards of the base.
    pub fn number(&self) -> u8 {
        self.id % 16
    }
}

/// Where a guard is, small enough to send often.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct GuardNews {
    time_ms: u32,
    /// Centimetres on the plan of the base, from [`MIDDLE`], and up.
    at: [i16; 3],
    /// In 10,000ths, on the plan.
    yaw: i16,
}

const MIDDLE: Vec2 = Vec2::new(105.0, 100.0);

impl GuardNews {
    fn new(time_ms: u32, at: &Transform, site: &Site) -> Self {
        let on_plan = site.on_plan(at.translation) - MIDDLE;
        let ahead = at.forward();
        let yaw = wrap((-ahead.x).atan2(-ahead.z) - site.yaw(0.0));
        Self {
            time_ms,
            at: [on_plan.x, on_plan.y, at.translation.y - site.y].map(|v| (v * 100.0) as i16),
            yaw: (yaw * 10_000.0) as i16,
        }
    }

    fn view(&self, site: &Site) -> View {
        let [x, y, up] = self.at.map(|v| f32::from(v) / 100.0);
        View {
            position: site.place(MIDDLE + Vec2::new(x, y), up),
            yaw: site.yaw(f32::from(self.yaw) / 10_000.0),
            pitch: 0.0,
        }
    }
}

/// A guard fires. `hit` is the player who feels it.
#[derive(Message, Serialize, Deserialize, Clone, Copy, Debug)]
pub struct GuardShot {
    pub guard: u8,
    pub to: Far,
    pub hit: Option<u8>,
}

/// A guard calls the others.
#[derive(Message, Serialize, Deserialize, Clone, Copy, Debug)]
pub struct Shout {
    pub guard: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Task {
    Post,
    /// Stop and look towards the spot. Then go there, or not.
    Turn {
        left: f32,
        go: bool,
    },
    /// Go to the spot and look around there.
    Search {
        left: f32,
        speed: f32,
    },
    Fight,
    Alarm {
        left: f32,
    },
    Ride(Entity),
}

/// On the host.
#[derive(Component)]
pub(crate) struct Brain {
    base: Entity,
    points: f32,
    task: Task,
    /// How sure they are that somebody is there, 0 to 1.
    aware: f32,
    /// Where they think somebody is.
    spot: Vec3,
    /// Whom they see now, how far away, and how quickly they become sure.
    sees: Option<(Prey, f32)>,
    unseen_for: f32,
    next_look: f32,
    shout_in: Option<f32>,
    path: Vec<Vec2>,
    goal: Vec2,
    /// The corner of their walk they head for, and how long they stay there.
    corner: usize,
    rest: f32,
    burst: u8,
    trigger: f32,
    /// Where they step to between bursts.
    dodge: Option<Vec2>,
    clock: f32,
}

impl Brain {
    fn new(base: Entity, points: f32, task: Task) -> Self {
        Self {
            base,
            points,
            task,
            aware: 0.0,
            spot: Vec3::ZERO,
            sees: None,
            unseen_for: 99.0,
            next_look: 0.0,
            shout_in: None,
            path: Vec::new(),
            goal: Vec2::ZERO,
            corner: 0,
            rest: 0.0,
            burst: 0,
            trigger: 0.0,
            dodge: None,
            clock: 0.0,
        }
    }

    fn is_free(&self) -> bool {
        !matches!(self.task, Task::Fight | Task::Alarm { .. } | Task::Ride(_))
    }

    fn turn_to(&mut self, spot: Vec3, go: bool) {
        self.spot = spot;
        self.task = Task::Turn { left: 1.1, go };
    }
}

/// A player, as the guards see them.
#[derive(Clone, Copy, Debug)]
struct Prey {
    id: u8,
    eye: Vec3,
    speed: f32,
    crouched: bool,
    car: Option<Entity>,
    /// In a car that could be a stranger's.
    disguised: bool,
}

#[derive(Resource, Default)]
struct Preys {
    now: Vec<Prey>,
    dice: i32,
}

/// On the host, on a [`Base`]: what its guards know together.
#[derive(Component, Default)]
pub(crate) struct Patrol {
    quiet_for: f32,
    spot: Vec3,
    /// Seconds until somebody runs for the alarm.
    runner_in: f32,
    /// Bodies that were found, one bit each.
    found: u32,
}

pub fn plugin(app: &mut App) {
    app.replicate::<Guard>()
        .replicate::<GuardNews>()
        .add_server_message::<GuardShot>(Channel::Unreliable)
        .add_server_message::<Shout>(Channel::Unreliable)
        .init_resource::<Preys>()
        .add_systems(Shifting, shift)
        .add_systems(
            Update,
            (
                clear_up,
                (post, find_preys, get_hurt, truck_guards, listen, look)
                    .chain()
                    .run_if(|net: Res<Net>| net.phase() == Phase::Hosting),
                (think, call_out)
                    .chain()
                    .run_if(|net: Res<Net>| net.phase() == Phase::Hosting),
                tell.run_if(on_timer(TELL_EVERY)),
                hear,
            )
                .chain()
                .after(crate::fight::FightSystems),
        );
}

fn clear_up(
    mut commands: Commands,
    net: Res<Net>,
    mut last: Local<Option<Phase>>,
    old: Query<Entity, With<Guard>>,
) {
    let phase = net.phase();
    if last.replace(phase) == Some(phase) || matches!(phase, Phase::Guest { .. }) {
        return;
    }
    for entity in &old {
        commands.entity(entity).despawn();
    }
}

fn shift(by: Res<Shift>, mut brains: Query<&mut Brain>, mut patrols: Query<&mut Patrol>) {
    for mut brain in &mut brains {
        brain.spot += by.0;
    }
    for mut patrol in &mut patrols {
        patrol.spot += by.0;
    }
}

/// Everyone to their posts when a base starts.
fn post(
    mut commands: Commands,
    mut bases: Query<(Entity, Ref<Base>, &Site, &mut Patrol)>,
    mut rounds: Local<bevy::platform::collections::HashMap<Entity, u8>>,
    old: Query<(Entity, &Guard)>,
) {
    rounds.retain(|base, _| bases.contains(*base));
    for (base, state, site, mut patrol) in &mut bases {
        if rounds.insert(base, state.round) == Some(state.round) {
            continue;
        }
        *patrol = default();
        for (entity, _) in old.iter().filter(|g| g.1.base() == state.slot) {
            commands.entity(entity).despawn();
        }
        let plan = site.plan();
        for (n, post) in plan.posts.iter().enumerate() {
            let n = n as u8;
            let up = plan.tower.filter(|t| t.0 == n).map_or(0.0, |t| t.1);
            let at = Transform::from_translation(site.place(post.walk[0], up))
                .with_rotation(Quat::from_rotation_y(site.yaw(post.yaw)));
            let brain = Brain::new(base, TOUGH, Task::Post);
            spawn(&mut commands, site, state.slot * 16 + n, at, brain);
        }
    }
}

fn spawn(commands: &mut Commands, site: &Site, id: u8, at: Transform, brain: Brain) {
    let mood = match brain.task {
        Task::Ride(_) => Mood::Riding,
        _ => Mood::Calm,
    };
    let guard = Guard {
        id,
        mood,
        notice: 0,
    };
    let news = GuardNews::new(1, &at, site);
    commands.spawn((Replicated, guard, news, at, brain));
}

fn find_preys(
    time: Res<Time>,
    mine: Res<MyView>,
    space: SpatialQuery,
    sites: Query<&Site, With<Base>>,
    cars: Query<(Entity, &Car, &Transform, &LinearVelocity)>,
    efforts: Query<(&Effort, &Wheels)>,
    players: Query<(&Player, &Life, Option<&Shown>, Has<LocalPlayer>)>,
    mut preys: ResMut<Preys>,
    mut speeds: Local<bevy::platform::collections::HashMap<u8, (Vec3, f32)>>,
    mut next_step: Local<f32>,
    mut noise: MessageWriter<Noise>,
) {
    let dt = time.delta_secs().max(0.001);
    preys.now.clear();
    *next_step -= dt;
    let heard = *next_step <= 0.0;
    if heard {
        *next_step = 0.3;
    }
    for (player, life, shown, local) in &players {
        let Some((eye, car)) = fight::eyes(player.id, local, shown, &mine, &cars) else {
            continue;
        };
        if life.down || !sites.iter().any(|s| s.is_near(eye)) {
            continue;
        }
        let known = speeds.entry(player.id).or_insert((eye, 0.0));
        let now = (eye - known.0).with_y(0.0).length() / dt;
        // Not when put back at the start.
        let now = if now > 60.0 { 0.0 } else { now };
        *known = (eye, known.1 + (now - known.1) * (1.0 - (-8.0 * dt).exp()));
        let speed = known.1;
        let filter = SpatialQueryFilter::from_mask(Layer::Ground);
        let below = space.cast_ray(eye, Dir3::NEG_Y, 3.0, true, &filter);
        let crouched = car.is_none() && below.is_some_and(|hit| hit.distance < 1.35);
        if heard {
            let reach = match car.and_then(|c| efforts.get(c).ok()) {
                Some((effort, wheels)) => {
                    let working = (wheels.speed.abs() / 20.0).min(1.0).max(effort.gas);
                    if working > 0.1 {
                        14.0 + 34.0 * working
                    } else {
                        0.0
                    }
                }
                None if crouched => 0.0,
                None if speed > 6.5 => 13.0,
                None if speed > 1.5 => 4.5,
                None => 0.0,
            };
            if reach > 0.0 {
                noise.write(Noise { at: eye, reach });
            }
        }
        preys.now.push(Prey {
            id: player.id,
            eye,
            speed,
            crouched,
            car,
            disguised: car
                .and_then(|c| cars.get(c).ok())
                .is_some_and(|c| checkpoint::is_disguise(c.1)),
        });
    }
}

fn get_hurt(
    mut hurts: MessageReader<Hurt>,
    mut guards: Query<(&mut Guard, &mut Brain, &Transform)>,
    mut noise: MessageWriter<Noise>,
) {
    for hurt in hurts.read() {
        for (mut guard, mut brain, at) in &mut guards {
            if guard.id != hurt.guard || guard.mood == Mood::Dead {
                continue;
            }
            brain.points -= hurt.harm;
            if brain.points <= 0.0 {
                guard.mood = Mood::Dead;
                guard.notice = 0;
                if !hurt.quiet {
                    noise.write(Noise {
                        at: at.translation,
                        reach: 18.0,
                    });
                }
            } else {
                brain.spot = hurt.from;
                brain.aware = 1.0;
            }
        }
    }
}

/// The number of the first one who comes later.
fn posted(site: &Site) -> u8 {
    site.plan().posts.len() as u8
}

fn truck_guards(
    mut commands: Commands,
    mut help: MessageReader<Help>,
    bases: Query<(&Base, &Site, &Patrol)>,
    trucks: Query<&Transform, (With<Car>, Without<Guard>)>,
    mut guards: Query<(&Guard, &mut Brain, &mut Transform)>,
) {
    for help in help.read() {
        match *help {
            Help::GetsIn { base, truck } => {
                let Ok((state, site, _)) = bases.get(base) else {
                    continue;
                };
                for i in 0..ON_TRUCK {
                    let at = trucks.get(truck).copied().unwrap_or_default();
                    let brain = Brain::new(base, TOUGH, Task::Ride(truck));
                    let id = state.slot * 16 + posted(site) + i;
                    spawn(&mut commands, site, id, at, brain);
                }
            }
            Help::GetsOut { base, hurt } => {
                let Ok((_, site, patrol)) = bases.get(base) else {
                    continue;
                };
                for (guard, mut brain, mut at) in &mut guards {
                    let Task::Ride(truck) = brain.task else {
                        continue;
                    };
                    if brain.base != base {
                        continue;
                    }
                    let side = f32::from(guard.number() - posted(site)) - 1.0;
                    if let Ok(truck) = trucks.get(truck) {
                        let back = truck.back().with_y(0.0).normalize_or(Vec3::X);
                        let out = truck.translation + back * (3.4 + side.abs());
                        let out = out + back.cross(Vec3::Y) * side * 1.8;
                        let plan = site.on_plan(out);
                        let plan = if site.plan().nav.can_stand(plan) {
                            plan
                        } else {
                            site.on_plan(truck.translation) + Vec2::new(0.0, 2.5 + side)
                        };
                        at.translation = site.on_ground(plan);
                    }
                    brain.points -= hurt;
                    brain.aware = 0.6;
                    brain.spot = patrol.spot;
                    brain.task = Task::Search {
                        left: 9.0,
                        speed: RUN,
                    };
                }
            }
        }
    }
}

fn listen(mut noises: MessageReader<Noise>, mut guards: Query<(&Guard, &mut Brain, &Transform)>) {
    for noise in noises.read() {
        for (guard, mut brain, at) in &mut guards {
            let far = at.translation.distance(noise.at);
            if guard.mood == Mood::Dead || far > noise.reach || !brain.is_free() {
                continue;
            }
            brain.aware = brain.aware.max(0.5);
            match brain.task {
                // Already on the way to something.
                Task::Turn { .. } | Task::Search { .. } => brain.spot = noise.at,
                _ => brain.turn_to(noise.at, true),
            }
        }
    }
}

/// Whether there is nothing but fences between two points.
fn can_see(space: &SpatialQuery, from: Vec3, to: Vec3, not: Option<Entity>) -> bool {
    let filter =
        SpatialQueryFilter::from_mask([Layer::Ground, Layer::Car]).with_excluded_entities(not);
    let way = to - from;
    let Ok(towards) = Dir3::new(way) else {
        return true;
    };
    space
        .cast_ray(from, towards, way.length(), true, &filter)
        .is_none()
}

fn look(
    time: Res<Time>,
    space: SpatialQuery,
    land: Res<Land>,
    origin: Res<Origin>,
    preys: Res<Preys>,
    mut bases: Query<(Entity, &Base, &Site, &mut Patrol)>,
    mut guards: Query<(&mut Guard, &mut Brain, &Transform)>,
) {
    let dt = time.delta_secs();
    for (base, state, site, mut patrol) in &mut bases {
        let loud = state.loud;
        patrol.quiet_for += dt;
        let bodies: Vec<(u8, Vec3)> = guards
            .iter()
            .filter(|g| g.1.base == base && g.0.mood == Mood::Dead)
            .filter(|g| patrol.found & (1 << g.0.number()) == 0)
            .map(|g| (g.0.number(), g.2.translation + Vec3::Y * 0.4))
            .collect();
        let mut found = None;
        for (mut guard, mut brain, at) in &mut guards {
            if brain.base != base {
                continue;
            }
            if guard.mood == Mood::Dead || matches!(brain.task, Task::Ride(_)) {
                continue;
            }
            brain.next_look -= dt;
            if brain.next_look <= 0.0 {
                brain.next_look = LOOK_EVERY;
                let eye = at.translation + Vec3::Y * EYES;
                let ahead = at.forward();
                let wary = loud || brain.aware >= 0.5;
                let cone = if wary { WARY_CONE } else { CALM_CONE };
                let in_cone = |to: Vec3| {
                    let way = (to - eye).with_y(0.0).normalize_or(*ahead);
                    way.angle_between(*ahead) < cone
                };
                let fooled = !loud && site.kind == BaseKind::Checkpoint;
                let sees = preys.now.iter().filter_map(|p| {
                    if fooled && p.disguised && p.speed < checkpoint::CALM_SPEED {
                        return None;
                    }
                    let far = eye.distance(p.eye);
                    let mut range = match (loud, p.car, p.crouched) {
                        (true, ..) => SIGHT_LOUD,
                        (_, Some(_), _) => SIGHT * 1.25,
                        (_, None, true) => SIGHT * 0.55,
                        _ => SIGHT,
                    };
                    if site.plan().is_up_there(guard.number()) {
                        range += 15.0;
                    }
                    if far > range || !(in_cone(p.eye) || far < 1.2) {
                        return None;
                    }
                    let chest = p.eye - Vec3::Y * if p.crouched { 0.3 } else { 0.5 };
                    let seen = [p.eye, chest].into_iter().any(|spot| {
                        can_see(&space, eye, spot, p.car) && !land.is_screened(eye, spot, &origin)
                    });
                    let still = if p.speed < 0.5 { 0.6 } else { 1.0 };
                    let sure = (0.15 + 4.0 * (1.0 - far / range).powi(2)) * still;
                    let sure = if loud { sure.max(1.5) } else { sure };
                    seen.then_some((*p, sure, far))
                });
                brain.sees = sees
                    .min_by(|a, b| a.2.total_cmp(&b.2))
                    .map(|(p, sure, _)| (p, sure));
                let body = bodies.iter().find(|(_, spot)| {
                    eye.distance(*spot) < 24.0
                        && in_cone(*spot)
                        && can_see(&space, eye, *spot, None)
                });
                if let Some((id, spot)) = body {
                    patrol.found |= 1 << id;
                    found = Some(*spot);
                }
            }
            if let Some((prey, sure)) = brain.sees {
                brain.spot = prey.eye - Vec3::Y;
                brain.unseen_for = 0.0;
                brain.aware = (brain.aware + sure * dt).min(1.0);
                if brain.aware >= 1.0 {
                    patrol.quiet_for = 0.0;
                    patrol.spot = brain.spot;
                }
            } else {
                brain.unseen_for += dt;
                if brain.task == Task::Post {
                    brain.aware = (brain.aware - 0.2 * dt).max(0.0);
                }
            }
            let mood = match brain.task {
                _ if brain.points <= 0.0 => Mood::Dead,
                Task::Post if brain.aware < 0.3 => Mood::Calm,
                Task::Post | Task::Turn { .. } | Task::Search { .. } => Mood::Curious,
                Task::Fight => Mood::Fighting,
                Task::Alarm { .. } => Mood::Alarm,
                Task::Ride(_) => Mood::Riding,
            };
            let id = guard.id;
            guard.set_if_neq(Guard {
                id,
                mood,
                notice: (brain.aware * 10.0) as u8,
            });
        }
        // Somebody lies there: everybody searches, but nobody runs for the alarm.
        if let Some(spot) = found {
            let mut free = guards
                .iter_mut()
                .filter(|g| g.1.base == base && g.1.is_free());
            for (_, mut brain, _) in &mut free {
                brain.aware = brain.aware.max(0.6);
                brain.turn_to(spot, true);
            }
        }
    }
}

fn wrap(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

fn face(at: &mut Transform, wanted: f32, quick: f32, dt: f32) -> f32 {
    let ahead = at.forward();
    let yaw = (-ahead.x).atan2(-ahead.z);
    let off = wrap(wanted - yaw);
    at.rotation = Quat::from_rotation_y(yaw + off.clamp(-quick * dt, quick * dt));
    off.abs()
}

fn yaw_to(from: Vec3, to: Vec3) -> f32 {
    let way = to - from;
    (-way.x).atan2(-way.z)
}

/// Take a step towards a place on the plan. True once there.
fn walk(
    brain: &mut Brain,
    at: &mut Transform,
    site: &Site,
    space: &SpatialQuery,
    goal: Vec2,
    speed: f32,
    dt: f32,
) -> bool {
    let here = site.on_plan(at.translation);
    if brain.goal.distance(goal) > 1.0 {
        brain.goal = goal;
        brain.path = site.plan().nav.path(here, goal);
    }
    let Some(next) = brain.path.first().copied() else {
        // There, or there is no way.
        brain.goal = Vec2::MAX;
        return true;
    };
    let step = (next - here).clamp_length_max(speed * dt);
    face(at, site.yaw(step.y.atan2(step.x) - FRAC_PI_2), 7.0, dt);
    let now = here + step;
    let above = site.place(now, 0.0).with_y(at.translation.y + 1.2);
    let filter = SpatialQueryFilter::from_mask(Layer::Ground);
    let down = space.cast_ray(above, Dir3::NEG_Y, 6.0, true, &filter);
    at.translation = above - Vec3::Y * down.map_or(1.2, |hit| hit.distance);
    if now.distance(next) < 0.1 {
        brain.path.remove(0);
        if brain.path.is_empty() {
            brain.goal = Vec2::MAX;
            return true;
        }
    }
    false
}

fn think(
    time: Res<Time>,
    space: SpatialQuery,
    mut preys: ResMut<Preys>,
    origin: Res<Origin>,
    mut bases: Query<(&mut Base, &Site)>,
    trucks: Query<&Transform, (With<Car>, Without<Guard>)>,
    mut guards: Query<(&Guard, &mut Brain, &mut Transform)>,
    mut players: Query<(&Player, &mut Wounds)>,
    mut shots: MessageWriter<ToClients<GuardShot>>,
) {
    let dt = time.delta_secs();
    let mut dice = || {
        preys.dice = preys.dice.wrapping_add(1);
        random(preys.dice, 3, 91)
    };
    for (guard, mut brain, mut at) in &mut guards {
        let Ok((mut state, site)) = bases.get_mut(brain.base) else {
            continue;
        };
        let plan = site.plan();
        let number = guard.number();
        let fixed = plan.is_up_there(number);
        if brain.points <= 0.0 || guard.mood == Mood::Dead {
            // The tower's guard comes down with the tower.
            if fixed && plan.tower_falls && state.blown.contains(&true) && at.translation.y > 0.1 {
                at.translation.y = (at.translation.y - 7.0 * dt).max(0.0);
            }
            continue;
        }
        let brain = &mut *brain;
        brain.clock += dt;
        if brain.aware >= 1.0 && brain.is_free() {
            brain.task = Task::Fight;
            brain.trigger = 0.55;
            brain.burst = 4;
            brain.dodge = None;
            brain.shout_in = Some(SHOUT_AFTER);
        }
        match brain.task {
            Task::Ride(truck) => {
                let seat = f32::from(number - posted(site)) - 1.0;
                if let Ok(truck) = trucks.get(truck) {
                    let back = if seat == 0.0 { 1.5 } else { 0.7 };
                    at.translation = *truck * Vec3::new(seat * 0.5, 0.35, back);
                    let ahead = truck.forward();
                    at.rotation = Quat::from_rotation_y((-ahead.x).atan2(-ahead.z));
                }
            }
            Task::Post => {
                let post = plan.posts.get(usize::from(number)).unwrap_or(&plan.late);
                let (corners, yaw) = (&post.walk, site.yaw(post.yaw));
                let sweep = (brain.clock * 0.45 + f32::from(number) * 2.0).sin();
                if brain.aware >= 0.3 {
                    let spot = brain.spot;
                    brain.turn_to(spot, brain.aware > 0.6);
                } else if brain.rest > 0.0 {
                    brain.rest -= dt;
                    let facing = yaw_to(at.translation, site.place(plan.heart, 0.0));
                    face(&mut at, facing + sweep * 0.5, 1.6, dt);
                } else if fixed {
                    // Mostly the road, and now and then the rest.
                    face(&mut at, yaw - 0.35 + sweep * 0.9, 0.9, dt);
                } else {
                    let goal = corners[brain.corner % corners.len()];
                    let far = site.on_plan(at.translation).distance(goal);
                    if corners.len() == 1 && far < 0.7 {
                        face(&mut at, yaw + sweep * 0.55, 1.2, dt);
                    } else if walk(brain, &mut at, site, &space, goal, WALK, dt) {
                        brain.corner += 1;
                        brain.rest = if corners.len() == 2 { 2.6 } else { 1.2 };
                    }
                }
            }
            Task::Turn { left, go } => {
                let wanted = yaw_to(at.translation, brain.spot);
                face(&mut at, wanted, 3.0, dt);
                brain.task = match (left > 0.0, go || brain.aware > 0.6) {
                    (true, _) => Task::Turn {
                        left: left - dt,
                        go,
                    },
                    (false, true) if !fixed => Task::Search {
                        left: 5.0,
                        speed: SEARCH,
                    },
                    (false, true) if brain.clock % 9.0 > dt => brain.task,
                    _ => {
                        brain.aware = brain.aware.min(0.25);
                        Task::Post
                    }
                };
            }
            Task::Search { left, speed } => {
                let spot = site.on_plan(brain.spot);
                let far = site.on_plan(at.translation).distance(spot);
                let there = far < 1.5 || walk(brain, &mut at, site, &space, spot, speed, dt);
                if there {
                    let wanted = yaw_to(at.translation, brain.spot);
                    face(&mut at, wanted + (left * 1.4).sin() * 1.6, 2.5, dt);
                    brain.task = if left > 0.0 {
                        // Stay here, even if the spot itself is out of reach.
                        brain.spot = if far < 1.5 {
                            brain.spot
                        } else {
                            at.translation + at.forward() * 1.0
                        };
                        Task::Search {
                            left: left - dt,
                            speed,
                        }
                    } else if state.loud {
                        // Somewhere else near by.
                        let r = Vec2::new(dice() - 0.5, dice() - 0.5) * 36.0;
                        brain.spot = site.on_ground(spot + r);
                        Task::Search {
                            left: 2.0,
                            speed: SEARCH,
                        }
                    } else {
                        brain.aware = 0.0;
                        Task::Post
                    };
                }
            }
            Task::Alarm { left } => {
                let alarm = plan.alarm.unwrap_or_default();
                if state.alarm != Alarm::Ready {
                    brain.task = Task::Search {
                        left: 4.0,
                        speed: RUN,
                    };
                } else if site.on_plan(at.translation).distance(alarm) < 0.9
                    || walk(brain, &mut at, site, &space, alarm, RUN, dt)
                {
                    face(&mut at, site.yaw(PI), 7.0, dt);
                    brain.task = Task::Alarm { left: left - dt };
                    if left <= 0.0 {
                        state.alarm = Alarm::Ringing;
                    }
                }
            }
            Task::Fight => {
                let Some((prey, _)) = brain.sees else {
                    // Lost them. Look where they were.
                    if brain.unseen_for > 1.3 {
                        brain.aware = 0.6;
                        brain.task = if fixed {
                            Task::Turn {
                                left: 6.0,
                                go: false,
                            }
                        } else {
                            Task::Search {
                                left: 5.0,
                                speed: RUN * 0.85,
                            }
                        };
                    }
                    continue;
                };
                // Between bursts, step aside.
                if let Some(to) = brain.dodge {
                    if walk(brain, &mut at, site, &space, to, RUN * 0.8, dt) || brain.trigger < 0.2
                    {
                        brain.dodge = None;
                        brain.goal = Vec2::MAX;
                    }
                    brain.trigger -= dt;
                    continue;
                }
                let wanted = yaw_to(at.translation, prey.eye);
                let off = face(&mut at, wanted, 5.0, dt);
                brain.trigger -= dt;
                if brain.trigger > 0.0 || off > 0.25 {
                    continue;
                }
                let far = at.translation.distance(prey.eye);
                let hidden = if prey.crouched { 0.7 } else { 1.0 };
                let quick = if prey.speed > 6.0 { 0.55 } else { 1.0 };
                let inside = if prey.car.is_some() { 0.6 } else { 1.0 };
                let chance = 0.5 * (1.0 - far / 95.0).clamp(0.05, 1.0) * hidden * quick * inside;
                let hit = dice() < chance;
                let spread = if hit { 0.1 } else { 0.8 + far * 0.02 };
                let miss = Vec3::new(dice() - 0.5, dice() - 0.4, dice() - 0.5) * 2.0 * spread;
                shots.write(ToClients {
                    targets: SendTargets::All,
                    message: GuardShot {
                        guard: guard.id,
                        to: origin.tell(prey.eye - Vec3::Y * 0.3 + miss),
                        hit: hit.then_some(prey.id),
                    },
                });
                if hit && let Some(mut p) = players.iter_mut().find(|p| p.0.id == prey.id) {
                    p.1.hurt(BULLET);
                }
                brain.burst = brain.burst.saturating_sub(1);
                brain.trigger = 0.13;
                if brain.burst == 0 {
                    brain.burst = 3 + (dice() * 3.0) as u8;
                    brain.trigger = 0.9 + dice() * 0.8;
                    let side = Vec2::new(dice() - 0.5, dice() - 0.5) * 9.0;
                    let to = site.on_plan(at.translation) + side;
                    brain.dodge = (!fixed && plan.nav.can_stand(to)).then_some(to);
                }
            }
        }
    }
}

/// Shouts, the run for the alarm, and calming down again.
fn call_out(
    time: Res<Time>,
    mut bases: Query<(Entity, &mut Base, &Site, &mut Patrol)>,
    mut guards: Query<(&Guard, &mut Brain, &Transform)>,
    mut shouts: MessageWriter<ToClients<Shout>>,
) {
    let dt = time.delta_secs();
    for (base, mut state, site, mut patrol) in &mut bases {
        // Only the guards of this base.
        let own = |b: &Brain| b.base == base;
        let mut called = None;
        for (guard, mut brain, _) in guards.iter_mut().filter(|g| own(&g.1)) {
            let Some(left) = brain.shout_in else { continue };
            if guard.mood == Mood::Dead {
                brain.shout_in = None;
            } else if left > 0.0 {
                brain.shout_in = Some(left - dt);
            } else {
                brain.shout_in = None;
                called = Some(brain.spot);
                shouts.write(ToClients {
                    targets: SendTargets::All,
                    message: Shout { guard: guard.id },
                });
            }
        }
        if let Some(spot) = called {
            if !state.loud {
                patrol.runner_in = 1.5;
            }
            state.loud = true;
            patrol.spot = spot;
            patrol.quiet_for = 0.0;
            for (guard, mut brain, _) in guards.iter_mut().filter(|g| own(&g.1) && g.1.is_free()) {
                // Not all at once, and not all to the same place.
                let i = f32::from(guard.number());
                let aside = Vec3::new((i * 2.4).cos(), 0.0, (i * 2.4).sin()) * (2.0 + i * 0.6);
                brain.aware = brain.aware.max(0.6);
                brain.spot = spot + aside;
                brain.task = Task::Turn {
                    left: 0.3 + i * 0.12,
                    go: true,
                };
            }
        }
        let mut ours = guards.iter().filter(|g| own(g.1)).peekable();
        let cleared = ours.peek().is_some() && ours.all(|g| g.0.mood == Mood::Dead);
        if state.cleared != cleared {
            state.cleared = cleared;
        }
        if state.loud && (cleared || patrol.quiet_for > FORGET) {
            state.loud = false;
            for (_, mut brain, _) in guards.iter_mut().filter(|g| own(&g.1) && g.1.is_free()) {
                brain.aware = 0.0;
                brain.task = Task::Post;
            }
        }
        let running = guards
            .iter()
            .any(|g| own(g.1) && g.0.mood != Mood::Dead && matches!(g.1.task, Task::Alarm { .. }));
        let Some(alarm) = site.plan().alarm else {
            continue;
        };
        if !state.loud || state.alarm != Alarm::Ready {
            continue;
        }
        if running {
            // Another one tries, some time after this one is stopped.
            patrol.runner_in = 4.0;
            continue;
        }
        patrol.runner_in -= dt;
        if patrol.runner_in <= 0.0 {
            let runner = guards
                .iter_mut()
                .filter(|g| {
                    own(&g.1) && g.0.mood != Mood::Dead && !site.plan().is_up_there(g.0.number())
                })
                .filter(|g| !matches!(g.1.task, Task::Ride(_)))
                .min_by(|a, b| {
                    let far = |t: &Transform| site.on_plan(t.translation).distance(alarm);
                    far(a.2).total_cmp(&far(b.2))
                });
            if let Some((_, mut brain, _)) = runner {
                brain.task = Task::Alarm { left: 1.3 };
                brain.dodge = None;
            }
        }
    }
}

fn tell(
    net: Res<Net>,
    time: Res<Time<Virtual>>,
    sites: Query<&Site>,
    mut guards: Query<(&Transform, &mut GuardNews, &Brain)>,
) {
    if net.phase() != Phase::Hosting {
        return;
    }
    let now = time.elapsed().as_millis() as u32 + 2;
    for (at, mut news, brain) in &mut guards {
        let Ok(site) = sites.get(brain.base) else {
            continue;
        };
        let next = GuardNews::new(now, at, site);
        let moved = next.at != news.at || next.yaw.abs_diff(news.yaw) > 60;
        if moved {
            *news = next;
        }
    }
}

/// On a guest: move the guards along their recent past.
fn hear(
    mut commands: Commands,
    time: Res<Time<Virtual>>,
    bases: Query<(&Base, &Site)>,
    mut guards: Query<
        (
            Entity,
            &Guard,
            Ref<GuardNews>,
            Option<&mut Motion>,
            Option<&mut Transform>,
        ),
        Without<Brain>,
    >,
) {
    let now = time.elapsed_secs_f64();
    for (entity, guard, news, motion, at) in &mut guards {
        let base = bases.iter().find(|d| d.0.slot == guard.base());
        let Some((_, site)) = base else { continue };
        let (Some(mut motion), Some(mut at)) = (motion, at) else {
            let view = news.view(site);
            commands.entity(entity).insert((
                <Motion>::default(),
                Transform::from_translation(view.position)
                    .with_rotation(Quat::from_rotation_y(view.yaw)),
            ));
            continue;
        };
        if news.is_changed() || motion.is_added() {
            motion.push(news.time_ms, now, news.view(site));
        }
        if let Some(view) = motion.sample(now) {
            at.translation = view.position;
            at.rotation = Quat::from_rotation_y(view.yaw);
        }
    }
}
