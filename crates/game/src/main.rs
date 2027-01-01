//! The Stealth Brothers: game entry point.

// Bevy systems and queries are long by nature.
#![allow(clippy::type_complexity, clippy::too_many_arguments)]

mod bot;
mod cars;
mod depot;
mod detail;
mod fade;
mod farm;
mod figure;
mod highway;
mod hud;
mod menu;
mod model;
mod part;
mod perf;
mod pictures;
mod player;
mod scene;
mod scenery;
mod smash;
mod sound;
mod startup_ok;
mod surface;
mod update;
mod vehicles;

use bevy::diagnostic::FrameTimeDiagnosticsPlugin;
use bevy::log::LogPlugin;
use bevy::prelude::*;
use bevy::window::{PresentMode, WindowResolution};

/// Build number, injected at build time. Dev builds show "dev".
pub const BUILD: &str = match option_env!("TSB_BUILD") {
    Some(b) => b,
    None => "dev",
};

/// jj change ID of the source, injected at build time.
pub const CHANGE: &str = match option_env!("TSB_CHANGE") {
    Some(c) => c,
    None => "unknown",
};

/// Keeps IDs and addresses, which iroh logs freely, out of the log.
const LOG_FILTER: &str = "info,wgpu=error,naga=warn,iroh=error,noq=error,noq_proto=error,\
    noq_udp=error,aeronet_iroh=error,portmapper=error,netwatch=error,hickory_resolver=error,\
    hickory_proto=error,iroh_relay=error,iroh_dns=error,\
    iroh_mdns_address_lookup=off,swarm_discovery=off";

fn main() -> AppExit {
    // Lets the release script check what it built. No window, no log.
    if std::env::args().any(|a| a == "--version") {
        println!("build {BUILD} change {CHANGE} {}", update::describe_build());
        return AppExit::Success;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--bot") {
        return bot::run(&args[1..]).unwrap_or_else(|e| {
            eprintln!("{e}");
            AppExit::error()
        });
    }
    if args.first().is_some_and(|a| a == "--pictures") {
        let folder = args.get(1).map_or("pictures", |a| a);
        return pictures::run(folder, args.get(2).map_or("", |a| a));
    }
    // Problems with the keys must not keep anyone from playing alone.
    let (identity, key_problem) = match tsb_launcher::Install::from_env() {
        Some(install) => match tsb_net::Identity::load(&install.home) {
            Ok(identity) => (identity, None),
            Err(e) => (None, Some(e)),
        },
        None => (None, None),
    };
    info!("The Stealth Brothers build {BUILD} ({CHANGE})");
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(LogPlugin {
                filter: LOG_FILTER.into(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "The Stealth Brothers".into(),
                    // The Deck's native size. Ignore the guessed scale factor so
                    // one UI pixel is one screen pixel.
                    resolution: WindowResolution::new(1280, 800).with_scale_factor_override(1.0),
                    present_mode: PresentMode::AutoVsync,
                    ..default()
                }),
                ..default()
            }),
    );
    if let Some(e) = key_problem {
        error!("cannot play with others: {e}");
    }
    let exit = app
        .add_plugins(tsb_net::NetPlugin(tsb_net::Options::new(identity)))
        .add_plugins(tsb_sim::SimPlugin)
        .add_plugins(FrameTimeDiagnosticsPlugin::default())
        .add_plugins((
            (surface::plugin, detail::plugin, fade::plugin, scene::plugin),
            player::plugin,
            cars::plugin,
            depot::plugin,
            (highway::plugin, smash::plugin),
            menu::plugin,
            hud::plugin,
            sound::plugin,
            perf::plugin,
            startup_ok::plugin,
            update::plugin,
        ))
        .run();
    // The window and GPU are closed by now.
    update::restart_if_asked();
    exit
}
