//! Connections: open the iroh endpoint, watch for friends who are playing,
//! host, join, and find the way back after a lost connection.

use crate::door::{self, Door, Sign, Status};
use crate::identity::Identity;
use crate::nearby::Nearby;
use crate::{MAX_PLAYERS, PROTOCOL_VERSION};
use aeronet_io::connection::{Disconnect, DisconnectReason, Disconnected};
use aeronet_io::packet::PacketRtt;
use aeronet_io::{Session, SessionEndpoint, server::Server};
use aeronet_iroh::endpoint::{EndpointClosed, IrohEndpoint};
use aeronet_iroh::session::{IrohSession, SelectedPath, SessionError, SessionRequest};
use aeronet_iroh::{IrohPlugin, IrohRuntime, session::SessionResponse};
use aeronet_replicon::client::AeronetRepliconClient;
use aeronet_replicon::server::AeronetRepliconServer;
use aeronet_transport::sampling::SessionStats;
use bevy::ecs::system::SystemParam;
use bevy::platform::time::Instant;
use bevy::prelude::*;
use iroh::EndpointId;
use iroh::address_lookup::MemoryLookup;
use iroh::endpoint::{QuicTransportConfig, presets};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use tokio::sync::{Notify, oneshot};

/// A connection with nothing arriving for this long is dead. On bad Wi-Fi, a
/// relayed one can stand still for several seconds and then go on, which is
/// quicker than dialling again. After sleep, `after_a_gap` does not wait.
const IDLE_TIMEOUT: Duration = Duration::from_secs(15);
/// Frames further apart than this mean that the device was asleep.
const ASLEEP: Duration = Duration::from_secs(5);
const KEEP_ALIVE: Duration = Duration::from_secs(1);
/// Pause between asking a peer what it is doing and asking again.
const PROBE_EVERY: Duration = Duration::from_secs(3);
/// Give up on joining after this long. Reconnecting never gives up by itself.
const JOIN_TIMEOUT: Duration = Duration::from_secs(30);
/// iroh ends an attempt by itself; this covers one that hangs.
const DIAL_TIMEOUT: Duration = Duration::from_secs(20);
/// Believe a peer's last answer for this long when new questions get lost, so
/// that the Join button does not come and go.
const REMEMBER_STATUS: Duration = Duration::from_secs(25);
/// An attempt older than this starts over when the host wakes up: it has been
/// waiting longer and longer between tries.
const STALE_DIAL: Duration = Duration::from_secs(3);
/// A host that asks something after this long without a word has woken up. One
/// that asks all the time is awake, and a slow attempt must get its chance.
const WOKE_UP: Duration = Duration::from_secs(15);
const REDIAL_AFTER: Duration = Duration::from_millis(500);
const REOPEN_AFTER: Duration = Duration::from_secs(1);

// Reasons that travel to the other side. Part of the protocol.
const LEFT: &str = "left";
const FULL: &str = "full";
const NOT_PLAYING: &str = "not-playing";
const REFUSED: &str = "refused";
/// The connection ended, but the game goes on: dial again.
const REDIAL: &str = "redial";

#[derive(Clone)]
pub struct Options {
    /// `None` when this device has no keys yet. It can still play alone.
    pub identity: Option<Identity>,
    pub protocol: u32,
    pub reach: Reach,
}

impl Options {
    pub fn new(identity: Option<Identity>) -> Self {
        Self {
            identity,
            protocol: PROTOCOL_VERSION,
            reach: Reach::Internet { relay_only: false },
        }
    }
}

/// How other devices are reached.
#[derive(Clone, Debug)]
pub enum Reach {
    /// Through iroh's public lookup and relays, directly where possible.
    Internet { relay_only: bool },
    /// The local network only, to try that part out by itself.
    SameNetwork,
    /// This machine only, for tests. No relays, no lookup service.
    Loopback(MemoryLookup),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Menu,
    /// In your own game, alone or not.
    Hosting,
    /// On the way into a peer's game.
    Joining {
        peer: usize,
    },
    /// In a peer's game.
    Guest {
        peer: usize,
    },
    /// The connection to a peer's game was lost and is being dialled again.
    Reconnecting {
        peer: usize,
    },
}

impl Phase {
    /// The host of the game this device is in, or on the way into.
    pub fn host(&self) -> Option<usize> {
        match *self {
            Phase::Menu | Phase::Hosting => None,
            Phase::Joining { peer } | Phase::Guest { peer } | Phase::Reconnecting { peer } => {
                Some(peer)
            }
        }
    }

    pub fn in_game(&self) -> bool {
        matches!(self, Phase::Hosting | Phase::Guest { .. })
    }
}

#[derive(Message, Clone, Copy, Debug)]
pub enum NetCommand {
    /// Start your own game.
    Host,
    /// Join a peer's game, leaving your own.
    Join(usize),
    /// Back to the menu, from anywhere.
    Leave,
    /// Never connect directly, to try out the relays.
    RelayOnly(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeerStatus {
    /// Not running the game, or out of reach.
    Away,
    /// Running the game, but there is nothing to join.
    Idle,
    CanJoin,
    /// Playing a version this one cannot talk to.
    OtherVersion {
        newer: bool,
    },
}

struct PeerWatch {
    id: EndpointId,
    name: String,
    status: Option<Status>,
    answered: Instant,
    /// When this peer last asked us something.
    knocked: Option<Instant>,
    next: Instant,
    knock: Arc<Notify>,
    asking: Option<oneshot::Receiver<Option<Status>>>,
}

/// One live connection, for the screen and the log. Has no IDs or addresses.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkInfo {
    pub name: String,
    pub ping_ms: f32,
    pub loss_percent: f32,
    /// How long ago anything last arrived.
    pub silent_secs: u64,
    /// Sent by the game each second, on average, before iroh's own overhead.
    pub sent_kb: f32,
    pub sent_packets: f32,
    /// `None` until iroh has settled on a path.
    pub relayed: Option<bool>,
}

#[derive(Resource)]
pub struct Net {
    options: Options,
    phase: Phase,
    /// Why the last game ended or could not start, for the player.
    pub notice: Option<String>,
    pub links: Vec<LinkInfo>,
    peers: Vec<PeerWatch>,
    sign: Arc<Mutex<Sign>>,
    /// When `Joining` or `Reconnecting` started.
    since: Instant,
    next_dial: Instant,
    /// The host of the game being dialled has just woken up.
    host_woke: bool,
    reopen_at: Instant,
}

impl Net {
    fn new(options: Options) -> Self {
        let now = Instant::now();
        let peers = options.identity.iter().flat_map(|i| &i.peers);
        Self {
            phase: Phase::Menu,
            notice: None,
            links: Vec::new(),
            peers: peers
                .map(|p| PeerWatch {
                    id: p.id,
                    name: p.name.clone(),
                    status: None,
                    answered: now,
                    knocked: None,
                    next: now,
                    knock: Arc::default(),
                    asking: None,
                })
                .collect(),
            sign: Arc::new(Mutex::new(Sign {
                protocol: options.protocol,
                max_guests: MAX_PLAYERS - 1,
                ..default()
            })),
            since: now,
            next_dial: now,
            host_woke: false,
            reopen_at: now,
            options,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn my_name(&self) -> &str {
        self.options.identity.as_ref().map_or("Player", |i| &i.name)
    }

    pub fn has_identity(&self) -> bool {
        self.options.identity.is_some()
    }

    pub fn relay_only(&self) -> bool {
        matches!(self.options.reach, Reach::Internet { relay_only: true })
    }

    pub fn peer_name(&self, peer: usize) -> &str {
        self.peers.get(peer).map_or("the host", |p| &p.name)
    }

    pub fn peers(&self) -> impl Iterator<Item = (usize, &str, PeerStatus)> {
        self.peers.iter().enumerate().map(|(i, p)| {
            let status = match p.status {
                None => PeerStatus::Away,
                Some(s) if s.protocol != self.options.protocol => PeerStatus::OtherVersion {
                    newer: s.protocol > self.options.protocol,
                },
                Some(s) if s.playing && s.open => PeerStatus::CanJoin,
                Some(_) => PeerStatus::Idle,
            };
            (i, p.name.as_str(), status)
        })
    }

    /// For tests that bring their own connection.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn pretend_to_join(&mut self) {
        self.enter(Phase::Joining { peer: 0 });
    }

    #[cfg(test)]
    pub(crate) fn questions(&self) -> usize {
        self.sign.lock().unwrap().questions
    }

    fn enter(&mut self, phase: Phase) {
        if self.phase != phase {
            info!("net: {:?} -> {phase:?}", self.phase);
            self.phase = phase;
            self.since = Instant::now();
        }
    }

    fn end(&mut self, notice: String) {
        info!("net: {notice}");
        self.notice = Some(notice);
        if let Some(peer) = self.phase.host() {
            // Whatever was known about the host is out of date now.
            if let Some(peer) = self.peers.get_mut(peer) {
                peer.status = None;
                peer.next = Instant::now();
            }
        }
        self.enter(Phase::Menu);
    }

    pub(crate) fn joined(&mut self) {
        if let Phase::Joining { peer } | Phase::Reconnecting { peer } = self.phase {
            self.enter(Phase::Guest { peer });
        }
    }
}

/// On the session of a guest, on the host.
#[derive(Component, Debug)]
pub struct Guest {
    pub name: String,
}

#[derive(Component)]
struct Endpoint;

/// On the session this device dialled.
#[derive(Component)]
struct Dial {
    started: Instant,
}

#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct LinkSystems;

pub struct LinkPlugin(pub Options);

impl Plugin for LinkPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(IrohPlugin)
            .insert_resource(Net::new(self.0.clone()))
            .init_resource::<Heard>()
            .add_message::<NetCommand>()
            .add_observer(on_request)
            .add_observer(on_disconnected)
            .add_observer(on_endpoint_closed)
            .add_systems(
                Update,
                (
                    after_a_gap,
                    drop_silent,
                    commands,
                    keep_endpoint_open,
                    serve,
                    dial,
                    update_sign,
                    watch_peers,
                    log_peers,
                    measure,
                    log_links,
                )
                    .chain()
                    .in_set(LinkSystems),
            )
            .add_systems(Last, say_goodbye.run_if(on_message::<AppExit>));
    }
}

#[derive(SystemParam)]
struct Hangup<'w, 's> {
    commands: Commands<'w, 's>,
    sessions: Query<'w, 's, Entity, With<SessionEndpoint>>,
}

impl Hangup<'_, '_> {
    fn all(&mut self, net: &Net, reason: &str) {
        net.sign.lock().unwrap().hang_up(reason);
        for session in &self.sessions {
            self.commands.trigger(Disconnect::new(session, reason));
        }
    }
}

fn commands(
    mut requests: MessageReader<NetCommand>,
    mut net: ResMut<Net>,
    mut hangup: Hangup,
    endpoints: Query<Entity, With<Endpoint>>,
) {
    for request in requests.read() {
        let now = Instant::now();
        match *request {
            NetCommand::Host if net.phase == Phase::Menu => {
                net.notice = None;
                net.enter(Phase::Hosting);
            }
            NetCommand::Join(peer) if peer < net.peers.len() && net.phase.host().is_none() => {
                hangup.all(&net, LEFT);
                net.notice = None;
                net.next_dial = now;
                net.enter(Phase::Joining { peer });
            }
            NetCommand::Leave => {
                hangup.all(&net, LEFT);
                net.notice = None;
                net.enter(Phase::Menu);
            }
            NetCommand::RelayOnly(relay_only) => {
                // Only the endpoint closes; a game goes on once it is back.
                if let Reach::Internet { relay_only: r } = &mut net.options.reach {
                    *r = relay_only;
                    hangup.all(&net, REDIAL);
                    for e in &endpoints {
                        hangup.commands.entity(e).despawn();
                    }
                    net.reopen_at = now + REOPEN_AFTER;
                }
            }
            NetCommand::Host | NetCommand::Join(_) => {}
        }
    }
}

fn keep_endpoint_open(
    mut commands: Commands,
    net: Res<Net>,
    runtime: Res<IrohRuntime>,
    endpoints: Query<(), With<Endpoint>>,
) {
    let Some(identity) = &net.options.identity else {
        return;
    };
    if !endpoints.is_empty() || Instant::now() < net.reopen_at {
        return;
    }
    let mut builder = match &net.options.reach {
        // Publishes the relay's address, never this device's (iroh's default).
        Reach::Internet { relay_only: false } => iroh::Endpoint::builder(presets::N0),
        Reach::Internet { relay_only: true } => {
            iroh::Endpoint::builder(presets::N0).clear_ip_transports()
        }
        Reach::SameNetwork => {
            iroh::Endpoint::builder(presets::Minimal).relay_mode(iroh::RelayMode::Disabled)
        }
        Reach::Loopback(lookup) => iroh::Endpoint::builder(presets::Minimal)
            .relay_mode(iroh::RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr((std::net::Ipv4Addr::LOCALHOST, 0))
            .expect("the loopback address is valid")
            .address_lookup(lookup.clone()),
    };
    let nearby = Nearby::default();
    if let Reach::Internet { relay_only: false } | Reach::SameNetwork = net.options.reach {
        builder = builder.address_lookup(nearby.clone());
        runtime.spawn_on_self(nearby.run(identity.key.public()));
    }
    builder = builder
        .secret_key(identity.key.clone())
        .alpns(vec![
            door::game_alpn(net.options.protocol),
            door::PRESENCE_ALPN.to_vec(),
        ])
        .transport_config(
            QuicTransportConfig::builder()
                .max_idle_timeout(Some(IDLE_TIMEOUT.try_into().expect("a short time")))
                .default_path_max_idle_timeout(IDLE_TIMEOUT)
                .keep_alive_interval(KEEP_ALIVE)
                .default_path_keep_alive_interval(KEEP_ALIVE)
                .build(),
        )
        .hooks(Door {
            allowed: identity.peers.iter().map(|p| p.id).collect(),
            sign: net.sign.clone(),
        });
    commands
        .spawn((Endpoint, nearby, AeronetRepliconServer))
        .queue(IrohEndpoint::open(builder));
}

fn on_endpoint_closed(closed: On<EndpointClosed>, mut net: ResMut<Net>) {
    warn!("net: the endpoint closed: {}", closed.error);
    net.reopen_at = Instant::now() + REOPEN_AFTER;
}

/// Accept guests exactly while hosting.
fn serve(
    mut commands: Commands,
    net: Res<Net>,
    endpoints: Query<(Entity, Has<Server>), (With<Endpoint>, With<IrohEndpoint>)>,
) {
    for (endpoint, open) in &endpoints {
        match (net.phase == Phase::Hosting, open) {
            (true, false) => {
                commands
                    .entity(endpoint)
                    .insert(Server::new(Instant::now()));
            }
            (false, true) => {
                commands.entity(endpoint).remove::<Server>();
            }
            _ => {}
        }
    }
}

fn on_request(
    mut request: On<SessionRequest>,
    mut commands: Commands,
    net: Res<Net>,
    servers: Query<(), With<Server>>,
    guests: Query<(Entity, &IrohSession), With<Guest>>,
) {
    let id = request.peer_id;
    // The door has already turned strangers away.
    let Some(peer) = net.peers.iter().find(|p| p.id == id) else {
        return request.respond(SessionResponse::rejected(REFUSED));
    };
    if net.phase != Phase::Hosting || !servers.contains(request.endpoint_entity) {
        return request.respond(SessionResponse::rejected(NOT_PLAYING));
    }
    let (mine, others): (Vec<_>, Vec<_>) = guests.iter().partition(|(_, s)| s.peer_id() == id);
    if others.len() + 1 >= MAX_PLAYERS {
        return request.respond(SessionResponse::rejected(FULL));
    }
    // Coming back after losing the connection, before this side noticed.
    for (old, _) in mine {
        commands.trigger(Disconnect::new(old, REDIAL));
    }
    info!("net: {} is joining", peer.name);
    commands.entity(request.session_entity).insert(Guest {
        name: peer.name.clone(),
    });
    request.respond(SessionResponse::Accepted);
}

fn dial(
    mut commands: Commands,
    mut net: ResMut<Net>,
    endpoints: Query<&IrohEndpoint, With<Endpoint>>,
    dials: Query<(Entity, &Dial, Has<Session>)>,
) {
    let now = Instant::now();
    let patience = if std::mem::take(&mut net.host_woke) {
        STALE_DIAL
    } else {
        DIAL_TIMEOUT
    };
    for (session, dial, connected) in &dials {
        if !connected && now > dial.started + patience {
            commands.entity(session).despawn();
        }
    }
    let peer = match net.phase {
        Phase::Joining { peer } if now > net.since + JOIN_TIMEOUT => {
            for (session, ..) in &dials {
                commands.trigger(Disconnect::new(session, LEFT));
            }
            let notice = format!("Could not reach {}. Try again.", net.peer_name(peer));
            return net.end(notice);
        }
        Phase::Joining { peer } | Phase::Reconnecting { peer } => peer,
        _ => return,
    };
    let Ok(endpoint) = endpoints.single() else {
        return;
    };
    if !dials.is_empty() || now < net.next_dial {
        return;
    }
    commands
        .spawn((AeronetRepliconClient, Dial { started: now }))
        .queue(endpoint.connect(net.peers[peer].id, door::game_alpn(net.options.protocol)));
}

fn on_disconnected(
    ended: On<Disconnected>,
    mut net: ResMut<Net>,
    dials: Query<(), With<Dial>>,
    guests: Query<&Guest>,
) {
    if let Ok(guest) = guests.get(ended.entity) {
        info!("net: {} is gone ({:?})", guest.name, ended.reason);
    }
    let Some(peer) = net.phase.host().filter(|_| dials.contains(ended.entity)) else {
        return;
    };
    let name = net.peer_name(peer).to_owned();
    match &ended.reason {
        // This side hung up. If that was to dial again, `dial` does so.
        DisconnectReason::ByUser(reason) if reason != REDIAL => return,
        DisconnectReason::ByPeer(reason) if reason == FULL => {
            return net.end(format!("{name}'s game is full."));
        }
        DisconnectReason::ByPeer(reason) if [LEFT, NOT_PLAYING].contains(&reason.as_str()) => {
            return net.end(format!("{name} is not playing any more."));
        }
        DisconnectReason::ByPeer(reason) if reason == REFUSED => {
            return net.end(format!("{name}'s game does not know this device."));
        }
        DisconnectReason::ByError(e) => {
            let error = e.downcast_ref::<SessionError>();
            if let Some(SessionError::Connect(e)) = error
                && door::is_version_mismatch(e)
            {
                return net.end("Update needed: the two games are different versions.".into());
            }
            let refused = match error {
                Some(SessionError::Connect(e)) => door::connection_error(e),
                Some(SessionError::AcceptAdmission(e) | SessionError::Connection(e)) => Some(e),
                _ => None,
            };
            if refused.is_some_and(door::is_refusal) {
                return net.end(format!("{name}'s game does not know this device."));
            }
            info!("net: connection to {name} lost or not made: {e}");
        }
        _ => {}
    }
    net.next_dial = Instant::now() + REDIAL_AFTER;
    if matches!(net.phase, Phase::Guest { .. }) {
        net.enter(Phase::Reconnecting { peer });
    }
}

/// After sleep the connections are dead, but both ends would wait to find out.
/// CLOCK_BOOTTIME also counts the time asleep.
fn after_a_gap(
    mut last: Local<Option<Duration>>,
    mut net: ResMut<Net>,
    mut hangup: Hangup,
    runtime: Res<IrohRuntime>,
    endpoints: Query<(&IrohEndpoint, &Nearby)>,
) {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::Boottime);
    let now = Duration::new(t.tv_sec as u64, t.tv_nsec as u32);
    let gap = now.saturating_sub(last.replace(now).unwrap_or(now));
    if gap < ASLEEP {
        return;
    }
    info!("net: back after {} s asleep", gap.as_secs());
    for (endpoint, nearby) in &endpoints {
        nearby.restart();
        let raw = endpoint.raw().clone();
        runtime.spawn_on_self(async move { raw.network_change().await });
    }
    hangup.all(&net, REDIAL);
    let now = Instant::now();
    net.since = now;
    for peer in &mut net.peers {
        peer.status = None;
        peer.asking = None;
        peer.next = now;
    }
}

/// Packets received by each session, and when that last changed.
#[derive(Resource, Default)]
struct Heard(HashMap<Entity, (usize, Instant)>);

/// Both ends send all the time, so silence means the connection is dead. iroh
/// can keep one open past its idle timeout while it looks for another path.
fn drop_silent(
    mut commands: Commands,
    sessions: Query<(Entity, &Session)>,
    mut heard: ResMut<Heard>,
) {
    let heard = &mut heard.0;
    let now = Instant::now();
    heard.retain(|e, _| sessions.contains(*e));
    for (entity, session) in &sessions {
        let received = session.stats.packets_recv.0;
        let last = heard.entry(entity).or_insert((received, now));
        if last.0 != received {
            *last = (received, now);
        } else if now > last.1 + IDLE_TIMEOUT {
            info!("net: a connection has gone silent");
            last.1 = now;
            commands.trigger(Disconnect::new(entity, REDIAL));
        }
    }
}

fn update_sign(net: Res<Net>, guests: Query<&IrohSession, With<Guest>>) {
    let mut sign = net.sign.lock().unwrap();
    sign.playing = net.phase == Phase::Hosting;
    sign.guests.clear();
    sign.guests.extend(guests.iter().map(IrohSession::peer_id));
}

/// Quietly ask the peers what they are doing, except those in this game.
fn watch_peers(mut net: ResMut<Net>, runtime: Res<IrohRuntime>, endpoints: Query<&IrohEndpoint>) {
    let net = &mut *net;
    let Ok(endpoint) = endpoints.single() else {
        return;
    };
    let now = Instant::now();
    let (knocks, guests) = {
        let mut sign = net.sign.lock().unwrap();
        (std::mem::take(&mut sign.knocks), sign.guests.clone())
    };
    let host = net
        .phase
        .host()
        .and_then(|p| net.peers.get(p))
        .map(|p| p.id);
    for peer in &mut net.peers {
        if knocks.contains(&peer.id) {
            let before = peer.knocked.replace(now);
            if host == Some(peer.id) && before.is_none_or(|t| now > t + WOKE_UP) {
                net.host_woke = true;
            }
        }
        // Whoever asks is awake and in reach.
        if peer.status.is_none() && knocks.contains(&peer.id) {
            peer.next = now;
            if peer.asking.is_some() {
                peer.knock.notify_waiters();
            }
        }
        if let Some(answer) = &mut peer.asking {
            match answer.try_recv() {
                Err(oneshot::error::TryRecvError::Empty) => continue,
                Ok(Some(status)) => {
                    peer.status = Some(status);
                    peer.answered = now;
                }
                Ok(None) | Err(oneshot::error::TryRecvError::Closed) => {
                    if now > peer.answered + REMEMBER_STATUS {
                        peer.status = None;
                    }
                }
            }
            peer.asking = None;
            peer.next = now + PROBE_EVERY;
        }
        if net.phase.host().is_some() || guests.contains(&peer.id) || now < peer.next {
            continue;
        }
        let (tx, rx) = oneshot::channel();
        let (raw, id, knock) = (endpoint.raw().clone(), peer.id, peer.knock.clone());
        runtime.spawn_on_self(async move {
            let _ = tx.send(door::probe(raw, id, knock).await);
        });
        peer.asking = Some(rx);
    }
}

/// So that the log can explain a missing Join button.
fn log_peers(net: Res<Net>, mut before: Local<Vec<PeerStatus>>) {
    let now: Vec<_> = net.peers().map(|p| p.2).collect();
    if *before != now {
        for (i, name, status) in net.peers() {
            if before.get(i) != Some(&status) {
                info!("net: {name} is {status:?}");
            }
        }
        *before = now;
    }
}

fn measure(
    mut net: ResMut<Net>,
    heard: Res<Heard>,
    sessions: Query<(
        Entity,
        Option<&Guest>,
        Option<&PacketRtt>,
        Option<&SelectedPath>,
        &SessionStats,
        &Session,
    )>,
) {
    let links = sessions
        .iter()
        .filter_map(|(entity, guest, rtt, path, stats, session)| {
            let sample = stats.last()?;
            let name = match guest {
                Some(guest) => &guest.name,
                None => net.peer_name(net.phase.host()?),
            };
            Some(LinkInfo {
                name: name.into(),
                ping_ms: rtt.map_or(sample.msg_rtt, |r| r.0).as_secs_f32() * 1000.0,
                loss_percent: sample.loss as f32 * 100.0,
                silent_secs: heard.0.get(&entity).map_or(0, |h| h.1.elapsed().as_secs()),
                sent_kb: session.stats.bytes_sent.0 as f32
                    / session.connected_at().elapsed().as_secs_f32().max(1.0)
                    / 1000.0,
                sent_packets: session.stats.packets_sent.0 as f32
                    / session.connected_at().elapsed().as_secs_f32().max(1.0),
                relayed: path.map(|p| p.0.is_relay()),
            })
        })
        .collect();
    if net.links != links {
        net.links = links;
    }
}

/// One line a minute for each connection, so a long session can be read back
/// from the log.
fn log_links(
    net: Res<Net>,
    time: Res<Time<Real>>,
    mut minute: Local<f32>,
    mut pings: Local<HashMap<String, Vec<f32>>>,
) {
    for link in &net.links {
        pings
            .entry(link.name.clone())
            .or_default()
            .push(link.ping_ms);
    }
    *minute += time.delta_secs();
    if *minute < 60.0 {
        return;
    }
    *minute = 0.0;
    for link in &net.links {
        let Some(p) = pings.get_mut(&link.name).filter(|p| !p.is_empty()) else {
            continue;
        };
        p.sort_by(f32::total_cmp);
        let at = |q: f32| p[((p.len() - 1) as f32 * q) as usize];
        info!(
            "net: last minute with {}: ping {:.0} ms median, {:.0} low, {:.0} high (95%), loss {:.1}%, {}",
            link.name,
            at(0.5),
            at(0.0),
            at(0.95),
            link.loss_percent,
            route(link.relayed),
        );
    }
    pings.clear();
}

pub fn route(relayed: Option<bool>) -> &'static str {
    match relayed {
        Some(true) => "relayed",
        Some(false) => "direct",
        None => "finding a path",
    }
}

/// Tell the others before the process ends, so they need not find out.
fn say_goodbye(
    mut hangup: Hangup,
    net: Res<Net>,
    runtime: Res<IrohRuntime>,
    endpoints: Query<&IrohEndpoint>,
    mut goodbyes: Local<Vec<mpsc::Receiver<()>>>,
) {
    net.sign.lock().unwrap().playing = false;
    hangup.all(&net, LEFT);
    for endpoint in &endpoints {
        let (tx, rx) = mpsc::channel();
        let raw = endpoint.raw().clone();
        runtime.spawn_on_self(async move {
            // The sessions close first, with their reason.
            tokio::time::sleep(Duration::from_millis(100)).await;
            let _ = tokio::time::timeout(Duration::from_secs(1), raw.close()).await;
            let _ = tx.send(());
        });
        goodbyes.push(rx);
    }
    hangup
        .commands
        .queue(wait_for_goodbyes(goodbyes.drain(..).collect()));
}

fn wait_for_goodbyes(goodbyes: Vec<mpsc::Receiver<()>>) -> impl Command {
    let goodbyes = Mutex::new(goodbyes);
    move |_: &mut World| {
        for goodbye in goodbyes.into_inner().unwrap() {
            let _ = goodbye.recv_timeout(Duration::from_secs(2));
        }
    }
}
