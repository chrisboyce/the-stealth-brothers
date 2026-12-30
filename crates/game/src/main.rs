//! The Stealth Brothers: game entry point.

mod beep;
mod hud;
mod perf;
mod player;
mod scene;
mod startup_ok;
mod update;

use bevy::diagnostic::FrameTimeDiagnosticsPlugin;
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

fn main() {
    // Lets the release script check what it built. No window, no log.
    if std::env::args().any(|a| a == "--version") {
        println!("build {BUILD} change {CHANGE} {}", update::describe_build());
        return;
    }
    info!("The Stealth Brothers build {BUILD} ({CHANGE})");
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "The Stealth Brothers".into(),
                // The Deck's native size. Ignore the guessed scale factor so
                // one UI pixel is one screen pixel.
                resolution: WindowResolution::new(1280, 800).with_scale_factor_override(1.0),
                present_mode: PresentMode::AutoVsync,
                ..default()
            }),
            ..default()
        }))
        .add_plugins(FrameTimeDiagnosticsPlugin::default())
        .add_plugins((
            scene::plugin,
            player::plugin,
            hud::plugin,
            beep::plugin,
            perf::plugin,
            startup_ok::plugin,
            update::plugin,
        ))
        .run();
    // The window and GPU are closed by now.
    update::restart_if_asked();
}
