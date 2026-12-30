//! Gameplay rules; runs headless (PLAN.md section 8). Empty until M3.

#[cfg(test)]
mod tests {
    use avian3d::prelude::*;
    use bevy::prelude::*;
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    /// The pinned physics and Bevy versions work together: a body falls.
    #[test]
    fn a_body_falls() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            PhysicsPlugins::default(),
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            20,
        )));
        app.finish();
        app.cleanup();
        let body = app
            .world_mut()
            .spawn((
                RigidBody::Dynamic,
                Collider::sphere(0.5),
                Transform::default(),
            ))
            .id();
        for _ in 0..50 {
            app.update();
        }
        let y = app.world().get::<Transform>(body).unwrap().translation.y;
        assert!(y < -1.0, "expected the body to fall, but y = {y}");
    }
}
