//! Keeps the endless land there where it is needed: moves this device's zero
//! along, makes the solid ground around the players and takes it away behind
//! them, and wakes the bases and puts out the cars along the road.

use crate::Layer;
use crate::base::{self, Base, GateGone, Of, Site};
use crate::car::Wheels;
use crate::checkpoint::Watch;
use crate::course;
use crate::fight::Raid;
use crate::fleet::{self, Car, Home};
use crate::guards::Patrol;
use crate::land::{self, SECTION, TILE, World as Generated};
use avian3d::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
use bevy_replicon::prelude::*;
use bevy_transform_interpolation::TranslationEasingState;
use serde::{Deserialize, Serialize};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::Arc;
use tsb_net::origin::{STEP, move_origin};
use tsb_net::{LocalPlayer, MyView, Net, Origin, Phase, Player, Shift, Shifting, Shown};

/// Solid ground reaches this far around a player, and goes a little later.
const SOLID: f32 = 90.0;
const SOLID_KEEP: f32 = 140.0;
/// While players are this close to a farm, its guards have ground to walk on
/// wherever they are, and around the way for the truck this far.
const GUARDED: f32 = 200.0;
const AT_BASE: f32 = 42.0;
/// Closer than this, the game waits for it instead of leaving a hole.
const SOLID_NOW: f32 = 30.0;
/// The same for a base as a whole.
const WALLS: f32 = 430.0;
const WALLS_KEEP: f32 = 620.0;
/// A base wakes up when a player is this close to its land, and is forgotten,
/// with all that happened there, once everybody is this far away.
const WAKE: f32 = 360.0;
const FORGET: f32 = 900.0;
/// Cars beside the road are there within this distance, and empty cars are
/// cleared away further off.
const CARS: f32 = 420.0;
const CARS_KEEP: f32 = 560.0;

/// The number of the map, from which every device makes the same land.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Map(pub u32);

/// The map for the next game that this device hosts. By chance if not given.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct NextMap(pub Option<u32>);

#[derive(Resource, Clone, Deref)]
pub struct Land(pub Arc<Generated>);

impl Default for Land {
    fn default() -> Self {
        // What the menu is in front of.
        Self(Arc::new(Generated::new(1)))
    }
}

enum Solid {
    Making(Task<Vec<(Collider, Transform)>>),
    /// And the physics step it was put there.
    There(Entity, u32),
}

/// The solid ground there is now.
#[derive(Resource, Default)]
pub struct Tiles {
    tiles: HashMap<IVec2, Solid>,
    /// By section, with the physics step.
    walls: HashMap<i32, u32>,
    step: u32,
}

/// Whether there is ground to stand on.
#[derive(SystemParam)]
pub struct Ground<'w> {
    tiles: Res<'w, Tiles>,
    land: Res<'w, Land>,
    origin: Res<'w, Origin>,
}

impl Ground<'_> {
    pub fn is_ready(&self, at: Vec3) -> bool {
        if course::is_here(at) {
            return true;
        }
        let along = self.origin.along(at.x);
        // Physics finds a thing only after the step it came in.
        let old = |step: &u32| self.tiles.step > *step + 1;
        let ground = |s: &Solid| matches!(s, Solid::There(_, step) if old(step));
        let tile = land::tile_at(along, at.z);
        let tile = self.tiles.tiles.get(&tile).is_some_and(ground);
        let (k, _) = land::split(along);
        let Some(site) = self.land.site(k, &self.origin) else {
            return tile;
        };
        let walls = self.tiles.walls.get(&k).is_some_and(old);
        // Metres into its land.
        match site.inside(at) {
            // The ground there is like any other.
            _ if !site.plan().own_ground => tile && walls,
            8.0.. => walls,
            -12.0..8.0 => tile && walls,
            _ => tile,
        }
    }
}

/// The places of the players that this device makes ground for: everybody on
/// the host, and only its own player on a guest.
#[derive(SystemParam)]
pub(crate) struct Around<'w, 's> {
    net: Res<'w, Net>,
    mine: Res<'w, MyView>,
    others: Query<'w, 's, &'static Shown, (With<Player>, Without<LocalPlayer>)>,
}

impl Around<'_, '_> {
    pub(crate) fn places(&self) -> Vec<Vec3> {
        let host = self.net.phase() == Phase::Hosting;
        let others = self.others.iter().filter(|_| host).map(|s| s.0.position);
        others.chain([self.mine.0.position]).collect()
    }
}

pub(crate) fn plugin(app: &mut App) {
    app.replicate::<Map>()
        .init_resource::<Land>()
        .init_resource::<NextMap>()
        .init_resource::<Tiles>()
        .init_resource::<Strays>()
        .add_systems(
            Update,
            (
                choose_map,
                hear_map,
                make_ground,
                make_walls,
                find_sites,
                (wake_bases, put_out_cars, clear_cars)
                    .chain()
                    .run_if(|net: Res<Net>| net.phase() == Phase::Hosting),
            )
                .chain()
                .after(fleet::clear_up)
                .before(fleet::CarSystems),
        )
        .add_systems(FixedFirst, |mut tiles: ResMut<Tiles>| tiles.step += 1)
        .add_systems(FixedUpdate, hold_cars.before(fleet::MoveCars))
        .add_systems(
            FixedPostUpdate,
            keep_zero_near.before(PhysicsSystems::First),
        )
        .add_systems(Shifting, shift);
}

/// A new game, a new land.
fn choose_map(
    mut commands: Commands,
    net: Res<Net>,
    next: Res<NextMap>,
    mut last: Local<Option<Phase>>,
    old: Query<Entity, With<Map>>,
) {
    let phase = net.phase();
    if last.replace(phase) == Some(phase) || matches!(phase, Phase::Guest { .. }) {
        return;
    }
    for map in &old {
        commands.entity(map).despawn();
    }
    if phase == Phase::Hosting {
        let chance = || RandomState::new().build_hasher().finish() % 9999 + 1;
        let map = next.0.unwrap_or_else(|| chance() as u32);
        info!("map {map}");
        commands.spawn((Replicated, Map(map)));
    }
}

fn hear_map(
    mut commands: Commands,
    maps: Query<&Map>,
    mut land: ResMut<Land>,
    mut tiles: ResMut<Tiles>,
    mut strays: ResMut<Strays>,
    parts: Query<Entity, With<Of>>,
) {
    let Ok(map) = maps.single() else { return };
    if land.seed == map.0 {
        return;
    }
    *land = Land(Arc::new(Generated::new(map.0)));
    for (_, tile) in tiles.tiles.drain() {
        if let Solid::There(entity, _) = tile {
            commands.entity(entity).despawn();
        }
    }
    tiles.walls.clear();
    strays.0.clear();
    for part in &parts {
        commands.entity(part).despawn();
    }
}

fn tile_distance(tile: IVec2, along: f64, z: f32) -> f32 {
    let x = (along - f64::from(tile.x) * f64::from(TILE)) as f32;
    let z = z - tile.y as f32 * TILE;
    let off = |v: f32| (v - v.clamp(0.0, TILE)).abs();
    off(x).hypot(off(z))
}

/// Everything solid on a tile, from its corner. The ground is the first.
fn solids(land: &Generated, tile: IVec2) -> Vec<(Collider, Transform)> {
    let ground = land.ground(tile, 1).into_iter().map(|f| f.corners);
    let roads = land.strips(tile, 1).into_iter().flat_map(|s| {
        let ([a, b, c], [d, e, f]) = (s.from, s.to);
        [[a, b, e], [a, e, d], [b, c, f], [b, f, e]]
    });
    let ground: Vec<_> = ground.chain(roads).collect();
    if ground.is_empty() {
        return Vec::new();
    }
    let mut out = vec![(base::solid_ground(ground), Transform::default())];
    // As one, because a forest has very many.
    let plants: Vec<_> = land
        .plants(tile)
        .into_iter()
        .filter_map(|(plant, at)| plant.solid_at(at))
        .collect();
    if !plants.is_empty() {
        out.push((Collider::compound(plants), Transform::default()));
    }
    for jump in land.jumps(tile) {
        out.extend(Collider::convex_hull(&jump.points()).map(|c| (c, jump.at)));
    }
    for (prop, at) in land.props(tile) {
        for (size, middle) in prop.solids() {
            let at = at * Transform::from_translation(*middle);
            out.push((Collider::cuboid(size.x, size.y, size.z), at));
        }
    }
    out
}

fn make_ground(
    mut commands: Commands,
    around: Around,
    land: Res<Land>,
    origin: Res<Origin>,
    bases: Query<&Site, With<Base>>,
    mut tiles: ResMut<Tiles>,
) {
    let host = around.net.phase() == Phase::Hosting;
    let places = around.places();
    // The guards, and the truck that comes to help them, need some too.
    let near = |s: &&Site| host && places.iter().any(|p| s.distance(*p) < GUARDED);
    let guarded: Vec<(f64, f32, f32)> = bases
        .iter()
        .filter(near)
        .flat_map(|site| {
            let way = site.plan().help.filter(|_| !site.plan().own_ground);
            let spots = way.into_iter().flat_map(|way| {
                let to = site.plan().land.max.x - 10.0;
                (0..=5).map(move |i| Vec2::new(way.from.x.lerp(to, i as f32 / 5.0), way.y))
            });
            spots.map(|at| {
                let at = site.place(at, 0.0);
                (origin.along(at.x), at.z, SOLID - AT_BASE)
            })
        })
        .collect();
    let places: Vec<(f64, f32, f32)> = places
        .iter()
        .filter(|p| !course::is_here(**p))
        .map(|p| (origin.along(p.x), p.z, 0.0))
        .chain(guarded)
        .collect();
    let distance = |tile: IVec2| {
        let far = places.iter().map(|p| tile_distance(tile, p.0, p.1) + p.2);
        far.fold(f32::MAX, f32::min)
    };
    tiles.tiles.retain(|tile, solid| {
        let keep = distance(*tile) < SOLID_KEEP;
        if let (false, Solid::There(entity, _)) = (keep, solid) {
            commands.entity(*entity).despawn();
        }
        keep
    });
    let reach = (SOLID / TILE).ceil() as i32;
    for (along, z, _) in &places {
        let middle = land::tile_at(*along, *z);
        for i in -reach..=reach {
            for j in -reach..=reach {
                let tile = middle + IVec2::new(i, j);
                if distance(tile) < SOLID && !tiles.tiles.contains_key(&tile) {
                    let land = land.0.clone();
                    let work = async move { solids(&land, tile) };
                    let task = AsyncComputeTaskPool::get().spawn(work);
                    tiles.tiles.insert(tile, Solid::Making(task));
                }
            }
        }
    }
    let step = tiles.step;
    for (tile, solid) in &mut tiles.tiles {
        let Solid::Making(task) = solid else { continue };
        let done = if distance(*tile) < SOLID_NOW {
            Some(block_on(task))
        } else {
            block_on(future::poll_once(task))
        };
        let Some(parts) = done else { continue };
        let layers = CollisionLayers::new(Layer::Ground, LayerMask::ALL);
        let corner = origin.local(f64::from(tile.x) * f64::from(TILE));
        let at = Transform::from_xyz(corner, 0.0, tile.y as f32 * TILE);
        let entity = commands
            .spawn((RigidBody::Static, at))
            .with_children(|c| {
                for (shape, at) in parts {
                    c.spawn((shape, layers, at));
                }
            })
            .id();
        *solid = Solid::There(entity, step);
    }
}

fn make_walls(
    mut commands: Commands,
    around: Around,
    land: Res<Land>,
    origin: Res<Origin>,
    awake: Query<&Base>,
    mut tiles: ResMut<Tiles>,
    parts: Query<(Entity, &Of)>,
) {
    let places = around.places();
    let distance = |site: &Site| {
        let far = places.iter().map(|p| site.distance(*p));
        far.fold(f32::MAX, f32::min)
    };
    let step = tiles.step;
    let host = around.net.phase() == Phase::Hosting;
    tiles.walls.retain(|k, _| {
        let site = land.site(*k, &origin);
        // The guards need something to stand on.
        let keep = (host && awake.iter().any(|d| d.section == *k))
            || site.is_some_and(|s| distance(&s) < WALLS_KEEP);
        if !keep {
            for (part, _) in parts.iter().filter(|p| p.1.0 == *k) {
                commands.entity(part).despawn();
            }
        }
        keep
    });
    for k in sections(&places, &origin, WALLS) {
        if !tiles.walls.contains_key(&k)
            && let Some(site) = land.site(k, &origin)
            && distance(&site) < WALLS
        {
            site.plan().spawn(&mut commands, &site);
            tiles.walls.insert(k, step);
        }
    }
}

/// The sections within some distance of these places, along the road.
fn sections(places: &[Vec3], origin: &Origin, far: f32) -> HashSet<i32> {
    let mut out = HashSet::default();
    for place in places.iter().filter(|p| !course::is_here(**p)) {
        let along = origin.along(place.x);
        let (from, _) = land::split(along - f64::from(far));
        let (to, _) = land::split(along + f64::from(far));
        out.extend(from..=to);
    }
    out
}

/// Every device works out for itself where a base is.
fn find_sites(
    mut commands: Commands,
    land: Res<Land>,
    origin: Res<Origin>,
    maps: Query<&Map>,
    new: Query<(Entity, &Base), Without<Site>>,
) {
    if maps.single().is_ok_and(|m| m.0 == land.seed) {
        for (entity, base) in &new {
            if let Some(site) = land.site(base.section, &origin) {
                commands.entity(entity).insert((site, GateGone::default()));
            }
        }
    }
}

fn wake_bases(
    mut commands: Commands,
    around: Around,
    land: Res<Land>,
    origin: Res<Origin>,
    tiles: Res<Tiles>,
    awake: Query<(Entity, &Base, &Site)>,
    guards: Query<(Entity, &crate::guards::Guard)>,
    cars: Query<(Entity, &Home)>,
) {
    let places = around.places();
    for (entity, base, site) in &awake {
        if places.iter().any(|p| site.distance(*p) < FORGET) {
            continue;
        }
        commands.entity(entity).despawn();
        for (guard, _) in guards.iter().filter(|g| g.1.base() == base.slot) {
            commands.entity(guard).despawn();
        }
        // They are now like any other car.
        for (car, _) in cars.iter().filter(|c| c.1.0 == entity) {
            commands.entity(car).remove::<Home>();
        }
    }
    for k in sections(&places, &origin, WAKE) {
        let near = |s: &Site| places.iter().any(|p| s.distance(*p) < WAKE);
        let solid = tiles.walls.get(&k).is_some_and(|s| tiles.step > *s + 1);
        if !solid || awake.iter().any(|a| a.1.section == k) {
            continue;
        }
        let slot = (0..16).find(|s| !awake.iter().any(|a| a.1.slot == *s));
        if let (Some(site), Some(slot)) = (land.site(k, &origin).filter(near), slot) {
            let base = Base {
                section: k,
                slot,
                ..default()
            };
            commands.spawn((
                Replicated,
                base,
                site,
                GateGone::default(),
                Raid::default(),
                Patrol::default(),
                Watch::default(),
            ));
            // One at a time, so that they get different numbers.
            return;
        }
    }
}

/// The sections whose cars have been put beside the road.
#[derive(Resource, Default)]
struct Strays(HashSet<i32>);

fn put_out_cars(
    mut commands: Commands,
    around: Around,
    land: Res<Land>,
    origin: Res<Origin>,
    mut strays: ResMut<Strays>,
    cars: Query<&Car>,
    maps: Query<&Map>,
) {
    if maps.single().is_ok_and(|m| m.0 != land.seed) {
        return;
    }
    let places = around.places();
    let mut ids = fleet::free_ids(cars.iter().map(|c| c.id));
    if places.iter().any(|p| course::is_here(*p)) {
        for (id, (at, yaw)) in course::PARKING.into_iter().enumerate() {
            let id = id as u8;
            if !cars.iter().any(|c| c.id == id) {
                fleet::park(&mut commands, &origin, id, id, at, yaw);
            }
        }
    }
    let near = sections(&places, &origin, CARS);
    // Not twice, unless everybody has been far away.
    let wide = sections(&places, &origin, SECTION);
    strays.0.retain(|k| wide.contains(k));
    for k in near {
        if !strays.0.insert(k) {
            continue;
        }
        for stray in &land.section(k).strays {
            let along = land::section_start(k) + f64::from(stray.at.x);
            let at = land.on_ground(along, stray.at.y, &origin) + Vec3::Y * 0.15;
            if let Some(id) = ids.next() {
                fleet::park(&mut commands, &origin, id, stray.look, at, stray.yaw);
            }
        }
    }
}

fn clear_cars(
    mut commands: Commands,
    around: Around,
    cars: Query<(Entity, &Car, &Transform), Without<Home>>,
) {
    let places = around.places();
    for (entity, car, at) in &cars {
        let empty = car.driver.is_none() && car.gunner.is_none();
        let far = |p: &Vec3| p.xz().distance(at.translation.xz()) > CARS_KEEP;
        if empty && places.iter().all(far) {
            commands.entity(entity).despawn();
        }
    }
}

/// A car waits in the air until there is ground under it.
pub(crate) fn hold_cars(
    mut commands: Commands,
    ground: Ground,
    cars: Query<(Entity, &Position, Has<RigidBodyDisabled>), With<Car>>,
) {
    for (entity, at, held) in &cars {
        let ready = ground.is_ready(at.0);
        if ready && held {
            commands.entity(entity).remove::<RigidBodyDisabled>();
        } else if !ready && !held {
            commands.entity(entity).insert(RigidBodyDisabled);
        }
    }
}

fn keep_zero_near(world: &mut World) {
    let x = world.resource::<MyView>().0.position.x;
    if x.abs() > 1.5 * STEP {
        move_origin(world, (x / STEP).round() as i32);
    }
}

/// Everything that stands in the world moves along with the zero.
fn shift(
    by: Res<Shift>,
    mut places: Query<&mut Transform, Without<ChildOf>>,
    mut bodies: Query<&mut Position, Without<ChildOf>>,
    mut drawn: Query<&mut TranslationEasingState>,
    mut sites: Query<&mut Site>,
    mut wheels: Query<&mut Wheels>,
) {
    for mut at in &mut places {
        at.translation += by.0;
    }
    for mut at in &mut bodies {
        at.0 += by.0;
    }
    for mut state in &mut drawn {
        let state = &mut *state;
        for at in [&mut state.start, &mut state.end].into_iter().flatten() {
            *at += by.0;
        }
    }
    for mut site in &mut sites {
        site.x += by.0.x;
    }
    for mut wheels in &mut wheels {
        for at in &mut wheels.contact {
            *at += by.0;
        }
    }
}
