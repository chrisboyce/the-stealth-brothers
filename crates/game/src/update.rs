//! Self-updating inside the game: run the updater in the background, say what
//! it is doing, and offer the restart. Nothing here interrupts play; the
//! player chooses when to restart.

use crate::startup_ok::StartIsGood;
use bevy::prelude::*;
use std::os::unix::process::CommandExt;
use std::sync::atomic::{AtomicBool, Ordering};
use tsb_launcher::{Install, LAUNCHER_BIN};
use tsb_updater::{Config, Status, Updater, VerifyingKey};

const DEFAULT_URL: &str =
    "https://github.com/chrisboyce/the-stealth-brothers/releases/latest/download";

/// A file in the install directory that replaces `DEFAULT_URL`, for trials.
/// Whatever it says, only correctly signed updates install.
const URL_FILE: &str = "update-url";

/// Build number and verification key, in release builds only. Missing or
/// malformed values fail the build.
struct Release {
    build: u32,
    key: [u8; 32],
}

#[cfg(feature = "self-update")]
const RELEASE: Option<Release> = Some(Release {
    build: match u32::from_str_radix(env!("TSB_BUILD"), 10) {
        Ok(n) => n,
        Err(_) => panic!("TSB_BUILD must be a number in a self-updating build"),
    },
    key: match tsb_updater::hex::decode(env!("TSB_UPDATE_KEY")) {
        Some(k) => k,
        None => panic!("TSB_UPDATE_KEY must be 64 lower-case hex digits"),
    },
});
#[cfg(not(feature = "self-update"))]
const RELEASE: Option<Release> = None;

/// Set just before the app exits, when the player asked to restart.
static RESTART: AtomicBool = AtomicBool::new(false);

pub fn plugin(app: &mut App) {
    app.init_resource::<Update>()
        .add_systems(Startup, spawn_prompt)
        .add_systems(
            bevy::app::Update,
            (
                start.run_if(resource_added::<StartIsGood>),
                poll,
                show_prompt,
                restart_on_button,
            )
                .chain(),
        );
}

#[derive(Resource, Default)]
pub struct Update {
    updater: Option<Updater>,
    status: Option<Status>,
}

impl Update {
    pub fn describe(&self) -> String {
        match &self.status {
            None if RELEASE.is_none() => "updates off (dev build)".into(),
            None | Some(Status::Checking) => "checking for updates".into(),
            Some(Status::UpToDate) => "up to date".into(),
            Some(Status::Downloading { build, percent }) => {
                format!("downloading build {build}  {percent}%")
            }
            Some(Status::Ready { build }) => format!("build {build} is ready"),
            Some(Status::Failed { .. }) => "could not check for updates, will retry".into(),
        }
    }

    fn ready(&self) -> bool {
        matches!(self.status, Some(Status::Ready { .. }))
    }
}

pub fn describe_build() -> String {
    match RELEASE {
        Some(r) => format!("updates {}", tsb_updater::hex::encode(&r.key)),
        None => "updates off".into(),
    }
}

/// Start the updater once this start counts as good. That way the build it
/// keeps as the fallback is one that works.
fn start(mut update: ResMut<Update>) {
    let (Some(release), Some(install)) = (RELEASE, Install::from_env()) else {
        return;
    };
    let Ok(key) = VerifyingKey::from_bytes(&release.key) else {
        error!("the update key in this build is not valid");
        return;
    };
    let url = std::fs::read_to_string(install.home.join(URL_FILE))
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|_| DEFAULT_URL.into());
    match Updater::spawn(Config::new(url, key, install, release.build)) {
        Ok(u) => update.updater = Some(u),
        Err(e) => warn!("could not start the updater: {e}"),
    }
}

fn poll(mut update: ResMut<Update>) {
    let Some(status) = update.updater.as_ref().map(Updater::status) else {
        return;
    };
    if update.status.as_ref() == Some(&status) {
        return;
    }
    match &status {
        Status::Failed { reason } => warn!("update: {reason}"),
        Status::Downloading { percent, .. } if *percent != 0 => {}
        other => info!("update: {other:?}"),
    }
    update.status = Some(status);
}

#[derive(Component)]
struct Prompt;

fn spawn_prompt(mut commands: Commands) {
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(40.0),
            width: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        Visibility::Hidden,
        Prompt,
        children![(
            Text::new("Restart to update: press the Menu button"),
            TextFont {
                font_size: FontSize::Px(28.0),
                ..default()
            },
            TextShadow::default(),
        )],
    ));
}

fn show_prompt(update: Res<Update>, mut prompt: Query<&mut Visibility, With<Prompt>>) {
    let wanted = if update.ready() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut v in &mut prompt {
        v.set_if_neq(wanted);
    }
}

/// The Menu button (`Start` to Bevy), or Enter on a desktop.
fn restart_on_button(
    update: Res<Update>,
    gamepads: Query<&Gamepad>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut exit: MessageWriter<AppExit>,
) {
    let pressed = gamepads
        .iter()
        .any(|g| g.just_pressed(GamepadButton::Start))
        || keys.is_some_and(|k| k.just_pressed(KeyCode::Enter));
    if pressed && update.ready() {
        info!("restarting to update");
        RESTART.store(true, Ordering::Relaxed);
        exit.write(AppExit::Success);
    }
}

/// Become the launcher again, still as the process Steam started.
pub fn restart_if_asked() {
    if !RESTART.load(Ordering::Relaxed) {
        return;
    }
    if let Some(install) = Install::from_env() {
        let launcher = install.home.join(LAUNCHER_BIN);
        let error = std::process::Command::new(&launcher)
            .args(std::env::args_os().skip(1))
            .exec();
        eprintln!("could not restart {}: {error}", launcher.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(status: Status) -> App {
        let mut app = App::new();
        app.add_message::<AppExit>()
            .insert_resource(Update {
                updater: None,
                status: Some(status),
            })
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(bevy::app::Update, restart_on_button);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        app
    }

    #[test]
    fn restarts_only_when_an_update_is_ready() {
        assert!(app(Status::UpToDate).should_exit().is_none());
        let downloading = Status::Downloading {
            build: 2,
            percent: 50,
        };
        assert!(app(downloading).should_exit().is_none());
        assert!(app(Status::Ready { build: 2 }).should_exit().is_some());
    }
}
