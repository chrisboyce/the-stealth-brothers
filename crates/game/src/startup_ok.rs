//! Tell the launcher this start worked, so it does not roll back the build.
//! PLAN.md: reset the failed-start counter after 10 seconds at the menu. It
//! counts from start-up, whether or not the player stays at the menu.

use bevy::prelude::*;
use tsb_launcher::Install;

const GOOD_AFTER_SECS: f32 = 10.0;

/// Present once this start has been marked good.
#[derive(Resource)]
pub struct StartIsGood;

pub fn plugin(app: &mut App) {
    app.add_systems(Update, mark_started);
}

fn mark_started(mut commands: Commands, time: Res<Time<Real>>, mut done: Local<bool>) {
    if *done || time.elapsed_secs() < GOOD_AFTER_SECS {
        return;
    }
    *done = true;
    // Dev runs are not started by the launcher and have no install.
    let Some(install) = Install::from_env() else {
        return;
    };
    match install.mark_started() {
        Ok(()) => {
            info!("start marked good after {GOOD_AFTER_SECS} s");
            commands.insert_resource(StartIsGood);
        }
        Err(e) => warn!("could not reset the failed-start counter: {e}"),
    }
}
