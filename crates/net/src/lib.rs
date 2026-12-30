//! iroh, identity and protocol (PLAN.md section 5). Empty until M2.

#[cfg(test)]
mod tests {
    use aeronet_iroh::IrohPlugin;
    use aeronet_replicon::{
        client::AeronetRepliconClientPlugin, server::AeronetRepliconServerPlugin,
    };
    use bevy::prelude::*;
    use bevy::state::app::StatesPlugin;
    use bevy_replicon::prelude::*;

    /// The pinned networking and Bevy versions work together: every plugin
    /// starts and runs. Opens no endpoint, so nothing touches the network.
    #[test]
    fn plugins_start_together() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            RepliconPlugins,
            IrohPlugin,
            AeronetRepliconClientPlugin,
            AeronetRepliconServerPlugin,
        ));
        app.finish();
        app.cleanup();
        for _ in 0..3 {
            app.update();
        }
    }
}
