//! The installed layout (PLAN.md section 6) and the launcher's start logic.
//!
//! ```text
//! <home>/launcher          what Steam points at
//! <home>/versions/<build>/ binary, libs, assets
//! <home>/current -> versions/<build>
//! <home>/previous -> versions/<build>
//! <home>/state.json        failed-start counter and bad builds
//! <home>/logs/             last.log and prev.log
//! ```

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

/// Failed starts of one build before the launcher switches back to `previous`.
pub const MAX_FAILED_STARTS: u32 = 2;

/// Environment variable the launcher sets so the game can find its install.
pub const HOME_ENV: &str = "TSB_HOME";

/// The launcher's own file name inside the install.
pub const LAUNCHER_BIN: &str = "launcher";

/// The game's executable inside a version directory.
pub const GAME_BIN: &str = "tsb";

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    /// The build the counter belongs to. A different `current` resets it.
    #[serde(default)]
    pub build: Option<String>,
    /// Starts of `build` that have not yet reached the menu for 10 seconds.
    #[serde(default)]
    pub failed_starts: u32,
    /// Builds that were rolled back. The updater must not offer these again.
    #[serde(default)]
    pub bad: Vec<String>,
}

/// What the launcher decided to do on this start.
#[derive(Debug, PartialEq, Eq)]
pub enum Launch {
    Run { build: String },
    RolledBack { from: String, to: String },
}

impl Launch {
    pub fn build(&self) -> &str {
        match self {
            Launch::Run { build } => build,
            Launch::RolledBack { to, .. } => to,
        }
    }
}

pub struct Install {
    pub home: PathBuf,
}

impl Install {
    pub fn new(home: impl Into<PathBuf>) -> Self {
        Self { home: home.into() }
    }

    /// The install the running game belongs to, if it was started by the launcher.
    pub fn from_env() -> Option<Self> {
        std::env::var_os(HOME_ENV).map(Self::new)
    }

    pub fn version_dir(&self, build: &str) -> PathBuf {
        self.home.join("versions").join(build)
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.home.join("logs")
    }

    fn state_path(&self) -> PathBuf {
        self.home.join("state.json")
    }

    /// The build a link (`current` or `previous`) points at.
    pub fn link(&self, name: &str) -> Option<String> {
        let target = fs::read_link(self.home.join(name)).ok()?;
        let build = target.file_name()?.to_str()?.to_owned();
        self.version_dir(&build).is_dir().then_some(build)
    }

    /// Point a link at a build, atomically.
    pub fn set_link(&self, name: &str, build: &str) -> io::Result<()> {
        let tmp = self.home.join(format!("{name}.new"));
        let _ = fs::remove_file(&tmp);
        symlink(Path::new("versions").join(build), &tmp)?;
        fs::rename(&tmp, self.home.join(name))
    }

    /// A missing or unreadable state file counts as a fresh one: the launcher
    /// must start the game whatever state it finds.
    pub fn load_state(&self) -> State {
        fs::read(self.state_path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Write the state file atomically (temporary file, fsync, rename).
    pub fn save_state(&self, state: &State) -> io::Result<()> {
        let tmp = self.home.join("state.json.new");
        let mut f = fs::File::create(&tmp)?;
        f.write_all(&serde_json::to_vec_pretty(state)?)?;
        f.sync_all()?;
        fs::rename(&tmp, self.state_path())
    }

    /// Decide which build to start, rolling back if `current` keeps failing,
    /// and count this start as failed until the game says otherwise.
    pub fn prepare_launch(&self) -> io::Result<Launch> {
        let current = self
            .link("current")
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no current build"))?;
        let mut state = self.load_state();
        if state.build.as_deref() != Some(current.as_str()) {
            state.build = Some(current.clone());
            state.failed_starts = 0;
        }

        let mut launch = Launch::Run {
            build: current.clone(),
        };
        if state.failed_starts >= MAX_FAILED_STARTS
            && let Some(prev) = self.link("previous")
            && prev != current
            && !state.bad.contains(&prev)
        {
            if !state.bad.contains(&current) {
                state.bad.push(current.clone());
            }
            self.set_link("current", &prev)?;
            // Nothing older to fall back to from here.
            let _ = fs::remove_file(self.home.join("previous"));
            state.build = Some(prev.clone());
            state.failed_starts = 0;
            launch = Launch::RolledBack {
                from: current,
                to: prev,
            };
        }

        state.failed_starts += 1;
        self.save_state(&state)?;
        Ok(launch)
    }

    /// Called by the game once it has been at the menu for a while: this start
    /// counts as good.
    pub fn mark_started(&self) -> io::Result<()> {
        let mut state = self.load_state();
        let current = self.link("current");
        if state.build.is_some() && state.build == current && state.failed_starts != 0 {
            state.failed_starts = 0;
            self.save_state(&state)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempHome(PathBuf);

    impl TempHome {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("tsb-launcher-test-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn install(&self, builds: &[&str], current: &str, previous: Option<&str>) -> Install {
            let i = Install::new(&self.0);
            for b in builds {
                fs::create_dir_all(i.version_dir(b)).unwrap();
            }
            i.set_link("current", current).unwrap();
            if let Some(p) = previous {
                i.set_link("previous", p).unwrap();
            }
            i
        }
    }

    impl Drop for TempHome {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn counts_failed_starts() {
        let t = TempHome::new("count");
        let i = t.install(&["1"], "1", None);
        assert_eq!(i.prepare_launch().unwrap().build(), "1");
        assert_eq!(i.load_state().failed_starts, 1);
        i.mark_started().unwrap();
        assert_eq!(i.load_state().failed_starts, 0);
    }

    #[test]
    fn rolls_back_after_two_failed_starts() {
        let t = TempHome::new("rollback");
        let i = t.install(&["1", "2"], "2", Some("1"));
        assert_eq!(i.prepare_launch().unwrap().build(), "2");
        assert_eq!(i.prepare_launch().unwrap().build(), "2");
        assert_eq!(
            i.prepare_launch().unwrap(),
            Launch::RolledBack {
                from: "2".into(),
                to: "1".into()
            }
        );
        assert_eq!(i.link("current").as_deref(), Some("1"));
        assert_eq!(i.link("previous"), None);
        let s = i.load_state();
        assert_eq!(s.bad, vec!["2".to_string()]);
        assert_eq!(s.failed_starts, 1);
    }

    #[test]
    fn keeps_trying_with_nothing_to_roll_back_to() {
        let t = TempHome::new("noprev");
        let i = t.install(&["1"], "1", None);
        for _ in 0..4 {
            assert_eq!(i.prepare_launch().unwrap().build(), "1");
        }
    }

    #[test]
    fn new_current_resets_counter() {
        let t = TempHome::new("reset");
        let i = t.install(&["1", "2"], "1", None);
        i.prepare_launch().unwrap();
        i.prepare_launch().unwrap();
        i.set_link("current", "2").unwrap();
        assert_eq!(i.prepare_launch().unwrap().build(), "2");
        assert_eq!(i.load_state().failed_starts, 1);
    }

    #[test]
    fn corrupt_state_is_ignored() {
        let t = TempHome::new("corrupt");
        let i = t.install(&["1"], "1", None);
        fs::write(i.state_path(), b"{not json").unwrap();
        assert_eq!(i.prepare_launch().unwrap().build(), "1");
    }
}
