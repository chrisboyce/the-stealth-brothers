//! The launcher Steam starts. It picks a build (rolling back a build that
//! keeps failing), then becomes the game with `exec`, so the game stays the
//! process Steam launched.

use std::fs::{self, File};
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use tsb_launcher::{GAME_BIN, HOME_ENV, Install, Launch};

fn main() -> ExitCode {
    // The launcher lives at `<home>/launcher`.
    let Some(home) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
    else {
        eprintln!("tsb launcher: cannot find its own location");
        return ExitCode::FAILURE;
    };
    let install = Install::new(&home);
    let mut log = open_log(&install);

    let launch = match install.prepare_launch() {
        Ok(l) => l,
        Err(e) => {
            say(&mut log, &format!("{e}"));
            return ExitCode::FAILURE;
        }
    };
    if let Launch::RolledBack { from, to } = &launch {
        say(
            &mut log,
            &format!("build {from} failed to start twice; rolled back to {to}"),
        );
    }
    let bin = install.version_dir(launch.build()).join(GAME_BIN);
    say(&mut log, &format!("starting {}", bin.display()));

    let mut cmd = Command::new(&bin);
    cmd.args(std::env::args_os().skip(1)).env(HOME_ENV, &home);
    if let Some(f) = &log
        && let (Ok(out), Ok(err)) = (f.try_clone(), f.try_clone())
    {
        cmd.stdout(out).stderr(err);
    }
    let err = cmd.exec();
    say(
        &mut log,
        &format!("could not start {}: {err}", bin.display()),
    );
    ExitCode::FAILURE
}

/// Keep the previous run's log as prev.log and send this run to last.log.
fn open_log(install: &Install) -> Option<File> {
    let dir = install.logs_dir();
    fs::create_dir_all(&dir).ok()?;
    let _ = fs::rename(dir.join("last.log"), dir.join("prev.log"));
    File::create(dir.join("last.log")).ok()
}

fn say(log: &mut Option<File>, msg: &str) {
    eprintln!("tsb launcher: {msg}");
    if let Some(f) = log {
        let _ = writeln!(f, "tsb launcher: {msg}");
    }
}
