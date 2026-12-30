//! On-screen build info, frame rate and raw gamepad values (for the M0 checks).

use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn).add_systems(Update, update);
}

#[derive(Component)]
struct HudText;

fn spawn(mut commands: Commands) {
    commands.spawn((
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(18.0),
            ..default()
        },
        TextShadow::default(),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(10.0),
            left: Val::Px(10.0),
            ..default()
        },
        HudText,
    ));
}

fn update(
    diagnostics: Res<DiagnosticsStore>,
    gamepads: Query<&Gamepad>,
    windows: Query<&Window>,
    perf: Res<crate::perf::PerfSettings>,
    update: Res<crate::update::Update>,
    mut hud: Query<&mut Text, With<HudText>>,
) {
    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    let frame_ms = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    let size = windows
        .iter()
        .next()
        .map(|w| format!("{}x{}", w.physical_width(), w.physical_height()))
        .unwrap_or_default();

    let mut s = format!(
        "The Stealth Brothers  build {}  {}\n{}\n{fps:.0} fps  {frame_ms:.1} ms  {size}\n{}\n",
        crate::BUILD,
        crate::CHANGE,
        update.describe(),
        perf.describe(),
    );
    for g in &gamepads {
        let (l, r) = (g.left_stick(), g.right_stick());
        let lt = g.get(GamepadButton::LeftTrigger2).unwrap_or(0.0);
        let rt = g.get(GamepadButton::RightTrigger2).unwrap_or(0.0);
        s += &format!(
            "L {:+.2} {:+.2}  R {:+.2} {:+.2}  LT {lt:.2}  RT {rt:.2}\n",
            l.x, l.y, r.x, r.y
        );
    }
    if gamepads.is_empty() {
        s += "no gamepad\n";
    }
    s += "left stick move, right stick look, RT sprint, LT beep";

    for mut text in &mut hud {
        **text = s.clone();
    }
}
