//! The menus: a title, a few lines of text and a list of buttons, worked with
//! the D-pad or left stick, A and B (arrow keys, Enter and Escape on a
//! desktop). For the second player, joining is: open the game, press Join.

use crate::player::{self, deadzone};
use crate::update::{self, Update as SelfUpdate};
use bevy::prelude::*;
use tsb_net::{LocalPlayer, MyView, Net, NetCommand, PeerStatus, Phase, Player};
use tsb_sim::depot::Site;
use tsb_sim::fight::Act;
use tsb_sim::{Assist, course};

pub fn plugin(app: &mut App) {
    app.init_resource::<Menu>()
        .add_systems(Startup, spawn)
        .add_systems(Update, (read_input, refresh, draw, pause).chain());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Play,
    Join(usize),
    Resume,
    Restart,
    /// Switch the driving help.
    Assist,
    /// Start the base again.
    Again,
    GoTo(player::Place),
    Leave,
    RelayOnly(bool),
    Quit,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Screen {
    title: String,
    text: String,
    buttons: Vec<(Action, String)>,
}

#[derive(Resource, Default)]
pub struct Menu {
    /// Opened with the Menu button while playing.
    paused: bool,
    screen: Option<Screen>,
    selected: usize,
}

impl Menu {
    pub fn is_open(&self) -> bool {
        self.screen.is_some()
    }

    /// Show another screen. The selection stays on the same button when that
    /// moves, except that the top button stays the top one: "Play" turning
    /// into "Join" must not push the selection down.
    fn show(&mut self, screen: Option<Screen>) {
        if self.screen == screen {
            return;
        }
        let kept = self.screen.as_ref().filter(|_| self.selected > 0);
        let kept = kept.zip(screen.as_ref()).and_then(|(old, new)| {
            let action = old.buttons.get(self.selected)?.0;
            (old.title == new.title)
                .then(|| new.buttons.iter().position(|b| b.0 == action))
                .flatten()
        });
        self.selected = kept.unwrap_or(0);
        self.screen = screen;
    }
}

struct Peer {
    index: usize,
    name: String,
    status: PeerStatus,
}

struct Situation {
    phase: Phase,
    paused: bool,
    host_name: String,
    notice: Option<String>,
    peers: Vec<Peer>,
    update_ready: bool,
    assist: Assist,
    /// On the driving course, not on the highway.
    on_course: bool,
    /// A base is close.
    at_base: bool,
    /// The other player, if there is one.
    friend: Option<String>,
    /// Only on test builds: whether the relay is forced.
    relay_only: Option<bool>,
}

fn screen(s: Situation) -> Option<Screen> {
    let button = |action, text: &str| (action, text.to_owned());
    let mut out = Screen::default();
    match s.phase {
        Phase::Joining { .. } => {
            out.title = format!("Joining {}...", s.host_name);
            out.buttons.push(button(Action::Leave, "Cancel"));
            return Some(out);
        }
        Phase::Reconnecting { .. } => {
            out.title = format!("Lost {}. Reconnecting...", s.host_name);
            out.text = "This carries on by itself once the connection is back.".into();
            out.buttons.push(button(Action::Leave, "Stop waiting"));
            return Some(out);
        }
        Phase::Hosting | Phase::Guest { .. } if !s.paused => return None,
        Phase::Hosting | Phase::Guest { .. } => {
            out.title = "Paused".into();
            out.buttons.push(button(Action::Resume, "Resume"));
        }
        Phase::Menu => out.title = "The Stealth Brothers".into(),
    }

    let mut lines: Vec<String> = s.notice.into_iter().collect();
    if !matches!(s.phase, Phase::Guest { .. }) {
        for peer in &s.peers {
            let name = &peer.name;
            match peer.status {
                PeerStatus::CanJoin => out
                    .buttons
                    .push((Action::Join(peer.index), format!("Join {name}"))),
                PeerStatus::OtherVersion { newer: true } => lines.push(format!(
                    "Update needed: {name} has a newer version of the game."
                )),
                PeerStatus::OtherVersion { newer: false } => lines.push(format!(
                    "Update needed: {name} has an older version of the game."
                )),
                PeerStatus::Idle | PeerStatus::Away => {}
            }
        }
    }
    out.text = lines.join("\n");

    if s.phase == Phase::Menu {
        out.buttons.push(button(Action::Play, "Play"));
    }
    if s.update_ready {
        out.buttons
            .push(button(Action::Restart, "Restart to update"));
    }
    if s.phase != Phase::Menu {
        let text = match s.assist {
            Assist::Full => "Driving help: full",
            Assist::Light => "Driving help: a little",
        };
        out.buttons.push(button(Action::Assist, text));
        if s.phase == Phase::Hosting && s.at_base {
            out.buttons
                .push(button(Action::Again, "Start the base again"));
        }
        if let Some(friend) = &s.friend {
            let go = Action::GoTo(player::Place::Friend);
            out.buttons.push((go, format!("Go to {friend}")));
        }
        out.buttons.push(if !s.on_course {
            button(
                Action::GoTo(player::Place::Course),
                "Go to the driving course",
            )
        } else {
            button(Action::GoTo(player::Place::Highway), "Go to the highway")
        });
    }
    match s.relay_only {
        Some(true) => out.buttons.push(button(
            Action::RelayOnly(false),
            "Connection test: relay only",
        )),
        Some(false) => out
            .buttons
            .push(button(Action::RelayOnly(true), "Connection test: off")),
        None => {}
    }
    out.buttons.push(if s.phase == Phase::Menu {
        button(Action::Quit, "Quit")
    } else {
        button(Action::Leave, "Leave game")
    });
    Some(out)
}

fn refresh(
    net: Res<Net>,
    update: Res<SelfUpdate>,
    options: Res<player::Options>,
    view: Res<MyView>,
    sites: Query<&Site>,
    friends: Query<&Player, Without<LocalPlayer>>,
    mut menu: ResMut<Menu>,
) {
    if !net.phase().in_game() {
        menu.paused = false;
    }
    let screen = screen(Situation {
        phase: net.phase(),
        paused: menu.paused,
        host_name: net
            .phase()
            .host()
            .map_or(String::new(), |p| net.peer_name(p).into()),
        notice: net.notice.clone(),
        peers: net
            .peers()
            .map(|(index, name, status)| Peer {
                index,
                name: name.into(),
                status,
            })
            .collect(),
        update_ready: update.ready(),
        assist: options.assist,
        on_course: course::is_here(view.0.position),
        at_base: sites.iter().any(|s| s.is_near(view.0.position)),
        friend: friends.iter().next().map(|f| f.name.clone()),
        relay_only: (net.has_identity() && update::IS_TEST_BUILD).then(|| net.relay_only()),
    });
    menu.show(screen);
}

#[derive(Default)]
struct Input {
    up: bool,
    down: bool,
    accept: bool,
    back: bool,
    menu: bool,
}

fn read_input(
    gamepads: Query<&Gamepad>,
    keys: Res<ButtonInput<KeyCode>>,
    mut stick_was: Local<i8>,
    mut menu: ResMut<Menu>,
    mut options: ResMut<player::Options>,
    net: Res<Net>,
    mut requests: MessageWriter<NetCommand>,
    mut acts: MessageWriter<Act>,
    mut trips: MessageWriter<player::GoTo>,
    mut exit: MessageWriter<AppExit>,
) {
    let pad = |b| gamepads.iter().any(|g| g.just_pressed(b));
    let mut input = Input {
        up: pad(GamepadButton::DPadUp) || keys.just_pressed(KeyCode::ArrowUp),
        down: pad(GamepadButton::DPadDown) || keys.just_pressed(KeyCode::ArrowDown),
        accept: pad(GamepadButton::South) || keys.just_pressed(KeyCode::Enter),
        back: pad(GamepadButton::East),
        menu: pad(GamepadButton::Start) || keys.just_pressed(KeyCode::Escape),
    };
    let y: f32 = gamepads.iter().map(|g| deadzone(g.left_stick()).y).sum();
    let stick = if y > 0.5 {
        1
    } else if y < -0.5 {
        -1
    } else {
        0
    };
    if std::mem::replace(&mut *stick_was, stick) != stick {
        input.up |= stick == 1;
        input.down |= stick == -1;
    }

    if input.menu && net.phase().in_game() {
        menu.paused = !menu.paused;
        return;
    }
    let Some(screen) = &menu.screen else {
        return;
    };
    if input.back && menu.paused {
        menu.paused = false;
        return;
    }
    let count = screen.buttons.len();
    let action = screen.buttons.get(menu.selected).map(|b| b.0);
    if input.down {
        menu.selected = (menu.selected + 1) % count;
    } else if input.up {
        menu.selected = (menu.selected + count - 1) % count;
    }
    let Some(action) = action.filter(|_| input.accept) else {
        return;
    };
    match action {
        Action::Play => {
            requests.write(NetCommand::Host);
        }
        Action::Join(peer) => {
            requests.write(NetCommand::Join(peer));
        }
        Action::Leave => {
            requests.write(NetCommand::Leave);
        }
        Action::RelayOnly(on) => {
            requests.write(NetCommand::RelayOnly(on));
        }
        Action::Assist => {
            options.assist = match options.assist {
                Assist::Full => Assist::Light,
                Assist::Light => Assist::Full,
            };
        }
        Action::Again => {
            acts.write(Act::Restart);
            menu.paused = false;
        }
        Action::GoTo(place) => {
            trips.write(player::GoTo(place));
            menu.paused = false;
        }
        Action::Resume => menu.paused = false,
        Action::Restart => update::restart(&mut exit),
        Action::Quit => {
            exit.write(AppExit::Success);
        }
    }
}

/// Pausing stops the game only while alone.
fn pause(menu: Res<Menu>, net: Res<Net>, mut time: ResMut<Time<Virtual>>) {
    let stop = menu.paused && net.phase() == Phase::Hosting && net.links.is_empty();
    if stop != time.is_paused() {
        if stop { time.pause() } else { time.unpause() }
    }
}

#[derive(Component)]
struct Panel;

fn spawn(mut commands: Commands) {
    commands.spawn((
        Panel,
        Visibility::Hidden,
        GlobalZIndex(1),
        BackgroundColor(Color::srgba(0.03, 0.04, 0.07, 0.75)),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            row_gap: Val::Px(14.0),
            ..default()
        },
    ));
}

fn draw(
    mut commands: Commands,
    menu: Res<Menu>,
    mut drawn: Local<Option<(Screen, usize)>>,
    mut panel: Query<(Entity, &mut Visibility), With<Panel>>,
) {
    let wanted = menu.screen.clone().map(|s| (s, menu.selected));
    if *drawn == wanted {
        return;
    }
    let Ok((panel, mut visibility)) = panel.single_mut() else {
        return;
    };
    commands.entity(panel).despawn_children();
    *visibility = if wanted.is_some() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    if let Some((screen, selected)) = &wanted {
        commands.entity(panel).with_children(|p| {
            let line = |text: &str, size: f32, colour: Color| {
                (
                    Text::new(text),
                    TextFont {
                        font_size: FontSize::Px(size),
                        ..default()
                    },
                    TextColor(colour),
                    TextLayout::justify(Justify::Center),
                )
            };
            p.spawn(line(&screen.title, 52.0, Color::WHITE));
            if !screen.text.is_empty() {
                p.spawn(line(&screen.text, 26.0, Color::srgb(1.0, 0.85, 0.4)));
            }
            for (i, (_, text)) in screen.buttons.iter().enumerate() {
                let (back, front) = if i == *selected {
                    (Color::srgb(0.95, 0.75, 0.2), Color::BLACK)
                } else {
                    (Color::srgba(1.0, 1.0, 1.0, 0.12), Color::WHITE)
                };
                p.spawn((
                    Node {
                        width: Val::Px(460.0),
                        padding: UiRect::axes(Val::Px(20.0), Val::Px(12.0)),
                        justify_content: JustifyContent::Center,
                        ..default()
                    },
                    BackgroundColor(back),
                    children![line(text, 32.0, front)],
                ));
            }
        });
    }
    *drawn = wanted;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(phase: Phase, status: PeerStatus) -> Situation {
        Situation {
            phase,
            paused: true,
            host_name: "Ann".into(),
            notice: None,
            peers: vec![Peer {
                index: 0,
                name: "Ann".into(),
                status,
            }],
            update_ready: false,
            assist: Assist::Full,
            on_course: false,
            at_base: true,
            friend: (phase != Phase::Menu).then(|| "Ann".into()),
            relay_only: None,
        }
    }

    fn labels(s: &Screen) -> Vec<&str> {
        s.buttons.iter().map(|b| b.1.as_str()).collect()
    }

    #[test]
    fn the_top_button_is_join_when_a_friend_is_playing() {
        let away = screen(at(Phase::Menu, PeerStatus::Away)).unwrap();
        assert_eq!(labels(&away), ["Play", "Quit"]);
        let playing = screen(at(Phase::Menu, PeerStatus::CanJoin)).unwrap();
        assert_eq!(labels(&playing), ["Join Ann", "Play", "Quit"]);
        let paused = screen(at(Phase::Hosting, PeerStatus::CanJoin)).unwrap();
        assert_eq!(
            labels(&paused),
            [
                "Resume",
                "Join Ann",
                "Driving help: full",
                "Start the base again",
                "Go to Ann",
                "Go to the driving course",
                "Leave game"
            ]
        );
    }

    #[test]
    fn a_guest_is_not_offered_another_join() {
        let s = screen(at(Phase::Guest { peer: 0 }, PeerStatus::CanJoin)).unwrap();
        assert_eq!(
            labels(&s),
            [
                "Resume",
                "Driving help: full",
                "Go to Ann",
                "Go to the driving course",
                "Leave game"
            ]
        );
    }

    #[test]
    fn other_versions_say_update_needed() {
        for newer in [true, false] {
            let s = screen(at(Phase::Menu, PeerStatus::OtherVersion { newer })).unwrap();
            assert!(s.text.contains("Update needed"));
            assert_eq!(labels(&s), ["Play", "Quit"]);
        }
    }

    #[test]
    fn restart_is_offered_only_when_an_update_is_ready() {
        let mut s = at(Phase::Menu, PeerStatus::Away);
        s.update_ready = true;
        assert_eq!(
            labels(&screen(s).unwrap()),
            ["Play", "Restart to update", "Quit"]
        );
    }

    #[test]
    fn the_selection_follows_its_button() {
        let mut menu = Menu::default();
        menu.show(screen(at(Phase::Menu, PeerStatus::Away)));
        // Untouched: whatever is on top.
        menu.show(screen(at(Phase::Menu, PeerStatus::CanJoin)));
        assert_eq!(menu.selected, 0);
        // On Quit, which moves up when Join goes away.
        menu.selected = 2;
        menu.show(screen(at(Phase::Menu, PeerStatus::Away)));
        assert_eq!(menu.selected, 1);
    }
}
