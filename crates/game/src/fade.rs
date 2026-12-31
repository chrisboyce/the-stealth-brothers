//! Lets one model turn into another without a jump: for a moment both are
//! drawn, each on the pixels that the other leaves out.

use crate::surface::Paint;
use bevy::light::NotShadowCaster;
use bevy::mesh::MeshTag;
use bevy::prelude::*;

/// Seconds it takes.
const TAKES: f32 = 0.4;
/// So many steps, as in Bevy's own pattern for this.
const STEPS: f32 = 16.0;

pub fn plugin(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (fade_all, fade).chain().after(crate::detail::choose),
    );
}

/// On what comes or goes. Whatever goes is taken away in the end.
#[derive(Component, Clone, Copy, Debug)]
pub struct Fade {
    pub goes: bool,
    age: f32,
}

impl Fade {
    pub const IN: Fade = Fade {
        goes: false,
        age: 0.0,
    };
    pub const OUT: Fade = Fade {
        goes: true,
        age: 0.0,
    };
}

/// The same for a thing with everything that belongs to it.
#[derive(Component, Clone, Copy, Debug)]
pub struct FadeAll(pub Fade);

fn fade_all(
    mut commands: Commands,
    new: Query<(Entity, &FadeAll)>,
    children: Query<&Children>,
    drawn: Query<(), With<Mesh3d>>,
) {
    for (root, FadeAll(fade)) in &new {
        commands.entity(root).remove::<FadeAll>();
        // It goes last, and takes the rest with it.
        if fade.goes {
            commands.entity(root).insert(*fade);
        }
        for part in children
            .iter_descendants(root)
            .filter(|e| drawn.contains(*e))
        {
            commands.entity(part).try_insert(*fade);
        }
    }
}

/// Leaves a copy with the old mesh behind, which goes while the new one comes.
pub fn swap(commands: &mut Commands, paint: &Paint, entity: Entity, old: Handle<Mesh>) {
    let ghost = (
        Mesh3d(old),
        MeshMaterial3d(paint.fading.clone()),
        MeshTag::new(tag(Fade::OUT)),
        NotShadowCaster,
        Fade::OUT,
    );
    commands.entity(entity).insert(Fade::IN).with_child(ghost);
}

/// What the shader gets: 32 more than the number that Bevy's pattern takes,
/// and nothing for what is there as a whole. The two always fit together.
fn tag(fade: Fade) -> u32 {
    let left = (STEPS * (1.0 - fade.age / TAKES)).ceil().clamp(0.0, STEPS) as u32;
    if fade.goes { 16 + left } else { 32 + left }
}

fn fade(
    mut commands: Commands,
    time: Res<Time<Real>>,
    paint: Res<Paint>,
    mut all: Query<(Entity, &mut Fade)>,
) {
    let dt = time.delta_secs().min(0.05);
    for (entity, mut fade) in &mut all {
        let Ok(mut it) = commands.get_entity(entity) else {
            continue;
        };
        let new = fade.age == 0.0;
        fade.age += dt.max(0.001);
        if fade.age >= TAKES {
            if fade.goes {
                it.try_despawn();
            } else {
                it.try_remove::<(Fade, MeshTag)>()
                    .try_insert(MeshMaterial3d(paint.plain.clone()));
            }
            continue;
        }
        it.try_insert(MeshTag::new(tag(*fade)));
        if new {
            it.try_insert(MeshMaterial3d(paint.fading.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As in Bevy's shader: whether a pixel with this number is drawn.
    fn is_drawn(tag: u32, threshold: i32) -> bool {
        let dither = tag as i32 - 32;
        match dither {
            0 => true,
            16.. | ..=-16 => false,
            1.. => dither + threshold < 16,
            _ => 1 + dither + threshold > 0,
        }
    }

    #[test]
    fn every_pixel_shows_the_old_or_the_new() {
        for i in 0..20 {
            let age = i as f32 / 20.0 * TAKES;
            let [comes, goes] = [Fade::IN, Fade::OUT].map(|f| tag(Fade { age, ..f }));
            for threshold in 0..16 {
                let (a, b) = (is_drawn(comes, threshold), is_drawn(goes, threshold));
                assert!(a || b, "a hole at {age}");
                assert!(!(a && b) || goes == 32, "both at {age}");
            }
        }
    }
}
