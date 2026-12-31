//! The players in a game. The host keeps the list; each player decides where
//! they are themselves and says so 30 times a second.

use crate::MAX_PLAYERS;
use crate::link::{Guest, LinkSystems, Net, Phase};
use crate::motion::{Motion, View};
use crate::origin::{Far, Origin};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::time::common_conditions::on_real_timer;
use bevy_replicon::prelude::*;
use bevy_replicon::server::increment_tick;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::time::Duration;

pub const SEND_EVERY: Duration = Duration::from_nanos(1_000_000_000 / 30);
const CLOCK_EVERY: Duration = Duration::from_secs(1);
/// Host clock messages to look back over.
const CLOCK_MEMORY: usize = 10;
/// Follow the host's clock by running at most this much faster or slower.
const CLOCK_SLEW: f32 = 0.1;
/// Set the clock at once when it is further off than this.
const CLOCK_JUMP: f32 = 2.0;

/// Keeps the list of players, in `Update`.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct PlayerSystems;

#[derive(Component, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Player {
    /// 0 is the host.
    pub id: u8,
    pub name: String,
}

/// Where a player last said they are. `time_ms` is that player's own clock.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    time_ms: u32,
    position: Far,
    yaw: f32,
    pitch: f32,
}

impl Pose {
    fn new(time_ms: u32, view: View, origin: &Origin) -> Self {
        Self {
            time_ms,
            position: origin.tell(view.position),
            yaw: view.yaw,
            pitch: view.pitch,
        }
    }

    pub fn view(&self, origin: &Origin) -> View {
        View {
            position: origin.hear(self.position),
            yaw: self.yaw,
            pitch: self.pitch,
        }
    }

    fn is_sane(&self) -> bool {
        self.position.is_finite() && self.yaw.is_finite() && self.pitch.is_finite()
    }
}

#[derive(Message, Serialize, Deserialize, Clone, Copy, Debug)]
struct MyPose(Pose);

/// Tells a guest which player they are.
#[derive(Message, Serialize, Deserialize, Clone, Copy, Debug)]
struct Welcome {
    you: u8,
}

/// The host's [`WorldTime`], for guests.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug)]
struct WorldClock(f32);

/// Seconds the current game has been running. The same on every device, give
/// or take the network delay.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct WorldTime(pub f32);

/// The player on this device. The game writes it; the others see it.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct MyView(pub View);

#[derive(Component)]
pub struct LocalPlayer;

/// Where to draw another device's player now.
#[derive(Component, Clone, Copy, Debug)]
pub struct Shown(pub View);

/// On a guest's session, on the host: the player they are.
#[derive(Component)]
pub struct Controls(Entity);

/// Tells the host which player sent a message.
#[derive(SystemParam)]
pub struct Senders<'w, 's> {
    sessions: Query<'w, 's, &'static Controls>,
    players: Query<'w, 's, (&'static Player, Has<LocalPlayer>)>,
}

impl Senders<'_, '_> {
    pub fn player(&self, sender: ClientId) -> Option<u8> {
        match sender {
            ClientId::Server => self.players.iter().find(|p| p.1).map(|p| p.0.id),
            ClientId::Client(session) => {
                let Controls(player) = self.sessions.get(session).ok()?;
                self.players.get(*player).ok().map(|p| p.0.id)
            }
        }
    }
}

#[derive(Resource, Default)]
struct MyId(Option<u8>);

pub fn plugin(app: &mut App) {
    app.replicate::<Player>()
        .replicate::<Pose>()
        .replicate::<WorldClock>()
        .add_client_message::<MyPose>(Channel::Unreliable)
        .add_server_message::<Welcome>(Channel::Ordered)
        .init_resource::<WorldTime>()
        .init_resource::<MyView>()
        .init_resource::<MyId>()
        .add_observer(add_guest)
        .add_observer(remove_guest)
        .add_systems(
            Update,
            (
                phase_changed,
                receive_poses,
                read_welcome,
                find_myself,
                run_clock,
                follow_others,
            )
                .chain()
                .after(LinkSystems)
                .in_set(PlayerSystems),
        )
        .add_systems(
            PostUpdate,
            (
                send_my_pose
                    .before(ClientSystems::Send)
                    .run_if(on_real_timer(SEND_EVERY)),
                share_clock
                    .before(ServerSystems::Send)
                    .run_if(on_real_timer(CLOCK_EVERY)),
                increment_tick
                    .in_set(ServerSystems::IncrementTick)
                    .run_if(in_state(ServerState::Running))
                    .run_if(on_real_timer(SEND_EVERY)),
            ),
        );
}

/// Set up a game when hosting starts, and clear whatever is left of the last
/// one whenever this device leaves a game.
fn phase_changed(
    mut commands: Commands,
    net: Res<Net>,
    mut last: Local<Option<Phase>>,
    mut my_id: ResMut<MyId>,
    mut time: ResMut<WorldTime>,
    old: Query<Entity, Or<(With<Player>, With<WorldClock>)>>,
) {
    let phase = net.phase();
    if last.replace(phase) == Some(phase) || matches!(phase, Phase::Guest { .. }) {
        return;
    }
    for entity in &old {
        commands.entity(entity).despawn();
    }
    my_id.0 = None;
    if phase == Phase::Hosting {
        time.0 = 0.0;
        commands.spawn((Replicated, WorldClock(0.0)));
        commands.spawn((
            Replicated,
            Player {
                id: 0,
                name: net.my_name().into(),
            },
            Pose::default(),
            LocalPlayer,
        ));
    }
}

fn add_guest(
    added: On<Add<AuthorizedClient>>,
    mut commands: Commands,
    guests: Query<&Guest>,
    players: Query<&Player>,
    mut welcome: MessageWriter<ToClients<Welcome>>,
) {
    let session = added.entity;
    let name = guests.get(session).map_or("Player", |g| &g.name).to_owned();
    let taken: Vec<u8> = players.iter().map(|p| p.id).collect();
    // A returning guest's old player may be on its way out in this same frame,
    // hence twice the room.
    let Some(id) = (1..2 * MAX_PLAYERS as u8).find(|id| !taken.contains(id)) else {
        return;
    };
    info!("net: {name} joined as player {id}");
    let player = commands
        .spawn((Replicated, Player { id, name }, Pose::default()))
        .id();
    commands.entity(session).insert(Controls(player));
    welcome.write(ToClients {
        targets: SendTargets::Single(session.into()),
        message: Welcome { you: id },
    });
}

fn remove_guest(removed: On<Remove<Controls>>, mut commands: Commands, sessions: Query<&Controls>) {
    if let Ok(Controls(player)) = sessions.get(removed.entity) {
        commands.entity(*player).try_despawn();
    }
}

fn receive_poses(
    mut messages: MessageReader<FromClient<MyPose>>,
    sessions: Query<&Controls>,
    mut players: Query<&mut Pose>,
    local: Query<Entity, With<LocalPlayer>>,
) {
    for message in messages.read() {
        let player = match message.client_id {
            ClientId::Server => local.single().ok(),
            ClientId::Client(session) => sessions.get(session).ok().map(|c| c.0),
        };
        let Some(mut pose) = player.and_then(|p| players.get_mut(p).ok()) else {
            continue;
        };
        let new = message.message.0;
        // Unreliable messages may overtake each other: the latest wins.
        if new.is_sane() && (new.time_ms > pose.time_ms) {
            *pose = new;
        }
    }
}

fn read_welcome(mut messages: MessageReader<Welcome>, mut my_id: ResMut<MyId>) {
    for welcome in messages.read() {
        my_id.0 = Some(welcome.you);
    }
}

/// A guest is in the game once their own player has arrived.
fn find_myself(
    mut commands: Commands,
    mut net: ResMut<Net>,
    my_id: Res<MyId>,
    players: Query<(Entity, &Player), Without<LocalPlayer>>,
) {
    let Some(id) = my_id.0 else {
        return;
    };
    for (entity, player) in &players {
        if player.id == id {
            commands
                .entity(entity)
                .insert(LocalPlayer)
                .remove::<(Motion, Shown)>();
            net.joined();
        }
    }
}

fn send_my_pose(
    net: Res<Net>,
    time: Res<Time<Real>>,
    view: Res<MyView>,
    origin: Res<Origin>,
    mut messages: MessageWriter<MyPose>,
) {
    if net.phase().in_game() {
        // Never 0, which is a player who has not said anything yet.
        let time_ms = time.elapsed().as_millis() as u32 + 1;
        messages.write(MyPose(Pose::new(time_ms, view.0, &origin)));
    }
}

fn follow_others(
    mut commands: Commands,
    time: Res<Time<Real>>,
    origin: Res<Origin>,
    mut players: Query<
        (Entity, Ref<Pose>, Option<&mut Motion>),
        (With<Player>, Without<LocalPlayer>),
    >,
) {
    let now = time.elapsed_secs_f64();
    for (entity, pose, motion) in &mut players {
        let Some(mut motion) = motion else {
            commands.entity(entity).insert(<Motion>::default());
            continue;
        };
        if pose.time_ms != 0 && (pose.is_changed() || motion.is_added()) {
            motion.push(pose.time_ms, now, pose.view(&origin));
        }
        if let Some(view) = motion.sample(now) {
            commands.entity(entity).insert(Shown(view));
        }
    }
}

/// How far the host's clock is ahead of this device's, from the clock messages.
#[derive(Default)]
struct ClockOffset {
    recent: VecDeque<f64>,
    /// The clock has been set since the connection was made.
    set: bool,
}

impl ClockOffset {
    fn heard(&mut self, host: f32, now: f64) {
        self.recent.push_back(f64::from(host) - now);
        if self.recent.len() > CLOCK_MEMORY {
            self.recent.pop_front();
        }
    }

    /// The next time to show. Every message is late, and some are very late:
    /// the least late one is right. Steers towards that, because everything
    /// that moves by the clock would jump along with it.
    fn step(&mut self, shown: f32, delta: f32, now: f64) -> f32 {
        let next = shown + delta;
        let Some(offset) = self.recent.iter().copied().reduce(f64::max) else {
            return next;
        };
        let target = (now + offset) as f32;
        let error = target - next;
        if !std::mem::replace(&mut self.set, true) || error.abs() > CLOCK_JUMP {
            return target;
        }
        next + error.clamp(-CLOCK_SLEW * delta, CLOCK_SLEW * delta)
    }
}

fn run_clock(
    net: Res<Net>,
    time: Res<Time>,
    real: Res<Time<Real>>,
    mut world: ResMut<WorldTime>,
    clocks: Query<Ref<WorldClock>>,
    mut offset: Local<ClockOffset>,
) {
    if net.phase() == Phase::Hosting {
        world.0 += time.delta_secs();
        return;
    }
    let now = real.elapsed_secs_f64();
    if let Ok(clock) = clocks.single() {
        if clock.is_added() {
            *offset = default();
        }
        if clock.is_changed() {
            offset.heard(clock.0, now);
        }
        world.0 = offset.step(world.0, real.delta_secs(), now);
    } else {
        world.0 += time.delta_secs();
    }
}

fn share_clock(net: Res<Net>, world: Res<WorldTime>, mut clocks: Query<&mut WorldClock>) {
    if net.phase() == Phase::Hosting {
        for mut clock in &mut clocks {
            clock.0 = world.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Clock messages that arrive 0.05 to 1.5 seconds late.
    #[test]
    fn late_clock_messages_do_not_make_the_world_jump() {
        let mut random = crate::testing::Random::new(3);
        let mut arrivals: Vec<_> = (0..60)
            .map(|i| (f64::from(i) + 0.05 + random.unit().powi(2) * 1.45, i as f32))
            .collect();
        arrivals.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut arrivals = arrivals.into_iter().peekable();

        let (mut offset, mut shown) = (ClockOffset::default(), 0.0);
        let delta = 1.0 / 60.0;
        for frame in 0..3600 {
            let now = f64::from(frame) / 60.0;
            while let Some((at, host)) = arrivals.next_if(|a| a.0 <= now) {
                offset.heard(host, at);
            }
            let was_set = offset.set;
            let next = offset.step(shown, delta, now);
            if was_set {
                let speed = (next - shown) / delta;
                assert!((0.88..1.12).contains(&speed), "frame {frame}: {speed}");
            }
            shown = next;
        }
        assert!((shown - 60.0).abs() < 0.4, "{shown}");
    }
}
