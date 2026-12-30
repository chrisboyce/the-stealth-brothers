//! Steam ends a game with SIGTERM. Leave properly, so that the other players
//! know at once.

use aeronet_iroh::IrohRuntime;
use bevy::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::signal::unix::{SignalKind, signal};

static ASKED: AtomicBool = AtomicBool::new(false);

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, listen).add_systems(Update, leave);
}

fn listen(runtime: Res<IrohRuntime>) {
    runtime.spawn_on_self(async {
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                term.recv().await;
                ASKED.store(true, Ordering::Relaxed);
            }
            Err(e) => warn!("cannot listen for SIGTERM: {e}"),
        }
    });
}

fn leave(mut exit: MessageWriter<AppExit>) {
    if ASKED.swap(false, Ordering::Relaxed) {
        info!("asked to stop");
        exit.write(AppExit::Success);
    }
}
