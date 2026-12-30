//! On the screen while playing: what the buttons do, the speed and a crosshair;
//! and in the corner the build, frame rate and connection. Never shows IDs or
//! addresses.

use crate::menu::Menu;
use crate::player::{Options, Prompt};
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use tsb_net::{Net, Phase, WorldTime, route};
use tsb_sim::{MySeat, Seat, Wheels};

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn)
        .add_systems(Update, (update, guide));
}

#[derive(Component)]
struct HudText;

fn spawn(mut commands: Commands) {
    commands.spawn((
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(14.0),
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
    let line = |size: f32| {
        (
            Text::new(""),
            TextFont {
                font_size: FontSize::Px(size),
                ..default()
            },
            TextShadow::default(),
        )
    };
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(26.0),
            width: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(Guide, line(24.0), TextLayout::justify(Justify::Center))],
    ));
    commands.spawn((
        Speed,
        line(40.0),
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(20.0),
            right: Val::Px(28.0),
            ..default()
        },
    ));
    commands.spawn((
        Crosshair,
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(50.0),
            top: Val::Percent(50.0),
            width: Val::Px(6.0),
            height: Val::Px(6.0),
            margin: UiRect {
                left: Val::Px(-3.0),
                top: Val::Px(-3.0),
                ..default()
            },
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BackgroundColor(Color::WHITE),
        BorderColor::all(Color::BLACK),
    ));
}

#[derive(Component)]
struct Guide;

#[derive(Component)]
struct Speed;

#[derive(Component)]
struct Crosshair;

/// What the buttons do where the player is now.
fn guide(
    net: Res<Net>,
    menu: Res<Menu>,
    seat: Res<MySeat>,
    prompt: Res<Prompt>,
    options: Res<Options>,
    time: Res<Time<Real>>,
    cars: Query<&Wheels>,
    mut since: Local<(Option<Seat>, f32)>,
    mut texts: ParamSet<(
        Query<&mut Text, With<Guide>>,
        Query<&mut Text, With<Speed>>,
        Query<&mut Visibility, With<Crosshair>>,
    )>,
) {
    let playing = net.phase().in_game() && !menu.is_open();
    let sitting = seat.0.map(|s| s.2);
    if since.0 != sitting || !playing {
        *since = (sitting, 0.0);
    }
    since.1 += time.delta_secs();
    // The full list is only in the way once it has been read.
    let new_here = since.1 < 12.0;
    let car = seat.0.map(|s| s.1);
    let help = match (sitting, prompt.0) {
        _ if !playing => String::new(),
        (None, Some((_, Seat::Driver))) => "X  Drive".into(),
        (None, Some((_, Seat::Gunner))) => "X  Take the gun".into(),
        (None, None) if new_here => {
            "Left stick  Walk     Right stick  Look     R2  Run\nWalk up to a car to get in".into()
        }
        (None, None) => String::new(),
        (Some(Seat::Driver), _) => {
            let shares = car.is_some_and(|c| c.gunner.is_some());
            let mut s = String::from("X  Get out");
            if !shares {
                s += "     Y  Go to the gun";
            }
            if new_here {
                let view = if options.chase {
                    "from the seat"
                } else {
                    "from behind"
                };
                let fire = if shares { "" } else { "R1  Shoot     " };
                s = format!(
                    "R2  Gas     L2  Brake, back     Left stick  Steer     A  Handbrake\n\
                     {fire}R3  View {view}     D-pad down  Set upright\n{s}"
                );
            }
            s
        }
        (Some(Seat::Gunner), _) => {
            let mut s = String::from("X  Get out");
            if car.is_some_and(|c| c.driver.is_none()) {
                s += "     Y  Drive";
            }
            if new_here {
                s = format!("R2  Shoot     L2  Zoom     Right stick  Aim\n{s}");
            }
            s
        }
    };
    for mut text in &mut texts.p0() {
        text.set_if_neq(Text(help.clone()));
    }
    let speed = seat.0.and_then(|s| cars.get(s.0).ok()).filter(|_| playing);
    let speed = speed.map_or(String::new(), |w| {
        format!("{:.0} km/h", w.speed.abs() * 3.6)
    });
    for mut text in &mut texts.p1() {
        text.set_if_neq(Text(speed.clone()));
    }
    let has_gun = match (sitting, car) {
        (Some(Seat::Gunner), _) => true,
        (Some(Seat::Driver), Some(car)) => car.gunner.is_none(),
        _ => false,
    };
    for mut visible in &mut texts.p2() {
        visible.set_if_neq(if playing && has_gun {
            Visibility::Visible
        } else {
            Visibility::Hidden
        });
    }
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
    if gamepads.is_empty() {
        s += "no gamepad\n";
    }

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
