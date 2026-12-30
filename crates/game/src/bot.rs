//! `tsb --bot host|join`: a player with no screen, for trying out multiplayer
//! with one Deck. It walks in circles and logs what it sees. Its keys come
//! from the folder in `TSB_HOME`.
//!
//! Options: `--relay-only`, `--same-network` to do without the internet, and `--protocol N` to pretend to be another version.

use bevy::app::ScheduleRunnerPlugin;
use bevy::log::LogPlugin;
use bevy::prelude::*;
use std::time::Duration;
use tsb_net::{
    MyView, Net, NetCommand, NetPlugin, Options, PeerStatus, Phase, Reach, Shown, View, WorldTime,
    route,
};

#[derive(Resource, Clone, Copy, PartialEq)]
enum Job {
    Host,
    Join,
}

pub fn run(args: &[String]) -> Result<AppExit, String> {
    let job = match args.first().map(String::as_str) {
        Some("host") => Job::Host,
        Some("join") => Job::Join,
        _ => {
            return Err(
                "usage: tsb --bot host|join [--relay-only|--same-network] [--protocol N]".into(),
            );
        }
    };
    let home = tsb_launcher::Install::from_env().ok_or("set TSB_HOME to a folder with keys")?;
    let identity = tsb_net::Identity::load(&home.home)?.ok_or("no keys in TSB_HOME")?;
    let mut options = Options::new(Some(identity));
    options.reach = if args.iter().any(|a| a == "--same-network") {
        Reach::SameNetwork
    } else {
        Reach::Internet {
            relay_only: args.iter().any(|a| a == "--relay-only"),
        }
    };
    if let Some(i) = args.iter().position(|a| a == "--protocol") {
        let value = args.get(i + 1).ok_or("--protocol needs a number")?;
        options.protocol = value.parse().map_err(|_| "--protocol needs a number")?;
    }
    Ok(App::new()
        .add_plugins((
            MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(16))),
            LogPlugin {
                filter: crate::LOG_FILTER.into(),
                ..default()
            },
            NetPlugin(options),
        ))
        .insert_resource(job)
        .add_systems(Update, (work, walk, report))
        .run())
}

fn work(job: Res<Job>, net: Res<Net>, mut requests: MessageWriter<NetCommand>) {
    if net.phase() != Phase::Menu {
        return;
    }
    if *job == Job::Host {
        requests.write(NetCommand::Host);
    } else if let Some((peer, ..)) = net.peers().find(|p| p.2 == PeerStatus::CanJoin) {
        requests.write(NetCommand::Join(peer));
    }
}

fn walk(time: Res<Time<Real>>, mut view: ResMut<MyView>) {
    const RADIUS: f32 = 2.0;
    const SPEED: f32 = 2.0;
    let angle = time.elapsed_secs() * SPEED / RADIUS;
    let out = Vec3::new(angle.cos(), 0.0, -angle.sin());
    view.0 = View {
        position: out * RADIUS + Vec3::new(0.0, crate::player::EYE_HEIGHT, 21.0),
        yaw: angle,
        pitch: 0.0,
    };
}

fn report(
    time: Res<Time<Real>>,
    net: Res<Net>,
    world: Res<WorldTime>,
    others: Query<&Shown>,
    mut next: Local<f32>,
    mut before: Local<Option<Vec<PeerStatus>>>,
) {
    let statuses: Vec<_> = net.peers().map(|p| p.2).collect();
    if before.as_ref() != Some(&statuses) {
        for (_, name, status) in net.peers() {
            info!("bot: {name} is {status:?}");
        }
        *before = Some(statuses);
    }
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 5.0;
    for link in &net.links {
        info!(
            "bot: {} ping {:.0} ms, loss {:.1}%, {:.1} kB/s in {:.0} packets, {}; game clock {:.0} s; sees {:?}",
            link.name,
            link.ping_ms,
            link.loss_percent,
            link.sent_kb,
            link.sent_packets,
            route(link.relayed),
            world.0,
            others.iter().map(|s| s.0.position).collect::<Vec<_>>(),
        );
    }
}
