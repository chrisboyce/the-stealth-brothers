//! First-person camera driven by a gamepad (left stick moves, right stick
//! looks, right trigger sprints).

use bevy::prelude::*;
use tsb_net::{LocalPlayer, MyView, Net, Phase, Player, View};

const WALK_SPEED: f32 = 5.0;
const SPRINT_SPEED: f32 = 10.0;
/// Radians per second at full stick deflection.
const LOOK_SPEED: f32 = 2.6;
pub const EYE_HEIGHT: f32 = 1.7;
const DEADZONE: f32 = 0.12;

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn).add_systems(
        Update,
        (
            enter_game,
            (look, walk).chain().run_if(playing),
            tell_others,
        )
            .chain(),
    );
}

/// The local player's view. Yaw and pitch are kept apart so the camera never rolls.
#[derive(Component, Default)]
pub struct FirstPerson {
    yaw: f32,
    pitch: f32,
}

fn spawn(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: 80f32.to_radians(),
            ..default()
        }),
        Transform::from_translation(start_position(0)),
        FirstPerson::default(),
    ));
}

/// Side by side, looking at the middle of the scene.
fn start_position(id: u8) -> Vec3 {
    Vec3::new(f32::from(id) * 2.5, EYE_HEIGHT, 25.0)
}

/// Walking and looking stop while a menu is open.
fn playing(net: Res<Net>, menu: Res<crate::menu::Menu>) -> bool {
    net.phase().in_game() && !menu.is_open()
}

/// Go to the start when a game begins, but not when it goes on after a lost
/// connection.
fn enter_game(
    net: Res<Net>,
    me: Query<&Player, Added<LocalPlayer>>,
    mut last: Local<Option<Phase>>,
    mut reconnected: Local<bool>,
    mut cams: Query<(&mut FirstPerson, &mut Transform)>,
) {
    let phase = net.phase();
    if last.replace(phase) != Some(phase) && !matches!(phase, Phase::Guest { .. }) {
        *reconnected = matches!(phase, Phase::Reconnecting { .. });
    }
    let Ok(me) = me.single() else {
        return;
    };
    if *reconnected {
        return;
    }
    for (mut fp, mut transform) in &mut cams {
        *fp = FirstPerson::default();
        *transform = Transform::from_translation(start_position(me.id));
    }
}

fn tell_others(mut view: ResMut<MyView>, cams: Query<(&FirstPerson, &Transform)>) {
    if let Ok((fp, transform)) = cams.single() {
        view.0 = View {
            position: transform.translation,
            yaw: fp.yaw,
            pitch: fp.pitch,
        };
    }
}

pub fn deadzone(v: Vec2) -> Vec2 {
    let len = v.length();
    if len < DEADZONE {
        Vec2::ZERO
    } else {
        // Rescale so motion starts from zero at the edge of the deadzone.
        v / len * ((len - DEADZONE) / (1.0 - DEADZONE)).min(1.0)
    }
}

fn look(
    time: Res<Time>,
    gamepads: Query<&Gamepad>,
    mut cams: Query<(&mut FirstPerson, &mut Transform)>,
) {
    let stick: Vec2 = gamepads.iter().map(|g| deadzone(g.right_stick())).sum();
    let dt = time.delta_secs();
    for (mut fp, mut transform) in &mut cams {
        fp.yaw -= stick.x * LOOK_SPEED * dt;
        fp.pitch = (fp.pitch + stick.y * LOOK_SPEED * dt).clamp(-1.5, 1.5);
        transform.rotation = Quat::from_euler(EulerRot::YXZ, fp.yaw, fp.pitch, 0.0);
    }
}

fn walk(
    time: Res<Time>,
    gamepads: Query<&Gamepad>,
    mut cams: Query<(&FirstPerson, &mut Transform)>,
) {
    let stick: Vec2 = gamepads.iter().map(|g| deadzone(g.left_stick())).sum();
    let sprint = gamepads
        .iter()
        .map(|g| g.get(GamepadButton::RightTrigger2).unwrap_or(0.0))
        .fold(0.0f32, f32::max);
    let speed = WALK_SPEED + (SPRINT_SPEED - WALK_SPEED) * sprint;
    for (fp, mut transform) in &mut cams {
        let forward = Quat::from_rotation_y(fp.yaw) * Vec3::NEG_Z;
        let right = Quat::from_rotation_y(fp.yaw) * Vec3::X;
        let step = (forward * stick.y + right * stick.x).clamp_length_max(1.0);
        transform.translation += step * speed * time.delta_secs();
        transform.translation.y = EYE_HEIGHT;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadzone_zeroes_small_input() {
        assert_eq!(deadzone(Vec2::new(0.05, 0.05)), Vec2::ZERO);
    }

    #[test]
    fn deadzone_keeps_full_deflection() {
        let v = deadzone(Vec2::new(1.0, 0.0));
        assert!((v.x - 1.0).abs() < 1e-6);
    }
}
