//! Smooth motion for things another device controls. States arrive about 30
//! times a second, unevenly, and some never do, so they are drawn slightly in
//! the past, between two states that have already arrived.

use bevy::prelude::*;
use std::collections::VecDeque;

/// How far in the past to draw, on top of the network's quickest trips. Covers
/// one lost state plus some jitter. When states come later than that, the delay
/// grows to fit, and shrinks slowly once they are on time again.
const DELAY: f64 = 0.1;
const MAX_DELAY: f64 = 0.4;
/// How much later than the latest recent state to stay.
const SPARE: f64 = 0.08;
/// Seconds of delay given back in a second.
const SHRINK: f64 = 0.02;
/// Keep moving this long past the newest state before standing still.
const MAX_EXTRAPOLATION: f64 = 0.1;
/// Slow down when the end of what is known is closer than this, so that
/// running out is a soft stop.
const ROOM: f64 = 0.15;
/// How quickly the playback speed changes, in seconds: normally, and when
/// running out.
const EASE: f64 = 0.25;
const EASE_OUT: f64 = 0.06;
/// Correct the playback clock by running it at most this much faster or slower.
const MAX_SLEW: f64 = 0.1;
/// How much of the error to correct in a second.
const STEER: f64 = 0.25;
/// Something that tells less often is drawn later, by its longest recent gap,
/// up to this much.
const USUAL_GAP: f64 = 0.05;
const MAX_GAP: f64 = 0.45;
/// Set the playback clock at once when it is further off than this.
const RESYNC: f64 = 0.8;
/// A jump longer than this, plus what this speed covers in the time that
/// passed, is a teleport and not movement.
const TELEPORT: f32 = 5.0;
const TOP_SPEED: f32 = 45.0;
/// States kept, about two seconds of them.
const KEEP: usize = 64;

/// The state of something that moves.
pub trait Moving: Copy + Send + Sync + 'static {
    fn position(&self) -> Vec3;
    fn position_mut(&mut self) -> &mut Vec3;
    /// The state `t` of the way to `to`, which is `seconds` later. `t` above 1
    /// continues the movement.
    fn blend(&self, to: &Self, t: f32, seconds: f32) -> Self;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    pub position: Vec3,
    pub yaw: f32,
    pub pitch: f32,
}

impl Moving for View {
    fn position(&self) -> Vec3 {
        self.position
    }

    fn position_mut(&mut self) -> &mut Vec3 {
        &mut self.position
    }

    fn blend(&self, to: &View, t: f32, _seconds: f32) -> View {
        let turn = (to.yaw - self.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        View {
            position: self.position + (to.position - self.position) * t,
            yaw: self.yaw + turn * t.min(1.0),
            pitch: self.pitch + (to.pitch - self.pitch) * t.min(1.0),
        }
    }
}

#[derive(Component, Debug)]
pub struct Motion<T: Moving = View> {
    /// Sender's clock in seconds, local arrival time, state. Oldest first.
    states: VecDeque<(f64, f64, T)>,
    /// When it was last drawn, and the sender's time drawn then.
    playing: Option<(f64, f64)>,
    /// Seconds played in a second.
    rate: f64,
    delay: f64,
    sparse: bool,
}

impl<T: Moving> Default for Motion<T> {
    fn default() -> Self {
        Self {
            states: VecDeque::new(),
            playing: None,
            rate: 1.0,
            delay: DELAY,
            sparse: false,
        }
    }
}

impl<T: Moving> Motion<T> {
    /// For something that tells where it is less often than players do.
    pub fn sparse(sparse: bool) -> Self {
        Self {
            sparse,
            ..default()
        }
    }

    /// Everything it remembers is somewhere else now.
    pub fn shift(&mut self, by: Vec3) {
        for (_, _, state) in &mut self.states {
            *state.position_mut() += by;
        }
    }

    pub fn push(&mut self, sent_ms: u32, now: f64, view: T) {
        let sent = f64::from(sent_ms) / 1000.0;
        if let Some((newest, _, last)) = self.states.back() {
            if sent <= *newest {
                return;
            }
            let reach = TELEPORT + TOP_SPEED * (sent - newest) as f32;
            if last.position().distance(view.position()) > reach {
                self.states.clear();
            }
        }
        self.states.push_back((sent, now, view));
        if self.states.len() > KEEP {
            self.states.pop_front();
        }
    }

    pub fn sample(&mut self, now: f64) -> Option<T> {
        // The quickest recent trip tells how the sender's clock relates to ours.
        let offset = self
            .states
            .iter()
            .map(|(sent, arrived, _)| arrived - sent)
            .reduce(f64::min)?;
        let passed = self.playing.map_or(0.0, |(then, _)| now - then);
        let latest = self
            .states
            .iter()
            .map(|(sent, arrived, _)| arrived - sent - offset)
            .fold(0.0, f64::max);
        self.delay = (latest + SPARE)
            .clamp(DELAY, MAX_DELAY)
            .max(self.delay - SHRINK * passed);
        let gaps = self.states.iter().rev().take(6).map(|s| s.0);
        let gaps = gaps.clone().zip(gaps.skip(1)).map(|(b, a)| b - a);
        let gap = match self.sparse {
            // Longer ones are from while it stood still.
            true => gaps.filter(|g| *g < MAX_GAP).fold(0.0, f64::max) - USUAL_GAP,
            false => 0.0,
        };
        let target = now - offset - self.delay - gap.max(0.0);
        let end = self.states.back()?.0 + MAX_EXTRAPOLATION;
        // The target jumps when trips get quicker or slower. Steer towards it,
        // so that nobody is seen to skip or step back.
        let time = match self.playing {
            Some((_, time)) if (target - time - passed).abs() < RESYNC => {
                let error = target - time - passed;
                let room = ((end - time) / ROOM).clamp(0.0, 1.0);
                let wish = (1.0 + (error * STEER).clamp(-MAX_SLEW, MAX_SLEW)) * room;
                let ease = if room < 1.0 { EASE_OUT } else { EASE };
                self.rate += (wish - self.rate) * (1.0 - (-passed / ease).exp());
                time + passed * self.rate
            }
            _ => {
                self.rate = 1.0;
                target
            }
        }
        .min(end);
        self.playing = Some((now, time));

        let after = self.states.partition_point(|(sent, ..)| *sent <= time);
        let (from, to) = match (after, self.states.len()) {
            (_, 1) | (0, _) => return Some(self.states[0].2),
            (i, len) if i == len => (&self.states[len - 2], &self.states[len - 1]),
            (i, _) => (&self.states[i - 1], &self.states[i]),
        };
        let seconds = to.0 - from.0;
        let t = ((time - from.0) / seconds) as f32;
        Some(from.2.blend(&to.2, t, seconds as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEED: f32 = 10.0;

    fn at(t: f64) -> View {
        View {
            position: Vec3::X * SPEED * t as f32,
            ..default()
        }
    }

    /// Walk at a steady speed over a link with 100 ms latency, 20 ms jitter
    /// and 2% loss, and look at every frame drawn.
    #[test]
    fn steady_movement_stays_steady_on_a_bad_link() {
        let mut random = crate::testing::Random::new(1);
        let mut arrivals = Vec::new();
        for i in 0..600u32 {
            let sent_ms = 5_000 + i * 1000 / 30;
            if random.unit() < 0.02 {
                continue;
            }
            let sent = f64::from(sent_ms) / 1000.0;
            arrivals.push((sent + 0.08 + random.unit() * 0.04, sent_ms, at(sent)));
        }
        arrivals.sort_by(|a, b| a.0.total_cmp(&b.0));

        let mut motion = Motion::default();
        let mut arrivals = arrivals.into_iter().peekable();
        let frame = 1.0 / 60.0;
        let mut last: Option<Vec3> = None;
        for i in 0..1200 {
            let now = 5.0 + f64::from(i) * frame;
            while let Some((arrived, sent_ms, view)) = arrivals.next_if(|a| a.0 <= now) {
                motion.push(sent_ms, arrived, view);
            }
            let Some(view) = motion.sample(now) else {
                continue;
            };
            // Skip the start, while the clock offset settles.
            if let Some(last) = last.filter(|_| i > 120 && i < 1190) {
                let step = (view.position.x - last.x) / frame as f32;
                assert!((step - SPEED).abs() < SPEED * 0.4, "frame {i}: {step} m/s");
            }
            last = Some(view.position);
        }
    }

    /// Traffic tells where it is less often, and less so further away.
    #[test]
    fn sparse_news_is_smooth_too() {
        let mut motion = Motion::sparse(true);
        let (mut next, mut last) = (0.0, None::<f32>);
        for i in 0..1800 {
            let now = f64::from(i) / 60.0;
            if now >= next {
                let sent = (now * 1000.0) as u32;
                motion.push(sent, now, at(f64::from(sent) / 1000.0));
                next = now + if i < 900 { 0.13 } else { 0.3 };
            }
            let Some(view) = motion.sample(now) else {
                continue;
            };
            if let Some(last) = last.filter(|_| i > 120) {
                let speed = (view.position.x - last) * 60.0;
                // It slows down a little for the first of the longer waits.
                let most = if (900..960).contains(&i) { 0.6 } else { 0.4 };
                assert!((speed - SPEED).abs() < SPEED * most, "frame {i}: {speed}");
            }
            last = Some(view.position.x);
        }
    }

    #[test]
    fn stands_still_when_nothing_arrives() {
        let mut motion = Motion::default();
        for i in 0..10u32 {
            let t = f64::from(i) * 0.033;
            motion.push(i * 33, t, at(t));
        }
        let soon = motion.sample(1.0).unwrap();
        assert_eq!(Some(soon), motion.sample(60.0));
        assert!(soon.position.x <= SPEED * (0.3 + MAX_EXTRAPOLATION as f32));
    }

    #[test]
    fn turns_the_short_way_round() {
        let from = View {
            yaw: 3.0,
            ..default()
        };
        let to = View {
            yaw: -3.0,
            ..default()
        };
        let mid = from.blend(&to, 0.5, 1.0).yaw;
        assert!((mid.abs() - std::f32::consts::PI).abs() < 0.01, "{mid}");
    }

    #[test]
    fn does_not_glide_through_a_teleport() {
        let mut motion = Motion::default();
        motion.push(0, 0.0, at(0.0));
        motion.push(33, 0.033, at(100.0));
        assert_eq!(motion.sample(0.05).unwrap(), at(100.0));
    }
}
