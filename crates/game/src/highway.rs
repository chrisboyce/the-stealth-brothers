//! The endless land as seen. It is made in tiles, ahead of the player and in
//! the background, coarser far away, and taken away behind.

use crate::detail::{Detail, Eye};
use crate::model::{self, Part, Stuff};
use crate::surface::Paint;
use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
use std::sync::{Arc, LazyLock};
use tsb_net::Origin;
use tsb_sim::course::{self, Plant, random};
use tsb_sim::land::{self, CELL, PropKind, RoadKind, Strip, TILE, World};
use tsb_sim::{Land, fleet::CarSystems};

/// How far the pieces of 4, 8 and 16 metres reach. The fog hides the rest.
const REACH: [f32; 3] = [170.0, 340.0, 600.0];
/// A tile keeps its pieces until it is this much further than it should be.
const SLACK: f32 = 24.0;
/// Handing a mesh to the GPU takes time, so not many in one frame.
const A_FRAME: usize = 2;
/// The same while there is nothing to see yet.
const AT_ONCE: usize = 200;

pub fn plugin(app: &mut App) {
    app.init_resource::<Drawn>()
        .add_systems(Startup, load)
        .add_systems(Update, (draw_land.after(CarSystems), tend_gardens).chain());
}

/// What a tile is made of.
struct Pieces {
    ground: Option<Mesh>,
    /// Signs, poles and jumps.
    things: Option<Mesh>,
    /// All its plants, for as long as nobody is close.
    plants: Option<Mesh>,
    /// The same one by one.
    each: Vec<(Plant, Transform)>,
}

#[derive(Default)]
struct Tile {
    /// How coarse it is: a place in [`REACH`].
    shown: Option<(usize, Entity)>,
    making: Option<(usize, Task<Pieces>)>,
}

/// On a tile that is drawn: its plants, as one mesh, or one by one while
/// somebody is close to some of them.
#[derive(Component)]
struct Garden {
    all: Option<Entity>,
    each: Vec<(Plant, Transform)>,
    apart: Vec<Entity>,
    shadows: bool,
}

/// Plants one by one, to have the close ones fine.
#[derive(Resource)]
struct Plants([Detail; 3]);

fn load(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    let both = [model::pine, model::rock, model::bush].map(|build| Detail::new(&mut meshes, build));
    commands.insert_resource(Plants(both));
}

/// Takes a tile's plants apart when somebody is close or looks at it through a
/// scope, and puts them together again. Nothing is built for it, so it can
/// happen at full speed.
fn tend_gardens(
    mut commands: Commands,
    plants: Res<Plants>,
    paint: Res<Paint>,
    cameras: Query<(&GlobalTransform, &Projection), With<Camera3d>>,
    mut gardens: Query<(Entity, &GlobalTransform, &mut Garden)>,
    mut visible: Query<&mut Visibility>,
) {
    let Ok((at, projection)) = cameras.single() else {
        return;
    };
    let eye = Eye::new(at, projection);
    for (tile, place, mut garden) in &mut gardens {
        let garden = &mut *garden;
        let Some(all) = garden.all else { continue };
        let was = !garden.apart.is_empty();
        let is = garden
            .each
            .iter()
            .any(|(_, at)| eye.is_close(place.transform_point(at.translation), 3.0, was));
        if is == was {
            continue;
        }
        if let Ok(mut visible) = visible.get_mut(all) {
            *visible = if is {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
        }
        for entity in std::mem::take(&mut garden.apart) {
            commands.entity(entity).despawn();
        }
        if is {
            let paint = MeshMaterial3d(paint.0.clone());
            for (plant, at) in &garden.each {
                let look = &plants.0[*plant as usize];
                let mut entity = commands.spawn((look.mesh(), paint.clone(), *at, ChildOf(tile)));
                if !garden.shadows || *plant == Plant::Bush {
                    entity.insert(NotShadowCaster);
                }
                let entity = entity.id();
                garden.apart.push(entity);
            }
        }
    }
}

#[derive(Resource, Default)]
struct Drawn {
    tiles: HashMap<IVec2, Tile>,
    /// The map they are from.
    seed: Option<u32>,
}

fn distance(tile: IVec2, along: f64, z: f32) -> f32 {
    let x = (along - f64::from(tile.x) * f64::from(TILE)) as f32;
    let at = Vec2::new(x, z - tile.y as f32 * TILE);
    land::distance(Rect::new(0.0, 0.0, TILE, TILE), at)
}

fn draw_land(
    mut commands: Commands,
    land: Res<Land>,
    origin: Res<Origin>,
    paint: Res<Paint>,
    camera: Query<&Transform, With<Camera3d>>,
    mut drawn: ResMut<Drawn>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let Ok(camera) = camera.single() else { return };
    if drawn.seed.replace(land.seed) != Some(land.seed) {
        for (_, tile) in drawn.tiles.drain() {
            if let Some((_, entity)) = tile.shown {
                commands.entity(entity).despawn();
            }
        }
    }
    let at = camera.translation;
    if course::is_here(at) && drawn.tiles.is_empty() {
        return;
    }
    let (along, z) = (origin.along(at.x), at.z);
    drawn.tiles.retain(|tile, state| {
        let keep = distance(*tile, along, z) < REACH[2] + SLACK;
        if let (false, Some((_, entity))) = (keep, state.shown) {
            commands.entity(entity).despawn();
        }
        keep
    });

    // Ask for what is missing, the closest first.
    let middle = land::tile_at(along, z);
    let reach = (REACH[2] / TILE).ceil() as i32;
    let around = (-reach..=reach).flat_map(|i| (-reach..=reach).map(move |j| IVec2::new(i, j)));
    let mut missing = Vec::new();
    for tile in around.map(|d| middle + d) {
        let far = distance(tile, along, z);
        let Some(level) = REACH.iter().position(|r| far < *r) else {
            continue;
        };
        let state = drawn.tiles.entry(tile).or_default();
        let has = state.making.as_ref().map(|m| m.0);
        let has = has.or(state.shown.map(|s| s.0));
        let good = has.is_some_and(|has| level >= has && far < REACH[has] + SLACK || level == has);
        if !good {
            missing.push((far, level, tile));
        }
    }
    missing.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, level, tile) in missing {
        let land = land.0.clone();
        let work = async move { make(&land, tile, level) };
        let task = AsyncComputeTaskPool::get().spawn(work);
        drawn.tiles.entry(tile).or_default().making = Some((level, task));
    }

    // Show what is ready. Without ground under the player, wait for it.
    let here = drawn.tiles.get(&middle);
    let blind = here.is_some_and(|t| t.shown.is_none());
    let mut room = if blind { AT_ONCE } else { A_FRAME };
    let mut waiting: Vec<(f32, IVec2)> = drawn
        .tiles
        .iter()
        .filter(|t| t.1.making.is_some())
        .map(|t| (distance(*t.0, along, z), *t.0))
        .collect();
    waiting.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (far, tile) in waiting {
        if room == 0 {
            break;
        }
        let state = drawn.tiles.entry(tile).or_default();
        let Some((level, task)) = &mut state.making else {
            continue;
        };
        let level = *level;
        let done = if blind && far < REACH[0] {
            Some(block_on(task))
        } else {
            block_on(future::poll_once(task))
        };
        let Some(pieces) = done else {
            continue;
        };
        room -= 1;
        state.making = None;
        if let Some((_, old)) = state.shown.take() {
            commands.entity(old).despawn();
        }
        let x = origin.local(f64::from(tile.x) * f64::from(TILE));
        let paint = MeshMaterial3d(paint.0.clone());
        let entity = commands
            .spawn((
                Transform::from_xyz(x, 0.0, tile.y as f32 * TILE),
                Visibility::default(),
            ))
            .id();
        let mut part = |mesh: Option<Mesh>, shadow: bool| {
            let mesh = Mesh3d(meshes.add(mesh?));
            let mut part = commands.spawn((mesh, paint.clone(), ChildOf(entity)));
            if !shadow {
                part.insert(NotShadowCaster);
            }
            Some(part.id())
        };
        part(pieces.ground, false);
        part(pieces.things, level == 0);
        let all = part(pieces.plants, level == 0);
        commands.entity(entity).insert(Garden {
            all,
            each: pieces.each,
            apart: Vec::new(),
            shadows: level == 0,
        });
        state.shown = Some((level, entity));
    }
}

/// Models and colours that are used many times.
struct Stock {
    plants: [Part; 3],
    sand: [Color; 3],
    slope: [Color; 3],
    cliff: [Color; 3],
    verge: [Color; 3],
    highway: [Color; 3],
    frontage: [Color; 3],
    dirt: [Color; 3],
    white: Color,
    yellow: Color,
}

static STOCK: LazyLock<Stock> = LazyLock::new(|| {
    let three = |c: [&str; 3]| c.map(model::paint);
    Stock {
        plants: [model::pine(false), model::rock(false), model::bush(false)],
        sand: three(["d6bf8f", "d0b988", "dbc596"]),
        slope: three(["b99a68", "b19262", "bfa170"]),
        cliff: three(["a9744f", "a06c49", "b17c56"]),
        verge: three(["c9b183", "c3ab7d", "ceb689"]),
        highway: three(["55565a", "525357", "58595d"]),
        frontage: three(["6b6a68", "676664", "706f6c"]),
        dirt: three(["a98a5c", "a28356", "b09163"]),
        white: model::paint("e6e2d6"),
        yellow: model::paint("e0b64a"),
    }
});

/// The colour of the ground at a corner.
fn sand(at: Vec3, up: f32, off_road: f32) -> Color {
    let stock = &*STOCK;
    let of = |colours| model::shade(at.xz(), colours);
    let ease = |from: f32, to: f32, x: f32| ((x - from) / (to - from)).clamp(0.0, 1.0);
    let flat = of(&stock.verge).mix(&of(&stock.sand), ease(3.0, 7.0, off_road));
    let slope = of(&stock.slope).mix(&flat, ease(0.84, 0.91, up));
    of(&stock.cliff).mix(&slope, ease(0.56, 0.68, up))
}

fn make(land: &Arc<World>, tile: IVec2, level: usize) -> Pieces {
    let stock = &*STOCK;
    // The depot's edge does not lie on the corners of bigger pieces.
    let coarse = if land.meets_depot(tile) {
        1
    } else {
        1 << level
    };
    let mut ground = Part::new(false);
    let corner = tile.as_vec2() * TILE;
    // The shades must be the same on both sides of an edge.
    let on_map = Vec3::new(corner.x % 8192.0, 0.0, corner.y);
    let faces = land.ground(tile, coarse);
    for face in &faces {
        let colours = std::array::from_fn(|i| {
            sand(
                on_map + face.corners[i].with_y(0.0),
                face.normals[i].y,
                face.off_road[i],
            )
        });
        ground.land(Stuff::Ground, colours, face.corners, face.normals);
    }
    skirts(&mut ground, &faces, coarse as f32 * CELL * 0.5);
    for strip in land.strips(tile, coarse) {
        draw_strip(&mut ground, &strip, level);
    }

    let mut plants = Part::new(false);
    let mut each = land.plants(tile);
    for (plant, at) in &each {
        let part = match plant {
            Plant::Pine => &stock.plants[0],
            Plant::Rock => &stock.plants[1],
            // Too small to see from far away.
            Plant::Bush if level == 2 => continue,
            Plant::Bush => &stock.plants[2],
        };
        plants.add(part, *at);
    }
    // Too far away to come close before the tile is made again.
    if level > 1 {
        each.clear();
    }

    // Few enough to be fine wherever there are shadows.
    let mut things = Part::new(level == 0);
    for jump in land.jumps(tile) {
        things.add(&model::dirt_bank(&jump), jump.at);
    }
    for (kind, at) in land.props(tile) {
        let mut prop = Part::new(level == 0);
        draw_prop(&mut prop, kind, at);
        things.add(&prop, at);
    }
    let [ground, things, plants] =
        [ground, things, plants].map(|p| (!p.is_empty()).then(|| p.build()));
    Pieces {
        ground,
        things,
        plants,
        each,
    }
}

/// Walls down from the edges, so that nobody looks through the gap between
/// tiles of different coarseness.
fn skirts(p: &mut Part, faces: &[land::Face], deep: f32) {
    let stock = &*STOCK;
    let on_edge = |v: f32| v == 0.0 || v == TILE;
    for face in faces {
        for i in 0..3 {
            let (a, b) = (face.corners[i], face.corners[(i + 1) % 3]);
            let edge = (a.x == b.x && on_edge(a.x)) || (a.z == b.z && on_edge(a.z));
            if edge {
                let down = Vec3::NEG_Y * deep;
                p.flat(Stuff::Ground, stock.sand[0], [b, a, a + down]);
                p.flat(Stuff::Ground, stock.sand[0], [b, a + down, b + down]);
            }
        }
    }
}

fn draw_strip(p: &mut Part, strip: &Strip, level: usize) {
    let stock = &*STOCK;
    let colours = match strip.kind {
        RoadKind::Highway | RoadKind::Half | RoadKind::Loop => &stock.highway,
        RoadKind::Frontage => &stock.frontage,
        RoadKind::Dirt => &stock.dirt,
    };
    let colour = colours[(random(strip.n, 3, 72) * 3.0) as usize % 3];
    let stuff = match strip.kind {
        RoadKind::Dirt => Stuff::Ground,
        _ => Stuff::Road,
    };
    let ([a, b, c], [d, e, f]) = (strip.from, strip.to);
    for corners in [[a, b, e], [a, e, d], [b, c, f], [b, f, e]] {
        p.flat(stuff, colour, corners);
    }
    if level > 1 || strip.kind == RoadKind::Dirt {
        return;
    }
    // Lines, from this share of the way across to that one.
    let half = strip.kind.half_width();
    let mut line = |colour: Color, from: f32, to: f32, start: f32, end: f32| {
        let across = |ends: [Vec3; 3], metres: f32| {
            let share = metres / half;
            let side = if share < 0.0 { ends[0] } else { ends[2] };
            ends[1].lerp(side, share.abs()) + Vec3::Y * 0.015
        };
        let along =
            |metres: f32, t: f32| across(strip.from, metres).lerp(across(strip.to, metres), t);
        let [a, b] = [from, to].map(|m| along(m, start));
        let [d, e] = [from, to].map(|m| along(m, end));
        p.flat(Stuff::Road, colour, [a, b, e]);
        p.flat(Stuff::Road, colour, [a, e, d]);
    };
    if strip.kind != RoadKind::Half && strip.n % 3 == 0 {
        line(stock.yellow, -0.09, 0.09, 0.0, 0.8);
    }
    if level == 0 && strip.kind != RoadKind::Frontage {
        let out = half - 0.45;
        line(stock.white, -out - 0.07, -out + 0.07, 0.0, 1.0);
        line(stock.white, out - 0.07, out + 0.07, 0.0, 1.0);
    }
}

/// Around its own foot. Its place only makes it differ from others.
fn draw_prop(p: &mut Part, kind: PropKind, at: Transform) {
    const WOOD: &str = "7a5b3c";
    const DARK: &str = "3a3d3c";
    const RED: &str = "bf4330";
    const WHITE: &str = "e9e4d6";
    let board = |i: usize| {
        let (size, middle) = kind.solids()[i];
        (size, Transform::from_translation(middle))
    };
    match kind {
        PropKind::Pole => {
            let (size, middle) = board(0);
            p.block(WOOD, size, middle);
            let arm = Transform::from_xyz(0.0, 8.3, 0.0);
            p.block(WOOD, Vec3::new(2.4, 0.16, 0.16), arm);
        }
        PropKind::Billboard => {
            for i in 0..2 {
                let (size, middle) = board(i);
                p.block(DARK, size, middle);
            }
            let (size, middle) = board(2);
            p.block(WHITE, size, middle);
            // Any picture will do, as long as it is bright.
            let r = |salt| random(at.translation.x as i32, at.translation.z as i32, salt);
            let colours = ["d0603a", "3f7f94", "e3b23c", "6c8a4b", "8a4f6d"];
            let colour = |n: f32| colours[(n * 5.0) as usize % 5];
            let face = middle * Transform::from_xyz(0.0, 0.0, size.z / 2.0);
            let sheet = Vec3::new(size.x - 0.5, size.y - 0.5, 0.06);
            p.block(colour(r(1)), sheet, face);
            let wide = 1.6 + 2.5 * r(2);
            let spot = face * Transform::from_xyz((r(3) - 0.5) * 3.0, 0.2, 0.05);
            p.block(colour(r(4) * 0.99), Vec3::new(wide, 1.7, 0.06), spot);
            let text = face * Transform::from_xyz(0.0, -1.15, 0.06);
            p.block(WHITE, Vec3::new(6.0, 0.35, 0.05), text);
        }
        PropKind::Sign { right } => {
            for i in 0..2 {
                let (size, middle) = board(i);
                p.block(DARK, size, middle);
            }
            let (size, middle) = board(2);
            p.block(WHITE, size, middle);
            let face = middle * Transform::from_xyz(0.0, 0.0, size.z / 2.0);
            p.block(RED, size.with_z(0.05) - Vec3::new(0.24, 0.24, 0.0), face);
            // A fuel tank, and an arrow to the side where the depot is.
            let world = if right { Vec3::Z } else { Vec3::NEG_Z };
            let side = (at.rotation.inverse() * world).x.signum();
            let tank = face * Transform::from_xyz(-side * 1.2, 0.0, 0.05);
            p.block(WHITE, Vec3::new(0.8, 0.95, 0.05), tank);
            p.block(RED, Vec3::new(0.84, 0.18, 0.08), tank);
            let shaft = face * Transform::from_xyz(side * 0.35, 0.0, 0.05);
            p.block(WHITE, Vec3::new(1.4, 0.2, 0.05), shaft);
            for s in [-1.0, 1.0] {
                let turn = Quat::from_rotation_z(-s * side * 0.75);
                let barb =
                    face * Transform::from_xyz(side * 0.82, s * 0.24, 0.05).with_rotation(turn);
                p.block(WHITE, Vec3::new(0.8, 0.2, 0.05), barb);
            }
        }
    }
}
