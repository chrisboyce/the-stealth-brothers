//! Helpers for the network tests: repeatable randomness, and an in-process
//! link with latency, jitter and loss.

use crate::link::Guest;
use crate::{NetCommand, NetPlugin, Options};
use aeronet_io::packet::{NoClearBuffers, RecvPacket};
use aeronet_io::{Session, SessionEndpoint, server::Server};
use aeronet_replicon::{client::AeronetRepliconClient, server::AeronetRepliconServer};
use bevy::platform::time::Instant;
use bevy::prelude::*;
use std::time::Duration;

/// SplitMix64. The same seed always gives the same run.
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// From 0 up to 1.
    pub fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

const HOLD: Duration = Duration::from_millis(300);

/// Carries packets between a session in one app and a session in another.
pub struct BadLink {
    random: Random,
    pub latency: Duration,
    pub jitter: Duration,
    pub loss: f64,
    /// About this often everything waits, for up to `HOLD`, and then arrives
    /// all at once, as on a busy relay.
    pub hold_every: Option<Duration>,
    /// When the last wait ends, and when the next one starts.
    hold: Option<(Instant, Instant)>,
    /// Arrival time, which end it is for, and the packet.
    travelling: Vec<(Instant, usize, RecvPacket)>,
}

impl BadLink {
    /// What PLAN.md section 10 asks regular tests to run with.
    pub fn new(seed: u64) -> Self {
        Self {
            random: Random::new(seed),
            latency: Duration::from_millis(100),
            jitter: Duration::from_millis(20),
            loss: 0.02,
            hold_every: None,
            hold: None,
            travelling: Vec::new(),
        }
    }

    /// Like the two Decks on 2026-12-30, one on Wi-Fi and one on a phone's
    /// hotspot: relayed, ping about 270 ms with peaks of 440 to 590, no loss.
    pub fn relayed(seed: u64) -> Self {
        Self {
            latency: Duration::from_millis(125),
            jitter: Duration::from_millis(30),
            loss: 0.0,
            hold_every: Some(Duration::from_millis(900)),
            ..Self::new(seed)
        }
    }

    pub fn carry(&mut self, ends: [(&mut App, Entity); 2]) {
        let now = Instant::now();
        let mut ends = ends.map(|(app, session)| app.world_mut().get_mut::<Session>(session));
        for (i, end) in ends.iter_mut().enumerate() {
            let Some(session) = end else { continue };
            for payload in std::mem::take(&mut session.send) {
                if self.random.unit() < self.loss {
                    continue;
                }
                let wobble = self.jitter.mul_f64(self.random.unit() * 2.0);
                let recv_at = now + self.latency.saturating_sub(self.jitter) + wobble;
                self.travelling
                    .push((recv_at, 1 - i, RecvPacket { recv_at, payload }));
            }
        }
        if let Some(every) = self.hold_every
            && self.hold.is_none_or(|(_, next)| next <= now)
        {
            let wait = HOLD.mul_f64(self.random.unit());
            let next = every.mul_f64(0.5 + self.random.unit());
            self.hold = Some((now + wait, now + next));
        }
        let waiting = self.hold.is_some_and(|(until, _)| now < until);
        for (at, end, packet) in std::mem::take(&mut self.travelling) {
            match &mut ends[end] {
                Some(session) if at <= now && !waiting => {
                    session.stats.packets_recv += 1;
                    session.recv.push(packet);
                }
                Some(_) => self.travelling.push((at, end, packet)),
                None => {}
            }
        }
    }
}

/// Two games joined by a [`BadLink`] instead of iroh: a host, and a guest
/// called B. `new_app` makes an app without the network plugin.
pub struct Pair {
    pub host: App,
    pub guest: App,
    pub link: BadLink,
    /// The sessions, at the host's and the guest's end.
    pub ends: [Entity; 2],
}

impl Pair {
    pub fn new(seed: u64, new_app: impl Fn(&mut App)) -> Self {
        let make = || {
            let mut app = App::new();
            new_app(&mut app);
            app.add_plugins(NetPlugin(Options::new(None)))
                // `BadLink` reads and fills the buffers between updates.
                .insert_resource(NoClearBuffers);
            app
        };
        let (host, guest) = (make(), make());
        Self {
            host,
            guest,
            link: BadLink::new(seed),
            ends: [Entity::PLACEHOLDER; 2],
        }
    }

    /// After adding any more plugins.
    pub fn connect(&mut self) {
        for app in [&mut self.host, &mut self.guest] {
            app.finish();
            app.cleanup();
        }
        self.host.world_mut().write_message(NetCommand::Host);
        self.host.update();
        let now = Instant::now();
        let server = self
            .host
            .world_mut()
            .spawn((AeronetRepliconServer, Server::new(now)))
            .id();
        self.guest
            .world_mut()
            .resource_mut::<crate::Net>()
            .pretend_to_join();
        self.guest.update();
        let far = (
            AeronetRepliconClient,
            SessionEndpoint,
            Session::new(now, 1200),
        );
        let near = (
            ChildOf(server),
            SessionEndpoint,
            Guest { name: "B".into() },
            Session::new(now, 1200),
        );
        self.ends = [
            self.host.world_mut().spawn(near).id(),
            self.guest.world_mut().spawn(far).id(),
        ];
    }

    pub fn update(&mut self) {
        self.host.update();
        self.guest.update();
        let [near, far] = self.ends;
        self.link
            .carry([(&mut self.host, near), (&mut self.guest, far)]);
    }
}
