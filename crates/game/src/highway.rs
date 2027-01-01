//! The endless land as seen. It is made in tiles, ahead of the player and in
//! the background, coarser far away, and taken away behind.

use crate::depot::{Bare, DepotFace};
use crate::detail::{Detail, Eye};
use crate::fade::{Fade, FadeAll};
use crate::farm::barn_mark;
use crate::model::{self, Part, Stuff};
use crate::scenery;
use crate::smash::Smashed;
use crate::surface::Paint;
use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
use std::sync::{Arc, LazyLock};
use tsb_net::Origin;
use tsb_sim::biome::{BIOMES, Biome, Blend};
use tsb_sim::course::{self, Plant, random};
use tsb_sim::land::{self, CELL, Field, Look, LooseKind, PropKind, RoadKind, Strip, TILE, World};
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
        .add_systems(
            Update,
            (draw_land.after(CarSystems), tend_gardens, turn).chain(),
        );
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
    /// Too small to throw shadows, and only close by.
    grass: Option<Mesh>,
    /// Fields: as one mesh further off, and by squares close by.
    field: Option<Mesh>,
    crops: Vec<(Field, Transform)>,
    moving: Vec<(Moving, Transform)>,
    loose: Vec<(LooseKind, Transform)>,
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

/// Something beside the road that never stands still.
#[derive(Component, Clone, Copy, Debug)]
enum Moving {
    /// The sails of a turbine.
    Rotor,
    /// A boat, with what its place on the waves starts from.
    Boat(f32),
}

/// Models that are drawn one by one.
#[derive(Resource)]
struct Models {
    /// To have the close ones fine.
    plants: [Detail; Plant::ALL.len()],
    rotor: Detail,
    boat: Detail,
}

pub const CROPS: [Field; 3] = [Field::Wheat, Field::Corn, Field::Sunflowers];

fn load(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    let mut detail = |build: &dyn Fn(bool) -> Part| Detail::new(&mut meshes, build);
    commands.insert_resource(Models {
        plants: Plant::ALL.map(|kind| detail(&|fine| scenery::plant(kind, fine))),
        rotor: detail(&scenery::rotor),
        boat: detail(&scenery::boat),
    });
}

fn turn(time: Res<Time>, mut things: Query<(&Moving, &mut Transform)>) {
    let now = time.elapsed_secs_wrapped();
    for (thing, mut at) in &mut things {
        match thing {
            Moving::Rotor => at.rotate_local_z(0.9 * time.delta_secs()),
            Moving::Boat(start) => {
                let (yaw, ..) = at.rotation.to_euler(EulerRot::YXZ);
                let wave = |speed: f32, by: f32| (now * speed + start).sin() * by;
                at.translation.y = land::WATER + wave(0.9, 0.18);
                at.rotation =
                    Quat::from_euler(EulerRot::YXZ, yaw, wave(0.6, 0.035), wave(0.8, 0.05));
            }
        }
    }
}

/// Takes a tile's plants apart when somebody is close or looks at it through a
/// scope, and puts them together again. Nothing is built for it, so it can
/// happen at full speed.
fn tend_gardens(
    mut commands: Commands,
    models: Res<Models>,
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
            .any(|(_, at)| eye.is_close(place.transform_point(at.translation), 8.0, was));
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
            let paint = MeshMaterial3d(paint.plain.clone());
            for (plant, at) in &garden.each {
                let look = &models.plants[*plant as usize];
                let mut entity =
                    commands.spawn((look.mesh_in_place(), paint.clone(), *at, ChildOf(tile)));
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
    models: Res<Models>,
    mut smashed: ResMut<Smashed>,
    camera: Query<&Transform, With<Camera3d>>,
    mut drawn: ResMut<Drawn>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let Ok(camera) = camera.single() else { return };
    if drawn.seed.replace(land.seed) != Some(land.seed) {
        smashed.forget();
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
        let old = state.shown.take().map(|s| s.1);
        if let Some(old) = old {
            commands.entity(old).insert(FadeAll(Fade::OUT));
        }
        let x = origin.local(f64::from(tile.x) * f64::from(TILE));
        let paint = MeshMaterial3d(paint.plain.clone());
        let entity = commands
            .spawn((
                Transform::from_xyz(x, 0.0, tile.y as f32 * TILE),
                Visibility::default(),
            ))
            .id();
        if old.is_some() {
            commands.entity(entity).insert(FadeAll(Fade::IN));
        }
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
        part(pieces.grass, false);
        part(pieces.field, false);
        let all = part(pieces.plants, level == 0);
        for (field, at) in pieces.crops {
            smashed.plant(&mut commands, &paint, entity, tile, field, at);
        }
        for (i, (kind, at)) in pieces.loose.into_iter().enumerate() {
            smashed.stand(&mut commands, &paint, entity, (tile, i), kind, at);
        }
        for (thing, at) in pieces.moving {
            let look = match thing {
                Moving::Rotor => &models.rotor,
                Moving::Boat(_) => &models.boat,
            };
            commands.spawn((look.mesh(), paint.clone(), at, thing, ChildOf(entity)));
        }
        commands.entity(entity).insert(Garden {
            all,
            each: pieces.each,
            apart: Vec::new(),
            shadows: level == 0,
        });
        state.shown = Some((level, entity));
    }
}

/// The colours of a biome's ground, each in three shades.
struct Tone {
    flat: [Color; 3],
    slope: [Color; 3],
    cliff: [Color; 3],
    /// Beside a road.
    verge: [Color; 3],
    dirt: [Color; 3],
    /// The ground is steep below this, and rock below that.
    steep: (f32, f32),
    grass: Color,
}

/// Models and colours that are used many times.
struct Stock {
    plants: [Part; Plant::ALL.len()],
    far_plants: [Part; Plant::ALL.len()],
    /// In the order of [`CROPS`].
    rows: [Part; 3],
    tones: [Tone; BIOMES.len()],
    /// In the order of the kinds.
    fields: [[Color; 3]; 5],
    beach: [Color; 3],
    snow: [Color; 3],
    /// On the depot's yard, by biome.
    gravel: [[Color; 3]; BIOMES.len()],
    highway: [Color; 3],
    frontage: [Color; 3],
    white: Color,
    yellow: Color,
}

static STOCK: LazyLock<Stock> = LazyLock::new(|| {
    let three = |c: [&str; 3]| c.map(model::paint);
    let tone = |biome: Biome| match biome {
        Biome::Desert => Tone {
            flat: three(["d6bf8f", "d0b988", "dbc596"]),
            slope: three(["b99a68", "b19262", "bfa170"]),
            cliff: three(["a9744f", "a06c49", "b17c56"]),
            verge: three(["c9b183", "c3ab7d", "ceb689"]),
            dirt: three(["a98a5c", "a28356", "b09163"]),
            steep: (0.91, 0.68),
            grass: model::paint("b0a05c"),
        },
        Biome::Farm => Tone {
            flat: three(["7f9a48", "76913f", "8aa350"]),
            slope: three(["7d9148", "748740", "87994f"]),
            cliff: three(["93845c", "84764f", "9c8d65"]),
            verge: three(["9c9a5a", "949253", "a5a262"]),
            dirt: three(["a98d5c", "a18555", "b19564"]),
            steep: (0.86, 0.62),
            grass: model::paint("8ea851"),
        },
        Biome::Mountain => Tone {
            flat: three(["66783f", "5d6f3a", "728247"]),
            slope: three(["6a7044", "62683e", "74794c"]),
            cliff: three(["8a8474", "797365", "938d7d"]),
            verge: three(["7f7d4c", "777546", "888654"]),
            dirt: three(["8d7750", "856f49", "967f58"]),
            steep: (0.82, 0.66),
            grass: model::paint("6f8544"),
        },
        Biome::Coast => Tone {
            flat: three(["8a9a52", "7e8f4b", "96a45b"]),
            slope: three(["9c9c62", "93935a", "a6a56b"]),
            cliff: three(["cfc3a4", "beb08f", "d6cbad"]),
            verge: three(["bfb581", "b8ad79", "c7bd8a"]),
            dirt: three(["cdb98a", "c5b182", "d4c193"]),
            steep: (0.86, 0.66),
            grass: model::paint("a3a95c"),
        },
    };
    Stock {
        plants: Plant::ALL.map(|kind| scenery::plant(kind, false)),
        far_plants: Plant::ALL.map(scenery::far_plant),
        rows: CROPS.map(|field| scenery::rows(field, land::PATCH, 3, land::PATCH / 2.0)),
        tones: BIOMES.map(tone),
        fields: [
            three(["bd9a40", "b5923a", "c5a248"]),
            three(["547533", "4d6e2e", "5c7d3a"]),
            three(["738535", "6b7d30", "7b8d3c"]),
            three(["75563a", "6a4d33", "7d5e41"]),
            three(["86a650", "7f9e4a", "8fae58"]),
        ],
        beach: three(["e2cf9f", "dbc796", "e8d6a8"]),
        snow: three(["e8edec", "e0e6e6", "eff3f2"]),
        gravel: [
            three(["cbbd9c", "c6b796", "d0c2a2"]),
            three(["b8ad92", "b2a78c", "beb398"]),
            three(["a09a8a", "9a9484", "a6a090"]),
            three(["d6caa9", "d1c4a3", "dbcfaf"]),
        ],
        highway: three(["55565a", "525357", "58595d"]),
        frontage: three(["6b6a68", "676664", "706f6c"]),
        white: model::paint("e6e2d6"),
        yellow: model::paint("e0b64a"),
    }
});

fn ease(from: f32, to: f32, x: f32) -> f32 {
    ((x - from) / (to - from)).clamp(0.0, 1.0)
}

/// The colour of the ground at a corner. `up` is 1 where it is level.
fn ground_colour(at: Vec3, up: f32, look: &Look) -> Color {
    let stock = &*STOCK;
    let of = |colours| model::shade(at.xz(), colours);
    let tone = |biome: Biome| {
        let tone = &stock.tones[biome as usize];
        let mut flat = of(&tone.flat);
        if biome == Biome::Coast {
            flat = of(&stock.beach).mix(&flat, ease(1.5, 4.5, look.height - land::WATER));
        }
        let flat = of(&tone.verge).mix(&flat, ease(3.0, 7.0, look.off_road));
        let (steep, rock) = tone.steep;
        let slope = of(&tone.slope).mix(&flat, ease(steep - 0.07, steep, up));
        let mut colour = of(&tone.cliff).mix(&slope, ease(rock - 0.12, rock, up));
        if biome == Biome::Mountain {
            // Snow stays on the peaks, but not on walls of rock.
            let high = ease(56.0, 70.0, look.height + 14.0 * (up - 0.8));
            colour = colour.mix(&of(&stock.snow), high * ease(0.45, 0.6, up));
        }
        colour
    };
    let mix = &look.mix;
    let mut colour = match mix.t {
        0.0 => tone(mix.from),
        1.0 => tone(mix.to),
        t => tone(mix.from).mix(&tone(mix.to), t),
    };
    if let Some(field) = look.field {
        let there = ease(4.0, 8.0, look.off_road) * ease(0.8, 0.9, up);
        // None on a base's land.
        let there = there * ease(2.0, 18.0, look.base);
        colour = colour.mix(&of(&stock.fields[field as usize]), there);
    }
    let worn = 0.85 * (1.0 - ease(-1.0, 7.0, look.worn));
    if worn > 0.0 {
        let gravel = |b: Biome| of(&stock.gravel[b as usize]);
        colour = colour.mix(&gravel(mix.from).mix(&gravel(mix.to), mix.t), worn);
    }
    colour
}

/// The ground of the depot in section `k`: its own shape, in the colours of
/// the land around it. For the site's transform.
pub fn depot_ground(land: &World, k: i32, shape: &[DepotFace]) -> Part {
    let stock = &*STOCK;
    let mut p = Part::new(false);
    for face in shape {
        let corners = face.corners;
        let looks = corners.map(|c| land.look_at_depot(k, Vec2::new(c.x, -c.z)));
        let colour = |i: usize| {
            let (on_map, look) = &looks[i];
            // Of the place on the map, like the land around it.
            let place = Vec3::new(on_map.x, 0.0, on_map.y);
            let of = |three: &[Color; 3]| model::shade(*on_map, three);
            let by_biome = |of: &dyn Fn(Biome) -> Color| {
                let mix = &look.mix;
                of(mix.from).mix(&of(mix.to), mix.t)
            };
            let dirt = || by_biome(&|b| of(&stock.tones[b as usize].dirt));
            let gravel = || by_biome(&|b| of(&stock.gravel[b as usize]));
            match face.kind {
                Bare::Road => of(&stock.highway),
                Bare::Gully => dirt().darker(0.03),
                Bare::Yard => gravel(),
                Bare::Drive => dirt().mix(&gravel(), 0.4),
                Bare::No => {
                    let wild = ground_colour(place, face.normals[i].y, look);
                    wild.mix(&dirt().mix(&gravel(), 0.3), 0.8 * face.trampled[i])
                }
            }
        };
        let colours = std::array::from_fn(colour);
        let stuff = match face.kind {
            Bare::Road => Stuff::Road,
            Bare::No if face.trampled[0] < 0.5 => ground_stuff(face.normals[0].y, &looks[0].1),
            _ => Stuff::Ground,
        };
        p.land(stuff, colours, corners, face.normals);
    }
    p
}

/// What the ground is made of there.
fn ground_stuff(up: f32, look: &Look) -> Stuff {
    let ploughed = look.field == Some(Field::Ploughed);
    let beach = look.mix.most() == Biome::Coast && look.height < land::WATER + 3.0;
    let green = look.mix.most() != Biome::Desert && look.off_road > 4.0 && look.worn > 3.0;
    if green && up > 0.66 && !ploughed && !beach {
        Stuff::Turf
    } else {
        Stuff::Ground
    }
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
        let up = face.normals.map(|n| n.y);
        let colours: [Color; 3] = std::array::from_fn(|i| {
            let at = on_map + face.corners[i].with_y(0.0);
            ground_colour(at, up[i], &face.looks[i])
        });
        let stuff = ground_stuff(up[0], &face.looks[0]);
        ground.land(stuff, colours, face.corners, face.normals);
    }
    skirts(&mut ground, &faces, coarse as f32 * CELL * 0.5);
    let start = f64::from(tile.x) * f64::from(TILE);
    for strip in land.strips(tile, coarse) {
        let mix = land.mix(start + f64::from(strip.from[1].x));
        draw_strip(&mut ground, &strip, &mix, level);
    }
    for corners in land.water(tile) {
        let deep = corners.map(|c| LinearRgba::rgb(c.1, 0.0, 0.0).into());
        ground.land(Stuff::Water, deep, corners.map(|c| c.0), [Vec3::Y; 3]);
    }

    let mut plants = Part::new(false);
    let mut each = land.plants(tile);
    for (plant, at) in &each {
        // Too small to see from far away.
        if *plant == Plant::Bush && level == 2 {
            continue;
        }
        let from = if level == 0 {
            &stock.plants
        } else {
            &stock.far_plants
        };
        plants.add(&from[*plant as usize], *at);
    }
    // Too far away to come close before the tile is made again.
    if level > 1 {
        each.clear();
    }
    let mut grass = Part::new(false);
    if level == 0 {
        for (mix, at) in land.grass(tile) {
            let [from, to] = [mix.from, mix.to].map(|b| stock.tones[b as usize].grass);
            grass.add(&scenery::tuft(from.mix(&to, mix.t)), at);
        }
    }
    let mut crops = if level < 2 {
        land.crops(tile)
    } else {
        Vec::new()
    };
    let mut field = Part::new(false);
    if level == 1 {
        for (kind, at) in crops.drain(..) {
            if let Some(i) = CROPS.iter().position(|f| *f == kind) {
                field.add(&stock.rows[i], at);
            }
        }
    }

    // Few enough to be fine wherever there are shadows.
    let mut things = Part::new(level == 0);
    let mut moving = Vec::new();
    for jump in land.jumps(tile) {
        things.add(&model::dirt_bank(&jump), jump.at);
    }
    for (kind, at) in land.props(tile) {
        match kind {
            PropKind::Turbine => moving.push((
                Moving::Rotor,
                at * Transform::from_translation(scenery::ROTOR),
            )),
            PropKind::Boat => moving.push((Moving::Boat(at.translation.x), at)),
            _ => {}
        }
        let prop = scenery::landmark(kind, level == 0).unwrap_or_else(|| {
            let mut prop = Part::new(level == 0);
            draw_prop(&mut prop, kind, at);
            prop
        });
        things.add(&prop, at);
    }
    let [ground, things, plants, grass, field] =
        [ground, things, plants, grass, field].map(|p| (!p.is_empty()).then(|| p.build()));
    Pieces {
        ground,
        things,
        plants,
        each,
        grass,
        field,
        crops,
        moving,
        // Nobody drives through what is far away.
        loose: if level < 2 {
            land.loose(tile)
        } else {
            Vec::new()
        },
    }
}

/// Walls down from the edges, so that nobody looks through the gap between
/// tiles of different coarseness.
fn skirts(p: &mut Part, faces: &[land::Face], deep: f32) {
    let on_edge = |v: f32| v == 0.0 || v == TILE;
    for face in faces {
        for i in 0..3 {
            let (a, b) = (face.corners[i], face.corners[(i + 1) % 3]);
            let colour = ground_colour(a, face.normals[i].y, &face.looks[i]);
            let edge = (a.x == b.x && on_edge(a.x)) || (a.z == b.z && on_edge(a.z));
            if edge {
                let down = Vec3::NEG_Y * deep;
                p.flat(Stuff::Ground, colour, [b, a, a + down]);
                p.flat(Stuff::Ground, colour, [b, a + down, b + down]);
            }
        }
    }
}

fn draw_strip(p: &mut Part, strip: &Strip, mix: &Blend, level: usize) {
    let stock = &*STOCK;
    let shade = (random(strip.n, 3, 72) * 3.0) as usize % 3;
    let colour = match strip.kind {
        RoadKind::Highway | RoadKind::Half | RoadKind::Loop => stock.highway[shade],
        RoadKind::Frontage => stock.frontage[shade],
        RoadKind::Dirt => {
            let of = |b: Biome| stock.tones[b as usize].dirt[shade];
            of(mix.from).mix(&of(mix.to), mix.t)
        }
    };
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
        PropKind::Sign { right, farm } => {
            for i in 0..2 {
                let (size, middle) = board(i);
                p.block(DARK, size, middle);
            }
            let (size, middle) = board(2);
            p.block(WHITE, size, middle);
            let face = middle * Transform::from_xyz(0.0, 0.0, size.z / 2.0);
            p.block(RED, size.with_z(0.05) - Vec3::new(0.24, 0.24, 0.0), face);
            // A fuel tank or a barn, and an arrow to the side where that is.
            let world = if right { Vec3::Z } else { Vec3::NEG_Z };
            let side = (at.rotation.inverse() * world).x.signum();
            let tank = face * Transform::from_xyz(-side * 1.2, 0.0, 0.05);
            if farm {
                p.block(WHITE, Vec3::new(1.0, 1.15, 0.05), tank);
                barn_mark(p, tank * Transform::from_xyz(0.0, -0.05, 0.03));
            } else {
                p.block(WHITE, Vec3::new(0.8, 0.95, 0.05), tank);
                p.block(RED, Vec3::new(0.84, 0.18, 0.08), tank);
            }
            let shaft = face * Transform::from_xyz(side * 0.35, 0.0, 0.05);
            p.block(WHITE, Vec3::new(1.4, 0.2, 0.05), shaft);
            for s in [-1.0, 1.0] {
                let turn = Quat::from_rotation_z(-s * side * 0.75);
                let barb =
                    face * Transform::from_xyz(side * 0.82, s * 0.24, 0.05).with_rotation(turn);
                p.block(WHITE, Vec3::new(0.8, 0.2, 0.05), barb);
            }
        }
        // `scenery` draws the others.
        _ => {}
    }
}
