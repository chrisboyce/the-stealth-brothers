//! Performance probes, toggled from the gamepad so testing needs no typing:
//! D-pad left switches vsync, D-pad right cycles the main GPU costs (shadows
//! and MSAA).

use bevy::prelude::*;
use bevy::render::view::Msaa;
use bevy::window::PresentMode;

pub fn plugin(app: &mut App) {
    app.init_resource::<PerfSettings>()
        .add_systems(Update, (toggle, apply).chain());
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
            "vsync {}  shadows {}  msaa {}x (D-pad left, right)",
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
