//! The endless highway (M5) as numbers: where the roads run, how high the
//! ground is, and what stands beside the road. Everything follows from the map
//! number and the place alone, never from what was visited before. So any
//! stretch can be made, thrown away and made again exactly the same, on either
//! device and in any order.
//!
//! The highway runs along X, in sections. At every border between two sections
//! each side has nothing, a frontage road or a dirt road, and each section
//! joins up whatever its two borders say. In some sections the highway passes
//! a fuel depot, which stands along a road of its own.
//!
//! `along` is metres from the beginning of the world, which this device's zero
//! ([`Origin`]) is not. Z is the same everywhere.

use crate::base::{BaseKind, Site};
use crate::biome::{Biome, Blend};
use crate::checkpoint;
use crate::course::{Plant, random, smoothstep};
use crate::depot;
use crate::farm;
use bevy::prelude::*;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::sync::{Arc, Mutex};
use tsb_net::Origin;

/// Length of a section, and size of a tile of ground: six to a section.
pub const SECTION: f32 = 768.0;
pub const TILE: f32 = 128.0;
/// Ground and roads are made of pieces this long, or a multiple of it.
pub const CELL: f32 = 4.0;
/// The highway winds around this line. The driving course is far from it.
pub const MIDDLE: f32 = 2048.0;
/// Beyond this far from the middle, the land rises too steeply to drive.
const RIM: f32 = 640.0;

/// Where the depot's land lies in its section, and how far from the highway
/// its road runs.
const DEPOT_FROM: f32 = 220.0;
const DEPOT_TO: f32 = 548.0;
const HIGHWAY_ON_PLAN: f32 = -62.0;
const LOOP: f32 = 136.0;
/// Flat ground around a base's land becomes hilly over this distance.
const LEVEL: f32 = 110.0;

/// How high the sea is. Roads by the sea are always higher than this.
pub const WATER: f32 = -6.0;
/// The bottom of the sea.
const SEA_BED: f32 = -9.5;
/// Lower than any valley. What is down here has fallen out of the world.
pub const ABYSS: f32 = -150.0;

/// A field with the lane beside it, along the road and across.
const FIELD: Vec2 = Vec2::new(80.0, 112.0);
/// Crops stand in squares of this size.
pub const PATCH: f32 = 8.0;
/// Crops grow on slopes up to this.
const STEEPEST_FIELD: f32 = 0.4;

/// What stands where: how many in a section, about, and how near and far from
/// the middle of the highway.
const LANDMARKS: [(PropKind, Biome, f32, f32, f32); 9] = [
    (PropKind::Barn, Biome::Farm, 0.8, 32.0, 75.0),
    (PropKind::Silo, Biome::Farm, 0.8, 30.0, 75.0),
    (PropKind::Turbine, Biome::Farm, 2.2, 60.0, 190.0),
    (PropKind::Cabin, Biome::Mountain, 0.8, 24.0, 70.0),
    (PropKind::Lookout, Biome::Mountain, 0.5, 30.0, 90.0),
    (PropKind::Logs, Biome::Mountain, 1.5, 15.0, 34.0),
    (PropKind::Lighthouse, Biome::Coast, 0.5, 22.0, 60.0),
    (PropKind::Boat, Biome::Coast, 3.0, 90.0, 260.0),
    (PropKind::Cabin, Biome::Coast, 0.8, 24.0, 60.0),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoadKind {
    Highway,
    /// One half of the highway, where it splits.
    Half,
    /// Past the depot.
    Loop,
    Frontage,
    Dirt,
}

impl RoadKind {
    pub fn half_width(self) -> f32 {
        match self {
            RoadKind::Highway | RoadKind::Loop => 6.0,
            RoadKind::Half => 3.0,
            RoadKind::Frontage => 3.6,
            RoadKind::Dirt => 3.1,
        }
    }

    /// Height above the ground. Different where roads meet, so that one of
    /// them is clearly on top.
    fn lift(self) -> f32 {
        match self {
            RoadKind::Highway | RoadKind::Half => 0.11,
            RoadKind::Loop => 0.095,
            RoadKind::Frontage => 0.08,
            RoadKind::Dirt => 0.065,
        }
    }
}

/// A road through a section, or through a part of it.
pub struct Road {
    pub kind: RoadKind,
    /// Its middle (Z) at every [`CELL`] along, the first one at this cell.
    from: usize,
    z: Vec<f32>,
}

impl Road {
    pub fn start(&self) -> f32 {
        self.from as f32 * CELL
    }

    pub fn end(&self) -> f32 {
        (self.from + self.z.len() - 1) as f32 * CELL
    }

    /// Z of the middle and how much it changes in a metre, this far into the
    /// section, or at the closer end.
    pub fn at(&self, x: f32) -> (f32, f32) {
        let i = (x / CELL - self.from as f32).clamp(0.0, (self.z.len() - 1) as f32);
        let n = (i as usize).min(self.z.len() - 2);
        let (a, b) = (self.z[n], self.z[n + 1]);
        (a + (b - a) * (i - n as f32), (b - a) / CELL)
    }

    /// The slope at a corner between two pieces.
    fn slope(&self, n: usize) -> f32 {
        let (a, b) = (n.saturating_sub(1), (n + 1).min(self.z.len() - 1));
        (self.z[b] - self.z[a]) / ((b - a) as f32 * CELL)
    }

    /// Metres from its edge. Negative on the road.
    fn distance(&self, x: f32, z: f32) -> f32 {
        let on = x.clamp(self.start(), self.end());
        let (middle, slope) = self.at(on);
        let across = (z - middle).abs() / (1.0 + slope * slope).sqrt();
        across.hypot(x - on) - self.kind.half_width()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropKind {
    Pole,
    Billboard,
    /// Warns of a checkpoint.
    Stop,
    /// Points to a depot or a farm: towards +Z, or not.
    Sign {
        right: bool,
        farm: bool,
    },
    Barn,
    Silo,
    Turbine,
    Cabin,
    /// A tower from which rangers look out for fires.
    Lookout,
    Logs,
    Lighthouse,
    Boat,
}

impl PropKind {
    /// Size and middle of what a car bumps into. Drivers who come from behind
    /// look at the +Z side.
    pub fn solids(self) -> &'static [(Vec3, Vec3)] {
        const POLE: &[(Vec3, Vec3)] = &[(Vec3::new(0.24, 9.0, 0.24), Vec3::new(0.0, 4.5, 0.0))];
        const BILLBOARD: &[(Vec3, Vec3)] = &[
            (Vec3::new(0.3, 5.0, 0.3), Vec3::new(-2.8, 2.5, 0.0)),
            (Vec3::new(0.3, 5.0, 0.3), Vec3::new(2.8, 2.5, 0.0)),
            (Vec3::new(9.0, 3.6, 0.25), Vec3::new(0.0, 5.0, 0.0)),
        ];
        const SIGN: &[(Vec3, Vec3)] = &[
            (Vec3::new(0.16, 3.4, 0.16), Vec3::new(-1.3, 1.7, 0.0)),
            (Vec3::new(0.16, 3.4, 0.16), Vec3::new(1.3, 1.7, 0.0)),
            (Vec3::new(4.2, 1.7, 0.14), Vec3::new(0.0, 3.0, 0.1)),
        ];
        const STOP: &[(Vec3, Vec3)] = &[
            (Vec3::new(0.14, 3.2, 0.14), Vec3::new(0.0, 1.6, 0.0)),
            (Vec3::new(1.5, 1.5, 0.1), Vec3::new(0.0, 2.9, 0.1)),
        ];
        const BARN: &[(Vec3, Vec3)] = &[(Vec3::new(11.0, 8.0, 15.0), Vec3::new(0.0, 3.0, 0.0))];
        const SILO: &[(Vec3, Vec3)] = &[(Vec3::new(4.2, 11.0, 4.2), Vec3::new(0.0, 4.5, 0.0))];
        const TURBINE: &[(Vec3, Vec3)] = &[(Vec3::new(1.9, 40.0, 1.9), Vec3::new(0.0, 19.0, 0.0))];
        const CABIN: &[(Vec3, Vec3)] = &[(Vec3::new(9.0, 5.0, 7.0), Vec3::new(0.0, 1.5, 0.0))];
        const LOOKOUT: &[(Vec3, Vec3)] = &[
            (Vec3::new(0.4, 13.0, 0.4), Vec3::new(-2.15, 5.0, -2.15)),
            (Vec3::new(0.4, 13.0, 0.4), Vec3::new(2.15, 5.0, -2.15)),
            (Vec3::new(0.4, 13.0, 0.4), Vec3::new(-2.15, 5.0, 2.15)),
            (Vec3::new(0.4, 13.0, 0.4), Vec3::new(2.15, 5.0, 2.15)),
            (Vec3::new(6.0, 3.0, 6.0), Vec3::new(0.0, 12.5, 0.0)),
        ];
        const LOGS: &[(Vec3, Vec3)] = &[(Vec3::new(6.0, 1.8, 2.5), Vec3::new(0.0, 0.9, 0.0))];
        const LIGHTHOUSE: &[(Vec3, Vec3)] =
            &[(Vec3::new(5.0, 24.0, 5.0), Vec3::new(0.0, 10.0, 0.0))];
        const BOAT: &[(Vec3, Vec3)] = &[(Vec3::new(3.2, 3.0, 10.0), Vec3::new(0.0, 0.8, 0.0))];
        match self {
            PropKind::Pole => POLE,
            PropKind::Billboard => BILLBOARD,
            PropKind::Sign { .. } => SIGN,
            PropKind::Stop => STOP,
            PropKind::Barn => BARN,
            PropKind::Silo => SILO,
            PropKind::Turbine => TURBINE,
            PropKind::Cabin => CABIN,
            PropKind::Lookout => LOOKOUT,
            PropKind::Logs => LOGS,
            PropKind::Lighthouse => LIGHTHOUSE,
            PropKind::Boat => BOAT,
        }
    }

    /// Metres from its middle to its furthest corner on the ground.
    pub fn radius(self) -> f32 {
        let far = |(size, at): &(Vec3, Vec3)| (at.xz().abs() + size.xz() / 2.0).length();
        self.solids().iter().map(far).fold(0.0, f32::max)
    }
}

/// Something beside the road. Places are from the start of the section.
#[derive(Clone, Copy, Debug)]
pub struct Prop {
    pub kind: PropKind,
    pub at: Vec2,
    pub yaw: f32,
}

/// What grows on a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Wheat,
    Corn,
    Sunflowers,
    Ploughed,
    Pasture,
}

impl Field {
    /// How tall it stands, for hiding in. Nothing for bare fields.
    pub fn tall(self) -> f32 {
        match self {
            Field::Wheat => 0.95,
            Field::Corn => 2.3,
            Field::Sunflowers => 1.7,
            Field::Ploughed | Field::Pasture => 0.0,
        }
    }
}

/// A jump on a side road.
#[derive(Clone, Copy, Debug)]
pub struct Jump {
    pub at: Vec2,
    /// The way up.
    pub towards: Vec2,
    pub size: Vec3,
}

/// A car that somebody left beside the road.
#[derive(Clone, Copy, Debug)]
pub struct Stray {
    pub at: Vec2,
    pub yaw: f32,
    pub look: u8,
}

/// Things to drive through. They fly off and never slow a car down, so every
/// device decides about them for itself and nothing is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LooseKind {
    /// A piece of a wooden fence, 3 metres.
    Rail,
    Bale,
    Scarecrow,
    /// A stand with fruit.
    Stand,
    Log,
    Boxes,
    Cone,
    Parasol,
    Tumbleweed,
}

impl LooseKind {
    /// In the order of their numbers.
    pub const ALL: [LooseKind; 9] = [
        LooseKind::Rail,
        LooseKind::Bale,
        LooseKind::Scarecrow,
        LooseKind::Stand,
        LooseKind::Log,
        LooseKind::Boxes,
        LooseKind::Cone,
        LooseKind::Parasol,
        LooseKind::Tumbleweed,
    ];

    /// How close a car must come to hit it.
    pub fn radius(self) -> f32 {
        match self {
            LooseKind::Rail | LooseKind::Log | LooseKind::Stand => 1.1,
            LooseKind::Bale | LooseKind::Boxes => 0.8,
            LooseKind::Tumbleweed => 0.6,
            LooseKind::Scarecrow | LooseKind::Parasol => 0.5,
            LooseKind::Cone => 0.3,
        }
    }

    /// How some of them stand together, how many, and how far apart. Two
    /// kinds are for everywhere.
    fn groups(biome: Biome) -> [(LooseKind, Row, i32, f32); 4] {
        use LooseKind::*;
        match biome {
            Biome::Desert => [
                (Tumbleweed, Row::Lane, 7, 11.0),
                (Rail, Row::Edge, 12, 3.1),
                (Boxes, Row::Pile, 6, 1.7),
                (Cone, Row::Lane, 9, 6.0),
            ],
            Biome::Farm => [
                (Rail, Row::Edge, 18, 3.1),
                (Bale, Row::Across, 4, 2.6),
                (Scarecrow, Row::Edge, 5, 13.0),
                (Stand, Row::Edge, 4, 4.0),
            ],
            Biome::Mountain => [
                (Rail, Row::Edge, 14, 3.1),
                (Log, Row::Across, 3, 4.0),
                (Boxes, Row::Pile, 5, 1.7),
                (Cone, Row::Lane, 9, 6.0),
            ],
            Biome::Coast => [
                (Parasol, Row::Edge, 8, 5.0),
                (Rail, Row::Edge, 12, 3.1),
                (Stand, Row::Edge, 4, 4.0),
                (Boxes, Row::Pile, 5, 1.7),
            ],
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Row {
    /// Beside the road, along it.
    Edge,
    /// Across the road.
    Across,
    /// Along the road, on it.
    Lane,
    Pile,
}

#[derive(Clone, Copy, Debug)]
pub struct Loose {
    pub kind: LooseKind,
    pub at: Vec2,
    pub yaw: f32,
}

pub struct Section {
    pub k: i32,
    pub roads: Vec<Road>,
    pub props: Vec<Prop>,
    pub jumps: Vec<Jump>,
    pub strays: Vec<Stray>,
    pub loose: Vec<Loose>,
    base: Option<Placed>,
}

/// The base in a section.
#[derive(Clone, Copy, Debug)]
struct Placed {
    kind: BaseKind,
    /// The highway's Z there, and whether the depot's yard, or the ridge at a
    /// checkpoint, is on the +Z side.
    z: f32,
    right: bool,
    /// How high it is.
    up: f32,
}

impl Section {
    /// The top of the ridge at a checkpoint or the hill at a farm, and what is in
    /// front of it.
    /// Nothing tall grows there, so that it is good to look down from.
    fn is_lookout(&self, at: Vec2) -> bool {
        if let Some(farm) = self.on_farm(at) {
            return farm::is_lookout(farm);
        }
        self.base_of(BaseKind::Checkpoint).is_some_and(|base| {
            let out = (at.y - base.z) * if base.right { 1.0 } else { -1.0 };
            let long = (at.x - SECTION / 2.0).abs();
            (44.0..checkpoint::RIDGE + 14.0).contains(&out) && long < 60.0
        })
    }

    /// Metres beyond the edge of the nearest road.
    pub fn off_road(&self, x: f32, z: f32) -> f32 {
        self.roads
            .iter()
            .map(|r| r.distance(x, z))
            .fold(f32::MAX, f32::min)
    }

    /// Z of the middle of the highway, also where it splits.
    pub fn middle(&self, x: f32) -> f32 {
        let first = self.roads[0].at(x).0;
        match self.roads[0].kind {
            RoadKind::Half => (first + self.roads[1].at(x).0) / 2.0,
            _ => first,
        }
    }

    fn base_of(&self, kind: BaseKind) -> Option<Placed> {
        self.base.filter(|b| b.kind == kind)
    }

    /// From a place to the plan of the farm in this section.
    fn on_farm(&self, at: Vec2) -> Option<Vec2> {
        let Placed { z, right, .. } = self.base_of(BaseKind::Farm)?;
        let turned = if right { -1.0 } else { 1.0 };
        Some(Vec2::new(at.x - SECTION / 2.0, z - at.y) * turned)
    }

    /// From the corner with the smallest X and Z to the other: what a base
    /// keeps clear.
    fn base_land(&self) -> Option<Rect> {
        match self.base?.kind {
            BaseKind::Depot => self.depot_land(),
            BaseKind::Checkpoint => {
                let middle = Vec2::new(SECTION / 2.0, self.base?.z);
                Some(Rect::from_center_half_size(middle, checkpoint::HALF))
            }
            BaseKind::Farm => {
                let Placed { z, right, .. } = self.base?;
                let Rect { min, max } = farm::LAND;
                let (low, high) = if right {
                    (min.y, max.y)
                } else {
                    (-max.y, -min.y)
                };
                let (from, to) = (SECTION / 2.0 + min.x, SECTION / 2.0 + max.x);
                Some(Rect::new(from, z + low, to, z + high))
            }
        }
    }

    /// The same, but only for a depot, which has its own ground there.
    fn depot_land(&self) -> Option<Rect> {
        let Placed { z, right, .. } = self.base_of(BaseKind::Depot)?;
        let near = depot::FROM.y - HIGHWAY_ON_PLAN;
        let far = depot::TO.y - HIGHWAY_ON_PLAN;
        let (low, high) = if right { (near, far) } else { (-far, -near) };
        Some(Rect::new(DEPOT_FROM, z + low, DEPOT_TO, z + high))
    }
}

/// What the ground is like at a place.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub height: f32,
    /// Metres beyond the edge of the nearest road.
    pub off_road: f32,
}

/// One triangle of ground.
pub struct Face {
    pub corners: [Vec3; 3],
    /// Which way the land faces at each corner, as if it were smooth.
    pub normals: [Vec3; 3],
    pub looks: [Look; 3],
}

/// What decides the colour of the ground at a place.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// Metres to the edge of the nearest road.
    pub off_road: f32,
    pub height: f32,
    /// Metres to a base's land, which has no fields.
    pub base: f32,
    /// Metres to where guards and cars have worn the ground bare.
    pub worn: f32,
    pub mix: Blend,
    pub field: Option<Field>,
}

/// A corner of the water on a tile, and how deep it is there. Not above 0
/// where there is ground.
pub type Shallow = (Vec3, f32);

/// A piece of road, across from -Z to +Z at both ends: edge, middle, edge.
pub struct Strip {
    pub kind: RoadKind,
    pub from: [Vec3; 3],
    pub to: [Vec3; 3],
    /// Counts the pieces of 4 metres.
    pub n: i32,
}

pub struct World {
    pub seed: u32,
    sections: Mutex<HashMap<i32, Arc<Section>>>,
}

/// The section at a place, and how far into it that is.
pub fn split(along: f64) -> (i32, f32) {
    let size = f64::from(SECTION);
    let k = (along / size).floor();
    (k as i32, (along - k * size) as f32)
}

pub fn section_start(k: i32) -> f64 {
    f64::from(k) * f64::from(SECTION)
}

/// The tile at a place.
pub fn tile_at(along: f64, z: f32) -> IVec2 {
    let i = (along / f64::from(TILE)).floor() as i32;
    IVec2::new(i, (z / TILE).floor() as i32)
}

/// From a section to the plan of the depot in it: the highway's Z there, and
/// whether the yard is on the +Z side.
fn on_plan(at: Vec2, middle: f32, right: bool) -> Vec2 {
    let turned = if right { -1.0 } else { 1.0 };
    Vec2::new(
        104.0 + (at.x - (DEPOT_FROM + DEPOT_TO) / 2.0) * turned,
        HIGHWAY_ON_PLAN - (at.y - middle) * turned,
    )
}

/// And back.
fn off_plan(plan: Vec2, middle: f32, right: bool) -> Vec2 {
    let turned = if right { -1.0 } else { 1.0 };
    Vec2::new(
        (DEPOT_FROM + DEPOT_TO) / 2.0 + (plan.x - 104.0) * turned,
        middle + (HIGHWAY_ON_PLAN - plan.y) * turned,
    )
}

fn mix_of(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl World {
    pub fn new(seed: u32) -> Self {
        Self {
            seed,
            sections: default(),
        }
    }

    /// From 0 up to 1, for this map.
    pub(crate) fn r(&self, a: i32, b: i32, salt: u32) -> f32 {
        random(a, b, salt ^ self.seed.wrapping_mul(0x9e37_79b9))
    }

    /// Smooth hills between -1 and 1, like [`crate::course::noise`], but
    /// precise at any distance.
    pub(crate) fn noise(&self, along: f64, z: f32, size: f32, salt: u32) -> f32 {
        let (x, z) = (along / f64::from(size), z / size);
        let (cx, cz) = (x.floor(), z.floor());
        let ease = |t: f32| t * t * (3.0 - 2.0 * t);
        let (tx, tz) = (ease((x - cx) as f32), ease(z - cz));
        let at = |i: i32, j: i32| self.r(cx as i32 + i, cz as i32 + j, salt) * 2.0 - 1.0;
        let near = mix_of(at(0, 0), at(1, 0), tx);
        let far = mix_of(at(0, 1), at(1, 1), tx);
        mix_of(near, far, tz)
    }

    /// One in every four sections has a depot or a farm, and never two in a row.
    /// The first one is close to the start.
    fn has_big(&self, k: i32) -> bool {
        let group = k.div_euclid(4);
        let place = if group == 0 {
            2
        } else {
            1 + (self.r(group, 0, 1) * 3.0) as i32
        };
        k.rem_euclid(4) == place
    }

    /// In the farmland most of them are farms.
    fn is_farmland(&self, k: i32) -> bool {
        let all_farm = |t: f64| {
            let mix = self.mix(section_start(k) + t * f64::from(SECTION));
            mix.share(Biome::Farm) > 0.99 && mix.shore() == 0.0
        };
        [0.3, 0.5, 0.7].into_iter().all(all_farm) && self.r(k, 0, 9) < 0.85
    }

    pub fn has_depot(&self, k: i32) -> bool {
        self.has_big(k) && !self.is_farmland(k)
    }

    pub fn has_farm(&self, k: i32) -> bool {
        self.has_big(k) && self.is_farmland(k)
    }

    /// Somewhere between the depots there is often a checkpoint too. The
    /// first one comes right after the first depot.
    pub fn has_checkpoint(&self, k: i32) -> bool {
        let wanted = |k: i32| {
            let group = k.div_euclid(4);
            if group == 0 {
                return k == 3;
            }
            let depot = (0..4).find(|i| self.has_big(group * 4 + i));
            let place = (depot.unwrap_or(0) + 2) % 4;
            k.rem_euclid(4) == place && self.r(group, 0, 8) < 0.7
        };
        let between = self.has_big(k - 1) && self.has_big(k + 1);
        wanted(k) && !wanted(k - 1) && !between
    }

    pub fn base_kind(&self, k: i32) -> Option<BaseKind> {
        match () {
            _ if self.has_depot(k) => Some(BaseKind::Depot),
            _ if self.has_farm(k) => Some(BaseKind::Farm),
            _ if self.has_checkpoint(k) => Some(BaseKind::Checkpoint),
            _ => None,
        }
    }

    /// The closest section with a depot from here on.
    pub fn next_depot(&self, k: i32) -> i32 {
        (k..k + 400).find(|k| self.has_depot(*k)).unwrap_or(k)
    }

    /// Where the highway crosses the border before section `k`, and its slope
    /// there. It runs straight past a base, and past two in a row.
    fn border(&self, k: i32) -> (f32, f32) {
        for k in [k, k - 1] {
            if let Some(kind) = self.base_kind(k) {
                let beside = [k - 1, k + 1].into_iter().find(|k| self.has_big(*k));
                let k = match kind {
                    BaseKind::Depot | BaseKind::Farm => k,
                    BaseKind::Checkpoint => beside.unwrap_or(k),
                };
                // Keeps the depot's land on whole cells.
                let off = ((self.r(k, 0, 2) - 0.5) * 50.0).round() * CELL;
                return (MIDDLE + off - 2.0, 0.0);
            }
        }
        if k == 0 {
            return (MIDDLE, 0.0);
        }
        let off = (self.r(k, 1, 2) - 0.5) * 240.0;
        (MIDDLE + off, (self.r(k, 2, 2) - 0.5) * 0.6)
    }

    /// What section borders have on each side: how far off, and if it is a
    /// dirt road.
    fn port(&self, k: i32, side: f32) -> Option<(f32, bool)> {
        for near in [k, k - 1] {
            // Room for the road past the depot, or around the checkpoint.
            match self.base_kind(near) {
                // Nothing passes a farm on either side.
                Some(BaseKind::Farm) => return None,
                Some(_) if self.yard_side(near) == side => return None,
                _ => {}
            }
        }
        let r = |salt| self.r(k, side as i32, salt);
        // Only close roads fit between the highway and the sea.
        let shore = side == self.sea_side() && self.mix(section_start(k)).shore() > 0.0;
        match r(3) {
            _ if k == 0 => None,
            p if p >= 0.68 && shore => None,
            p if p < 0.36 => None,
            p if p < 0.68 => Some((side * (32.0 + 14.0 * r(4)), false)),
            _ => Some((side * (85.0 + 90.0 * r(4)), true)),
        }
    }

    fn yard_side(&self, k: i32) -> f32 {
        // Away from the sea.
        let along = section_start(k) + f64::from(SECTION) / 2.0;
        if self.mix(along).shore() > 0.0 {
            return -self.sea_side();
        }
        if self.r(k, 0, 5) < 0.5 { -1.0 } else { 1.0 }
    }

    pub fn section(&self, k: i32) -> Arc<Section> {
        let mut known = self.sections.lock().expect("nobody panics with this");
        if let Some(section) = known.get(&k) {
            return section.clone();
        }
        if known.len() > 64 {
            known.retain(|other, _| other.abs_diff(k) < 16);
        }
        let section = Arc::new(self.build(k));
        known.insert(k, section.clone());
        section
    }

    fn build(&self, k: i32) -> Section {
        let r = |salt: u32| self.r(k, 7, 100 + salt);
        let kind = self.base_kind(k);
        let has_depot = kind == Some(BaseKind::Depot);
        let has_checkpoint = kind == Some(BaseKind::Checkpoint);
        let has_farm = kind == Some(BaseKind::Farm);
        let ((z0, m0), (z1, m1)) = (self.border(k), self.border(k + 1));
        let start = section_start(k);
        let middle = |t: f32| {
            // The curve through both borders, with the slopes they have.
            let (t2, t3) = (t * t, t * t * t);
            let curve = z0 * (2.0 * t3 - 3.0 * t2 + 1.0)
                + m0 * SECTION * (t3 - 2.0 * t2 + t)
                + z1 * (3.0 * t2 - 2.0 * t3)
                + m1 * SECTION * (t3 - t2);
            let calm = if has_depot || has_farm {
                0.0
            } else {
                16.0 * t2 * (1.0 - t).powi(2)
            };
            let calm = if has_checkpoint {
                // Straight where it is guarded.
                calm * smoothstep(90.0, 260.0, (t * SECTION - SECTION / 2.0).abs())
            } else {
                calm
            };
            let along = start + f64::from(t * SECTION);
            let winding = self.mix(along).blend(Biome::winding);
            curve + calm * winding * self.noise(along, 0.0, 170.0, 6)
        };
        let cells = (SECTION / CELL) as usize;
        let mut roads: Vec<Road> = Vec::new();
        let mut add = |kind, t0: f32, t1: f32, off: &dyn Fn(f32) -> f32| {
            let from = (t0 * cells as f32).round() as usize;
            let to = (t1 * cells as f32).round() as usize;
            let z = |i: usize| {
                let t = i as f32 / cells as f32;
                middle(t) + off(t)
            };
            roads.push(Road {
                kind,
                from,
                z: (from..=to).map(z).collect(),
            });
        };

        // How far each half of a split highway swings out.
        let splits = kind.is_none() && k != 0 && (k == 1 || r(0) < 0.5);
        let spread = if splits { 26.0 + 34.0 * r(1) } else { 0.0 };
        let gap = |t: f32| {
            let t = ((t - 0.06) / 0.88).clamp(0.0, 1.0);
            16.0 * (t * (1.0 - t)).powi(2) * spread
        };
        if splits {
            for side in [-1.0, 1.0] {
                add(RoadKind::Half, 0.0, 1.0, &|t| side * (3.0 + gap(t)));
            }
        } else {
            add(RoadKind::Highway, 0.0, 1.0, &|_| 0.0);
        }
        let yard = self.yard_side(k);
        let sea = self.sea_side();
        let shore = [0.0, 0.5, 1.0].map(|t| self.mix(start + t * f64::from(SECTION)));
        let shore = shore.iter().any(|m| m.shore() > 0.0);
        if has_depot {
            let (enter, leave) = (DEPOT_FROM - 8.0, DEPOT_TO + 8.0);
            add(RoadKind::Loop, 16.0 / SECTION, 1.0 - 16.0 / SECTION, &|t| {
                let x = t * SECTION;
                let out = smoothstep(16.0, enter, x) * smoothstep(SECTION - 16.0, leave, x);
                yard * mix_of(2.0, LOOP, out)
            });
        }
        if has_checkpoint {
            // Out of sight, behind the ridge.
            add(RoadKind::Dirt, 0.12, 0.88, &|t| {
                let t = (t - 0.5).abs();
                yard * (2.5 + (checkpoint::TRACK - 2.5) * smoothstep(0.36, 0.11, t))
            });
        }
        if has_farm {
            // From the highway to the gate on its side.
            let along = |t: f32| (t - 0.5) * SECTION * -yard;
            let (from, to) = (-284.0, farm::TRACK_END);
            let ends = [from, to].map(|x: f32| 0.5 - x * yard / SECTION);
            add(
                RoadKind::Dirt,
                ends[0].min(ends[1]),
                ends[0].max(ends[1]),
                &|t| yard * mix_of(2.5, farm::TRACK, smoothstep(from, -150.0, along(t))),
            );
        }
        for side in [-1.0f32, 1.0] {
            if kind.is_some() && (side == yard || has_farm) {
                continue;
            }
            let r = |salt: u32| r(10 + salt + if side > 0.0 { 20 } else { 0 });
            let (turn, waves) = (r(0) * TAU, 1.0 + r(1) * 1.6);
            let sway = |size: f32, from: f32, to: f32, t: f32| {
                let t = ((t - from) / (to - from)).clamp(0.0, 1.0);
                side * size * 16.0 * (t * (1.0 - t)).powi(2) * (turn + t * waves * TAU).sin()
            };
            let kind = |dirt| {
                if dirt {
                    RoadKind::Dirt
                } else {
                    RoadKind::Frontage
                }
            };
            // Side roads give way when the highway swings out.
            let push = |t: f32| side * gap(t);
            let edge = |t: f32| side * (2.5 + gap(t));
            match (self.port(k, side), self.port(k + 1, side)) {
                (Some((a, x)), Some((b, y))) => {
                    let size = if x || y { 22.0 } else { 4.0 };
                    add(kind(x || y), 0.0, 1.0, &|t| {
                        mix_of(a, b, smoothstep(0.1, 0.9, t)) + push(t) + sway(size, 0.0, 1.0, t)
                    });
                }
                (Some((a, dirt)), None) => {
                    let end = if dirt { 0.62 } else { 0.45 } + 0.2 * r(2);
                    let size = if dirt { 16.0 } else { 3.0 };
                    add(kind(dirt), 0.0, end, &|t| {
                        let out = a + push(t) + sway(size, 0.0, end, t);
                        mix_of(out, edge(t), smoothstep(0.05, end, t))
                    });
                }
                (None, Some((b, dirt))) => {
                    let start = if dirt { 0.18 } else { 0.35 } + 0.2 * r(2);
                    let size = if dirt { 16.0 } else { 3.0 };
                    add(kind(dirt), start, 1.0, &|t| {
                        let out = b + push(t) + sway(size, start, 1.0, t);
                        mix_of(edge(t), out, smoothstep(start, 0.95, t))
                    });
                }
                (None, None) if k != 0 && r(3) < 0.7 && !(side == sea && shore) => {
                    let (from, to) = (0.06 + 0.1 * r(4), 0.84 + 0.1 * r(5));
                    let peak = 50.0 + 95.0 * r(6);
                    add(RoadKind::Dirt, from, to, &|t| {
                        let u = ((t - from) / (to - from)).clamp(0.0, 1.0);
                        let out = smoothstep(0.0, 0.45, u) * smoothstep(1.0, 0.55, u);
                        edge(t) + out * (side * peak + sway(14.0, from, to, t))
                    });
                }
                _ => {}
            }
        }

        let mut section = Section {
            k,
            roads,
            props: Vec::new(),
            jumps: Vec::new(),
            strays: Vec::new(),
            loose: Vec::new(),
            base: None,
        };
        if let Some(kind) = kind {
            let z = section.middle(SECTION / 2.0);
            let up = match kind {
                BaseKind::Depot => 0.0,
                BaseKind::Checkpoint | BaseKind::Farm => {
                    let along = start + f64::from(SECTION / 2.0);
                    self.hills(self.mix(along), &section, along, SECTION / 2.0, z)
                }
            };
            section.base = Some(Placed {
                kind,
                z,
                right: yard > 0.0,
                up,
            });
        }
        self.furnish(&mut section);
        section.loose = self.put_loose(&section);
        section
    }

    /// Jumps, cars to take, signs, and things to look at.
    fn furnish(&self, section: &mut Section) {
        let k = section.k;
        let r = |salt: u32| self.r(k, 8, 200 + salt);
        let highway = &section.roads[0];
        let beside = |road: &Road, x: f32, off: f32| {
            let (z, slope) = road.at(x);
            let across = Vec2::new(-slope, 1.0).normalize();
            Vec2::new(x, z) + across * off
        };
        // Facing along the road.
        let ahead = |road: &Road, x: f32| -PI / 2.0 - road.at(x).1.atan();

        for (i, road) in section.roads.iter().enumerate().skip(1) {
            let i = i as u32 * 10;
            let long = road.end() - road.start();
            let side = matches!(road.kind, RoadKind::Dirt | RoadKind::Frontage);
            // Nobody sneaks around a checkpoint with a jump, or to a farm.
            let around = i == 10 && section.base.is_some_and(|b| b.kind != BaseKind::Depot);
            if !side || around || long < 300.0 || r(i) > 0.75 {
                continue;
            }
            let x = road.start() + long * mix_of(0.35, 0.65, r(i + 1));
            let (z, slope) = road.at(x);
            let back = if r(i + 2) < 0.5 { -1.0 } else { 1.0 };
            section.jumps.push(Jump {
                at: Vec2::new(x, z),
                towards: Vec2::new(1.0, slope).normalize() * back,
                size: Vec3::new(4.6, 1.5 + 0.7 * r(i + 3), 9.5),
            });
        }

        let free = |at: Vec2, room: f32, section: &Section| {
            section.off_road(at.x, at.y) > room
                && (8.0..SECTION - 8.0).contains(&at.x)
                && section
                    .base_land()
                    .is_none_or(|land| !land.inflate(room).contains(at))
        };
        if k == 0 {
            for (i, x) in [212.0, 221.0].into_iter().enumerate() {
                section.strays.push(Stray {
                    at: beside(highway, x, 9.5),
                    yaw: ahead(highway, x),
                    look: i as u8,
                });
            }
        } else if section.base.is_none() && r(60) < 0.8 {
            let road = &section.roads[(r(61) * section.roads.len() as f32) as usize];
            let x = mix_of(road.start(), road.end(), 0.25 + 0.5 * r(62));
            let side = if r(63) < 0.5 { -1.0 } else { 1.0 };
            let at = beside(road, x, side * (road.kind.half_width() + 3.0));
            if free(at, 1.5, section) {
                let look = [0, 1, depot::SPARE][(r(65) * 3.0) as usize % 3];
                section.strays.push(Stray {
                    at,
                    yaw: ahead(road, x) + (r(64) - 0.5) * 1.2,
                    look,
                });
            }
        }

        let mut props = Vec::new();
        for (depot, x, from) in [(k + 1, SECTION - 110.0, 0.0), (k - 1, 110.0, PI)] {
            if self.has_big(depot) {
                let farm = self.has_farm(depot);
                let right = self.yard_side(depot) > 0.0;
                let off = if right { 11.0 } else { -11.0 };
                props.push(Prop {
                    kind: PropKind::Sign { right, farm },
                    at: beside(highway, x, off),
                    yaw: ahead(highway, x) + from,
                });
            }
        }
        if section.base_of(BaseKind::Checkpoint).is_some() {
            for (x, side) in [(SECTION / 2.0 - 230.0, 1.0), (SECTION / 2.0 + 230.0, -1.0)] {
                props.push(Prop {
                    kind: PropKind::Stop,
                    at: beside(highway, x, side * 9.0),
                    yaw: ahead(highway, x) + if side > 0.0 { 0.0 } else { PI },
                });
            }
        }
        if highway.kind == RoadKind::Highway {
            for i in 0..12 {
                let x = 32.0 + i as f32 * 64.0;
                props.push(Prop {
                    kind: PropKind::Pole,
                    at: beside(highway, x, -12.0),
                    yaw: ahead(highway, x),
                });
            }
        }
        for i in 0..3 {
            let r = |salt: u32| r(80 + i * 10 + salt);
            let x = 40.0 + (SECTION - 80.0) * r(0);
            let side = if r(1) < 0.5 { -1.0 } else { 1.0 };
            let from = if r(2) < 0.5 { 0.0 } else { PI };
            if r(3) < 0.5 {
                props.push(Prop {
                    kind: PropKind::Billboard,
                    at: beside(highway, x, side * 17.0),
                    yaw: ahead(highway, x) + from + (r(4) - 0.5) * 0.5,
                });
            }
        }
        self.landmarks(section, &mut props);
        for prop in props {
            let room = match prop.kind {
                PropKind::Pole | PropKind::Sign { .. } | PropKind::Stop => 1.5,
                PropKind::Billboard => 5.0,
                kind => kind.radius() + 1.5,
            };
            let clear = section
                .strays
                .iter()
                .all(|s| s.at.distance(prop.at) > room + 4.0)
                && section
                    .props
                    .iter()
                    .all(|p| p.at.distance(prop.at) > room + p.kind.radius());
            if clear && free(prop.at, room, section) {
                section.props.push(prop);
            }
        }
    }

    /// Things to drive through: a few groups in every section.
    fn put_loose(&self, section: &Section) -> Vec<Loose> {
        let mut out: Vec<Loose> = Vec::new();
        // The start is for finding a car, and at a base nobody wants noise.
        if section.k == 0 || section.base.is_some() {
            return out;
        }
        let start = section_start(section.k);
        for group in 0..4 {
            let r = |salt: u32| self.r(section.k, group, 500 + salt);
            let middle = SECTION * (group as f32 + 0.25 + 0.5 * r(0)) / 4.0;
            let mix = self.mix(start + f64::from(middle));
            let biome = if r(1) < mix.t { mix.to } else { mix.from };
            let (kind, row, count, gap) = LooseKind::groups(biome)[(r(2) * 4.0) as usize % 4];
            let road = &section.roads[(r(3) * section.roads.len() as f32) as usize];
            let (side, half) = (if r(4) < 0.5 { -1.0 } else { 1.0 }, road.kind.half_width());
            // The lane that a line of them stands in.
            let lane = side * half * 0.45;
            for i in 0..count {
                let r = |salt: u32| self.r(section.k, group * 32 + i, 510 + salt);
                let n = i as f32 - (count - 1) as f32 / 2.0;
                let (ahead, across, turn) = match row {
                    Row::Edge => (n * gap, side * (half + 1.7), 0.0),
                    Row::Across => (n * 0.2, n * gap, PI / 2.0 + (r(0) - 0.5) * 0.3),
                    Row::Lane => (n * gap, lane + (r(0) - 0.5) * 2.0, r(1) * TAU),
                    Row::Pile => (
                        (i / 3) as f32 * gap,
                        lane + ((i % 3) as f32 - 1.0) * gap,
                        (r(1) - 0.5) * 0.6,
                    ),
                };
                let x = middle + ahead;
                if x < road.start().max(8.0) || x > road.end().min(SECTION - 8.0) {
                    continue;
                }
                let (z, slope) = road.at(x);
                let at = Vec2::new(x, z) + Vec2::new(-slope, 1.0).normalize() * across;
                // Beside one road may be on another.
                let clear = (row != Row::Edge || section.off_road(at.x, at.y) > 0.6)
                    && section.strays.iter().all(|s| s.at.distance(at) > 5.0)
                    && section.jumps.iter().all(|j| j.at.distance(at) > 14.0)
                    && section
                        .props
                        .iter()
                        .all(|p| p.at.distance(at) > p.kind.radius() + kind.radius() + 0.3);
                if clear {
                    let yaw = -slope.atan() + turn;
                    out.push(Loose { kind, at, yaw });
                }
            }
        }
        out
    }

    /// The things to drive through on a tile, from the tile's corner.
    pub fn loose(&self, tile: IVec2) -> Vec<(LooseKind, Transform)> {
        let start = f64::from(tile.x) * f64::from(TILE);
        let (k, x0) = split(start);
        let section = self.section(k);
        let corner = Vec2::new(x0, tile.y as f32 * TILE);
        let land = Rect::from_corners(corner, corner + TILE);
        let on = section.loose.iter().filter(|l| within(land, l.at));
        on.map(|l| {
            let at = l.at - corner;
            let up = self.height(section_start(k) + f64::from(l.at.x), l.at.y);
            let turn = Quat::from_rotation_y(l.yaw);
            let at = Transform::from_xyz(at.x, up, at.y).with_rotation(turn);
            (l.kind, at)
        })
        .collect()
    }

    /// Buildings and other things that belong to the biome.
    fn landmarks(&self, section: &Section, props: &mut Vec<Prop>) {
        use PropKind::*;
        let start = section_start(section.k);
        for (i, (kind, home, chance, near, far)) in LANDMARKS.into_iter().enumerate() {
            let r = |salt: u32| self.r(section.k, i as i32, 400 + salt);
            let mut left = (chance + r(0)) as i32;
            for n in (0..10).map(|n| 10 + n * 4) {
                if left == 0 {
                    break;
                }
                let x = 24.0 + r(n) * (SECTION - 48.0);
                let along = start + f64::from(x);
                let mix = self.mix(along);
                if mix.share(home) < 0.6 {
                    continue;
                }
                let sea = self.sea_side();
                let side = match kind {
                    Boat | Lighthouse => sea,
                    _ if home == Biome::Coast => -sea,
                    _ if r(n + 1) < 0.5 => -1.0,
                    _ => 1.0,
                };
                let z = section.middle(x) + side * mix_of(near, far, r(n + 2));
                let spot = self.spot_in(section, along, x, z);
                let radius = kind.radius();
                let step = radius * 0.7;
                let up = |a: f32, b: f32| {
                    self.spot_in(section, along + f64::from(a), x + a, z + b)
                        .height
                };
                let around = [up(-step, 0.0), up(step, 0.0), up(0.0, -step), up(0.0, step)];
                let low = around.into_iter().fold(spot.height, f32::min);
                let high = around.into_iter().fold(spot.height, f32::max);
                let good = match kind {
                    Boat => high < WATER - 2.0,
                    // Their feet reach this far into the ground.
                    Turbine | Lookout => high - low < 1.6,
                    _ => high - low < 0.9,
                };
                let dry = kind == Boat || mix.sea() == 0.0 || low > WATER + 1.0;
                let others = props.iter().filter(|p| p.kind.radius() > 2.0);
                let crowded = others
                    .into_iter()
                    .any(|p| p.at.distance(Vec2::new(x, z)) < p.kind.radius() + radius + 4.0);
                if !good || !dry || crowded || spot.off_road < radius + 2.0 {
                    continue;
                }
                left -= 1;
                props.push(Prop {
                    kind,
                    at: Vec2::new(x, z),
                    // Fronts face the road, turbines the wind.
                    yaw: match kind {
                        Turbine => 0.6,
                        Boat | Lookout => r(n + 3) * TAU,
                        _ if side > 0.0 => 0.0,
                        _ => PI,
                    },
                });
            }
        }
    }

    /// Where the base of a section is, from this device's zero.
    pub fn site(&self, k: i32, origin: &Origin) -> Option<Site> {
        let Placed { kind, z, right, up } = self.section(k).base?;
        let start = origin.local(section_start(k));
        // The middle of the plan's land is at x = 104.
        let middle = (DEPOT_FROM + DEPOT_TO) / 2.0;
        let turned = if right { -1.0 } else { 1.0 };
        Some(Site {
            kind,
            section: k,
            x: match kind {
                BaseKind::Depot => start + middle - turned * 104.0,
                BaseKind::Checkpoint | BaseKind::Farm => start + SECTION / 2.0,
            },
            y: up,
            z: match kind {
                BaseKind::Depot => z + turned * HIGHWAY_ON_PLAN,
                BaseKind::Checkpoint | BaseKind::Farm => z,
            },
            turned: right,
            biome: self.mix(section_start(k) + f64::from(middle)).most(),
        })
    }

    /// What decides the colour of the ground at a place on a depot's plan, and
    /// where it is on the map.
    pub fn look_at_depot(&self, k: i32, plan: Vec2) -> (Vec2, Look) {
        let section = self.section(k);
        let at = section
            .base
            .map_or(plan, |base| off_plan(plan, base.z, base.right));
        let along = section_start(k) + f64::from(at.x);
        let look = Look {
            off_road: section.off_road(at.x, at.y),
            height: depot::height(plan),
            base: 0.0,
            worn: f32::MAX,
            mix: self.mix_at(along, at.y),
            field: None,
        };
        (Vec2::new((along % 8192.0) as f32, at.y), look)
    }

    /// Where player `id` comes back to at a base.
    pub fn start_at(&self, site: &Site, id: u8, origin: &Origin) -> Vec3 {
        self.on_site(site, (site.plan().start)(id), origin)
    }

    /// The ground at a place on a base's plan, also beyond its own land.
    pub fn on_site(&self, site: &Site, at: Vec2, origin: &Origin) -> Vec3 {
        let at = site.place(at, 0.0);
        self.on_ground(origin.along(at.x), at.z, origin)
    }

    /// The gentle hills that roads lie on. Level at a base.
    fn low(&self, section: &Section, along: f64, x: f32, z: f32) -> f32 {
        self.low_in(self.mix(along), section, along, x, z)
    }

    fn low_in(&self, mix: Blend, section: &Section, along: f64, x: f32, z: f32) -> f32 {
        let land = section.base_land();
        let level = land.map_or(1.0, |land| {
            smoothstep(0.0, LEVEL, distance(land, Vec2::new(x, z)))
        });
        let up = section.base.map_or(0.0, |b| b.up);
        if level == 0.0 {
            return up;
        }
        mix_of(up, self.hills(mix, section, along, x, z), level)
    }

    /// The same without any base.
    fn hills(&self, mix: Blend, section: &Section, along: f64, x: f32, z: f32) -> f32 {
        let mut hills =
            13.0 * self.noise(along, z, 520.0, 11) + 4.0 * self.noise(along, z, 190.0, 12);
        // By the sea they are low before there is any water.
        let shore = mix.shore();
        let inland = if mix.from == Biome::Coast {
            mix.to
        } else {
            mix.from
        };
        hills *= if shore > 0.0 {
            mix_of(inland.hills(), Biome::Coast.hills(), shore)
        } else {
            mix.blend(Biome::hills)
        };
        let mountain = mix.share(Biome::Mountain) * (1.0 - shore);
        if mountain > 0.0 {
            // Side roads climb the slope that the highway runs along.
            let u = z - section.middle(x);
            let up = u.signum() * (u.abs() - 34.0).clamp(0.0, 320.0);
            hills += mountain * 0.09 * self.uphill(along) * up;
        }
        hills
    }

    /// In the mountains, which side of the highway is uphill, from -1 to 1.
    fn uphill(&self, along: f64) -> f32 {
        (self.noise(along, 0.0, 900.0, 19) * 3.5).clamp(-1.0, 1.0)
    }

    /// What is at a place. The ground is made of flat triangles, so it can be
    /// a little off this.
    pub fn spot(&self, along: f64, z: f32) -> Spot {
        let (k, x) = split(along);
        let section = self.section(k);
        self.spot_in(&section, along, x, z)
    }

    fn spot_in(&self, section: &Section, along: f64, x: f32, z: f32) -> Spot {
        self.spot_of(self.mix(along), section, along, x, z)
    }

    fn spot_of(&self, mix: Blend, section: &Section, along: f64, x: f32, z: f32) -> Spot {
        let off_road = section.off_road(x, z);
        let mut clear = off_road;
        let mut ridge = (0.0, 0.0);
        if let (Some(land), Some(base)) = (section.base_land(), section.base) {
            let at = Vec2::new(x, z);
            match base.kind {
                BaseKind::Checkpoint => ridge = self.ridge(&base, along, at),
                BaseKind::Farm => ridge = section.on_farm(at).map_or(ridge, farm::hill),
                BaseKind::Depot if land.contains(at) => {
                    return Spot {
                        height: depot::height(on_plan(at, base.z, base.right)),
                        off_road,
                    };
                }
                BaseKind::Depot => {}
            }
            clear = clear.min(distance(land, at));
        }
        let mut height = self.low_in(mix, section, along, x, z);
        let mut rim = 90.0 * smoothstep(RIM, RIM + 260.0, (z - MIDDLE).abs()).powi(2);
        // Beside the roads it gets rough.
        if clear > 4.5 {
            let u = z - section.middle(x);
            for biome in [mix.from, mix.to] {
                let share = if mix.from == mix.to {
                    0.5
                } else {
                    mix.share(biome)
                };
                if share == 0.0 {
                    continue;
                }
                let mut rough = self.rough(biome, along, z, u);
                if rough < 0.0 && biome != Biome::Coast {
                    // No holes for the sea to run into.
                    rough *= 1.0 - mix.shore();
                }
                height += share * smoothstep(4.5, biome.room(), clear) * rough * (1.0 - ridge.1);
            }
            height += ridge.0 * ridge.1 * smoothstep(4.5, 26.0, clear);
            let sea = mix.sea();
            if sea > 0.0 {
                let out = u * self.sea_side() + 16.0 * self.noise(along, z, 140.0, 20);
                let open = sea * smoothstep(8.0, 70.0, out);
                height = mix_of(height, SEA_BED, open * smoothstep(4.5, 20.0, clear));
                rim *= 1.0 - open;
            }
        }
        height += rim;
        Spot { height, off_road }
    }

    /// The ridge beside a checkpoint: its height, and how much of the ground is
    /// ridge instead of whatever would be there. It rises away from the road,
    /// so that its top looks over all of its slope.
    fn ridge(&self, base: &Placed, along: f64, at: Vec2) -> (f32, f32) {
        let out = (at.y - base.z) * if base.right { 1.0 } else { -1.0 };
        let long = (at.x - SECTION / 2.0).abs();
        let there = smoothstep(190.0, 120.0, long)
            * smoothstep(8.0, 20.0, out)
            * smoothstep(checkpoint::TRACK + 40.0, checkpoint::TRACK, out);
        let up = 11.5 * smoothstep(16.0, checkpoint::RIDGE, out);
        (up + 0.6 * self.noise(along, at.y, 23.0, 27), there)
    }

    /// How a biome's ground rises and falls away from the roads. `u` is how
    /// far the place is from the middle of the highway.
    fn rough(&self, biome: Biome, along: f64, z: f32, u: f32) -> f32 {
        let noise = |size, salt| self.noise(along, z, size, salt);
        match biome {
            Biome::Desert => {
                let dunes = 2.2 * noise(74.0, 13) + 0.7 * noise(23.0, 14);
                let big = noise(240.0, 15);
                let mesas = 27.0 * smoothstep(0.28, 0.4, big) + 9.0 * smoothstep(0.5, 0.58, big);
                // Some stretches are canyons.
                let canyon = smoothstep(0.0, 0.35, self.noise(along, 0.0, 1700.0, 16));
                let steps = if canyon > 0.0 {
                    let n = noise(160.0, 17) + 0.3 * noise(57.0, 18);
                    15.0 * smoothstep(-0.4, -0.26, n) + 14.0 * smoothstep(0.02, 0.14, n)
                } else {
                    0.0
                };
                dunes + 1.5 + mesas + canyon * steps
            }
            Biome::Farm => 11.0 * (noise(210.0, 21) + 0.35) + 1.5 * noise(70.0, 22),
            Biome::Mountain => {
                let slope = (u * self.uphill(along) * 0.3).clamp(-30.0, 80.0);
                let peaks = 34.0 * smoothstep(0.2, 0.6, noise(230.0, 23));
                slope + peaks + 13.0 * noise(90.0, 24) + 3.0
            }
            Biome::Coast => {
                let inland = -u * self.sea_side() - 16.0 * noise(140.0, 20);
                let cliffs = 30.0 * smoothstep(50.0, 120.0, inland);
                cliffs * (1.0 + 0.5 * noise(120.0, 25)) + 1.2 * noise(40.0, 26)
            }
        }
    }

    /// Where there is sea along the road: the direction to it across the
    /// highway, or 0. Only the ground says how deep it is.
    pub fn sea(&self, along: f64) -> f32 {
        if self.mix(along).sea() > 0.0 {
            self.sea_side()
        } else {
            0.0
        }
    }

    /// The field at a place, and whether the place is on the lane beside it.
    fn field(&self, along: f64, z: f32) -> Option<(Field, bool)> {
        let (i, j) = ((along / f64::from(FIELD.x)).floor(), (z / FIELD.y).floor());
        let corner = (i * f64::from(FIELD.x), j * FIELD.y);
        let middle = (
            corner.0 + f64::from(FIELD.x) / 2.0,
            corner.1 + FIELD.y / 2.0,
        );
        // Whole fields come and go, never half of one.
        let mix = self.mix(middle.0);
        if mix.share(Biome::Farm) == 0.0 {
            return None;
        }
        if self.patchy(mix, middle.0, middle.1).most() != Biome::Farm {
            return None;
        }
        let kind = match (self.r(i as i32, j as i32, 76) * 9.0) as i32 {
            0 | 1 => Field::Wheat,
            2..=4 => Field::Corn,
            5 => Field::Sunflowers,
            6 => Field::Ploughed,
            _ => Field::Pasture,
        };
        let lane = along - corner.0 < f64::from(PATCH) || z - corner.1 < PATCH;
        Some((kind, lane))
    }

    /// What stands in the square of crops at a place.
    fn crop(&self, section: &Section, along: f64, x: f32, z: f32) -> Option<Field> {
        let at = Vec2::new(x, z);
        if section.base_of(BaseKind::Farm).is_some()
            && section.base_land().is_some_and(|land| land.contains(at))
        {
            // Its own corn, by whole squares.
            let middle = ((at / PATCH).floor() + 0.5) * PATCH;
            let corn = farm::has_corn(section.on_farm(middle)?)
                && section.off_road(middle.x, middle.y) > PATCH / 2.0;
            return corn.then_some(Field::Corn);
        }
        let (field, lane) = self.field(along, z)?;
        let half = PATCH * 0.7;
        let clear = !lane
            && field.tall() > 0.0
            && section.off_road(x, z) > 4.0 + half
            && section
                .base_land()
                .is_none_or(|land| distance(land, at) > 2.0 + half)
            && section
                .props
                .iter()
                .all(|p| p.at.distance(at) > p.kind.radius() + 2.0 + half)
            && section
                .strays
                .iter()
                .all(|s| s.at.distance(at) > 4.0 + half)
            && (z - MIDDLE).abs() < RIM
            && !section.is_lookout(at);
        if !clear {
            return None;
        }
        // Nobody ploughs a bank.
        let up = |a: f32, b: f32| {
            self.spot_in(section, along + f64::from(a), x + a, z + b)
                .height
        };
        let rise = |a: f32, b: f32| (up(a, b) - up(-a, -b)).abs() / PATCH;
        let half = PATCH / 2.0;
        (rise(half, 0.0) < STEEPEST_FIELD && rise(0.0, half) < STEEPEST_FIELD).then_some(field)
    }

    /// The crops on a tile, from the tile's corner.
    pub fn crops(&self, tile: IVec2) -> Vec<(Field, Transform)> {
        let start = f64::from(tile.x) * f64::from(TILE);
        let farm = |x: f32| self.mix(start + f64::from(x)).share(Biome::Farm) > 0.0;
        // As far as a field can reach that has its middle in the farmland.
        if !farm(-FIELD.x) && !farm(TILE + FIELD.x) {
            return Vec::new();
        }
        let (k, x0) = split(start);
        let section = self.section(k);
        let z0 = tile.y as f32 * TILE;
        let n = (TILE / PATCH) as i32;
        let mut out = Vec::new();
        for (i, j) in (0..n).flat_map(|j| (0..n).map(move |i| (i, j))) {
            let [dx, dz] = [i, j].map(|v| (v as f32 + 0.5) * PATCH);
            let along = start + f64::from(dx);
            let Some(field) = self.crop(&section, along, x0 + dx, z0 + dz) else {
                continue;
            };
            let up = |a: f32, b: f32| {
                self.spot_in(&section, along + f64::from(a), x0 + dx + a, z0 + dz + b)
                    .height
            };
            let step = PATCH / 2.0 - 0.01;
            let [w, e, n, s] = [up(-step, 0.0), up(step, 0.0), up(0.0, -step), up(0.0, step)];
            let normal = Vec3::new(w - e, PATCH, n - s).normalize();
            let half_turns = (self.r(tile.x * 16 + i, tile.y * 16 + j, 77) * 2.0) as i32 as f32;
            let at = Transform::from_xyz(dx, (w + e + n + s) / 4.0, dz).with_rotation(
                Quat::from_rotation_arc(Vec3::Y, normal) * Quat::from_rotation_y(half_turns * PI),
            );
            out.push((field, at));
        }
        out
    }

    /// Whether crops hide one point from the other. Both are near `origin`.
    pub fn is_screened(&self, from: Vec3, to: Vec3, origin: &Origin) -> bool {
        if self.mix(origin.along(to.x)).share(Biome::Farm) == 0.0 {
            return false;
        }
        const STEP: f32 = 1.5;
        let way = to - from;
        let steps = (way.length() / STEP) as i32;
        let mut hidden = 0.0;
        // From the one who hides: crops are most often close to them.
        for i in 0..steps {
            let at = to - way * ((i as f32 + 0.5) / steps as f32);
            let along = origin.along(at.x);
            let (k, x) = split(along);
            let section = self.section(k);
            if let Some(field) = self.crop(&section, along, x, at.z)
                && at.y < self.spot_in(&section, along, x, at.z).height + field.tall()
            {
                hidden += STEP;
                if hidden > 4.0 {
                    return true;
                }
            }
        }
        false
    }

    pub fn height(&self, along: f64, z: f32) -> f32 {
        self.spot(along, z).height
    }

    /// The middle of the lane on the right for somebody who drives towards +X,
    /// or towards -X. Where the highway splits, that is the half on the right.
    pub fn lane(&self, along: f64, forwards: bool) -> f32 {
        let (k, x) = split(along);
        let section = self.section(k);
        let side = if forwards { 1.0 } else { -1.0 };
        match section.roads[0].kind {
            RoadKind::Half => section.roads[usize::from(forwards)].at(x).0,
            _ => section.roads[0].at(x).0 + side * 3.0,
        }
    }

    /// Whether each way of the highway has a road of its own here.
    pub fn highway_splits(&self, along: f64) -> bool {
        self.section(split(along).0).roads[0].kind == RoadKind::Half
    }

    /// Where player `id` starts: beside the first cars.
    pub fn start(&self, id: u8, origin: &Origin) -> Vec3 {
        let along = 208.0 + f64::from(id) * 9.0;
        let z = self.section(0).roads[0].at(along as f32).0 + 12.6;
        self.on_ground(along, z, origin)
    }

    /// On foot beside the highway, not far from here.
    pub fn beside_road(&self, along: f64, origin: &Origin) -> Vec3 {
        self.on_ground(along, self.lane(along, true) + 8.0, origin)
    }

    pub fn on_ground(&self, along: f64, z: f32, origin: &Origin) -> Vec3 {
        Vec3::new(origin.local(along), self.height(along, z), z)
    }

    /// Whether a tile has some of a depot's land in it. Such a tile must have
    /// small cells, which end where the depot's own ground begins.
    pub fn meets_depot(&self, tile: IVec2) -> bool {
        let (k, x) = split(f64::from(tile.x) * f64::from(TILE));
        let from = Vec2::new(x, tile.y as f32 * TILE);
        let tile = Rect::from_corners(from, from + TILE);
        self.section(k)
            .depot_land()
            .is_some_and(|land| !land.intersect(tile).is_empty())
    }

    /// The ground of a tile, from the tile's corner. `coarse` is how many
    /// [`CELL`]s wide a cell is: 1, 2 or 4.
    pub fn ground(&self, tile: IVec2, coarse: usize) -> Vec<Face> {
        let step = CELL * coarse as f32;
        let n = (TILE / step) as usize;
        let start = f64::from(tile.x) * f64::from(TILE);
        let z0 = tile.y as f32 * TILE;
        let (k, x0) = split(start);
        let own = self.section(k);
        let next = self.section(k + 1);
        let mut corners = Vec::with_capacity((n + 1) * (n + 1));
        let mut heights = Vec::with_capacity((n + 1) * (n + 1));
        let mut looks = Vec::with_capacity((n + 1) * (n + 1));
        for j in 0..=n {
            for i in 0..=n {
                let (dx, dz) = (i as f32 * step, j as f32 * step);
                let along = start + f64::from(dx);
                // The far edge may belong to the next section.
                let (section, x) = if x0 + dx < SECTION {
                    (&own, x0 + dx)
                } else {
                    (&next, 0.0)
                };
                let mix = self.mix(along);
                let mut spot = self.spot_of(mix, section, along, x, z0 + dz);
                heights.push(spot.height);
                let field = self.field(along, z0 + dz);
                looks.push(Look {
                    off_road: spot.off_road,
                    height: spot.height,
                    base: section
                        .base_land()
                        .map_or(f32::MAX, |land| distance(land, Vec2::new(x, z0 + dz))),
                    worn: worn(section, Vec2::new(x, z0 + dz)),
                    mix: self.patchy(mix, along, z0 + dz),
                    // Lanes are too narrow for big triangles.
                    field: field.filter(|f| !f.1 || coarse > 1).map(|f| f.0),
                });
                if coarse > 1 && spot.off_road < step {
                    // Big triangles must not stick out through the road.
                    spot.height -= 0.12 * step;
                }
                corners.push(Vec3::new(dx, spot.height, dz));
            }
        }
        // From the heights on both sides, some of which are on other tiles.
        let height = |i: i32, j: i32| {
            let (side, inside) = (n as i32 + 1, 0..=n as i32);
            if inside.contains(&i) && inside.contains(&j) {
                heights[(j * side + i) as usize]
            } else {
                self.height(start + f64::from(i as f32 * step), z0 + j as f32 * step)
            }
        };
        let normals: Vec<Vec3> = (0..=n as i32)
            .flat_map(|j| (0..=n as i32).map(move |i| (i, j)))
            .map(|(i, j)| {
                let x = height(i - 1, j) - height(i + 1, j);
                let z = height(i, j - 1) - height(i, j + 1);
                Vec3::new(x, 2.0 * step, z).normalize()
            })
            .collect();
        let land = own.depot_land();
        let mut out = Vec::with_capacity(2 * n * n);
        for j in 0..n {
            for i in 0..n {
                let middle = Vec2::new(x0 + (i as f32 + 0.5) * step, z0 + (j as f32 + 0.5) * step);
                if land.is_some_and(|land| land.contains(middle)) {
                    continue;
                }
                let [a, b, c, d] =
                    [(0, 0), (0, 1), (1, 1), (1, 0)].map(|(p, q)| (j + q) * (n + 1) + i + p);
                // Not all cut the same way, which would look like corduroy.
                let faces = if (i + j) % 2 == 0 {
                    [[a, b, c], [a, c, d]]
                } else {
                    [[a, b, d], [b, c, d]]
                };
                out.extend(faces.map(|f| Face {
                    corners: f.map(|c| corners[c]),
                    normals: f.map(|c| normals[c]),
                    looks: f.map(|c| looks[c]),
                }));
            }
        }
        out
    }

    /// The sea on a tile, from the tile's corner, as triangles.
    pub fn water(&self, tile: IVec2) -> Vec<[Shallow; 3]> {
        const STEP: f32 = 8.0;
        let start = f64::from(tile.x) * f64::from(TILE);
        let sea = |x: f32| self.sea(start + f64::from(x));
        let side = [0.0, TILE / 2.0, TILE].map(sea).iter().sum::<f32>();
        let (k, x0) = split(start);
        let section = self.section(k);
        let z0 = tile.y as f32 * TILE;
        // Not on the other side of the highway, where a low place stays dry.
        let far = [0.0, TILE].map(|z| (z0 + z - section.middle(x0)) * side);
        if side == 0.0 || far[0].max(far[1]) < 0.0 {
            return Vec::new();
        }
        let n = (TILE / STEP) as usize;
        let mut corners: Vec<Shallow> = Vec::with_capacity((n + 1) * (n + 1));
        for (i, j) in (0..=n).flat_map(|j| (0..=n).map(move |i| (i, j))) {
            let [dx, dz] = [i, j].map(|v| v as f32 * STEP);
            let deep = WATER - self.height(start + f64::from(dx), z0 + dz);
            corners.push((Vec3::new(dx, WATER, dz), deep));
        }
        let mut out = Vec::new();
        for (i, j) in (0..n).flat_map(|j| (0..n).map(move |i| (i, j))) {
            let [a, b, c, d] =
                [(0, 0), (0, 1), (1, 1), (1, 0)].map(|(p, q)| (j + q) * (n + 1) + i + p);
            for f in [[a, b, c], [a, c, d]] {
                if f.iter().any(|c| corners[*c].1 > -0.5) {
                    out.push(f.map(|c| corners[c]));
                }
            }
        }
        out
    }

    /// The roads on a tile, from the tile's corner.
    pub fn strips(&self, tile: IVec2, coarse: usize) -> Vec<Strip> {
        let start = f64::from(tile.x) * f64::from(TILE);
        let (k, x0) = split(start);
        let section = self.section(k);
        let first = (x0 / CELL).round() as usize;
        let last = first + (TILE / CELL) as usize;
        let z0 = tile.y as f32 * TILE;
        let mut out = Vec::new();
        for road in &section.roads {
            let half = road.kind.half_width();
            let across = |cell: usize| {
                let n = cell - road.from;
                let slope = road.slope(n);
                let side = Vec2::new(-slope, 1.0) / (1.0 + slope * slope).sqrt() * half;
                let middle = Vec2::new(cell as f32 * CELL, road.z[n]);
                [-1.0, 0.0, 1.0].map(|s| {
                    let at = middle + side * s;
                    let along = start + f64::from(at.x - x0);
                    let mut lift = road.kind.lift();
                    if road.kind == RoadKind::Loop {
                        // Down to the level of the depot's own road.
                        let near = (DEPOT_FROM - at.x).max(at.x - DEPOT_TO);
                        lift *= (near / 16.0).clamp(0.15, 1.0);
                    }
                    let up = self.low(&section, along, at.x, at.y) + lift;
                    Vec3::new(at.x - x0, up, at.y - z0)
                })
            };
            let (from, to) = (
                road.from.max(first),
                (road.from + road.z.len() - 1).min(last),
            );
            let mut cell = from;
            while cell < to {
                let end = ((cell / coarse + 1) * coarse).min(to);
                let middle = (road.z[cell - road.from] + road.z[end - road.from]) / 2.0;
                let x = cell as f32 * CELL;
                let in_depot = road.kind == RoadKind::Loop && (DEPOT_FROM..DEPOT_TO).contains(&x);
                if (middle / TILE).floor() as i32 == tile.y && !in_depot {
                    out.push(Strip {
                        kind: road.kind,
                        from: across(cell),
                        to: across(end),
                        n: cell as i32,
                    });
                }
                cell = end;
            }
        }
        out
    }

    /// What grows and lies about on a tile, from the tile's corner.
    pub fn plants(&self, tile: IVec2) -> Vec<(Plant, Transform)> {
        let start = f64::from(tile.x) * f64::from(TILE);
        let (k, x0) = split(start);
        let section = self.section(k);
        let z0 = tile.y as f32 * TILE;
        let most = |of: &dyn Fn(Biome) -> i32| {
            let ends = [0.0, TILE].map(|x| self.mix(start + f64::from(x)));
            let all = ends.iter().flat_map(|m| [of(m.from), of(m.to)]);
            all.max().unwrap_or_default()
        };
        (0..most(&Biome::plants))
            .filter_map(|i| {
                let r = |salt: u32| self.r(tile.x * 199 + i, tile.y, 300 + salt);
                let (dx, dz) = (r(0) * TILE, r(1) * TILE);
                let at = Vec2::new(x0 + dx, z0 + dz);
                let along = start + f64::from(dx);
                let mix = self.mix_at(along, at.y);
                let biome = if r(5) < mix.t { mix.to } else { mix.from };
                if i >= biome.plants() {
                    return None;
                }
                let plant = Plant::of(biome, r(2))?;
                let room = if plant.is_tree() { 6.0 } else { 5.0 };
                let clear = section.off_road(at.x, at.y) > room
                    && section
                        .base_land()
                        .is_none_or(|land| distance(land, at) > 2.0)
                    && section
                        .props
                        .iter()
                        .all(|p| p.at.distance(at) > p.kind.radius() + 3.5)
                    && section.strays.iter().all(|s| s.at.distance(at) > 7.0)
                    && (at.y - MIDDLE).abs() < RIM + 40.0
                    && !(plant.is_tree() && section.is_lookout(at))
                    // Fields are kept clear, but not the lanes between them.
                    && self
                        .field(along, at.y)
                        .is_none_or(|(f, lane)| lane || f == Field::Pasture);
                if !clear {
                    return None;
                }
                let height = |dx: f32, dz: f32| {
                    self.spot_in(&section, along + f64::from(dx), at.x + dx, at.y + dz)
                        .height
                };
                let up = height(0.0, 0.0);
                if up < WATER + 0.7 && self.sea(along) != 0.0 {
                    return None;
                }
                let steep = Vec2::new(height(1.5, 0.0) - up, height(0.0, 1.5) - up).length() / 1.5;
                let most = match plant {
                    Plant::Rock => 0.9,
                    Plant::Pine if biome == Biome::Mountain => 0.8,
                    _ => 0.5,
                };
                if steep > most {
                    return None;
                }
                let bigger = match plant {
                    Plant::Rock => 0.9,
                    Plant::Pine if biome == Biome::Mountain => 0.8,
                    _ => 0.45,
                };
                let at = Transform::from_xyz(dx, up - 0.15, dz)
                    .with_rotation(Quat::from_rotation_y(r(3) * TAU))
                    .with_scale(Vec3::splat(0.8 + r(4) * bigger));
                Some((plant, at))
            })
            .chain(self.cover(&section, start, x0, z0))
            .collect()
    }

    /// What is planted at a base: at a checkpoint rocks and bushes to hide behind,
    /// down from the ridge. The ones on a tile that starts there.
    fn cover(&self, section: &Section, start: f64, x0: f32, z0: f32) -> Vec<(Plant, Transform)> {
        let tile = Rect::new(x0, z0, x0 + TILE, z0 + TILE);
        if let Some(farm) = section.base_of(BaseKind::Farm) {
            let turned = if farm.right { -1.0 } else { 1.0 };
            let all = farm::PLANTS.into_iter().enumerate();
            return all
                .filter_map(|(i, (plant, plan, size))| {
                    let at =
                        Vec2::new(SECTION / 2.0, farm.z) + plan * Vec2::new(1.0, -1.0) * turned;
                    if !within(tile, at) {
                        return None;
                    }
                    let (dx, dz) = (at.x - x0, at.y - z0);
                    let spot = self.spot_in(section, start + f64::from(dx), at.x, at.y);
                    let at = Transform::from_xyz(dx, spot.height - 0.15, dz)
                        .with_rotation(Quat::from_rotation_y(i as f32 * 2.3))
                        .with_scale(Vec3::splat(size));
                    Some((plant, at))
                })
                .collect();
        }
        let Some(base) = section.base_of(BaseKind::Checkpoint) else {
            return Vec::new();
        };
        let side = if base.right { 1.0 } else { -1.0 };
        let r = |i: i32, salt: u32| self.r(section.k * 32 + i, 9, 340 + salt);
        (0..18)
            .filter_map(|i| {
                // In three rows, the last one along the top.
                let (row, n) = (i / 6, i % 6);
                let x = (n as f32 - 2.5 + 0.5 * (row % 2) as f32 + 0.6 * r(i, 0)) * 13.0;
                let out = [26.0, 42.0, 60.0][row as usize] + 6.0 * r(i, 1);
                let at = Vec2::new(SECTION / 2.0 + x, base.z + side * out);
                if !tile.contains(at) || at.x == tile.max.x || at.y == tile.max.y {
                    return None;
                }
                let plant = if (i + row) % 3 == 0 {
                    Plant::Bush
                } else {
                    Plant::Rock
                };
                let (dx, dz) = (at.x - x0, at.y - z0);
                let spot = self.spot_in(section, start + f64::from(dx), at.x, at.y);
                let at = Transform::from_xyz(dx, spot.height - 0.15, dz)
                    .with_rotation(Quat::from_rotation_y(r(i, 2) * TAU))
                    .with_scale(Vec3::splat(1.1 + 0.5 * r(i, 3)));
                Some((plant, at))
            })
            .collect()
    }

    /// Tufts of grass on a tile, from the tile's corner. Only to look at.
    pub fn grass(&self, tile: IVec2) -> Vec<(Blend, Transform)> {
        let start = f64::from(tile.x) * f64::from(TILE);
        let (k, x0) = split(start);
        let section = self.section(k);
        let z0 = tile.y as f32 * TILE;
        let ends = [0.0, TILE].map(|x| self.mix(start + f64::from(x)));
        let most = ends.iter().flat_map(|m| [m.from.grass(), m.to.grass()]);
        (0..most.max().unwrap_or_default())
            .filter_map(|i| {
                let r = |salt: u32| self.r(tile.x * 199 + i, tile.y, 320 + salt);
                let (dx, dz) = (r(0) * TILE, r(1) * TILE);
                let (x, z) = (x0 + dx, z0 + dz);
                let along = start + f64::from(dx);
                let mix = self.mix_at(along, z);
                if i as f32 >= mix.blend(|b| b.grass() as f32) {
                    return None;
                }
                let bare = self
                    .field(along, z)
                    .is_some_and(|(f, lane)| !lane && f != Field::Pasture);
                let at = Vec2::new(x, z);
                let cleared = section.base.is_some_and(|base| {
                    section.base_land().is_some_and(|land| land.contains(at))
                        && !match base.kind {
                            BaseKind::Depot => depot::has_grass(on_plan(at, base.z, base.right)),
                            BaseKind::Checkpoint => false,
                            BaseKind::Farm => section.on_farm(at).is_some_and(farm::has_grass),
                        }
                });
                let spot = self.spot_in(&section, along, x, z);
                let wet = spot.height < WATER + 1.5 && self.sea(along) != 0.0;
                if bare || cleared || wet || spot.off_road < 1.2 {
                    return None;
                }
                let at = Transform::from_xyz(dx, spot.height - 0.05, dz)
                    .with_rotation(Quat::from_rotation_y(r(2) * TAU))
                    .with_scale(Vec3::splat(0.8 + 0.8 * r(3)));
                Some((mix, at))
            })
            .collect()
    }

    /// The jumps on a tile, from the tile's corner.
    pub fn jumps(&self, tile: IVec2) -> Vec<crate::course::Ramp> {
        let start = f64::from(tile.x) * f64::from(TILE);
        let (k, x0) = split(start);
        let section = self.section(k);
        let corner = Vec2::new(x0, tile.y as f32 * TILE);
        let land = Rect::from_corners(corner, corner + TILE);
        let up = |at: Vec2| {
            let along = section_start(k) + f64::from(at.x);
            let at3 = at - corner;
            Vec3::new(at3.x, self.low(&section, along, at.x, at.y), at3.y)
        };
        section
            .jumps
            .iter()
            .filter(|jump| within(land, jump.at))
            .map(|jump| {
                let half = jump.towards * jump.size.z / 2.0;
                let (back, front) = (up(jump.at - half), up(jump.at + half));
                // A little sunk in, so that there is no step.
                let middle = (back + front) / 2.0 - Vec3::Y * 0.03;
                crate::course::Ramp {
                    at: Transform::from_translation(middle).looking_to(front - back, Vec3::Y),
                    size: jump.size,
                }
            })
            .collect()
    }

    /// The things beside the road on a tile, from the tile's corner.
    pub fn props(&self, tile: IVec2) -> Vec<(PropKind, Transform)> {
        let start = f64::from(tile.x) * f64::from(TILE);
        let (k, x0) = split(start);
        let section = self.section(k);
        let corner = Vec2::new(x0, tile.y as f32 * TILE);
        let land = Rect::from_corners(corner, corner + TILE);
        section
            .props
            .iter()
            .filter(|p| within(land, p.at))
            .map(|p| {
                let at = p.at - corner;
                let mut up = self.height(section_start(k) + f64::from(p.at.x), p.at.y);
                if p.kind == PropKind::Boat {
                    up = WATER;
                }
                let at =
                    Transform::from_xyz(at.x, up, at.y).with_rotation(Quat::from_rotation_y(p.yaw));
                (p.kind, at)
            })
            .collect()
    }
}

/// Metres to where a base without ground of its own has worn it bare.
fn worn(section: &Section, at: Vec2) -> f32 {
    if let Some(farm) = section.on_farm(at) {
        return farm::worn(farm);
    }
    let checkpoint = section.base_of(BaseKind::Checkpoint);
    // Not all the way along the road.
    let land = checkpoint.and(section.base_land());
    land.map_or(f32::MAX, |land| distance(land.inflate(-4.0), at))
}

/// Like `Rect::contains`, but never in two tiles.
fn within(land: Rect, at: Vec2) -> bool {
    at.cmpge(land.min).all() && at.cmplt(land.max).all()
}

/// From a place to the edge of some land. 0 inside.
pub fn distance(land: Rect, at: Vec2) -> f32 {
    at.distance(at.clamp(land.min, land.max))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEEDS: [u32; 4] = [1, 7, 4242, 9999];

    #[test]
    fn a_stretch_is_the_same_whichever_way_you_come() {
        let (a, b) = (World::new(5), World::new(5));
        for k in 0..30 {
            a.section(k);
        }
        for k in [29, 3, 12, -4] {
            let tile = IVec2::new(k * 6 + 2, 16);
            let faces = |w: &World| -> Vec<_> {
                w.ground(tile, 1).into_iter().map(|f| f.corners).collect()
            };
            assert_eq!(faces(&a), faces(&b));
            assert_eq!(a.plants(tile), b.plants(tile));
            let roads = |w: &World| -> Vec<_> {
                w.strips(tile, 1)
                    .into_iter()
                    .map(|s| (s.from, s.to))
                    .collect()
            };
            assert_eq!(roads(&a), roads(&b));
        }
        assert_ne!(
            a.height(5000.0, 2100.0),
            World::new(6).height(5000.0, 2100.0)
        );
    }

    /// A road that crosses a border goes on, on the other side.
    #[test]
    fn roads_meet_at_the_borders() {
        for seed in SEEDS {
            let world = World::new(seed);
            for k in -40..40 {
                let (a, b) = (world.section(k), world.section(k + 1));
                let ends = |s: &Section, x: f32| -> Vec<(f32, f32)> {
                    let here = |r: &&Road| (if x == 0.0 { r.start() } else { r.end() }) == x;
                    let mut all: Vec<_> = s
                        .roads
                        .iter()
                        .filter(here)
                        .map(|r| (r.at(x).0, r.kind.half_width()))
                        .collect();
                    all.sort_by(|a, b| a.0.total_cmp(&b.0));
                    all
                };
                let (mut left, right) = (ends(&a, SECTION), ends(&b, 0.0));
                // Two halves are as wide as the whole.
                let edge = |all: &[(f32, f32)]| {
                    let low = all.iter().map(|r| r.0 - r.1).fold(f32::MAX, f32::min);
                    let high = all.iter().map(|r| r.0 + r.1).fold(f32::MIN, f32::max);
                    (low, high)
                };
                let ((l0, l1), (r0, r1)) = (edge(&left), edge(&right));
                assert!((l0 - r0).abs() < 0.7 && (l1 - r1).abs() < 0.7, "{seed} {k}");
                left.retain(|r| r.1 != 3.0);
                for end in left.iter().filter(|r| r.1 < 6.0) {
                    let meets = right.iter().any(|r| (r.0 - end.0).abs() < 0.05);
                    assert!(meets, "a side road ends at the border {seed} {k}");
                }
            }
        }
    }

    #[test]
    fn there_are_splits_side_roads_depots_and_cars_to_find() {
        for seed in SEEDS {
            let world = World::new(seed);
            let all: Vec<_> = (0..200).map(|k| world.section(k)).collect();
            let count = |f: &dyn Fn(&Section) -> bool| all.iter().filter(|s| f(s)).count();
            let has = |s: &Section, kind| s.roads.iter().any(|r| r.kind == kind);
            let big = |s: &Section| world.has_big(s.k);
            assert_eq!(count(&big), 50);
            assert!(count(&|s| s.base_of(BaseKind::Farm).is_some()) >= 4);
            assert!((40..130).contains(&count(&|s| has(s, RoadKind::Half))));
            assert!(count(&|s| has(s, RoadKind::Frontage)) > 50);
            assert!(count(&|s| has(s, RoadKind::Dirt)) > 80);
            assert!(count(&|s| !s.strays.is_empty()) > 60);
            assert!(count(&|s| !s.jumps.is_empty()) > 60);
            for k in 0..200 {
                assert!(!(world.has_big(k) && world.has_big(k + 1)));
            }
        }
    }

    /// Not too steep, and not too sharp a bend, for a car at speed.
    #[test]
    fn roads_can_be_driven() {
        let (mut steepest, mut sharpest) = (0.0f32, 0.0f32);
        for seed in SEEDS {
            let world = World::new(seed);
            for k in -60..60 {
                let section = world.section(k);
                for road in &section.roads {
                    let points: Vec<Vec2> = (road.from..road.from + road.z.len())
                        .map(|i| {
                            let x = i as f32 * CELL;
                            Vec2::new(x, road.at(x).0)
                        })
                        .collect();
                    let up = |p: Vec2| {
                        let along = section_start(k) + f64::from(p.x);
                        world.low(&section, along, p.x, p.y)
                    };
                    for w in points.windows(3) {
                        let slope = (up(w[1]) - up(w[0])).abs() / w[0].distance(w[1]);
                        let bend = (w[1] - w[0]).angle_to(w[2] - w[1]).abs() / w[0].distance(w[1]);
                        steepest = steepest.max(slope);
                        if road.kind != RoadKind::Dirt {
                            sharpest = sharpest.max(bend);
                        }
                    }
                }
            }
        }
        println!("steepest {steepest}, sharpest bend {} m", 1.0 / sharpest);
        assert!(steepest < 0.35, "{steepest}");
        assert!(sharpest < 1.0 / 28.0, "{} m", 1.0 / sharpest);
    }

    /// The generated ground and the depot's own ground have the same edge.
    #[test]
    fn the_depot_fits_into_the_land() {
        for seed in SEEDS {
            let world = World::new(seed);
            let mut turned = [false; 2];
            for k in (0..60).filter(|k| world.has_depot(*k)) {
                let origin = Origin(k * 3 / 4);
                let site = world.site(k, &origin).unwrap();
                turned[usize::from(site.turned)] = true;
                // The road on the plan is where the generated one leads.
                let lane = site.place(Vec2::new(-60.0, 74.0), 0.0);
                // Its colours are those of the place where it stands.
                let plan = Vec2::new(70.0, 99.0);
                let on_map = world.look_at_depot(k, plan).0;
                let there = site.place(plan, 0.0);
                let along = (origin.along(there.x) % 8192.0) as f32;
                assert!(on_map.distance(Vec2::new(along, there.z)) < 0.01);
                let (_, x) = split(origin.along(lane.x));
                let section = world.section(k);
                let road = section.roads.iter().find(|r| r.kind == RoadKind::Loop);
                assert!((road.unwrap().at(x).0 - lane.z).abs() < 0.1);
                for corner in depot::triangles().into_iter().flatten() {
                    let plan = Vec2::new(corner.x, -corner.z);
                    let inside = (plan - depot::FROM).min(depot::TO - plan).min_element();
                    if inside < 0.01 {
                        let at = site.place(plan, 0.0);
                        let on_x = plan.x == depot::FROM.x || plan.x == depot::TO.x;
                        let on_edge = if on_x { at.x } else { at.z };
                        assert_eq!(on_edge % CELL, 0.0);
                        assert!(corner.y.abs() < 0.001, "{corner}");
                        // Just outside.
                        let out = site.place(plan + (plan - depot::OVERWATCH).normalize(), 0.0);
                        let up = world.height(origin.along(out.x), out.z);
                        assert!(up.abs() < 0.05, "{up} at {plan}");
                    }
                }
            }
            assert_eq!(turned, [true; 2], "only on one side of the highway");
        }
    }

    #[test]
    fn the_ground_faces_up_and_is_quick_to_make() {
        let world = World::new(3);
        for i in 0..24 {
            for f in world.ground(IVec2::new(i, 16), 1) {
                let [a, b, c] = f.corners;
                assert!((b - a).cross(c - a).y > 0.0);
            }
        }
        let start = std::time::Instant::now();
        for i in 0..50 {
            world.ground(IVec2::new(100 + i, 16), 1);
            world.plants(IVec2::new(100 + i, 16));
        }
        println!("{:?} for a fine tile", start.elapsed() / 50);
    }

    /// No road is ever flooded, and there is a real sea beside the coast road.
    #[test]
    fn the_sea_stays_off_the_roads() {
        let (mut wet, mut coast) = (0, 0);
        for seed in SEEDS {
            let world = World::new(seed);
            for k in -60..60 {
                let section = world.section(k);
                for i in 0..SECTION as i32 / 16 {
                    let x = i as f32 * 16.0;
                    let along = section_start(k) + f64::from(x);
                    let sea = world.sea(along);
                    if sea == 0.0 {
                        continue;
                    }
                    for road in &section.roads {
                        if (road.start()..=road.end()).contains(&x) {
                            let up = world.height(along, road.at(x).0);
                            assert!(up > WATER + 1.0, "{up} on a road {seed} {k} {x}");
                        }
                    }
                    if world.mix(along).share(Biome::Coast) == 1.0 {
                        coast += 1;
                        let out = world.height(along, section.middle(x) + sea * 160.0);
                        wet += i32::from(out < WATER - 2.0);
                    }
                }
                // Nowhere does the water end in the middle of nothing.
                for i in 0..6 {
                    for j in 8..24 {
                        let tile = IVec2::new(k * 6 + i, j);
                        for corner in world.water(tile).into_iter().flatten() {
                            let start = f64::from(tile.x) * f64::from(TILE);
                            let along = start + f64::from(corner.0.x);
                            if world.mix(along).sea() < 0.02 {
                                let mix = world.mix(along);
                                assert!(corner.1 < 0.0, "{corner:?} at {along} {seed} {mix:?} {j}");
                            }
                        }
                    }
                }
            }
        }
        assert!(coast > 1000 && wet > coast * 9 / 10, "{wet} of {coast}");
    }

    #[test]
    fn every_biome_has_its_own_things() {
        use PropKind::*;
        let kinds = [Barn, Silo, Turbine, Cabin, Lookout, Logs, Lighthouse, Boat];
        let mut found = [0; 8];
        let (mut plants, mut crops, mut grass) = ([0; 5], 0, 0);
        let mut loose = [0; LooseKind::ALL.len()];
        for seed in SEEDS {
            let world = World::new(seed);
            for k in 0..60 {
                for prop in &world.section(k).props {
                    if let Some(i) = kinds.iter().position(|kind| *kind == prop.kind) {
                        found[i] += 1;
                    }
                }
                for thing in &world.section(k).loose {
                    loose[thing.kind as usize] += 1;
                }
                let tile = IVec2::new(k * 6, 16);
                crops += world.crops(tile).len();
                grass += world.grass(tile).len();
                for (plant, _) in world.plants(tile) {
                    plants[plant as usize] += 1;
                }
            }
        }
        println!("{found:?} {plants:?}, crops {crops}, grass {grass}");
        assert!(found.iter().all(|n| *n > 5), "{found:?}");
        assert!(plants.iter().all(|n| *n > 100), "{plants:?}");
        assert!(crops > 1000 && grass > 5000);
        println!("{loose:?}");
        assert!(loose.iter().all(|n| *n > 30), "{loose:?}");
    }

    /// Somebody who stands in the corn cannot be seen from outside it.
    #[test]
    fn corn_hides_people_and_wheat_does_not() {
        let world = World::new(7);
        let (mut corn, mut hides, mut wheat) = (0, 0, 0);
        for i in 0..400 {
            let tile = IVec2::new(i, 16);
            let start = f64::from(tile.x) * f64::from(TILE);
            let origin = Origin((start / 1024.0) as i32);
            for (field, at) in world.crops(tile) {
                let along = start + f64::from(at.translation.x);
                let z = f64::from(tile.y as f32 * TILE + at.translation.z) as f32;
                let eye = |along: f64, z: f32| world.on_ground(along, z, &origin) + Vec3::Y * 1.6;
                let hidden = world.is_screened(eye(along + 9.0, z), eye(along, z), &origin);
                match field {
                    Field::Corn => {
                        corn += 1;
                        hides += i32::from(hidden);
                    }
                    Field::Wheat if !hidden => wheat += 1,
                    _ => {}
                }
            }
        }
        // Not always at the edge of a field, for somebody uphill.
        println!("{hides} of {corn}");
        assert!(
            corn > 100 && hides > corn * 9 / 10 && wheat > 100,
            "{wheat}"
        );
    }

    /// Hours away from the start, the ground is as smooth as at the start.
    #[test]
    fn far_away_is_as_precise_as_here() {
        let world = World::new(3);
        let base = section_start(20_000);
        for i in 0..2000 {
            let at = base + f64::from(i) * 0.1;
            let z = world.lane(at, true);
            let step = world.height(at + 0.1, z) - world.height(at, z);
            assert!(step.abs() < 0.05, "{step}");
        }
    }
}
