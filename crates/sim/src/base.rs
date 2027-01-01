//! What all bases along the highway have in common: where each one stands, what
//! has happened to it, and what is solid in it. What a kind of base looks like
//! is in its [`Plan`]: [`crate::depot`], [`crate::checkpoint`] and
//! [`crate::farm`].

use crate::biome::{BIOMES, Biome};
use crate::nav::Nav;
use crate::{Layer, checkpoint, depot, farm};
use avian3d::prelude::*;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BaseKind {
    Depot,
    Checkpoint,
    Farm,
}

impl BaseKind {
    /// In the order of their numbers.
    pub const ALL: [BaseKind; 3] = [BaseKind::Depot, BaseKind::Checkpoint, BaseKind::Farm];

    pub fn plan(self) -> &'static Plan {
        static PLANS: LazyLock<[Plan; BaseKind::ALL.len()]> =
            LazyLock::new(|| [depot::plan(), checkpoint::plan(), farm::plan()]);
        &PLANS[self as usize]
    }
}

/// Where a guard stands, or walks up and down.
#[derive(Clone, Debug)]
pub struct Post {
    pub walk: Vec<Vec2>,
    /// Which way they mostly look if they stand.
    pub yaw: f32,
}

/// What a car can crash through, from one end to the other.
#[derive(Clone, Copy, Debug)]
pub struct Gate {
    pub from: Vec2,
    pub to: Vec2,
}

impl Gate {
    pub fn middle(&self) -> Vec2 {
        (self.from + self.to) / 2.0
    }

    /// Whether the way from one place to another leads through it.
    pub fn is_crossed(&self, from: Vec2, to: Vec2) -> bool {
        let along = self.to - self.from;
        let side = |at: Vec2| along.perp_dot(at - self.from);
        let (a, b) = (side(from), side(to));
        if a * b > 0.0 || a == b {
            return false;
        }
        let at = from.lerp(to, a / (a - b));
        let t = (at - self.from).dot(along) / along.length_squared();
        (0.0..=1.0).contains(&t)
    }
}

/// How the truck gets to a base that rings its alarm: straight along the road.
#[derive(Clone, Copy, Debug)]
pub struct HelpRoad {
    /// Where it waits.
    pub from: Vec2,
    /// The guards get out once its `x` is past this.
    pub stop: f32,
    /// The line it drives along.
    pub y: f32,
}

impl HelpRoad {
    /// Along `x`: 1, or -1.
    pub(crate) fn way(&self) -> f32 {
        (self.stop - self.from.x).signum()
    }
}

/// A kind of base. Places are in metres, `x` along the road and `y` away from
/// it, around the plan's own zero.
pub struct Plan {
    /// Kept clear of everything else.
    pub land: Rect,
    /// Its ground is not that of the land around it.
    pub own_ground: bool,
    /// Of the ground on its land.
    pub height: fn(Vec2) -> f32,
    /// Where player `id` comes back to.
    pub start: fn(u8) -> Vec2,
    /// The guards, in the order of their numbers.
    pub posts: Vec<Post>,
    /// For those who come later.
    pub late: Post,
    /// The guard who stands up there, and how high that is.
    pub tower: Option<(u8, f32)>,
    /// Together with the first fuel tank.
    pub tower_falls: bool,
    /// What guards look at while they rest.
    pub heart: Vec2,
    pub gates: Vec<Gate>,
    /// Where to stand at the alarm box.
    pub alarm: Option<Vec2>,
    /// The same at the stashes.
    pub stashes: Vec<Vec2>,
    pub tanks: Vec<Vec2>,
    /// The cars here: their looks, places and headings.
    pub cars: Vec<(u8, Vec2, f32)>,
    pub help: Option<HelpRoad>,
    /// Solid ground and the like.
    pub(crate) plain: Vec<(Collider, Transform)>,
    /// What grows there, by biome.
    pub(crate) plants: [Vec<(Collider, Transform)>; BIOMES.len()],
    /// Everything built.
    pub solids: Vec<Solid>,
    pub(crate) nav: Nav,
}

impl Plan {
    pub(crate) fn is_up_there(&self, guard: u8) -> bool {
        self.tower.is_some_and(|t| t.0 == guard)
    }

    /// Puts its solid parts at a [`Site`].
    pub(crate) fn spawn(&self, commands: &mut Commands, site: &Site) {
        let (to, of) = (site.transform(), Of(site.section));
        let layers = |layer| CollisionLayers::new(layer, LayerMask::ALL);
        for (shape, at) in self.plain.iter().chain(&self.plants[site.biome as usize]) {
            commands.spawn((
                of,
                RigidBody::Static,
                shape.clone(),
                layers(Layer::Ground),
                to * *at,
            ));
        }
        for solid in &self.solids {
            let layer = match solid.kind {
                Kind::Fence | Kind::Gate(_) | Kind::Bar(_) | Kind::FieldGate(_) | Kind::Rail(_) => {
                    Layer::Fence
                }
                _ => Layer::Ground,
            };
            let Vec3 { x, y, z } = solid.size;
            let shape = match solid.kind {
                Kind::Tank(_) | Kind::Silo => Collider::cylinder(x / 2.0, y),
                Kind::BarnRoof => gable(solid.size),
                _ => Collider::cuboid(x, y, z),
            };
            commands.spawn((
                of,
                solid.kind,
                RigidBody::Static,
                shape,
                layers(layer),
                to * Transform::from_translation(solid.at),
            ));
        }
    }
}

/// Where one of the bases is, from this device's zero. North on its plan is
/// -Z, or +Z if it is turned to the other side of the highway.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Site {
    pub kind: BaseKind,
    /// The section of the highway it is in.
    pub section: i32,
    /// The plan's zero.
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub turned: bool,
    /// The land around it.
    pub biome: Biome,
}

impl Site {
    fn sign(&self) -> f32 {
        if self.turned { -1.0 } else { 1.0 }
    }

    pub fn plan(&self) -> &'static Plan {
        self.kind.plan()
    }

    /// From the plan to the world.
    pub fn place(&self, at: Vec2, up: f32) -> Vec3 {
        let s = self.sign();
        Vec3::new(self.x + s * at.x, self.y + up, self.z - s * at.y)
    }

    /// And back.
    pub fn on_plan(&self, at: Vec3) -> Vec2 {
        Vec2::new(at.x - self.x, self.z - at.z) * self.sign()
    }

    /// Only on its own land, for a base that has no ground of its own.
    pub fn on_ground(&self, at: Vec2) -> Vec3 {
        self.place(at, (self.plan().height)(at))
    }

    /// For what is built around the plan's zero, such as [`Plan::solids`].
    pub fn transform(&self) -> Transform {
        Transform::from_xyz(self.x, self.y, self.z)
            .with_rotation(Quat::from_rotation_y(self.yaw(0.0)))
    }

    pub fn yaw(&self, on_plan: f32) -> f32 {
        on_plan + if self.turned { PI } else { 0.0 }
    }

    /// Metres to its land.
    pub fn distance(&self, at: Vec3) -> f32 {
        crate::land::distance(self.plan().land, self.on_plan(at))
    }

    /// Metres from the edge of its land: negative outside.
    pub fn inside(&self, at: Vec3) -> f32 {
        let plan = self.on_plan(at);
        let Rect { min, max } = self.plan().land;
        let edge = (plan - min).min_element().min((max - plan).min_element());
        if edge < 0.0 { -self.distance(at) } else { edge }
    }

    /// Close enough for the guards to care.
    pub fn is_near(&self, at: Vec3) -> bool {
        self.distance(at) < 100.0
    }
}

/// Around the plan's zero.
pub fn place(at: Vec2, up: f32) -> Vec3 {
    Vec3::new(at.x, up, -at.y)
}

/// What something solid is, for its look and for what can happen to it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Office,
    Garage,
    Blue,
    Red,
    /// A container like the blue and the red one.
    White,
    Crate,
    /// Sacks on a pallet.
    Pallet,
    /// One or more barrels, as many as fit.
    Barrels,
    /// Lying along the road.
    Pipes,
    Tyres,
    Sandbags,
    /// Parked for good, nose towards the road.
    Lorry,
    Tanker,
    Desk,
    Shelf,
    /// Stops people and cars. Not bullets, and not looks.
    Fence,
    /// The number is its place in [`Plan::gates`].
    Gate(u8),
    /// The same for a barrier across one lane, which can also be lifted.
    Bar(u8),
    /// The guards' hut.
    Booth,
    /// A wooden gate, a piece of a wooden fence, and boards across a door. Cars
    /// go through them, and nobody sees through the boards. Their numbers are
    /// like a gate's.
    FieldGate(u8),
    Rail(u8),
    Boards(u8),
    House,
    /// The roof over the house's door.
    Porch,
    Barn,
    /// Pointed, along the way from the road.
    BarnRoof,
    Shed,
    Silo,
    /// Around a silo, for whoever keeps a lookout.
    Walkway,
    Hay,
    Tank(u8),
    Tower,
    AlarmBox,
    Stash(u8),
    Concrete,
    Asphalt,
}

impl Kind {
    /// Its number in [`Plan::gates`], if it is one.
    pub fn gate(self) -> Option<u8> {
        match self {
            Kind::Gate(i) | Kind::Bar(i) | Kind::FieldGate(i) | Kind::Rail(i) | Kind::Boards(i) => {
                Some(i)
            }
            _ => None,
        }
    }

    /// Whether it can be broken.
    pub fn breaks(self) -> bool {
        self.gate().is_some() || matches!(self, Kind::Tank(_) | Kind::Tower)
    }
}

/// A roof this big around its middle, with its ridge along Z.
fn gable(size: Vec3) -> Collider {
    let Vec3 { x, y, z } = size / 2.0;
    let ends = [-z, z].map(|z| {
        [
            Vec3::new(-x, -y, z),
            Vec3::new(x, -y, z),
            Vec3::new(0.0, y, z),
        ]
    });
    Collider::convex_hull(ends.as_flattened()).expect("a roof")
}

pub struct Solid {
    pub kind: Kind,
    /// Its middle, around the plan's zero.
    pub at: Vec3,
    /// Along the road, up, and away from it.
    pub size: Vec3,
}

impl Solid {
    /// From corner to corner on the plan, and from low to high.
    pub(crate) fn new(kind: Kind, x: (f32, f32), y: (f32, f32), up: (f32, f32)) -> Self {
        let middle = Vec2::new(x.0 + x.1, y.0 + y.1) / 2.0;
        Self {
            kind,
            at: place(middle, (up.0 + up.1) / 2.0),
            size: Vec3::new(x.1 - x.0, up.1 - up.0, y.1 - y.0),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Alarm {
    #[default]
    Ready,
    Cut,
    Ringing,
}

/// What has happened to a base so far. The host decides.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Base {
    /// The section of the highway it is in.
    pub section: i32,
    /// Its number among the bases that are awake. Never two the same.
    pub slot: u8,
    /// Goes up when the base starts again.
    pub round: u8,
    /// What somebody has driven through: a bit for each of [`Plan::gates`].
    pub smashed: u64,
    /// Barriers that are up.
    pub lifted: [bool; 2],
    /// The fuel tanks. The tower goes with them.
    pub blown: [bool; 2],
    pub alarm: Alarm,
    /// The stashes.
    pub opened: [bool; 3],
    /// The guards know that somebody is here.
    pub loud: bool,
    /// Every guard is down.
    pub cleared: bool,
}

impl Base {
    pub fn is_smashed(&self, gate: u8) -> bool {
        self.smashed & (1 << gate) != 0
    }

    pub fn is_lifted(&self, gate: u8) -> bool {
        self.lifted.get(usize::from(gate)).is_some_and(|l| *l)
    }

    pub fn stands(&self, kind: Kind) -> bool {
        match kind {
            _ if kind.gate().is_some_and(|i| self.is_smashed(i)) => false,
            Kind::Tank(i) => !self.blown[usize::from(i)],
            Kind::Tower => !self.blown.contains(&true),
            _ => true,
        }
    }
}

/// The driver's device opens a gate at once, before the host has heard.
#[derive(Component, Default)]
pub(crate) struct GateGone(pub u64);

/// On whatever solid belongs to the base in a section.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Of(pub i32);

pub fn plugin(app: &mut App) {
    app.replicate::<Base>().add_systems(Update, make_way);
}

/// What is broken is no longer in the way.
fn make_way(
    mut commands: Commands,
    mut bases: Query<(&Base, &mut GateGone)>,
    mut rounds: Local<HashMap<i32, u8>>,
    parts: Query<(Entity, &Kind, &Of, Has<ColliderDisabled>), With<Collider>>,
) {
    rounds.retain(|k, _| bases.iter().any(|b| b.0.section == *k));
    for (base, mut gone) in &mut bases {
        if rounds.insert(base.section, base.round) != Some(base.round) {
            gone.0 = default();
        }
    }
    for (entity, kind, of, off) in &parts {
        if !kind.breaks() {
            continue;
        }
        let base = bases.iter().find(|b| b.0.section == of.0);
        let stands = base.is_none_or(|(base, gone)| {
            let open = kind
                .gate()
                .is_some_and(|i| gone.0 & (1 << i) != 0 || base.is_lifted(i));
            base.stands(*kind) && !open
        });
        if stands && off {
            commands.entity(entity).remove::<ColliderDisabled>();
        } else if !stands && !off {
            commands.entity(entity).insert(ColliderDisabled);
        }
    }
}

/// Ground to drive on, from triangles that face up.
pub(crate) fn solid_ground(triangles: impl IntoIterator<Item = [Vec3; 3]>) -> Collider {
    let points: Vec<Vec3> = triangles.into_iter().flatten().collect();
    let faces = (0..points.len() as u32 / 3)
        .map(|i| [3 * i, 3 * i + 1, 3 * i + 2])
        .collect();
    Collider::trimesh_with_config(
        points,
        faces,
        TrimeshFlags::MERGE_DUPLICATE_VERTICES | TrimeshFlags::FIX_INTERNAL_EDGES,
    )
}
