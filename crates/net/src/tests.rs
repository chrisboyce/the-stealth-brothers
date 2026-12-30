//! Two games in one process. The first group uses real iroh connections over
//! the loopback address, with no relays and no lookup service. The last test
//! replaces iroh with an in-process link that behaves badly.

use crate::testing::BadLink;
use crate::*;
use aeronet_io::{Session, SessionEndpoint, connection::Disconnect, server::Server};
use aeronet_iroh::endpoint::IrohEndpoint;
use aeronet_replicon::{client::AeronetRepliconClient, server::AeronetRepliconServer};
use bevy::platform::time::Instant;
use iroh::{SecretKey, address_lookup::MemoryLookup};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(30);

fn key(n: u8) -> SecretKey {
    SecretKey::from_bytes(&[n; 32])
}

/// Player `n`, who knows the players in `peers`.
fn game(n: u8, peers: &[u8], lookup: &MemoryLookup) -> App {
    game_with(n, peers, lookup, PROTOCOL_VERSION)
}

fn game_with(n: u8, peers: &[u8], lookup: &MemoryLookup, protocol: u32) -> App {
    let identity = Identity {
        name: format!("P{n}"),
        key: key(n),
        peers: peers
            .iter()
            .map(|p| identity::Peer {
                name: format!("P{p}"),
                id: key(*p).public(),
            })
            .collect(),
    };
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        NetPlugin(Options {
            protocol,
            reach: Reach::Loopback(lookup.clone()),
            ..Options::new(Some(identity))
        }),
    ));
    app.finish();
    app.cleanup();
    let lookup = lookup.clone();
    run(&mut [&mut app], |apps| {
        let world = apps[0].world_mut();
        let Ok(endpoint) = world.query::<&IrohEndpoint>().single(world) else {
            return false;
        };
        lookup.set_endpoint_info(endpoint.addr());
        true
    });
    app
}

#[track_caller]
fn run(apps: &mut [&mut App], mut done: impl FnMut(&mut [&mut App]) -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        for app in apps.iter_mut() {
            app.update();
        }
        if done(apps) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn net(app: &App) -> &Net {
    app.world().resource::<Net>()
}

fn say(app: &mut App, command: NetCommand) {
    app.world_mut().write_message(command);
}

fn status(app: &App) -> PeerStatus {
    net(app).peers().next().unwrap().2
}

fn names(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut names: Vec<_> = world
        .query::<&Player>()
        .iter(world)
        .map(|p| p.name.clone())
        .collect();
    names.sort();
    names
}

fn both_in(apps: &mut [&mut App]) -> bool {
    apps.iter_mut()
        .all(|a| net(a).phase().in_game() && names(a) == ["P1", "P2"])
}

fn walk_to(app: &mut App, x: f32) {
    app.world_mut().resource_mut::<MyView>().0.position.x = x;
}

/// Where this device draws the other player.
fn other_x(app: &mut App) -> Option<f32> {
    let world = app.world_mut();
    let shown = world.query::<&Shown>().single(world).ok()?;
    Some(shown.0.position.x)
}

/// Two games, with the second one in the first one's game.
fn together() -> (App, App, MemoryLookup) {
    let lookup = MemoryLookup::new();
    let mut a = game(1, &[2], &lookup);
    let mut b = game(2, &[1], &lookup);
    say(&mut a, NetCommand::Host);
    run(&mut [&mut a, &mut b], |g| {
        status(g[1]) == PeerStatus::CanJoin
    });
    say(&mut b, NetCommand::Join(0));
    run(&mut [&mut a, &mut b], both_in);
    (a, b, lookup)
}

#[test]
fn join_a_game_in_progress_leave_and_rejoin() {
    let lookup = MemoryLookup::new();
    let mut a = game(1, &[2], &lookup);
    say(&mut a, NetCommand::Host);
    let start = Instant::now();
    run(&mut [&mut a], |_| start.elapsed().as_secs() >= 1);

    let mut b = game(2, &[1], &lookup);
    let started = Instant::now();
    run(&mut [&mut a, &mut b], |g| {
        status(g[1]) == PeerStatus::CanJoin
    });
    assert!(started.elapsed() < Duration::from_secs(10));
    for _ in 0..2 {
        say(&mut b, NetCommand::Join(0));
        run(&mut [&mut a, &mut b], both_in);
        walk_to(&mut a, 3.0);
        walk_to(&mut b, -4.0);
        run(&mut [&mut a, &mut b], |g| {
            let near = |x: Option<f32>, to: f32| x.is_some_and(|x| (x - to).abs() < 0.01);
            near(other_x(g[0]), -4.0) && near(other_x(g[1]), 3.0)
        });
        // The guest has the host's clock, not one that started on joining.
        run(&mut [&mut a, &mut b], |g| {
            let [a, b] = [&g[0], &g[1]].map(|a| a.world().resource::<WorldTime>().0);
            a > 1.0 && (a - b).abs() < 0.3
        });
        // On this machine the path is direct.
        run(&mut [&mut a, &mut b], |g| {
            g.iter()
                .all(|a| net(a).links.len() == 1 && net(a).links[0].relayed == Some(false))
        });

        say(&mut b, NetCommand::Leave);
        run(&mut [&mut a, &mut b], |g| names(g[0]) == ["P1"]);
        assert_eq!(net(&a).phase(), Phase::Hosting);
        assert_eq!(names(&mut b), [""; 0]);
        run(&mut [&mut a, &mut b], |g| {
            status(g[1]) == PeerStatus::CanJoin
        });
    }
}

#[test]
fn the_session_ends_when_the_host_leaves() {
    let (mut a, mut b, _) = together();
    say(&mut a, NetCommand::Leave);
    run(&mut [&mut a, &mut b], |g| net(g[1]).phase() == Phase::Menu);
    assert!(net(&b).notice.as_deref().unwrap().contains("not playing"));
    assert_eq!(names(&mut b), [""; 0]);
    run(&mut [&mut a, &mut b], |g| status(g[1]) == PeerStatus::Idle);
}

/// Questions get lost on bad Wi-Fi. That must not take the Join button away.
#[test]
fn a_few_lost_answers_do_not_hide_the_join_button() {
    let lookup = MemoryLookup::new();
    let mut a = game(1, &[2], &lookup);
    let mut b = game(2, &[1], &lookup);
    say(&mut a, NetCommand::Host);
    run(&mut [&mut a, &mut b], |g| {
        status(g[1]) == PeerStatus::CanJoin
    });
    drop(a);
    let gone = Instant::now();
    // Longer than one round of questions that nobody answers.
    run(&mut [&mut b], |g| {
        assert_eq!(status(g[0]), PeerStatus::CanJoin);
        gone.elapsed() > Duration::from_secs(14)
    });
}

#[test]
fn quitting_tells_the_other_side() {
    let (mut a, mut b, _) = together();
    a.world_mut().write_message(AppExit::Success);
    a.update();
    drop(a);
    let quit = Instant::now();
    run(&mut [&mut b], |g| net(g[0]).phase() == Phase::Menu);
    assert!(quit.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_host_can_join_the_other_game_instead() {
    let lookup = MemoryLookup::new();
    let mut a = game(1, &[2], &lookup);
    let mut b = game(2, &[1], &lookup);
    say(&mut a, NetCommand::Host);
    say(&mut b, NetCommand::Host);
    run(&mut [&mut a, &mut b], |g| {
        status(g[0]) == PeerStatus::CanJoin && status(g[1]) == PeerStatus::CanJoin
    });
    say(&mut a, NetCommand::Join(0));
    run(&mut [&mut a, &mut b], both_in);
    assert_eq!(net(&a).phase(), Phase::Guest { peer: 0 });
    assert_eq!(net(&b).phase(), Phase::Hosting);
}

#[test]
fn a_lost_connection_is_dialled_again() {
    let (mut a, mut b, _) = together();
    let world = b.world_mut();
    let session = world
        .query_filtered::<Entity, With<Session>>()
        .single(world)
        .unwrap();
    world.trigger(Disconnect::new(session, "redial"));
    run(&mut [&mut b], |g| {
        matches!(net(g[0]).phase(), Phase::Reconnecting { .. })
    });
    assert_eq!(names(&mut b), [""; 0]);
    let lost = Instant::now();
    run(&mut [&mut a, &mut b], both_in);
    assert!(lost.elapsed() < Duration::from_secs(10));
}

/// Two games that notice each other at the same moment must not keep setting
/// each other off with their questions.
#[test]
fn asking_does_not_set_off_a_flood() {
    let lookup = MemoryLookup::new();
    let mut a = game(1, &[2], &lookup);
    let mut b = game(2, &[1], &lookup);
    let start = Instant::now();
    run(&mut [&mut a, &mut b], |_| {
        start.elapsed() > Duration::from_secs(5)
    });
    for app in [&a, &b] {
        assert_eq!(status(app), PeerStatus::Idle);
        assert!(net(app).questions() < 12, "{}", net(app).questions());
    }
}

#[test]
fn strangers_are_refused() {
    let lookup = MemoryLookup::new();
    let mut host = game(1, &[2], &lookup);
    let mut stranger = game(3, &[1], &lookup);
    say(&mut host, NetCommand::Host);
    say(&mut stranger, NetCommand::Join(0));
    run(&mut [&mut host, &mut stranger], |g| {
        assert_eq!(names(g[0]).len().max(1), 1);
        net(g[1]).notice.is_some()
    });
    assert!(
        net(&stranger)
            .notice
            .as_deref()
            .unwrap()
            .contains("not know")
    );
    // Not even whether the host is playing.
    assert_eq!(status(&stranger), PeerStatus::Away);
}

#[test]
fn a_full_game_takes_nobody_else() {
    let lookup = MemoryLookup::new();
    let mut a = game(1, &[2, 3], &lookup);
    let mut b = game(2, &[1], &lookup);
    let mut c = game(3, &[1], &lookup);
    say(&mut a, NetCommand::Host);
    run(&mut [&mut a, &mut b, &mut c], |g| {
        status(g[1]) == PeerStatus::CanJoin
    });
    say(&mut b, NetCommand::Join(0));
    run(&mut [&mut a, &mut b, &mut c], |g| {
        names(g[0]).len() == 2 && status(g[2]) == PeerStatus::Idle
    });
    say(&mut c, NetCommand::Join(0));
    run(&mut [&mut a, &mut b, &mut c], |g| {
        net(g[2]).notice.is_some()
    });
    assert!(net(&c).notice.as_deref().unwrap().contains("full"));
    assert_eq!(names(&mut a), ["P1", "P2"]);
}

#[test]
fn different_versions_say_update_needed() {
    let lookup = MemoryLookup::new();
    let mut a = game(1, &[2], &lookup);
    let mut b = game_with(2, &[1], &lookup, PROTOCOL_VERSION + 1);
    say(&mut a, NetCommand::Host);
    run(&mut [&mut a, &mut b], |g| {
        status(g[0]) == PeerStatus::OtherVersion { newer: true }
            && status(g[1]) == PeerStatus::OtherVersion { newer: false }
    });
    // Joining anyway fails with a clear message.
    say(&mut b, NetCommand::Join(0));
    run(&mut [&mut a, &mut b], |g| net(g[1]).notice.is_some());
    assert!(net(&b).notice.as_deref().unwrap().contains("Update needed"));
}

/// 100 ms latency, 20 ms jitter and 2% loss, without iroh.
#[test]
fn players_move_smoothly_over_a_bad_link() {
    let new_app = || {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, NetPlugin(Options::new(None))))
            // `BadLink` reads and fills the buffers between updates.
            .insert_resource(aeronet_io::packet::NoClearBuffers);
        app.finish();
        app.cleanup();
        app
    };
    let (mut a, mut b) = (new_app(), new_app());
    say(&mut a, NetCommand::Host);
    a.update();
    let now = Instant::now();
    let server = a
        .world_mut()
        .spawn((AeronetRepliconServer, Server::new(now)))
        .id();
    b.update();
    let far = b
        .world_mut()
        .spawn((
            AeronetRepliconClient,
            SessionEndpoint,
            Session::new(now, 1200),
        ))
        .id();
    let near = a
        .world_mut()
        .spawn((
            ChildOf(server),
            SessionEndpoint,
            link::Guest { name: "B".into() },
            Session::new(now, 1200),
        ))
        .id();

    let mut link = BadLink::new(7);
    let start = Instant::now();
    let (mut last, mut frames) = (None::<(f32, Instant)>, 0);
    while start.elapsed() < Duration::from_secs(8) {
        const SPEED: f32 = 8.0;
        walk_to(&mut a, start.elapsed().as_secs_f32() * SPEED);
        a.update();
        b.update();
        link.carry([(&mut a, near), (&mut b, far)]);
        std::thread::sleep(Duration::from_millis(8));
        if start.elapsed() < Duration::from_secs(3) {
            continue;
        }
        let now = Instant::now();
        let world = b.world_mut();
        let x = world
            .query::<(&Player, &Shown)>()
            .iter(world)
            .find(|(p, _)| p.id == 0)
            .expect("the host is on the guest's screen")
            .1
            .0
            .position
            .x;
        // Allow for this machine being busy: compare with the time that passed.
        if let Some((before, at)) = last {
            let expected = (now - at).as_secs_f32() * SPEED;
            assert!(x >= before - 0.01, "went backwards");
            assert!(x - before < expected + 0.4, "jumped {} m", x - before);
        }
        let behind = start.elapsed().as_secs_f32() - x / SPEED;
        assert!((0.1..0.5).contains(&behind), "{behind} s behind");
        last = Some((x, now));
        frames += 1;
    }
    assert!(frames > 50);

    // Then nothing arrives any more. Neither side waits for iroh to notice.
    let cut = Instant::now();
    let connected = |app: &App, session| app.world().get::<Session>(session).is_some();
    assert!(connected(&a, near) && connected(&b, far));
    while connected(&a, near) || connected(&b, far) {
        assert!(cut.elapsed() < Duration::from_secs(18), "still connected");
        a.update();
        b.update();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(cut.elapsed() > Duration::from_secs(10));
}
