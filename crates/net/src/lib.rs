//! iroh, identity and protocol (PLAN.md section 5).
//!
//! The game talks to this crate through [`Net`] (what is going on),
//! [`NetCommand`] (what the player wants) and [`MyView`] (where the player
//! is). Playing alone is hosting with nobody else in the game.

// Bevy systems and queries are long by nature.
#![allow(clippy::type_complexity, clippy::too_many_arguments)]

pub mod door;
pub mod identity;
pub mod link;
pub mod motion;
mod nearby;
pub mod origin;
pub mod players;
mod sigterm;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;

pub use identity::Identity;
pub use link::{LinkInfo, Net, NetCommand, Options, PeerStatus, Phase, Reach, route};
pub use motion::{Motion, Moving, View};
pub use origin::{Far, Origin, Shift, Shifting};
pub use players::{
    LocalPlayer, MyView, Player, PlayerSystems, SEND_EVERY, Senders, Shown, WorldTime,
};
pub use tsb_updater::PROTOCOL_VERSION;

use aeronet_replicon::{client::AeronetRepliconClientPlugin, server::AeronetRepliconServerPlugin};
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy_replicon::prelude::*;

/// Players in one game, the host included.
pub const MAX_PLAYERS: usize = 2;

/// Everything both devices must agree on, plus the connection itself.
pub struct NetPlugin(pub Options);

impl Plugin for NetPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<StatesPlugin>() {
            app.add_plugins(StatesPlugin);
        }
        app.add_plugins((
            RepliconPlugins.set(ServerPlugin {
                // `players` ticks it, by real time, so that pausing the game
                // does not stop the network.
                tick_schedule: None,
                ..default()
            }),
            AeronetRepliconClientPlugin,
            AeronetRepliconServerPlugin,
            link::LinkPlugin(self.0.clone()),
            origin::plugin,
            players::plugin,
            sigterm::plugin,
        ));
    }
}
