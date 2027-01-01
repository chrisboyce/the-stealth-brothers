//! The bases as seen: their land, buildings and guards, made of plain blocks
//! for now, and the local player's hands and guns.

use crate::cars::Shake;
use crate::detail::Detail;
use crate::farm;
use crate::highway::depot_ground;
use crate::model::{self, Part, Stuff};
use crate::part::Dye;
use crate::player::{EYE_HEIGHT, FirstPerson};
use crate::scenery;
use crate::surface::Paint;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
use std::collections::BTreeMap;
use std::sync::Arc;
use tsb_net::{LocalPlayer, Origin};
use tsb_sim::base::{Base, BaseKind, Kind, Of, Solid, place};
use tsb_sim::biome::{BIOMES, Biome};
use tsb_sim::checkpoint;
use tsb_sim::course::{Plant, random};
use tsb_sim::depot;
use tsb_sim::fight::{Arms, Gun, Life, Slash};
use tsb_sim::guards::{Guard, Mood};
use tsb_sim::land::{SECTION, split};
use tsb_sim::{Fired, Land, MySeat};

/// A base is drawn when it is this close. The fog hides the rest.
const SEEN: f32 = 480.0;
const SEEN_KEEP: f32 = 560.0;

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, setup)
        // The camera is made during `Startup`.
        .add_systems(PostStartup, make_hands)
        .add_systems(
            Update,
            (
                draw_bases,
                lay_ground,
                show_what_stands,
                lift_arms,
                dress_guards,
                pose_guards,
            )
                .chain(),
        )
        .add_systems(Update, move_hands.after(tsb_sim::fight::FightSystems));
}

/// Shown while this part of the depot stands, or once it is broken.
#[derive(Component, Clone, Copy)]
struct Shows {
    kind: Kind,
    broken: bool,
}

/// The arm of a barrier, which turns around its foot.
#[derive(Component)]
struct Arm {
    section: i32,
    gate: u8,
    /// How far it is up, from 0 to 1.
    up: f32,
}

/// In the order of the kinds.
#[derive(Resource)]
struct Looks([BaseLook; BaseKind::ALL.len()]);

/// All bases of a kind look the same, but for the land they are on.
struct BaseLook {
    /// Of its own ground, if it has that.
    shape: Option<Arc<[DepotFace]>>,
    /// What always stands, with whether it casts a shadow.
    always: Vec<(Detail, bool)>,
    /// The same for what grows there, by biome.
    plants: [Vec<(Detail, bool)>; BIOMES.len()],
    /// What can be broken, and what is left of it, each at its place.
    parts: Vec<(Shows, Detail, Transform)>,
    arms: Vec<Detail>,
}

type Pieces = BTreeMap<(i32, i32), [Part; 2]>;

/// A base is drawn in pieces this big, so that only the close ones are fine.
const PIECE: f32 = 24.0;

/// What always stands, or what grows there in a biome, by piece: with a shadow,
/// and without.
fn standing(kind: BaseKind, plants: Option<Biome>, fine: bool) -> Pieces {
    let mut pieces = BTreeMap::new();
    let mut piece = |at: Vec3, shadow: bool, make: &dyn Fn(&mut Part)| {
        let [x, z] = (at.xz() / PIECE).floor().as_ivec2().to_array();
        let both = pieces
            .entry((x, z))
            .or_insert_with(|| [Part::new(fine), Part::new(fine)]);
        make(&mut both[usize::from(!shadow)]);
    };
    if let Some(biome) = plants {
        if kind != BaseKind::Depot {
            return pieces;
        }
        let models = Plant::ALL.map(|plant| scenery::plant(plant, fine));
        for (plant, at) in depot::plants(biome) {
            piece(at.translation, plant != Plant::Bush, &|p| {
                p.add(&models[plant as usize], at);
            });
        }
        return pieces;
    }
    match kind {
        BaseKind::Depot => {
            let bank = depot::bank();
            piece(bank.at.translation, true, &|p| {
                p.add(&model::dirt_bank(&bank), bank.at);
            });
            piece(place(SIGN, 0.0), true, &sign);
        }
        BaseKind::Checkpoint => {
            for gate in 0..2 {
                piece(pivot(gate), true, &|p| barrier_foot(p, gate));
            }
        }
        BaseKind::Farm => farm::extras(|at, make| piece(at, true, make)),
    }
    for solid in kind.plan().solids.iter().filter(|s| !s.kind.breaks()) {
        piece(solid.at, true, &|p| {
            build(p, solid.kind, solid.at, solid.size);
        });
    }
    pieces
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    let looks = BaseKind::ALL.map(|kind| look_of(kind, &mut meshes));
    commands.insert_resource(Looks(looks));
}

fn look_of(base: BaseKind, meshes: &mut Assets<Mesh>) -> BaseLook {
    let mut always = |plants: Option<Biome>| {
        let (plain, fine) = (standing(base, plants, false), standing(base, plants, true));
        let mut out = Vec::new();
        for (place, both) in &plain {
            for (i, part) in both.iter().enumerate().filter(|(_, p)| !p.is_empty()) {
                let pick = |f: bool| if f { &fine[place][i] } else { part }.clone();
                out.push((Detail::new(meshes, pick), i == 0));
            }
        }
        out
    };
    let mut look = BaseLook {
        shape: (base == BaseKind::Depot).then(|| shape().into()),
        always: always(None),
        plants: BIOMES.map(|biome| always(Some(biome))),
        parts: Vec::new(),
        arms: Vec::new(),
    };
    let mut show = |kind, broken, make: &dyn Fn(&mut Part)| {
        let detail = Detail::new(meshes, |fine| {
            let mut part = Part::new(fine);
            make(&mut part);
            part
        });
        look.parts.push((Shows { kind, broken }, detail, default()));
    };
    // Those need a mesh of their own, but arms and fences share theirs.
    let alone = |s: &&Solid| matches!(s.kind, Kind::Gate(_) | Kind::Tank(_) | Kind::Tower);
    let plan = base.plan();
    for solid in plan.solids.iter().filter(alone) {
        show(solid.kind, false, &|p| {
            build(p, solid.kind, solid.at, solid.size)
        });
    }
    if base == BaseKind::Checkpoint {
        for gate in 0..2 {
            show(Kind::Bar(gate), true, &|p| snapped(p, gate));
        }
        look.arms = (0..2)
            .map(|gate| {
                Detail::new(meshes, |fine| {
                    let mut part = Part::new(fine);
                    arm(&mut part, gate);
                    part
                })
            })
            .collect();
        return look;
    }
    for (i, tank) in plan.tanks.iter().enumerate() {
        show(Kind::Tank(i as u8), true, &|p| wreck(p, i, *tank));
    }
    if base == BaseKind::Farm {
        for wood in farm::Wood::ALL {
            for broken in [false, true] {
                let detail = Detail::new(meshes, |fine| {
                    let mut part = Part::new(fine);
                    farm::wood(&mut part, wood, broken);
                    part
                });
                let all = farm::all_wood().into_iter().filter(|w| w.1 == wood);
                look.parts
                    .extend(all.map(|(kind, _, at)| (Shows { kind, broken }, detail.clone(), at)));
            }
        }
        return look;
    }
    show(Kind::Tower, false, &ladder);
    show(Kind::Tower, true, &fallen);
    show(Kind::Gate(0), true, &bent);
    look
}

/// How far a barrier's arm reaches from its foot.
const ARM: f32 = 5.85;
const ARM_UP: f32 = 0.95;

/// What a barrier's arm turns around, on the outer side of its lane, and which
/// way from there the arm lies: 1 for +Z.
fn pivot(gate: u8) -> Vec3 {
    let s = if gate == 0 { -1.0 } else { 1.0 };
    place(Vec2::new(s * checkpoint::BAR, s * 6.35), ARM_UP)
}

fn arm_way(gate: u8) -> f32 {
    -pivot(gate).z.signum()
}

fn barrier_foot(p: &mut Part, gate: u8) {
    let foot = pivot(gate).with_y(0.0);
    let s = arm_way(gate);
    // Beside the arm, along the road.
    p.block(DARK, Vec3::new(0.34, 1.25, 0.34), on(foot, 0.3, 0.6, 0.0));
    p.block(YELLOW, Vec3::new(0.4, 0.14, 0.4), on(foot, 0.3, 1.26, 0.0));
    p.cone(RED, 0.09, 0.07, 0.2, 8, on(foot, 0.3, 1.42, 0.0));
    let slab = Vec3::new(1.3, 0.16, 1.2);
    p.block(("b7b3a6", Stuff::Concrete), slab, on(foot, 0.1, 0.06, 0.0));
    // Where the other end rests.
    let rest = on(foot, 0.0, 0.42, s * (ARM + 0.1));
    p.block(DARK, Vec3::new(0.1, 0.9, 0.1), rest);
}

/// Red and white, around what it turns about.
fn arm(p: &mut Part, gate: u8) {
    let s = arm_way(gate);
    let n = 9;
    let long = ARM / n as f32;
    for i in 0..n {
        let colour = [RED, WHITE][i % 2];
        let middle = on(Vec3::ZERO, 0.0, 0.0, s * (i as f32 + 0.5) * long);
        p.block(colour, Vec3::new(0.1, 0.17, long), middle);
    }
    for i in 0..6 {
        let z = s * (0.8 + i as f32 * 0.85);
        p.bar(STEEL, [0.0, -0.05, z], [0.0, -0.6, z], 0.018);
    }
    let low = |z: f32| [0.0, -0.6, s * z];
    p.bar(STEEL, low(0.8), low(0.8 + 5.0 * 0.85), 0.018);
    p.block(
        DARK,
        Vec3::new(0.3, 0.4, 0.55),
        on(Vec3::ZERO, 0.0, 0.0, -s * 0.5),
    );
}

/// What is left of it after a car.
fn snapped(p: &mut Part, gate: u8) {
    let at = pivot(gate);
    let s = arm_way(gate);
    let turn = Quat::from_euler(EulerRot::YXZ, 0.35, s * 0.3, 0.0);
    let stump = Transform::from_translation(at).with_rotation(turn);
    for i in 0..2 {
        let colour = [RED, WHITE][i % 2];
        let piece = stump * Transform::from_xyz(0.0, 0.0, s * (i as f32 + 0.5) * 0.62);
        p.block(colour, Vec3::new(0.1, 0.17, 0.62), piece);
    }
    // The way the cars go that come to it.
    let ahead = if gate == 0 { 1.0 } else { -1.0 };
    for i in 0..5 {
        let r = |salt| random(i, i32::from(gate), salt);
        let lies = Vec3::new(
            at.x + ahead * (2.0 + 9.0 * r(1)),
            0.16,
            at.z + s * (0.4 - 1.6 * r(2)),
        );
        let turn = Quat::from_rotation_y(r(3) * 6.0);
        let lies = Transform::from_translation(lies).with_rotation(turn);
        let colour = [RED, WHITE][i as usize % 2];
        p.block(colour, Vec3::new(0.1, 0.12, 0.4 + r(4)), lies);
    }
}

fn ladder(ladder: &mut Part) {
    let foot = place(depot::TOWER, 0.0);
    let (x, z) = (foot.x, foot.z);
    for s in [-0.3, 0.3] {
        ladder.bar(DARK, [x + s, 0.0, z - 2.6], [x + s, 5.8, z - 2.6], 0.04);
    }
    for i in 1..14 {
        let y = i as f32 * 0.4;
        ladder.bar(DARK, [x - 0.3, y, z - 2.6], [x + 0.3, y, z - 2.6], 0.03);
    }
    for (a, b) in [
        ((-2.4, -2.4), (2.4, -2.4)),
        ((2.4, -2.4), (2.4, 2.4)),
        ((2.4, 2.4), (-2.4, 2.4)),
        ((-2.4, 2.4), (-2.4, -2.4)),
    ] {
        for up in [5.45, 5.9] {
            ladder.bar(STEEL, [x + a.0, up, z + a.1], [x + b.0, up, z + b.1], 0.03);
        }
        ladder.bar(
            STEEL,
            [x + a.0, 5.0, z + a.1],
            [x + a.0, 5.9, z + a.1],
            0.04,
        );
    }
}

fn fallen(fallen: &mut Part) {
    let foot = place(depot::TOWER, 0.0);
    let (x, z) = (foot.x, foot.z);
    for i in 0..9 {
        let r = |salt| random(i, 5, salt);
        let at = Transform::from_xyz(
            x + (r(1) - 0.5) * 6.0,
            0.12 + r(2) * 0.3,
            z + (r(3) - 0.5) * 6.0,
        )
        .with_rotation(Quat::from_euler(EulerRot::YXZ, r(4) * 6.0, 0.2, r(5) * 0.4));
        fallen.block(WOOD, Vec3::new(0.3, 0.25, 2.0 + 2.5 * r(6)), at);
    }
}

fn wreck(wreck: &mut Part, i: usize, tank: Vec2) {
    let p = place(tank, 0.0);
    let flat = Transform::from_translation(p + Vec3::Y * 0.04);
    wreck.cone(("35302b", Stuff::Stone), 5.5, 5.5, 0.08, 14, flat);
    for k in 0..9 {
        let a = k as f32 / 9.0 * std::f32::consts::TAU;
        let tall = 0.3 + random(k, i as i32, 9) * 1.1;
        let at = Transform::from_translation(
            p + Vec3::new(a.cos(), 0.0, a.sin()) * 2.4 + Vec3::Y * tall / 2.0,
        )
        .with_rotation(Quat::from_euler(EulerRot::YXZ, -a, 0.0, -0.25));
        wreck.block(("4a3a30", Stuff::Metal), Vec3::new(0.08, tall, 1.5), at);
    }
}

fn bent(bent: &mut Part) {
    for s in [-1.0, 1.0] {
        let at = Transform::from_translation(place(Vec2::new(75.0 + s * 4.9, 100.5), 0.75))
            .with_rotation(Quat::from_euler(EulerRot::YXZ, s * 1.2, 0.9, 0.0));
        bent.block(RED, Vec3::new(0.12, 2.0, 0.12), at);
        bent.block(STEEL, Vec3::new(3.4, 0.1, 0.1), at);
    }
}

fn draw_bases(
    mut commands: Commands,
    looks: Res<Looks>,
    paint: Res<Paint>,
    land: Res<Land>,
    origin: Res<Origin>,
    camera: Query<&Transform, With<Camera3d>>,
    old: Query<(Entity, &Of), With<Drawn>>,
    mut seed: Local<u32>,
) {
    let Ok(camera) = camera.single() else { return };
    let at = camera.translation;
    let new_map = std::mem::replace(&mut *seed, land.seed) != land.seed;
    let mut there = Vec::new();
    for (entity, of) in &old {
        let site = land.site(of.0, &origin);
        if new_map || site.is_none_or(|s| s.distance(at) > SEEN_KEEP) {
            commands.entity(entity).despawn();
        } else {
            there.push(of.0);
        }
    }
    let along = origin.along(at.x);
    let (from, _) = split(along - f64::from(SECTION));
    for k in from..from + 3 {
        let site = land.site(k, &origin);
        let Some(site) = site.filter(|s| s.distance(at) < SEEN && !there.contains(&k)) else {
            continue;
        };
        let paint = MeshMaterial3d(paint.plain.clone());
        let look = &looks.0[site.kind as usize];
        let mut root = commands.spawn((Drawn, Of(k), site.transform(), Visibility::default()));
        if let Some(shape) = look.shape.clone() {
            let land = land.0.clone();
            root.insert(Ground(AsyncComputeTaskPool::get().spawn(async move {
                let mut ground = depot_ground(&land, k, &shape);
                road_lines(&mut ground);
                ground.build()
            })));
        }
        root.with_children(|c| {
            for (detail, shadow) in look.always.iter().chain(&look.plants[site.biome as usize]) {
                let mut part = c.spawn((detail.mesh(), paint.clone()));
                if !shadow {
                    part.insert(NotShadowCaster);
                }
            }
            for (shows, detail, at) in &look.parts {
                c.spawn((*shows, Of(k), detail.mesh(), paint.clone(), *at));
            }
            for (gate, detail) in look.arms.iter().enumerate() {
                let gate = gate as u8;
                let shows = Shows {
                    kind: Kind::Bar(gate),
                    broken: false,
                };
                let arm = Arm {
                    section: k,
                    gate,
                    up: 0.0,
                };
                let at = Transform::from_translation(pivot(gate));
                c.spawn((shows, arm, Of(k), detail.mesh(), paint.clone(), at));
            }
        });
    }
}

/// On a base whose ground is still being made.
#[derive(Component)]
struct Ground(Task<Mesh>);

/// So far away that it can take a few frames, unless somebody was put there.
fn lay_ground(
    mut commands: Commands,
    paint: Res<Paint>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut bases: Query<(Entity, &mut Ground)>,
) {
    for (depot, mut ground) in &mut bases {
        if let Some(mesh) = block_on(future::poll_once(&mut ground.0)) {
            let mesh = Mesh3d(meshes.add(mesh));
            let paint = MeshMaterial3d(paint.plain.clone());
            commands.spawn((mesh, paint, NotShadowCaster, ChildOf(depot)));
            commands.entity(depot).remove::<Ground>();
        }
    }
}

/// The root of a drawn base.
#[derive(Component)]
struct Drawn;

const DARK: &str = "2f3436";
const STEEL: &str = "7b827f";
const WOOD: &str = "8f6a43";
const WHITE: &str = "e9e4d6";
const RED: &str = "bf4330";
const YELLOW: &str = "e3b23c";

fn build(p: &mut Part, kind: Kind, at: Vec3, size: Vec3) {
    let place = Transform::from_translation(at);
    let mut block = |colour: Dye| {
        p.block(colour, size, place);
    };
    match kind {
        Kind::Office => block(("a4785f", Stuff::Concrete).into()),
        Kind::Garage => block("76836d".into()),
        Kind::Blue => block("44709a".into()),
        Kind::Red => block("a8553d".into()),
        Kind::White => block("c9c6b8".into()),
        Kind::Crate => {
            block("a9814b".into());
            // A frame around it.
            for side in [-1.0, 1.0] {
                let up = Transform::from_xyz(0.0, side * (size.y / 2.0 - 0.09), 0.0);
                let rim = Vec3::new(size.x + 0.05, 0.14, size.z + 0.05);
                p.block(WOOD, rim, place * up);
                for z in [-1.0, 1.0] {
                    let x = side * (size.x / 2.0 - 0.07);
                    let z = z * (size.z / 2.0 - 0.07);
                    let post = Vec3::new(0.19, size.y - 0.05, 0.19);
                    p.block(WOOD, post, place * Transform::from_xyz(x, 0.0, z));
                }
            }
        }
        Kind::Pallet => {
            let foot = at - Vec3::Y * size.y / 2.0;
            let boards = Vec3::new(size.x, 0.14, size.z);
            p.block(WOOD, boards, on(foot, 0.0, 0.07, 0.0));
            let rows = ((size.y - 0.14) / 0.3).round().max(1.0);
            let tall = (size.y - 0.14) / rows;
            for i in 0..rows as i32 {
                let up = 0.14 + (i as f32 + 0.5) * tall;
                // Every other layer lies across.
                for s in [-0.25, 0.25] {
                    let (x, z) = if i % 2 == 0 { (s, 0.0) } else { (0.0, s) };
                    let sack = Vec3::new(
                        if x == 0.0 { 0.96 } else { 0.47 } * size.x,
                        tall * 0.94,
                        if z == 0.0 { 0.96 } else { 0.47 } * size.z,
                    );
                    let colour = if i % 2 == 0 { "c4b48c" } else { "b8a67c" };
                    p.block(
                        (colour, Stuff::Cloth),
                        sack,
                        on(foot, x * size.x, up, z * size.z),
                    );
                }
            }
        }
        Kind::Barrels => {
            let wide = 0.6;
            let count = (size.xz() / wide).floor().max(Vec2::ONE);
            let gap = size.xz() / count;
            for i in 0..(count.x * count.y) as i32 {
                let (x, z) = (i % count.x as i32, i / count.x as i32);
                let x = (x as f32 + 0.5) * gap.x - size.x / 2.0;
                let z = (z as f32 + 0.5) * gap.y - size.z / 2.0;
                let colour = ["44709a", "a8553d", "55613f"][(i % 3) as usize];
                let r = wide / 2.0 - 0.01;
                p.cone(colour, r, r, size.y, 10, on(at, x, 0.0, z));
                for up in [-0.16, 0.16] {
                    let ring = on(at, x, up * size.y, z);
                    p.cone(DARK, r + 0.015, r + 0.015, 0.05, 10, ring);
                }
            }
        }
        Kind::Pipes => {
            let r = size.z / 6.0;
            let foot = at - Vec3::Y * size.y / 2.0;
            for (row, n) in [3, 2, 1].into_iter().enumerate() {
                for i in 0..n {
                    let up = r + row as f32 * (size.y - 2.0 * r) / 2.0;
                    let z = (i as f32 - (n - 1) as f32 / 2.0) * r * 2.0;
                    let end = |s: f32| (foot + Vec3::new(s * size.x / 2.0, up, z)).to_array();
                    let colour = if (row + i) % 2 == 0 { STEEL } else { "8d6f5c" };
                    p.bar((colour, Stuff::Metal), end(-1.0), end(1.0), r * 0.97);
                }
            }
        }
        Kind::Tyres => {
            let n = 5;
            let tall = size.y / n as f32;
            for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                // One pile is lower.
                for i in 0..if x + z > 1.0 { n - 2 } else { n } {
                    let up = (i as f32 + 0.5) * tall - size.y / 2.0;
                    let at = on(at, x * size.x / 4.0, up, z * size.z / 4.0);
                    p.cone("26282a", size.x / 4.0, size.x / 4.2, tall * 0.88, 10, at);
                }
            }
        }
        Kind::Sandbags => {
            let (rows, n) = (4, (size.x / 0.6).round() as i32);
            let (long, tall) = (size.x / n as f32, size.y / rows as f32);
            for row in 0..rows {
                let odd = row % 2;
                for i in 0..n - odd {
                    let x = (i as f32 + 0.5 + odd as f32 / 2.0) * long - size.x / 2.0;
                    let up = (row as f32 + 0.5) * tall - size.y / 2.0;
                    let deep = size.z * (1.0 - 0.12 * row as f32);
                    let colour = if (i + row) % 2 == 0 {
                        "b39d6d"
                    } else {
                        "a48e60"
                    };
                    let bag = Vec3::new(long * 0.96, tall * 0.95, deep);
                    p.soft((colour, Stuff::Cloth), bag, 0.08, on(at, x, up, 0.0));
                }
            }
        }
        Kind::Lorry | Kind::Tanker => lorry(p, kind, at, size),
        Kind::Desk => {
            let foot = at - Vec3::Y * size.y / 2.0;
            let top = Vec3::new(size.x, 0.08, size.z);
            p.block(WOOD, top, on(foot, 0.0, size.y - 0.04, 0.0));
            for s in [-1.0, 1.0] {
                let box_ = Vec3::new(0.5, size.y - 0.08, size.z * 0.9);
                let x = s * (size.x / 2.0 - 0.27);
                p.block(STEEL, box_, on(foot, x, box_.y / 2.0, 0.0));
            }
            // Nothing to see under it: a car cannot, so eyes cannot either.
            let back = Vec3::new(size.x - 0.4, size.y - 0.1, 0.06);
            p.block(DARK, back, on(foot, 0.0, back.y / 2.0, 0.0));
        }
        Kind::Shelf => {
            block(STEEL.into());
            for i in 0..3 {
                let up = (i as f32 - 1.0) * size.y * 0.3;
                for k in 0..5 {
                    let x = (k as f32 - 2.0) * size.x * 0.19;
                    let colour = ["a9814b", "44709a", "c9c6b8"][(i * 2 + k) as usize % 3];
                    let thing = Vec3::new(size.x * 0.15, size.y * 0.2, 0.1);
                    p.block(colour, thing, on(at, x, up, size.z / 2.0));
                }
            }
        }
        Kind::Booth => booth(p, at, size),
        // `arm` draws the first, and `farm::wood` the others.
        Kind::Bar(_) | Kind::FieldGate(_) | Kind::Rail(_) | Kind::Boards(_) => {}
        Kind::House
        | Kind::Porch
        | Kind::Barn
        | Kind::BarnRoof
        | Kind::Shed
        | Kind::Silo
        | Kind::Walkway
        | Kind::Hay => farm::build(p, kind, at, size),
        Kind::Tower => block(WOOD.into()),
        Kind::Concrete => block(("b7b3a6", Stuff::Concrete).into()),
        Kind::Asphalt => block(("55565a", Stuff::Road).into()),
        Kind::Stash(_) => {
            block("55613f".into());
            let lid = Vec3::new(size.x + 0.06, 0.1, size.z + 0.06);
            p.block(
                YELLOW,
                lid,
                place * Transform::from_xyz(0.0, size.y / 2.0, 0.0),
            );
        }
        Kind::AlarmBox => {
            block(YELLOW.into());
            let lamp = Transform::from_translation(at + Vec3::Y * (size.y / 2.0 + 0.1));
            p.cone(RED, 0.12, 0.08, 0.22, 8, lamp);
        }
        Kind::Tank(_) => {
            let r = depot::TANK_RADIUS;
            p.cone(WHITE, r, r, size.y, 18, place);
            for y in [-1.2, 0.9] {
                let band = place * Transform::from_xyz(0.0, y, 0.0);
                p.cone(RED, r + 0.03, r + 0.03, 0.5, 18, band);
            }
        }
        // See-through: posts and wires.
        Kind::Fence | Kind::Gate(_) => {
            let long = if size.x > size.z { Vec3::X } else { Vec3::Z };
            let half = size.dot(long) / 2.0;
            let foot = at.with_y(0.0);
            let gate = matches!(kind, Kind::Gate(_));
            let (post, wire) = if gate { (RED, RED) } else { (DARK, "8d9391") };
            let posts = (half * 2.0 / 3.0).round().max(1.0) as i32;
            for i in 0..=posts {
                let to = foot + long * (i as f32 / posts as f32 * 2.0 - 1.0) * half;
                let thick = Vec3::new(0.09, 2.3, 0.09);
                p.block(
                    post,
                    thick,
                    Transform::from_translation(to + Vec3::Y * 1.15),
                );
            }
            for i in 0..6 {
                let up = Vec3::Y * (0.25 + i as f32 * 0.39);
                let (a, b) = (foot - long * half + up, foot + long * half + up);
                let thick = if gate { 0.035 } else { 0.014 };
                p.bar(wire, a.to_array(), b.to_array(), thick);
            }
        }
    }
}

/// Somewhere beside `at`.
fn on(at: Vec3, x: f32, y: f32, z: f32) -> Transform {
    Transform::from_translation(at + Vec3::new(x, y, z))
}

/// The guards' hut, with its door and a wide window to the road, which is +Z.
fn booth(p: &mut Part, at: Vec3, size: Vec3) {
    let foot = at - Vec3::Y * size.y / 2.0;
    p.block(
        ("d8d2bf", Stuff::Concrete),
        size,
        Transform::from_translation(at),
    );
    let base = Vec3::new(size.x + 0.05, 0.75, size.z + 0.05);
    p.block("4f6a5a", base, on(foot, 0.0, base.y / 2.0, 0.0));
    let roof = Vec3::new(size.x + 0.9, 0.18, size.z + 1.1);
    p.block(
        ("4a4f50", Stuff::Metal),
        roof,
        on(foot, 0.0, size.y + 0.09, 0.15),
    );
    let glass = ("2b3a42", Stuff::Glass);
    let front = size.z / 2.0;
    p.block(
        WHITE,
        Vec3::new(2.3, 1.15, 0.08),
        on(foot, 0.5, 1.65, front),
    );
    p.block(
        glass,
        Vec3::new(2.1, 0.95, 0.1),
        on(foot, 0.5, 1.65, front + 0.01),
    );
    p.block(
        "6d4e31",
        Vec3::new(0.85, 2.05, 0.08),
        on(foot, -1.35, 1.05, front),
    );
    for s in [-1.0, 1.0] {
        let x = s * size.x / 2.0;
        p.block(WHITE, Vec3::new(0.08, 1.05, 1.5), on(foot, x, 1.65, 0.2));
        p.block(
            glass,
            Vec3::new(0.1, 0.85, 1.3),
            on(foot, x + s * 0.01, 1.65, 0.2),
        );
    }
    // A lamp, and an aerial.
    p.cone(YELLOW, 0.14, 0.1, 0.24, 8, on(foot, 1.6, size.y + 0.3, 0.9));
    let (x, z) = (foot.x - 1.5, foot.z - 0.9);
    let y = foot.y + size.y;
    p.bar(DARK, [x, y, z], [x, y + 3.2, z], 0.03);
    p.bar(DARK, [x - 0.4, y + 2.6, z], [x + 0.4, y + 2.6, z], 0.02);
}

/// A big one that never moves. It faces the road, which is +Z here.
fn lorry(p: &mut Part, kind: Kind, at: Vec3, size: Vec3) {
    let foot = at - Vec3::Y * size.y / 2.0;
    let Vec3 {
        x: wide,
        y: tall,
        z: long,
    } = size;
    let (cab, trim) = match kind {
        Kind::Tanker => ("a8553d", "8c4532"),
        _ => ("55704f", "435a3f"),
    };
    let front = long / 2.0;
    p.block(
        DARK,
        Vec3::new(wide * 0.7, 0.3, long * 0.96),
        on(foot, 0.0, 0.75, 0.0),
    );
    p.block(
        cab,
        Vec3::new(wide, 1.1, 1.9),
        on(foot, 0.0, 1.15, front - 0.95),
    );
    p.block(
        trim,
        Vec3::new(wide * 0.94, 0.9, 1.3),
        on(foot, 0.0, 2.1, front - 1.1),
    );
    p.block(
        "2b3a42",
        Vec3::new(wide * 0.84, 0.55, 0.1),
        on(foot, 0.0, 2.1, front - 0.44),
    );
    p.block(
        DARK,
        Vec3::new(wide, 0.35, 0.15),
        on(foot, 0.0, 0.7, front - 0.05),
    );
    for s in [-1.0, 1.0] {
        p.block(
            "fff1c2",
            Vec3::new(0.3, 0.2, 0.06),
            on(foot, s * wide * 0.36, 1.1, front),
        );
        for z in [front - 1.0, -front + 1.0, -front + 2.2] {
            let out = |x: f32| (foot + Vec3::new(s * x, 0.5, z)).to_array();
            p.bar(
                "26282a",
                out(wide / 2.0 - 0.36),
                out(wide / 2.0 - 0.02),
                0.5,
            );
            p.bar(STEEL, out(wide / 2.0 - 0.1), out(wide / 2.0), 0.22);
        }
    }
    let bed = long - 2.2;
    let middle = -front + bed / 2.0;
    if kind == Kind::Tanker {
        let end = |z: f32| (foot + Vec3::new(0.0, tall - 1.0, z)).to_array();
        p.bar(WHITE, end(-front), end(-front + bed), 0.98);
        for z in [0.2, 0.8] {
            let z = -front + bed * z;
            p.bar(RED, end(z - 0.12), end(z + 0.12), 1.0);
        }
    } else {
        p.block(WOOD, Vec3::new(wide, 0.12, bed), on(foot, 0.0, 1.0, middle));
        // A cover over the load.
        p.block(
            "7a7a58",
            Vec3::new(wide, tall - 1.06, bed),
            on(foot, 0.0, (tall + 1.06) / 2.0, middle),
        );
        for z in [-0.33, 0.0, 0.33] {
            let rib = Vec3::new(wide + 0.04, tall - 1.0, 0.08);
            p.block(
                "66664a",
                rib,
                on(foot, 0.0, (tall + 1.0) / 2.0, middle + z * bed),
            );
        }
    }
}

fn road_lines(p: &mut Part) {
    let colour = model::paint("e6d9a8");
    for i in -20..80 {
        let at = Vec2::new(i as f32 * 6.0 + 60.0, 74.0);
        if !(-56.0..264.0).contains(&at.x) {
            continue;
        }
        let ends = [-1.3, 1.3].map(|d| depot::on_ground(at + Vec2::X * d));
        let corner = |end: usize, side: f32| {
            let v = ends[end];
            Vec3::new(v.x, v.y.max(0.0) + 0.045, v.z + side * 0.09)
        };
        let [a, b, c, d] = [(0, 1.0), (1, 1.0), (1, -1.0), (0, -1.0)].map(|(e, s)| corner(e, s));
        p.flat(Stuff::Road, colour, [a, b, c]);
        p.flat(Stuff::Road, colour, [a, c, d]);
    }
}

const SIGN: Vec2 = Vec2::new(66.0, 90.0);

/// Nobody can bump into it.
fn sign(p: &mut Part) {
    let sign = place(SIGN, 0.0);
    for s in [-1.4, 1.4] {
        let (x, z) = (sign.x + s, sign.z);
        p.bar(DARK, [x, 0.0, z], [x, 3.4, z], 0.07);
    }
    let board = Transform::from_translation(sign + Vec3::Y * 2.8);
    p.block(RED, Vec3::new(3.4, 1.3, 0.12), board);
    p.block(WHITE, Vec3::new(2.9, 0.25, 0.16), board);
}

/// Where people and cars keep the ground bare, with a clear edge around it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Bare {
    Road,
    Gully,
    Yard,
    Drive,
    /// Whatever the land around it looks like.
    No,
}

/// A triangle of the depot's ground, for the site's transform.
pub struct DepotFace {
    pub corners: [Vec3; 3],
    pub normals: [Vec3; 3],
    pub trampled: [f32; 3],
    pub kind: Bare,
}

fn shape() -> Vec<DepotFace> {
    let on_plan = |c: Vec3| Vec2::new(c.x, -c.z);
    let face = |corners: [Vec3; 3]| {
        let at = on_plan((corners[0] + corners[1] + corners[2]) / 3.0);
        let height = |at: Vec2| depot::height(Vec2::new(at.x, -at.y));
        let kind = match () {
            _ if (depot::ROAD.0..depot::ROAD.1).contains(&at.y) && depot::in_gully(at) < 0.05 => {
                Bare::Road
            }
            _ if depot::in_gully(at) > 0.1 => Bare::Gully,
            _ if depot::YARD.contains(at) => Bare::Yard,
            _ if (71.0..79.0).contains(&at.x) && (80.0..98.0).contains(&at.y) => Bare::Drive,
            _ => Bare::No,
        };
        DepotFace {
            corners,
            normals: corners.map(|c| model::slope(c.xz(), height)),
            trampled: corners.map(|c| depot::trampled(on_plan(c))),
            kind,
        }
    };
    depot::triangles().into_iter().map(face).collect()
}

/// The arms go up and down like real ones.
fn lift_arms(time: Res<Time>, bases: Query<&Base>, mut arms: Query<(&mut Arm, &mut Transform)>) {
    let step = time.delta_secs() / 0.9;
    for (mut arm, mut at) in &mut arms {
        let base = bases.iter().find(|b| b.section == arm.section);
        let goal = f32::from(base.is_some_and(|b| b.is_lifted(arm.gate)));
        if arm.up == goal {
            continue;
        }
        arm.up += (goal - arm.up).clamp(-step, step);
        let angle = 1.4 * arm.up * arm.up * (3.0 - 2.0 * arm.up);
        at.rotation = Quat::from_rotation_x(-arm_way(arm.gate) * angle);
    }
}

fn show_what_stands(bases: Query<&Base>, mut parts: Query<(&Shows, &Of, &mut Visibility)>) {
    for (shows, of, mut visible) in &mut parts {
        let base = bases.iter().find(|d| d.section == of.0);
        let base = base.copied().unwrap_or_default();
        visible.set_if_neq(if base.stands(shows.kind) != shows.broken {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[derive(Component)]
struct GuardBody;

/// Over a guard's head: yellow while they wonder, red once they know.
#[derive(Component)]
struct Mark;

#[derive(Resource)]
struct GuardLook {
    body: Detail,
    mark: Handle<Mesh>,
    wonders: Handle<StandardMaterial>,
    knows: Handle<StandardMaterial>,
    runs: Handle<StandardMaterial>,
}

fn dress_guards(
    mut commands: Commands,
    paint: Res<Paint>,
    look: Res<GuardLook>,
    new: Query<Entity, (With<Guard>, With<Transform>, Without<Visibility>)>,
) {
    for guard in &new {
        commands
            .entity(guard)
            .insert(Visibility::default())
            .with_children(|c| {
                c.spawn((
                    GuardBody,
                    look.body.mesh(),
                    MeshMaterial3d(paint.plain.clone()),
                ));
                c.spawn((
                    Mark,
                    Mesh3d(look.mark.clone()),
                    MeshMaterial3d(look.wonders.clone()),
                    NotShadowCaster,
                    Visibility::Hidden,
                    Transform::from_xyz(0.0, 2.25, 0.0),
                ));
            });
    }
}

fn pose_guards(
    time: Res<Time>,
    look: Res<GuardLook>,
    guards: Query<(&Guard, &Children)>,
    mut bodies: Query<&mut Transform, (With<GuardBody>, Without<Mark>)>,
    mut marks: Query<
        (
            &mut Transform,
            &mut Visibility,
            &mut MeshMaterial3d<StandardMaterial>,
        ),
        With<Mark>,
    >,
) {
    for (guard, children) in &guards {
        for child in children {
            if let Ok(mut at) = bodies.get_mut(*child) {
                let dead = guard.mood == Mood::Dead;
                let goal = if dead {
                    // On the back, not half in the ground.
                    Transform::from_xyz(0.0, 0.2, 0.6)
                        .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2))
                } else {
                    Transform::default()
                };
                if *at != goal {
                    let ease = 1.0 - (-9.0 * time.delta_secs()).exp();
                    at.rotation = at.rotation.slerp(goal.rotation, ease);
                    at.translation = at.translation.lerp(goal.translation, ease);
                }
            }
            if let Ok((mut at, mut visible, mut material)) = marks.get_mut(*child) {
                let (size, colour) = match guard.mood {
                    Mood::Dead | Mood::Riding => (0.0, &look.wonders),
                    Mood::Fighting => (1.0, &look.knows),
                    Mood::Alarm => (1.2, &look.runs),
                    _ => (f32::from(guard.notice) / 10.0, &look.wonders),
                };
                visible.set_if_neq(if size > 0.05 {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
                at.scale = Vec3::splat(0.35 + 0.65 * size);
                at.rotate_y(time.delta_secs() * 2.0);
                if material.0 != *colour {
                    material.0 = colour.clone();
                }
            }
        }
    }
}

/// The local player's gun, in front of the camera.
#[derive(Component)]
struct InHand(Gun);

#[derive(Component)]
struct Knife;

fn make_hands(
    mut commands: Commands,
    paint: Res<Paint>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    cameras: Query<Entity, With<FirstPerson>>,
) {
    let mut glow = |hex| {
        materials.add(StandardMaterial {
            unlit: true,
            fog_enabled: false,
            ..StandardMaterial::from(model::paint(hex))
        })
    };
    let mut mark = Part::new(false);
    mark.cone("ffffff", 0.02, 0.13, 0.26, 4, Transform::default());
    commands.insert_resource(GuardLook {
        body: Detail::new(&mut meshes, model::guard),
        mark: meshes.add(mark.build()),
        wonders: glow("ffd23c"),
        knows: glow("ff3a24"),
        runs: glow("ff8a1e"),
    });
    let paint = MeshMaterial3d(paint.plain.clone());
    for camera in &cameras {
        commands
            .entity(camera)
            .insert(Visibility::default())
            .with_children(|c| {
                for (gun, mesh) in [
                    (Gun::Auto, model::automatic(true, true)),
                    (Gun::Rifle, model::rifle(true, true)),
                    (Gun::Pistol, model::pistol(true)),
                ] {
                    c.spawn((
                        InHand(gun),
                        Mesh3d(meshes.add(mesh.build())),
                        paint.clone(),
                        NotShadowCaster,
                        NotShadowReceiver,
                        Visibility::Hidden,
                    ));
                }
                c.spawn((
                    Knife,
                    Mesh3d(meshes.add(model::knife(true).build())),
                    paint.clone(),
                    NotShadowCaster,
                    NotShadowReceiver,
                    Visibility::Hidden,
                ));
            });
    }
}

fn move_hands(
    time: Res<Time>,
    arms: Res<Arms>,
    seat: Res<MySeat>,
    me: Query<Option<&Life>, With<LocalPlayer>>,
    eyes: Query<&FirstPerson>,
    mut fired: MessageReader<Fired>,
    mut slashes: MessageReader<Slash>,
    mut shake: ResMut<Shake>,
    mut kick: Local<f32>,
    mut swing: Local<f32>,
    mut hands: Query<(&InHand, &mut Transform, &mut Visibility), Without<Knife>>,
    mut knife: Query<(&mut Transform, &mut Visibility), With<Knife>>,
) {
    let dt = time.delta_secs();
    for shot in fired.read().filter(|f| f.gun != Gun::Car) {
        let strong = if shot.gun == Gun::Rifle { 1.0 } else { 0.35 };
        *kick = (*kick + strong).min(1.2);
        shake.0 = shake.0.max(strong * 0.2);
    }
    *kick *= (-11.0 * dt).exp();
    if slashes.read().count() > 0 {
        *swing = 1.0;
    }
    *swing = (*swing - dt * 3.2).max(0.0);
    let Ok(eyes) = eyes.single() else { return };
    let life = me.single().ok().flatten();
    let on_foot = (seat.0.is_none() || seat.rides_along()) && life.is_some();
    for (gun, mut at, mut visible) in &mut hands {
        let zoom = eyes.zoom();
        let held = gun.0 == arms.held;
        // Nothing but the scope once looking through it.
        let scoped = gun.0 == Gun::Rifle && zoom > 0.7;
        visible.set_if_neq(if on_foot && held && !scoped {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        let hip = Vec3::new(0.2, -0.2, -0.42);
        let aimed = Vec3::new(0.0, -0.127, -0.36);
        let reload = if arms.reloading > 0.0 {
            (arms.reloading / arms.held.reload() * std::f32::consts::PI).sin()
        } else {
            (arms.wait * 0.5).min(0.15) * f32::from(arms.held == Gun::Auto)
        };
        let bob = eyes.stride().sin() * 0.008 * (1.0 - zoom);
        at.translation = hip.lerp(aimed, zoom)
            + Vec3::new(bob, bob.abs() - 0.16 * reload - 0.1 * *swing, 0.05 * *kick);
        at.rotation = Quat::from_rotation_x(0.07 * *kick - 0.7 * reload)
            * Quat::from_rotation_z(0.4 * reload);
    }
    for (mut at, mut visible) in &mut knife {
        visible.set_if_neq(if on_foot && *swing > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        let t = 1.0 - *swing;
        at.translation = Vec3::new(-0.35 + 0.6 * t, -0.18 + 0.1 * (t * 3.0).sin(), -0.55);
        at.rotation = Quat::from_rotation_y(0.9 - 1.8 * t);
    }
}

/// Where somebody lies who is down, given their eyes.
pub fn lying(eyes: Vec3, yaw: f32) -> Transform {
    let turn = Quat::from_rotation_y(yaw);
    Transform::from_translation(eyes - Vec3::Y * 0.2 + turn * Vec3::Z * EYE_HEIGHT)
        .with_rotation(turn * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
}
