//! On the screen while playing: what the buttons do, the speed, a crosshair or
//! a scope, how the player and the base are; and in the corner the build, frame rate and connection. Never shows IDs or
//! addresses.

use crate::menu::Menu;
use crate::player::{FirstPerson, Offer, Options, Prompt};
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use tsb_net::{LocalPlayer, MyView, Net, Origin, Phase, Player, WorldTime, route};
use tsb_sim::base::{Alarm, Base as Fort, BaseKind, Site};
use tsb_sim::checkpoint;
use tsb_sim::fight::{Arms, Gun, Life};
use tsb_sim::guards::{Guard, GuardShot, Mood};
use tsb_sim::land::{SECTION, section_start, split};
use tsb_sim::{Car, Fired, Land, MySeat, Seat, Wheels, course};

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn)
        .add_systems(Update, (update, guide, base, wounds, scope));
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
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(14.0),
            width: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(Base, line(24.0), TextLayout::justify(Justify::Center))],
    ));
    commands.spawn((
        Health,
        line(34.0),
        Node {
            position_type: PositionType::Absolute,
            // Above the help.
            bottom: Val::Px(126.0),
            left: Val::Px(28.0),
            ..default()
        },
    ));
    let whole = || Node {
        position_type: PositionType::Absolute,
        width: Val::Percent(100.0),
        height: Val::Percent(100.0),
        ..default()
    };
    commands.spawn((
        Pain(0.0),
        GlobalZIndex(-1),
        BackgroundColor(Color::NONE),
        whole(),
    ));
    // The scope: dark at both sides, a ring, and two thin lines.
    let dark = || {
        (
            Node {
                flex_grow: 1.0,
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(Color::srgb(0.01, 0.01, 0.01)),
        )
    };
    let hair = |width, height| {
        (
            Node {
                position_type: PositionType::Absolute,
                width,
                height,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.85)),
        )
    };
    commands.spawn((
        Scope,
        GlobalZIndex(-2),
        Visibility::Hidden,
        whole(),
        children![
            dark(),
            (
                Node {
                    // As wide as the Deck's screen is high.
                    width: Val::Vh(100.0),
                    height: Val::Percent(100.0),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    overflow: Overflow::clip(),
                    ..default()
                },
                children![
                    (
                        // A thick ring that leaves a round hole.
                        Node {
                            position_type: PositionType::Absolute,
                            width: Val::Vh(150.0),
                            height: Val::Vh(150.0),
                            border: UiRect::all(Val::Vh(27.0)),
                            border_radius: BorderRadius::MAX,
                            ..default()
                        },
                        BorderColor::all(Color::srgb(0.01, 0.01, 0.01)),
                    ),
                    hair(Val::Percent(96.0), Val::Px(1.5)),
                    hair(Val::Px(1.5), Val::Percent(96.0)),
                ],
            ),
            dark(),
        ],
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

/// How the base is.
#[derive(Component)]
struct Base;

#[derive(Component)]
struct Health;

/// Red over everything, from 0 to 1, after a wound.
#[derive(Component)]
struct Pain(f32);

#[derive(Component)]
struct Scope;

/// The line at the top: whether anybody knows, and what there is to do.
fn base(
    net: Res<Net>,
    menu: Res<Menu>,
    view: Res<MyView>,
    land: Res<Land>,
    origin: Res<Origin>,
    seat: Res<MySeat>,
    bases: Query<(&Fort, &Site)>,
    guards: Query<&Guard>,
    lives: Query<(&Player, &Life, Has<LocalPlayer>)>,
    mut texts: Query<(&mut Text, &mut TextColor), With<Base>>,
) {
    let mut lines = Vec::new();
    let mut colour = Color::WHITE;
    let here = view.0.position;
    let playing = net.phase().in_game() && !menu.is_open();
    let base = bases.iter().find(|b| playing && b.1.is_near(here));
    if base.is_none() && playing && !course::is_here(here) {
        lines.push(next_base(&land, &origin, view.0));
    }
    if let Some((base, site)) = base {
        let plan = site.plan();
        let guards = || guards.iter().filter(|g| g.base() == base.slot);
        let up = guards().filter(|g| g.mood != Mood::Dead).count();
        let looking = guards().any(|g| g.mood == Mood::Curious);
        let seen = guards().any(|g| g.mood == Mood::Fighting);
        let running = guards().any(|g| g.mood == Mood::Alarm);
        let coming = guards().any(|g| g.mood == Mood::Riding);
        let state = match () {
            _ if base.cleared && site.kind == BaseKind::Checkpoint => "Checkpoint cleared!",
            _ if base.cleared => "Base cleared!",
            _ if coming => "The alarm is ringing: a truck is coming up the road",
            _ if running => "A guard is running for the alarm box!",
            _ if base.loud => "They know you are here",
            _ if seen => "Somebody has seen you, and will shout!",
            _ if looking => "Somebody is looking around",
            _ => "Nobody knows you are here",
        };
        colour = match () {
            _ if base.cleared => Color::srgb(0.6, 1.0, 0.6),
            _ if coming || running || base.loud => Color::srgb(1.0, 0.5, 0.4),
            _ if looking || seen => Color::srgb(1.0, 0.85, 0.35),
            _ => Color::WHITE,
        };
        lines.push(state.to_owned());
        if up == plan.posts.len() && !base.loud && !seen {
            let taken = seat.0.is_some_and(|s| checkpoint::is_disguise(&s.1));
            let hint = match site.kind {
                BaseKind::Depot => "The fuel depot is over the ridge. Clear out the guards.",
                BaseKind::Farm => {
                    "The farm is across the road. Corn hides you, but not from the silo."
                }
                BaseKind::Checkpoint if taken => {
                    "In this car they take you for a stranger. Drive slowly and wait."
                }
                BaseKind::Checkpoint => "Guards block the road. Go through them, or around.",
            };
            lines.push(hint.into());
        }
        let mut facts = Vec::new();
        if !base.cleared {
            facts.push(format!("Guards {up}"));
        }
        let opened = base.opened.iter().filter(|o| **o).count();
        facts.push(format!("Stashes {opened}/{}", plan.stashes.len()));
        if base.alarm == Alarm::Cut {
            facts.push("Alarm cut".into());
        }
        lines.push(facts.join("     "));
        for (player, life, me) in &lives {
            if life.down && !me {
                lines.push(format!(
                    "{} is down: {} s to help",
                    player.name, life.points
                ));
            }
        }
    }
    let text = lines.join("\n");
    for (mut old, mut old_colour) in &mut texts {
        old.set_if_neq(Text(text.clone()));
        old_colour.set_if_neq(TextColor(colour));
    }
}

/// How far it is to the next base, the way the player looks.
fn next_base(land: &Land, origin: &Origin, view: tsb_net::View) -> String {
    let along = origin.along(view.position.x);
    let forwards = (Quat::from_rotation_y(view.yaw) * Vec3::NEG_Z).x > 0.0;
    // Where the road to it leaves the highway.
    let next = (0..12).find_map(|i| {
        let k = split(along).0 + if forwards { i } else { -i };
        let site = land.site(k, origin)?;
        // Or where it lies across the highway.
        let place = match (site.kind, forwards) {
            (BaseKind::Checkpoint | BaseKind::Farm, _) => SECTION / 2.0,
            (BaseKind::Depot, true) => 16.0,
            (BaseKind::Depot, false) => SECTION - 16.0,
        };
        let turn = section_start(k) + f64::from(place);
        let left = if forwards { turn - along } else { along - turn };
        if left <= 0.0 {
            return None;
        }
        let side = if site.turned == forwards {
            "right"
        } else {
            "left"
        };
        Some((left, side, site.kind))
    });
    match next {
        Some((left, _, BaseKind::Checkpoint)) if left >= 950.0 => {
            format!("Checkpoint on the road in {:.1} km", left / 1000.0)
        }
        Some((left, _, BaseKind::Checkpoint)) => {
            let left = ((left / 50.0).ceil() * 50.0) as u32;
            format!("Checkpoint on the road in {left} m")
        }
        Some((left, side, kind)) if left >= 950.0 => {
            let what = match kind {
                BaseKind::Farm => "Guarded farm",
                _ => "Fuel depot",
            };
            format!("{what} in {:.1} km, on the {side}", left / 1000.0)
        }
        Some((left, side, BaseKind::Farm)) => {
            let left = ((left / 50.0).ceil() * 50.0) as u32;
            format!("Guarded farm in {left} m, on the {side}")
        }
        Some((left, side, _)) => {
            let left = ((left / 50.0).ceil() * 50.0) as u32;
            format!("Fuel depot: turn {side} in {left} m")
        }
        None => String::new(),
    }
}

fn wounds(
    time: Res<Time>,
    net: Res<Net>,
    menu: Res<Menu>,
    seat: Res<MySeat>,
    arms: Res<Arms>,
    lives: Query<(&Player, &Life, Has<LocalPlayer>)>,
    mut shots: MessageReader<GuardShot>,
    mut texts: Query<&mut Text, With<Health>>,
    mut pain: Query<(&mut Pain, &mut BackgroundColor)>,
) {
    let me = lives.iter().find(|l| l.2);
    let hit = shots
        .read()
        .any(|s| s.hit.is_some() && s.hit == me.map(|m| m.0.id));
    let life = me.map(|m| *m.1).unwrap_or_default();
    let playing = net.phase().in_game() && !menu.is_open();
    let text = if !playing {
        String::new()
    } else {
        let mut s = match life.down {
            true => "Down".to_owned(),
            false => format!("Health {}", life.points),
        };
        if seat.0.is_none() || seat.rides_along() {
            let name = match arms.held {
                Gun::Rifle => "Rifle",
                Gun::Pistol => "Pistol",
                _ => "Automatic",
            };
            s += &if arms.reloading > 0.0 {
                format!("\n{name}  reloading")
            } else {
                format!("\n{name}  {} / {}", arms.left(), arms.held.rounds())
            };
        }
        s
    };
    for mut old in &mut texts {
        old.set_if_neq(Text(text.clone()));
    }
    for (mut pain, mut colour) in &mut pain {
        if hit {
            pain.0 = (pain.0 + 0.4).min(1.0);
        }
        pain.0 *= (-3.0 * time.delta_secs()).exp();
        let weak = (0.5 - f32::from(life.points) / 100.0).max(0.0) * 0.45;
        let red = match () {
            _ if !playing => 0.0,
            _ if life.down => 0.4,
            _ => pain.0 * 0.35 + weak,
        };
        colour.set_if_neq(BackgroundColor(Color::srgba(0.6, 0.02, 0.0, red)));
    }
}

fn scope(
    menu: Res<Menu>,
    seat: Res<MySeat>,
    arms: Res<Arms>,
    eyes: Query<&FirstPerson>,
    mut scope: Query<&mut Visibility, With<Scope>>,
) {
    let on = (seat.0.is_none() || seat.rides_along())
        && arms.held == Gun::Rifle
        && !menu.is_open()
        && eyes.single().is_ok_and(|e| e.zoom() > 0.7);
    for mut visible in &mut scope {
        visible.set_if_neq(if on {
            Visibility::Visible
        } else {
            Visibility::Hidden
        });
    }
}

/// What the buttons do where the player is now.
fn guide(
    net: Res<Net>,
    menu: Res<Menu>,
    seat: Res<MySeat>,
    prompt: Res<Prompt>,
    options: Res<Options>,
    time: Res<Time<Real>>,
    cars: Query<(&Car, &Wheels)>,
    lives: Query<(&Life, Has<LocalPlayer>)>,
    arms: Res<Arms>,
    eyes: Query<&FirstPerson>,
    mut fired: MessageReader<Fired>,
    mut struck: Local<f32>,
    mut since: Local<(Option<Seat>, f32)>,
    mut texts: ParamSet<(
        Query<&mut Text, With<Guide>>,
        Query<&mut Text, With<Speed>>,
        Query<(&mut Visibility, &mut BackgroundColor), With<Crosshair>>,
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
    let down = lives.iter().find(|l| l.1 && l.0.down).map(|l| l.0);
    let friends = lives.iter().filter(|l| !l.1).count();
    let hold = |what: &str| {
        let done = (prompt.held * 10.0) as usize;
        if done == 0 {
            format!("Hold X  {what}")
        } else {
            format!("{what}  {}{}", "|".repeat(done), ".".repeat(10 - done))
        }
    };
    let help = match (sitting, prompt.offer) {
        _ if !playing => String::new(),
        _ if let Some(life) = down => {
            if friends > 0 {
                format!(
                    "You are down, but you still have your pistol\nYour friend can help you up, or you are back at the ridge in {} s",
                    life.points
                )
            } else {
                "You are down\nThe base starts again".into()
            }
        }
        (None, _) if prompt.stab => "R1  Knife".into(),
        (None, Some(Offer::Seat(id, seat))) => {
            let car = cars.iter().find(|c| c.0.id == id).map(|c| c.0);
            match (seat, car.map(|c| (c.ride(), c.stranger))) {
                (Seat::Driver, Some((ride, true))) => format!("X  Borrow the {}", ride.name),
                (Seat::Driver, Some((ride, _))) if !ride.armed => {
                    format!("X  Drive the {}", ride.name)
                }
                (Seat::Driver, _) => "X  Drive".into(),
                (Seat::Gunner, Some((ride, _))) if !ride.armed => {
                    format!("X  Climb on the {}", ride.name)
                }
                (Seat::Gunner, _) => "X  Take the gun".into(),
            }
        }
        (None, Some(Offer::CutAlarm(_))) => hold("Cut the alarm"),
        (None, Some(Offer::Stash(..))) => hold("Open the stash"),
        (None, Some(Offer::Revive(_))) => hold("Help your friend up"),
        (None, None) if since.1 < 25.0 => "Left stick  Walk, click to run     Right stick  Look\n\
             R2  Shoot     L2  Aim     Y  Other gun     X  Reload     R1  Knife\n\
             B  Crouch     A  Jump     Walk up to a car to get in"
            .into(),
        (None, None) => String::new(),
        (Some(Seat::Driver), _) => {
            let shares = car.is_some_and(|c| c.gunner.is_some());
            let armed = car.is_some_and(|c| c.ride().armed);
            let mut s = String::from("X  Get out");
            if !shares {
                s += match armed {
                    true => "     Y  Go to the gun",
                    false => "     Y  Climb on the back",
                };
            }
            if new_here {
                let view = if options.chase {
                    "from the seat"
                } else {
                    "from behind"
                };
                let fire = if shares || !armed {
                    ""
                } else {
                    "R1  Shoot     "
                };
                s = format!(
                    "R2  Gas     L2  Brake, back     Left stick  Steer     A  Handbrake\n\
                     {fire}B  Horn     R3  View {view}     D-pad down  Set upright\n{s}"
                );
            }
            s
        }
        (Some(Seat::Gunner), _) => {
            let mut s = String::from("X  Get out");
            if car.is_some_and(|c| c.stranger) {
                s += "     Y  Take the wheel";
            } else if car.is_some_and(|c| c.driver.is_none()) {
                s += "     Y  Drive";
            }
            if new_here {
                let more = match seat.rides_along() {
                    true => "     R1  Other gun     B  Reload",
                    false => "",
                };
                s = format!("R2  Shoot     L2  Zoom     Right stick  Aim{more}\n{s}");
            }
            s
        }
    };
    for mut text in &mut texts.p0() {
        text.set_if_neq(Text(help.clone()));
    }
    let speed = seat.0.and_then(|s| cars.get(s.0).ok()).filter(|_| playing);
    let speed = speed.map_or(String::new(), |(_, w)| {
        format!("{:.0} km/h", w.speed.abs() * 3.6)
    });
    for mut text in &mut texts.p1() {
        text.set_if_neq(Text(speed.clone()));
    }
    let has_gun = match (sitting, car) {
        // The scope has its own.
        _ if sitting.is_none() || seat.rides_along() => {
            let scoped = arms.held == Gun::Rifle && eyes.single().is_ok_and(|e| e.zoom() > 0.7);
            !scoped
        }
        (Some(Seat::Gunner), _) => true,
        (Some(Seat::Driver), Some(car)) => car.gunner.is_none() && car.ride().armed,
        _ => false,
    };
    // Red for a moment when a shot counts.
    *struck -= time.delta_secs();
    if fired.read().any(|f| f.hit) {
        *struck = 0.14;
    }
    let colour = if *struck > 0.0 {
        Color::srgb(1.0, 0.15, 0.1)
    } else {
        Color::WHITE
    };
    for (mut visible, mut old) in &mut texts.p2() {
        old.set_if_neq(BackgroundColor(colour));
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
    land: Res<Land>,
    origin: Res<Origin>,
    view: Res<MyView>,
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
    if net.phase().in_game() {
        let along = origin.along(view.0.position.x) / 1000.0;
        s += &format!("map {}  at {along:.1} km\n", land.seed);
    }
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
