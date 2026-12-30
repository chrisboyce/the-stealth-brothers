//! The players in a game. The host keeps the list; each player decides where
//! they are themselves and says so 30 times a second.

use crate::MAX_PLAYERS;
use crate::link::{Guest, LinkSystems, Net, Phase};
use crate::motion::{Motion, View};
use bevy::prelude::*;
use bevy::time::common_conditions::on_real_timer;
use bevy_replicon::prelude::*;
use bevy_replicon::server::increment_tick;
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const SEND_EVERY: Duration = Duration::from_nanos(1_000_000_000 / 30);
const CLOCK_EVERY: Duration = Duration::from_secs(1);
/// Follow the host's clock when further off than this.
const CLOCK_SLACK: f32 = 0.15;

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
    position: [f32; 3],
    yaw: f32,
    pitch: f32,
}

impl Pose {
    fn new(time_ms: u32, view: View) -> Self {
        Self {
            time_ms,
            position: view.position.to_array(),
            yaw: view.yaw,
            pitch: view.pitch,
        }
    }

    pub fn view(&self) -> View {
        View {
            position: self.position.into(),
            yaw: self.yaw,
            pitch: self.pitch,
        }
    }

    fn is_sane(&self) -> bool {
        self.view().position.is_finite() && self.yaw.is_finite() && self.pitch.is_finite()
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
struct Controls(Entity);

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
                .after(LinkSystems),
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
    mut messages: MessageWriter<MyPose>,
) {
    if net.phase().in_game() {
        // Never 0, which is a player who has not said anything yet.
        let time_ms = time.elapsed().as_millis() as u32 + 1;
        messages.write(MyPose(Pose::new(time_ms, view.0)));
    }
}

fn follow_others(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut players: Query<
        (Entity, Ref<Pose>, Option<&mut Motion>),
        (With<Player>, Without<LocalPlayer>),
    >,
) {
    let now = time.elapsed_secs_f64();
    for (entity, pose, motion) in &mut players {
        let Some(mut motion) = motion else {
            commands.entity(entity).insert(Motion::default());
            continue;
        };
        if pose.time_ms != 0 && (pose.is_changed() || motion.is_added()) {
            motion.push(pose.time_ms, now, pose.view());
        }
        if let Some(view) = motion.sample(now) {
            commands.entity(entity).insert(Shown(view));
        }
    }
}

fn run_clock(
    net: Res<Net>,
    time: Res<Time>,
    mut world: ResMut<WorldTime>,
    clocks: Query<&WorldClock, Changed<WorldClock>>,
) {
    world.0 += time.delta_secs();
    if net.phase() != Phase::Hosting
        && let Ok(clock) = clocks.single()
        && (clock.0 - world.0).abs() > CLOCK_SLACK
    {
        world.0 = clock.0;
    }
}

fn share_clock(net: Res<Net>, world: Res<WorldTime>, mut clocks: Query<&mut WorldClock>) {
    if net.phase() == Phase::Hosting {
        for mut clock in &mut clocks {
            clock.0 = world.0;
        }
    }
}
