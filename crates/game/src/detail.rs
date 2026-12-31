//! Which version of a model is drawn: the fine one up close or through a
//! scope, and plainer ones otherwise.

use crate::fade;
use crate::part::Part;
use crate::surface::Paint;
use bevy::prelude::*;

/// Closer than this, a model is fine. Through a scope it counts as closer.
const CLOSE: f32 = 34.0;
/// It stays fine until this much further.
const KEEP: f32 = 1.12;
/// The view, top to bottom, at which things look as big as they are.
const PLAIN_VIEW: f32 = 80.0;

pub fn plugin(app: &mut App) {
    app.add_systems(PostUpdate, choose.after(TransformSystems::Propagate));
}

/// All versions of a model, the finest first.
#[derive(Component, Clone)]
pub struct Detail {
    /// With how close each must be. The last one is for the rest.
    levels: Vec<(Handle<Mesh>, f32)>,
    /// A ball around it.
    middle: Vec3,
    radius: f32,
    now: usize,
    /// Somebody may have seen it already, so it must not jump.
    seen: bool,
}

impl Detail {
    pub fn new(meshes: &mut Assets<Mesh>, build: impl Fn(bool) -> Part) -> Self {
        Self::of(meshes, vec![(build(true), CLOSE), (build(false), f32::MAX)])
    }

    pub fn of(meshes: &mut Assets<Mesh>, levels: Vec<(Part, f32)>) -> Self {
        let (from, to) = levels.last().expect("a model").0.bounds();
        Self {
            now: levels.len() - 1,
            levels: levels
                .into_iter()
                .map(|(part, until)| (meshes.add(part.build()), until))
                .collect(),
            middle: (from + to) / 2.0,
            radius: from.distance(to) / 2.0,
            seen: false,
        }
    }

    /// Always spawn it with both.
    pub fn mesh(&self) -> (Mesh3d, Detail) {
        (Mesh3d(self.levels[self.now].0.clone()), self.clone())
    }

    /// The same for what takes the place of a mesh that looked just like the
    /// plain version.
    pub fn mesh_in_place(&self) -> (Mesh3d, Detail) {
        let (mesh, detail) = self.mesh();
        (
            mesh,
            Detail {
                seen: true,
                ..detail
            },
        )
    }

    fn wanted(&self, distance: f32) -> usize {
        let fits = |(i, level): (usize, &(Handle<Mesh>, f32))| {
            let keep = if self.now <= i { KEEP } else { 1.0 };
            distance < level.1 * keep
        };
        let last = self.levels.len() - 1;
        self.levels
            .iter()
            .enumerate()
            .position(fits)
            .unwrap_or(last)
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

pub fn choose(
    mut commands: Commands,
    paint: Res<Paint>,
    cameras: Query<(&GlobalTransform, &Projection), With<Camera3d>>,
    mut things: Query<(Entity, &mut Detail, &GlobalTransform, &mut Mesh3d)>,
) {
    let Ok((at, projection)) = cameras.single() else {
        return;
    };
    let eye = Eye::new(at, projection);
    for (entity, mut detail, at, mut mesh) in &mut things {
        let radius = detail.radius * at.scale().max_element();
        let distance = eye.distance(at.transform_point(detail.middle), radius);
        let wanted = detail.wanted(distance);
        if wanted != detail.now {
            let new = detail.levels[wanted].0.clone();
            let old = std::mem::replace(&mut mesh.0, new);
            if detail.seen {
                fade::swap(&mut commands, &paint, entity, old);
            }
            detail.now = wanted;
        }
        if !detail.seen {
            detail.seen = true;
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
