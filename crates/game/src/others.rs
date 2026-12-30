//! The other players: one capsule each, with a block for a face.

use crate::player::EYE_HEIGHT;
use bevy::prelude::*;
use tsb_net::{Player, Shown};

const RADIUS: f32 = 0.4;

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, load)
        .add_systems(Update, (dress, place).chain());
}

#[derive(Resource)]
struct Look {
    body: Handle<Mesh>,
    face: Handle<Mesh>,
    dark: Handle<StandardMaterial>,
}

/// Turns with the player's head.
#[derive(Component)]
struct Face;

fn load(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(Look {
        body: meshes.add(Capsule3d::new(RADIUS, 1.0)),
        face: meshes.add(Cuboid::new(0.5, 0.2, 0.3)),
        dark: materials.add(Color::srgb(0.1, 0.1, 0.15)),
    });
}

fn dress(
    mut commands: Commands,
    look: Res<Look>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    new: Query<(Entity, &Player), Added<Shown>>,
) {
    for (entity, player) in &new {
        let colour = Color::hsl(f32::from(player.id) * 140.0 + 20.0, 0.9, 0.55);
        commands.entity(entity).insert((
            Mesh3d(look.body.clone()),
            MeshMaterial3d(materials.add(colour)),
            children![(
                Face,
                Mesh3d(look.face.clone()),
                MeshMaterial3d(look.dark.clone()),
            )],
        ));
    }
}

fn place(
    mut players: Query<(&Shown, &mut Transform, &Children), Without<Face>>,
    mut faces: Query<&mut Transform, With<Face>>,
) {
    for (Shown(view), mut body, children) in &mut players {
        // The view is from the eyes; the capsule stands on the ground.
        body.translation = view.position - Vec3::Y * (EYE_HEIGHT - 0.9);
        body.rotation = Quat::from_rotation_y(view.yaw);
        for child in children {
            if let Ok(mut face) = faces.get_mut(*child) {
                let tilt = Quat::from_rotation_x(view.pitch);
                face.rotation = tilt;
                face.translation = Vec3::Y * 0.6 + tilt * Vec3::NEG_Z * RADIUS;
            }
        }
    }
}
