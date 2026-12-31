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

use crate::course::{Plant, random, smoothstep};
use crate::depot::{self, Site};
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
/// Flat ground around the depot's land becomes hilly over this distance.
const LEVEL: f32 = 110.0;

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
    /// Points to the depot: towards +Z, or not.
    Sign {
        right: bool,
    },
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
        match self {
            PropKind::Pole => POLE,
            PropKind::Billboard => BILLBOARD,
            PropKind::Sign { .. } => SIGN,
        }
    }
}

/// Something beside the road. Places are from the start of the section.
#[derive(Clone, Copy, Debug)]
pub struct Prop {
    pub kind: PropKind,
    pub at: Vec2,
    pub yaw: f32,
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

pub struct Section {
    pub k: i32,
    pub roads: Vec<Road>,
    pub props: Vec<Prop>,
    pub jumps: Vec<Jump>,
    pub strays: Vec<Stray>,
    /// The highway's Z where the depot is, and whether its yard is on the +Z side.
    depot: Option<(f32, bool)>,
}

impl Section {
    /// Metres beyond the edge of the nearest road.
    pub fn off_road(&self, x: f32, z: f32) -> f32 {
        self.roads
            .iter()
            .map(|r| r.distance(x, z))
            .fold(f32::MAX, f32::min)
    }

    /// The corner of the depot's land with the smallest X and Z, and the other.
    fn depot_land(&self) -> Option<Rect> {
        let (z, right) = self.depot?;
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
    /// Metres from each corner to the edge of the nearest road.
    pub off_road: [f32; 3],
}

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

fn mix(a: f32, b: f32, t: f32) -> f32 {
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
    fn r(&self, a: i32, b: i32, salt: u32) -> f32 {
        random(a, b, salt ^ self.seed.wrapping_mul(0x9e37_79b9))
    }

    /// Smooth hills between -1 and 1, like [`crate::course::noise`], but
    /// precise at any distance.
    fn noise(&self, along: f64, z: f32, size: f32, salt: u32) -> f32 {
        let (x, z) = (along / f64::from(size), z / size);
        let (cx, cz) = (x.floor(), z.floor());
        let ease = |t: f32| t * t * (3.0 - 2.0 * t);
        let (tx, tz) = (ease((x - cx) as f32), ease(z - cz));
        let at = |i: i32, j: i32| self.r(cx as i32 + i, cz as i32 + j, salt) * 2.0 - 1.0;
        let near = mix(at(0, 0), at(1, 0), tx);
        let far = mix(at(0, 1), at(1, 1), tx);
        mix(near, far, tz)
    }

    /// One in every four sections has a depot, and never two in a row. The
    /// first one is close to the start.
    pub fn has_depot(&self, k: i32) -> bool {
        let group = k.div_euclid(4);
        let place = if group == 0 {
            2
        } else {
            1 + (self.r(group, 0, 1) * 3.0) as i32
        };
        k.rem_euclid(4) == place
    }

    /// The closest section with a depot from here on.
    pub fn next_depot(&self, k: i32) -> i32 {
        (k..k + 8).find(|k| self.has_depot(*k)).unwrap_or(k)
    }

    /// Where the highway crosses the border before section `k`, and its slope
    /// there. It runs straight past a depot.
    fn border(&self, k: i32) -> (f32, f32) {
        for k in [k, k - 1] {
            if self.has_depot(k) {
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
            // Room for the road past the depot.
            if self.has_depot(near) && self.yard_side(near) == side {
                return None;
            }
        }
        let r = |salt| self.r(k, side as i32, salt);
        match r(3) {
            _ if k == 0 => None,
            p if p < 0.36 => None,
            p if p < 0.68 => Some((side * (32.0 + 14.0 * r(4)), false)),
            _ => Some((side * (85.0 + 90.0 * r(4)), true)),
        }
    }

    fn yard_side(&self, k: i32) -> f32 {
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
        let has_depot = self.has_depot(k);
        let ((z0, m0), (z1, m1)) = (self.border(k), self.border(k + 1));
        let start = section_start(k);
        let middle = |t: f32| {
            // The curve through both borders, with the slopes they have.
            let (t2, t3) = (t * t, t * t * t);
            let curve = z0 * (2.0 * t3 - 3.0 * t2 + 1.0)
                + m0 * SECTION * (t3 - 2.0 * t2 + t)
                + z1 * (3.0 * t2 - 2.0 * t3)
                + m1 * SECTION * (t3 - t2);
            let calm = if has_depot {
                0.0
            } else {
                16.0 * t2 * (1.0 - t).powi(2)
            };
            let along = start + f64::from(t * SECTION);
            curve + calm * 22.0 * self.noise(along, 0.0, 170.0, 6)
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
        let splits = !has_depot && k != 0 && (k == 1 || r(0) < 0.5);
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
        if has_depot {
            let (enter, leave) = (DEPOT_FROM - 8.0, DEPOT_TO + 8.0);
            add(RoadKind::Loop, 16.0 / SECTION, 1.0 - 16.0 / SECTION, &|t| {
                let x = t * SECTION;
                let out = smoothstep(16.0, enter, x) * smoothstep(SECTION - 16.0, leave, x);
                yard * mix(2.0, LOOP, out)
            });
        }
        for side in [-1.0f32, 1.0] {
            if has_depot && side == yard {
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
                        mix(a, b, smoothstep(0.1, 0.9, t)) + push(t) + sway(size, 0.0, 1.0, t)
                    });
                }
                (Some((a, dirt)), None) => {
                    let end = if dirt { 0.62 } else { 0.45 } + 0.2 * r(2);
                    let size = if dirt { 16.0 } else { 3.0 };
                    add(kind(dirt), 0.0, end, &|t| {
                        let out = a + push(t) + sway(size, 0.0, end, t);
                        mix(out, edge(t), smoothstep(0.05, end, t))
                    });
                }
                (None, Some((b, dirt))) => {
                    let start = if dirt { 0.18 } else { 0.35 } + 0.2 * r(2);
                    let size = if dirt { 16.0 } else { 3.0 };
                    add(kind(dirt), start, 1.0, &|t| {
                        let out = b + push(t) + sway(size, start, 1.0, t);
                        mix(edge(t), out, smoothstep(start, 0.95, t))
                    });
                }
                (None, None) if k != 0 && r(3) < 0.7 => {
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
            depot: has_depot.then_some((z0, yard > 0.0)),
        };
        self.furnish(&mut section);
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
            if !side || long < 300.0 || r(i) > 0.75 {
                continue;
            }
            let x = road.start() + long * mix(0.35, 0.65, r(i + 1));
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
                    .depot_land()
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
        } else if section.depot.is_none() && r(60) < 0.8 {
            let road = &section.roads[(r(61) * section.roads.len() as f32) as usize];
            let x = mix(road.start(), road.end(), 0.25 + 0.5 * r(62));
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
            if self.has_depot(depot) {
                let right = self.yard_side(depot) > 0.0;
                let off = if right { 11.0 } else { -11.0 };
                props.push(Prop {
                    kind: PropKind::Sign { right },
                    at: beside(highway, x, off),
                    yaw: ahead(highway, x) + from,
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
        for prop in props {
            let room = if prop.kind == PropKind::Billboard {
                5.0
            } else {
                1.5
            };
            let clear = section
                .strays
                .iter()
                .all(|s| s.at.distance(prop.at) > room + 4.0)
                && section
                    .props
                    .iter()
                    .all(|p| p.at.distance(prop.at) > room + 2.0);
            if clear && free(prop.at, room, section) {
                section.props.push(prop);
            }
        }
    }

    /// Where the depot of a section is, from this device's zero.
    pub fn site(&self, k: i32, origin: &Origin) -> Option<Site> {
        let (z, right) = self.section(k).depot?;
        let start = origin.local(section_start(k));
        // The middle of the plan's land is at x = 104.
        let middle = (DEPOT_FROM + DEPOT_TO) / 2.0;
        let turned = if right { -1.0 } else { 1.0 };
        Some(Site {
            section: k,
            x: start + middle - turned * 104.0,
            z: z + turned * HIGHWAY_ON_PLAN,
            turned: right,
        })
    }

    /// The gentle hills that roads lie on. Level at a depot.
    fn low(&self, section: &Section, along: f64, x: f32, z: f32) -> f32 {
        let land = section.depot_land();
        let level = land.map_or(1.0, |land| {
            smoothstep(0.0, LEVEL, distance(land, Vec2::new(x, z)))
        });
        if level == 0.0 {
            return 0.0;
        }
        let hills = 13.0 * self.noise(along, z, 520.0, 11) + 4.0 * self.noise(along, z, 190.0, 12);
        hills * level
    }

    /// What is at a place. The ground is made of flat triangles, so it can be
    /// a little off this.
    pub fn spot(&self, along: f64, z: f32) -> Spot {
        let (k, x) = split(along);
        let section = self.section(k);
        self.spot_in(&section, along, x, z)
    }

    fn spot_in(&self, section: &Section, along: f64, x: f32, z: f32) -> Spot {
        let off_road = section.off_road(x, z);
        let mut clear = off_road;
        if let (Some(land), Some((middle, right))) = (section.depot_land(), section.depot) {
            let at = Vec2::new(x, z);
            if land.contains(at) {
                let turned = if right { -1.0 } else { 1.0 };
                let plan = Vec2::new(
                    104.0 + (x - (DEPOT_FROM + DEPOT_TO) / 2.0) * turned,
                    HIGHWAY_ON_PLAN - (z - middle) * turned,
                );
                return Spot {
                    height: depot::height(plan),
                    off_road,
                };
            }
            clear = clear.min(distance(land, at));
        }
        let mut height = self.low(section, along, x, z);
        // Beside the roads it gets rough.
        let rough = smoothstep(4.5, 52.0, clear);
        if rough > 0.0 {
            let dunes = 2.2 * self.noise(along, z, 74.0, 13) + 0.7 * self.noise(along, z, 23.0, 14);
            let big = self.noise(along, z, 240.0, 15);
            let mesas = 27.0 * smoothstep(0.28, 0.4, big) + 9.0 * smoothstep(0.5, 0.58, big);
            // Some stretches are canyons.
            let canyon = smoothstep(0.0, 0.35, self.noise(along, 0.0, 1700.0, 16));
            let steps = if canyon > 0.0 {
                let n = self.noise(along, z, 160.0, 17) + 0.3 * self.noise(along, z, 57.0, 18);
                15.0 * smoothstep(-0.4, -0.26, n) + 14.0 * smoothstep(0.02, 0.14, n)
            } else {
                0.0
            };
            height += rough * (dunes + 1.5 + mesas + canyon * steps);
        }
        height += 90.0 * smoothstep(RIM, RIM + 260.0, (z - MIDDLE).abs()).powi(2);
        Spot { height, off_road }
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
                let mut spot = self.spot_in(section, along, x, z0 + dz);
                heights.push(spot.height);
                if coarse > 1 && spot.off_road < step {
                    // Big triangles must not stick out through the road.
                    spot.height -= 0.12 * step;
                }
                corners.push((Vec3::new(dx, spot.height, dz), spot.off_road));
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
                    corners: f.map(|c| corners[c].0),
                    normals: f.map(|c| normals[c]),
                    off_road: f.map(|c| corners[c].1),
                }));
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
        (0..64)
            .filter_map(|i| {
                let r = |salt: u32| self.r(tile.x * 97 + i, tile.y, 300 + salt);
                let (dx, dz) = (r(0) * TILE, r(1) * TILE);
                let at = Vec2::new(x0 + dx, z0 + dz);
                let along = start + f64::from(dx);
                let clear = section.off_road(at.x, at.y) > 5.0
                    && section
                        .depot_land()
                        .is_none_or(|land| distance(land, at) > 2.0)
                    && section.props.iter().all(|p| p.at.distance(at) > 4.0)
                    && section.strays.iter().all(|s| s.at.distance(at) > 7.0)
                    && (at.y - MIDDLE).abs() < RIM + 40.0;
                if !clear {
                    return None;
                }
                let height = |dx: f32, dz: f32| {
                    self.spot_in(&section, along + f64::from(dx), at.x + dx, at.y + dz)
                        .height
                };
                let up = height(0.0, 0.0);
                let steep = Vec2::new(height(1.5, 0.0) - up, height(0.0, 1.5) - up).length() / 1.5;
                let plant = match r(2) {
                    p if p < 0.05 => Plant::Pine,
                    p if p < 0.36 => Plant::Rock,
                    _ => Plant::Bush,
                };
                if steep > if plant == Plant::Rock { 0.9 } else { 0.5 } {
                    return None;
                }
                let bigger = if plant == Plant::Rock { 0.9 } else { 0.45 };
                let at = Transform::from_xyz(dx, up - 0.15, dz)
                    .with_rotation(Quat::from_rotation_y(r(3) * TAU))
                    .with_scale(Vec3::splat(0.8 + r(4) * bigger));
                Some((plant, at))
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
                let up = self.height(section_start(k) + f64::from(p.at.x), p.at.y);
                let at =
                    Transform::from_xyz(at.x, up, at.y).with_rotation(Quat::from_rotation_y(p.yaw));
                (p.kind, at)
            })
            .collect()
    }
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
            assert_eq!(count(&|s| s.depot.is_some()), 50);
            assert!((40..130).contains(&count(&|s| has(s, RoadKind::Half))));
            assert!(count(&|s| has(s, RoadKind::Frontage)) > 50);
            assert!(count(&|s| has(s, RoadKind::Dirt)) > 80);
            assert!(count(&|s| !s.strays.is_empty()) > 60);
            assert!(count(&|s| !s.jumps.is_empty()) > 60);
            for k in 0..200 {
                assert!(!(world.has_depot(k) && world.has_depot(k + 1)));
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
