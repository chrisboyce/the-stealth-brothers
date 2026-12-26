//! Tell the launcher this start worked, so it does not roll back the build.
//! PLAN.md: reset the failed-start counter after 10 seconds at the menu. There
//! is no menu yet, so this counts from start-up.

use bevy::prelude::*;
use tsb_launcher::Install;

const GOOD_AFTER_SECS: f32 = 10.0;

pub fn plugin(app: &mut App) {
    app.add_systems(Update, mark_started);
}

fn mark_started(time: Res<Time>, mut done: Local<bool>) {
    if *done || time.elapsed_secs() < GOOD_AFTER_SECS {
        return;
    }
    *done = true;
    // Dev runs are not started by the launcher and have no install.
    let Some(install) = Install::from_env() else {
        return;
    };
    match install.mark_started() {
        Ok(()) => info!("start marked good after {GOOD_AFTER_SECS} s"),
        Err(e) => warn!("could not reset the failed-start counter: {e}"),
    }
}
