//! The Stealth Brothers: game entry point.

use bevy::prelude::*;

/// Build number, injected at build time. Dev builds show "dev".
const BUILD: &str = match option_env!("TSB_BUILD") {
    Some(b) => b,
    None => "dev",
};

/// jj change ID of the source, injected at build time.
const CHANGE: &str = match option_env!("TSB_CHANGE") {
    Some(c) => c,
    None => "unknown",
};

fn main() {
    info!("The Stealth Brothers build {BUILD} ({CHANGE})");
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "The Stealth Brothers".into(),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(Color::srgb(0.1, 0.12, 0.16)))
        .add_systems(Startup, setup)
        .run();
}

fn setup(mut commands: Commands) {
    commands.spawn(Camera2d);
    commands.spawn((
        Text::new(format!("The Stealth Brothers\nbuild {BUILD} · {CHANGE}")),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(12.0),
            left: Val::Px(12.0),
            ..default()
        },
    ));
}
