//! On-screen build info, frame rate, connection quality and raw gamepad values.
//! Never shows IDs or addresses.

use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use tsb_net::{Net, Phase, WorldTime, route};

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
    net: Res<Net>,
    world: Res<WorldTime>,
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
    s += &describe_net(&net, world.0);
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
    s += "left stick move, right stick look, RT sprint, LT beep, Menu button menu";

    for mut text in &mut hud {
        **text = s.clone();
    }
}

fn describe_net(net: &Net, world_secs: f32) -> String {
    let secs = world_secs as u32;
    let clock = format!("{}:{:02}", secs / 60, secs % 60);
    let mut s = match net.phase() {
        _ if !net.has_identity() => "this device has no keys, so nobody can join\n".into(),
        Phase::Menu | Phase::Joining { .. } | Phase::Reconnecting { .. } => String::new(),
        Phase::Hosting if net.links.is_empty() => format!("your game, alone  {clock}\n"),
        Phase::Hosting => format!("your game  {clock}\n"),
        Phase::Guest { peer } => format!("{}'s game  {clock}\n", net.peer_name(peer)),
    };
    for link in &net.links {
        s += &format!(
            "{}: ping {:.0} ms  loss {:.1}%  {}\n",
            link.name,
            link.ping_ms,
            link.loss_percent,
            route(link.relayed),
        );
        if link.silent_secs >= 2 {
            s += &format!("nothing from {} for {} s\n", link.name, link.silent_secs);
        }
    }
    if net.relay_only() {
        s += "relay only (test)\n";
    }
    s
}
