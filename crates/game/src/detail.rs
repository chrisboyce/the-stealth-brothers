//! Which version of a model is drawn: the fine one up close or through a
//! scope, the plain one otherwise.

use crate::part::Part;
use bevy::prelude::*;

/// Closer than this, a model is fine. Through a scope it counts as closer.
const CLOSE: f32 = 22.0;
/// It stays fine until this much further.
const KEEP: f32 = 1.15;
/// The view, top to bottom, at which things look as big as they are.
const PLAIN_VIEW: f32 = 80.0;

pub fn plugin(app: &mut App) {
    app.add_systems(PostUpdate, choose.after(TransformSystems::Propagate));
}

/// Both versions of a model.
#[derive(Component, Clone)]
pub struct Detail {
    plain: Handle<Mesh>,
    fine: Handle<Mesh>,
    /// A ball around it.
    middle: Vec3,
    radius: f32,
}

impl Detail {
    pub fn new(meshes: &mut Assets<Mesh>, build: impl Fn(bool) -> Part) -> Self {
        let [plain, fine] = [false, true].map(build);
        let (from, to) = plain.bounds();
        Self {
            plain: meshes.add(plain.build()),
            fine: meshes.add(fine.build()),
            middle: (from + to) / 2.0,
            radius: from.distance(to) / 2.0,
        }
    }

    /// Always spawn it with both.
    pub fn mesh(&self) -> (Mesh3d, Detail) {
        (Mesh3d(self.plain.clone()), self.clone())
    }
}

/// What the player sees from where.
pub struct Eye {
    at: Vec3,
    ahead: Vec3,
    /// How much further away things look than they would without a scope: less
    /// than 1 through one.
    shrink: f32,
}

impl Eye {
    pub fn new(at: &GlobalTransform, projection: &Projection) -> Self {
        let shrink = match projection {
            Projection::Perspective(p) => {
                (p.fov / 2.0).tan() / (PLAIN_VIEW.to_radians() / 2.0).tan()
            }
            _ => 1.0,
        };
        Self {
            at: at.translation(),
            ahead: *at.forward(),
            shrink: shrink.min(1.0),
        }
    }

    /// How far away a ball looks.
    pub fn distance(&self, middle: Vec3, radius: f32) -> f32 {
        let to = middle - self.at;
        let far = (to.length() - radius).max(0.0);
        // What is outside the scope must not become fine because of it.
        let along = to.dot(self.ahead);
        let aside = (to - self.ahead * along).length() - radius;
        if along > 0.0 && aside < along * self.shrink * 1.8 {
            far * self.shrink
        } else {
            far
        }
    }

    pub fn is_close(&self, middle: Vec3, radius: f32, was: bool) -> bool {
        self.distance(middle, radius) < if was { CLOSE * KEEP } else { CLOSE }
    }
}

fn choose(
    cameras: Query<(&GlobalTransform, &Projection), With<Camera3d>>,
    mut things: Query<(&Detail, &GlobalTransform, &mut Mesh3d)>,
) {
    let Ok((at, projection)) = cameras.single() else {
        return;
    };
    let eye = Eye::new(at, projection);
    for (detail, at, mut mesh) in &mut things {
        let radius = detail.radius * at.scale().max_element();
        let was = mesh.0 == detail.fine;
        let is = eye.is_close(at.transform_point(detail.middle), radius, was);
        if is != was {
            mesh.0 = if is { &detail.fine } else { &detail.plain }.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eye(fov: f32) -> Eye {
        let projection = Projection::Perspective(PerspectiveProjection {
            fov: fov.to_radians(),
            ..default()
        });
        Eye::new(&GlobalTransform::IDENTITY, &projection)
    }

    #[test]
    fn a_scope_brings_only_what_is_in_it_closer() {
        let guard = Vec3::new(0.0, 0.0, -120.0);
        let beside = Vec3::new(80.0, 0.0, -90.0);
        assert!(!eye(80.0).is_close(guard, 1.0, false));
        assert!(eye(13.0).is_close(guard, 1.0, false));
        assert!(!eye(13.0).is_close(beside, 1.0, false));
        assert!(!eye(13.0).is_close(-guard, 1.0, false));
    }

    #[test]
    fn it_does_not_flicker_at_the_border() {
        let guard = Vec3::NEG_Z * (CLOSE + 1.5);
        assert!(!eye(80.0).is_close(guard, 0.5, false));
        assert!(eye(80.0).is_close(guard, 0.5, true));
    }

    #[test]
    fn a_wide_view_does_not_push_things_away() {
        assert_eq!(eye(95.0).distance(Vec3::NEG_Z * 9.0, 1.0), 8.0);
    }
}
