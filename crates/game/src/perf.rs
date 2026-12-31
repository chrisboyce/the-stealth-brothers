//! Performance probes, toggled from the gamepad so testing needs no typing:
//! D-pad left switches vsync, D-pad right cycles the main GPU costs (shadows
//! and MSAA). Frame times go to the log once a minute.

use bevy::prelude::*;
use bevy::render::view::Msaa;
use bevy::window::PresentMode;
use std::time::Instant;

pub fn plugin(app: &mut App) {
    app.init_resource::<PerfSettings>()
        .add_systems(Update, ((toggle, apply).chain(), log_frames));
}

/// Shadows and MSAA combinations that D-pad right cycles through, heaviest first.
const LEVELS: [(bool, Msaa); 4] = [
    (true, Msaa::Sample4),
    (true, Msaa::Off),
    (false, Msaa::Sample4),
    (false, Msaa::Off),
];

#[derive(Resource)]
pub struct PerfSettings {
    pub vsync: bool,
    level: usize,
}

impl Default for PerfSettings {
    fn default() -> Self {
        Self {
            vsync: true,
            level: 0,
        }
    }
}

impl PerfSettings {
    pub fn shadows(&self) -> bool {
        LEVELS[self.level].0
    }

    pub fn msaa(&self) -> Msaa {
        LEVELS[self.level].1
    }

    pub fn describe(&self) -> String {
        format!(
            "vsync {}  shadows {}  msaa {}x",
            if self.vsync { "on" } else { "off" },
            if self.shadows() { "on" } else { "off" },
            self.msaa().samples(),
        )
    }
}

fn toggle(gamepads: Query<&Gamepad>, mut settings: ResMut<PerfSettings>) {
    for g in &gamepads {
        if g.just_pressed(GamepadButton::DPadLeft) {
            settings.vsync = !settings.vsync;
        }
        if g.just_pressed(GamepadButton::DPadRight) {
            settings.level = (settings.level + 1) % LEVELS.len();
        }
    }
}

fn apply(
    settings: Res<PerfSettings>,
    mut windows: Query<&mut Window>,
    mut lights: Query<&mut DirectionalLight>,
    mut cameras: Query<&mut Msaa, With<Camera3d>>,
) {
    if !settings.is_changed() {
        return;
    }
    let present = if settings.vsync {
        PresentMode::AutoVsync
    } else {
        PresentMode::AutoNoVsync
    };
    for mut w in &mut windows {
        w.present_mode = present;
    }
    for mut light in &mut lights {
        light.shadow_maps_enabled = settings.shadows();
    }
    for mut msaa in &mut cameras {
        *msaa = settings.msaa();
    }
    info!("perf settings: {}", settings.describe());
}

/// How long frames took, so that a log can tell whether a game was smooth.
#[derive(Default)]
struct Frames {
    last: Option<Instant>,
    took: Vec<f32>,
    passed: f32,
}

impl Frames {
    /// Adds one frame, in milliseconds. Gives a line for the log once a minute.
    fn add(&mut self, took: f32) -> Option<String> {
        // The Deck was asleep, or the game was just starting.
        if took > 2000.0 {
            return None;
        }
        self.took.push(took);
        self.passed += took;
        if self.passed < 60_000.0 {
            return None;
        }
        let over = |ms: f32| self.took.iter().filter(|t| **t > ms).count();
        let (late, bad) = (over(25.0), over(50.0));
        self.took.sort_by(f32::total_cmp);
        let at = |q: f32| self.took[((self.took.len() - 1) as f32 * q) as usize];
        let line = format!(
            "last minute: {} frames, {:.1} ms median, {:.1} ms 99%, worst {:.0} ms, \
             {late} over 25 ms, {bad} over 50 ms",
            self.took.len(),
            at(0.5),
            at(0.99),
            at(1.0),
        );
        self.took.clear();
        self.passed = 0.0;
        Some(line)
    }
}

fn log_frames(mut frames: Local<Frames>) {
    let now = Instant::now();
    if let Some(last) = frames.last.replace(now)
        && let Some(line) = frames.add((now - last).as_secs_f32() * 1000.0)
    {
        info!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_minute_of_frames_makes_one_line() {
        let mut frames = Frames::default();
        assert_eq!(frames.add(9000.0), None);
        assert_eq!(frames.add(40.0), None);
        let lines: Vec<_> = (0..4000).filter_map(|_| frames.add(16.0)).collect();
        assert_eq!(
            lines,
            [
                "last minute: 3749 frames, 16.0 ms median, 16.0 ms 99%, worst 40 ms, \
              1 over 25 ms, 0 over 50 ms"
            ]
        );
    }
}
