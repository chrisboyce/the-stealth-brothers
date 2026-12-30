//! Helpers for the network tests: repeatable randomness, and an in-process
//! link with latency, jitter and loss.

use aeronet_io::{Session, packet::RecvPacket};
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

/// Carries packets between a session in one app and a session in another.
pub struct BadLink {
    random: Random,
    pub latency: Duration,
    pub jitter: Duration,
    pub loss: f64,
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
            travelling: Vec::new(),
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
        for (at, end, packet) in std::mem::take(&mut self.travelling) {
            match &mut ends[end] {
                Some(session) if at <= now => {
                    session.stats.packets_recv += 1;
                    session.recv.push(packet);
                }
                Some(_) => self.travelling.push((at, end, packet)),
                None => {}
            }
        }
    }
}
