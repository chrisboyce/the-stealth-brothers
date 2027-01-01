//! What a farm is built of: the base of the farmland. Places are around the
//! plan's zero, like those of the other bases.

use crate::part::{Dye, Part, Stuff};
use crate::scenery;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI};
use tsb_sim::base::{BaseKind, Kind, place};
use tsb_sim::course::random;
use tsb_sim::farm::{LOOKOUT, LOOKOUT_TALL};

const BOARD: &str = "a37d52";
const DARK_BOARD: &str = "7a5b3c";
const WHITE: &str = "e9e4d6";
const RED: (&str, Stuff) = ("a03a2c", Stuff::Wood);
const DARK_RED: (&str, Stuff) = ("7d2c21", Stuff::Wood);
const STEEL: &str = "9aa09c";
const CONCRETE: (&str, Stuff) = ("b7b3a6", Stuff::Concrete);
const ROOF: (&str, Stuff) = ("4d4744", Stuff::Metal);

/// Length of a piece of fence as it is drawn. It is stretched to fit.
const RAIL: f32 = 8.5;

fn on(at: Vec3, x: f32, y: f32, z: f32) -> Transform {
    Transform::from_translation(at + Vec3::new(x, y, z))
}

/// One of the solid things that always stand here.
pub fn build(p: &mut Part, kind: Kind, at: Vec3, size: Vec3) {
    let foot = at - Vec3::Y * size.y / 2.0;
    match kind {
        Kind::House => house(p, foot, size),
        Kind::Porch => {
            p.block(ROOF, size, Transform::from_translation(at));
            let out = size.x / 2.0 - 0.15;
            for z in [-1.0, 1.0] {
                let (x, z) = (at.x + out, at.z + z * (size.z / 2.0 - 0.15));
                p.bar(WHITE, [x, 0.0, z], [x, foot.y, z], 0.07);
            }
            let floor = Vec3::new(size.x, 0.12, size.z);
            p.block(DARK_BOARD, floor, on(at.with_y(0.0), 0.0, 0.0, 0.0));
        }
        Kind::Barn => barn_wall(p, at, size),
        Kind::BarnRoof => barn_roof(p, foot, size),
        Kind::Shed => {
            let roof = size.y < 1.0;
            let colour: Dye = if roof { ROOF } else { ("8d7a5c", Stuff::Wood) }.into();
            p.block(colour, size, Transform::from_translation(at));
            if !roof && p.is_fine() {
                planks(p, at, size, "75644a");
            }
        }
        Kind::Silo => {
            let r = size.x / 2.0;
            p.cone(CONCRETE, r, r, size.y, 18, Transform::from_translation(at));
            p.cone(
                ("7d5a48", Stuff::Metal),
                r + 0.1,
                0.5,
                1.9,
                18,
                on(foot, 0.0, size.y + 0.9, 0.0),
            );
            for i in 0..5 {
                let y = 1.2 + i as f32 * 2.1;
                p.cone(STEEL, r + 0.06, r + 0.06, 0.16, 18, on(foot, 0.0, y, 0.0));
            }
        }
        Kind::Walkway => walkway(p, at, size),
        Kind::Hay => hay(p, at, size),
        _ => {}
    }
}

/// What stands here that nobody can bump into.
pub fn extras(mut piece: impl FnMut(Vec3, &dyn Fn(&mut Part))) {
    // A sign with the farm's gate behind it.
    let at = |x: f32, y: f32| place(Vec2::new(x, y), 0.0);
    let sign = at(8.0, 10.5);
    piece(sign, &|p| {
        for x in [-1.3, 1.3] {
            p.block(
                DARK_BOARD,
                Vec3::new(0.16, 2.6, 0.16),
                on(sign, x, 1.3, 0.0),
            );
        }
        p.block(BOARD, Vec3::new(3.2, 1.1, 0.12), on(sign, 0.0, 2.1, 0.0));
        barn_mark(p, on(sign, 0.0, 2.05, 0.07));
    });
    // The frame over the gate.
    let gate = at(0.0, 39.0);
    piece(gate, &|p| {
        for x in [-3.15, 3.15] {
            p.block(
                DARK_BOARD,
                Vec3::new(0.24, 4.6, 0.24),
                on(gate, x, 2.3, 0.0),
            );
        }
        p.block(
            DARK_BOARD,
            Vec3::new(7.4, 0.3, 0.2),
            on(gate, 0.0, 4.5, 0.0),
        );
    });
}

/// A small barn, for signs: on a face that looks along +Z.
pub fn barn_mark(p: &mut Part, face: Transform) {
    let roof = [(0.42f32, 0.18f32), (0.0, 0.42), (-0.42, 0.18)];
    let corner = |x: f32, y: f32| face * Vec3::new(x, y, 0.03);
    p.block(
        RED,
        Vec3::new(0.84, 0.62, 0.05),
        face * Transform::from_xyz(0.0, -0.13, 0.0),
    );
    p.face(RED, &roof.map(|(x, y)| corner(x, y)));
    p.block(
        WHITE,
        Vec3::new(0.34, 0.4, 0.05),
        face * Transform::from_xyz(0.0, -0.24, 0.02),
    );
}

fn house(p: &mut Part, foot: Vec3, size: Vec3) {
    let mut house = Part::new(p.is_fine());
    let wall = ("e3dcc8", Stuff::Wood);
    scenery::house(&mut house, size, wall, ("6b4038", Stuff::Wood));
    p.add(&house, Transform::from_translation(foot));
    let glass = ("2b3a42", Stuff::Glass);
    let mut window = |x: f32, y: f32, z: f32, along_x: bool| {
        let (wide, thick) = if along_x { (1.3, 0.1) } else { (0.1, 1.3) };
        let frame = Vec3::new(wide, 1.4, thick);
        p.block(
            WHITE,
            frame + Vec3::splat(0.03) * Vec3::Y,
            on(foot, x, y, z),
        );
        let pane = Vec3::new(
            if along_x { 1.06 } else { 0.14 },
            1.15,
            if along_x { 0.14 } else { 1.06 },
        );
        p.block(glass, pane, on(foot, x, y, z));
    };
    let (x, z) = (size.x / 2.0, size.z / 2.0);
    for side in [-1.0, 1.0] {
        for along in [-3.8, 0.0, 3.8] {
            window(along, 1.9, side * z, true);
        }
        window(-x, 1.9, side * 2.6, false);
        window(x, 1.9, side * 3.1, false);
    }
    // The door, under the porch.
    p.block("4f6a5a", Vec3::new(0.12, 2.1, 1.05), on(foot, x, 1.1, 0.0));
    p.cube(
        CONCRETE,
        [1.0, 3.2, 1.0],
        [foot.x - 3.0, size.y + 1.4, foot.z + 1.2],
    );
}

/// Lines between the boards of a wall, on both sides.
fn planks(p: &mut Part, at: Vec3, size: Vec3, colour: &str) {
    let along_x = size.x > size.z;
    let long = size.x.max(size.z);
    let n = (long / 1.1) as i32;
    for i in 1..n {
        let off = (i as f32 / n as f32 - 0.5) * long;
        let (x, z) = if along_x { (off, 0.0) } else { (0.0, off) };
        let line = if along_x {
            Vec3::new(0.05, size.y - 0.02, size.z + 0.03)
        } else {
            Vec3::new(size.x + 0.03, size.y - 0.02, 0.05)
        };
        p.block((colour, Stuff::Wood), line, on(at, x, 0.0, z));
    }
}

fn barn_wall(p: &mut Part, at: Vec3, size: Vec3) {
    p.block(RED, size, Transform::from_translation(at));
    if p.is_fine() {
        planks(p, at, size, DARK_RED.0);
    }
    // White along the foot and the top of the long walls.
    if size.z > 5.0 {
        let trim = Vec3::new(size.x + 0.08, 0.22, size.z);
        p.block(WHITE, trim, on(at, 0.0, size.y / 2.0 - 0.3, 0.0));
        p.block(
            CONCRETE,
            Vec3::new(size.x + 0.1, 0.5, size.z),
            on(at, 0.0, 0.2 - size.y / 2.0, 0.0),
        );
    }
}

fn barn_roof(p: &mut Part, foot: Vec3, size: Vec3) {
    let (half, tall) = (size.x / 2.0, size.y);
    let long = size.z;
    // Its side views run along Z, and the gables are at the ends of that.
    let mut gable = Part::new(p.is_fine());
    let wall = [(-half + 0.6, 0.0), (0.0, tall - 0.35), (half - 0.6, 0.0)];
    gable.slab(RED, &wall, long - 1.2, 0.0);
    let turn = Transform::from_translation(foot).with_rotation(Quat::from_rotation_y(FRAC_PI_2));
    p.add(&gable, turn);
    for s in [-1.0, 1.0] {
        let way = Vec2::new(half, tall);
        let sheet = Vec3::new(way.length() + 0.15, 0.16, long);
        let lean = Quat::from_rotation_z(-s * way.y.atan2(way.x));
        let middle = on(foot, s * half / 2.0, tall / 2.0 + 0.04, 0.0).with_rotation(lean);
        p.block(ROOF, sheet, middle);
        // The edge of the roof, and a window under it.
        let z = s * (long / 2.0 - 0.55);
        p.block(WHITE, Vec3::new(1.5, 1.4, 0.12), on(foot, 0.0, 1.45, z));
        p.block(
            "3a3d3c",
            Vec3::new(1.15, 1.05, 0.16),
            on(foot, 0.0, 1.45, z),
        );
        for e in [-1.0, 1.0] {
            let edge = Vec3::new(way.length() + 0.1, 0.26, 0.1);
            let middle = on(foot, e * half / 2.0, tall / 2.0 - 0.1, s * long / 2.0)
                .with_rotation(Quat::from_rotation_z(-e * way.y.atan2(way.x)));
            p.block(WHITE, edge, middle);
        }
    }
    // White around the big door to the yard.
    let front = long / 2.0 - 0.55;
    p.block(
        WHITE,
        Vec3::new(6.9, 0.25, 0.14),
        on(foot, 0.0, -0.95, front),
    );
    for x in [-3.3, 3.3] {
        p.block(WHITE, Vec3::new(0.25, 4.0, 0.14), on(foot, x, -3.0, front));
    }
    // One half of the door, slid to the side.
    for s in [-1.0, 1.0] {
        let door = on(foot, s * 5.0, -3.05, front);
        p.block(DARK_RED, Vec3::new(2.9, 3.7, 0.1), door);
        for turn in [-0.92, 0.92] {
            let bar = door * Transform::from_rotation(Quat::from_rotation_z(turn));
            p.block(WHITE, Vec3::new(4.3, 0.16, 0.14), bar);
        }
    }
}

/// Around the side of the silo, with a rail and a ladder up to it.
fn walkway(p: &mut Part, at: Vec3, size: Vec3) {
    p.block(
        ("6e7472", Stuff::Metal),
        size,
        Transform::from_translation(at),
    );
    let floor = at.y + size.y / 2.0;
    let (west, east) = (at.x - size.x / 2.0 + 0.05, at.x + size.x / 2.0 - 0.4);
    let (north, south) = (at.z - size.z / 2.0 + 0.05, at.z + size.z / 2.0 - 0.05);
    let corners = [(east, north), (west, north), (west, south), (east, south)];
    for (i, (x, z)) in corners.into_iter().enumerate() {
        p.bar(STEEL, [x, floor, z], [x, floor + 1.05, z], 0.035);
        // Struts to the silo.
        let (to_x, to_z) = (at.x + 1.6, at.z + (z - at.z) * 0.6);
        p.bar(STEEL, [x, floor - 0.2, z], [to_x, floor - 1.9, to_z], 0.05);
        if let Some((a, b)) = corners.get(i + 1) {
            for up in [0.55, 1.05] {
                p.bar(STEEL, [x, floor + up, z], [*a, floor + up, *b], 0.03);
            }
        }
    }
    let x = place(LOOKOUT, 0.0).x - 1.15;
    for s in [-0.25, 0.25] {
        let z = at.z + s;
        p.bar(STEEL, [x, 0.0, z], [x, floor + 1.0, z], 0.035);
    }
    for i in 1..(LOOKOUT_TALL / 0.4) as i32 {
        let y = i as f32 * 0.4;
        p.bar(STEEL, [x, y, at.z - 0.25], [x, y, at.z + 0.25], 0.022);
    }
}

/// Square bales, stacked.
fn hay(p: &mut Part, at: Vec3, size: Vec3) {
    let foot = at - Vec3::Y * size.y / 2.0;
    let count = (size / Vec3::new(1.15, 0.7, 1.15)).round().max(Vec3::ONE);
    let each = size / count;
    let n = count.as_ivec3();
    for y in 0..n.y {
        for z in 0..n.z {
            for x in 0..n.x {
                let hidden = x > 0 && z > 0 && x + 1 < n.x && z + 1 < n.z && y + 1 < n.y;
                if hidden {
                    continue;
                }
                let i = x + z * 7 + y * 3;
                let colour = ["d3ab52", "dcb75f", "c89f49"][(i % 3) as usize];
                let middle =
                    (Vec3::new(x as f32, y as f32, z as f32) + 0.5) * each - size.with_y(0.0) / 2.0;
                let bale = Transform::from_translation(foot + middle);
                p.soft((colour, Stuff::Cloth), each * 0.985, 0.06, bale);
                if p.is_fine() {
                    for s in [-0.24, 0.24] {
                        let band = Vec3::new(0.03, each.y, each.z);
                        let band = band * 0.995 + Vec3::new(0.0, 0.01, 0.01);
                        p.block(
                            "8a6b34",
                            band,
                            bale * Transform::from_xyz(s * each.x, 0.0, 0.0),
                        );
                    }
                }
            }
        }
    }
}

/// What can be broken here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wood {
    Rail,
    Gate,
    Boards,
}

impl Wood {
    pub const ALL: [Wood; 3] = [Wood::Rail, Wood::Gate, Wood::Boards];
}

/// Each breakable thing of wood: what it is, and where from [`wood`].
pub fn all_wood() -> Vec<(Kind, Wood, Transform)> {
    let plan = BaseKind::Farm.plan();
    let solids = plan.solids.iter().filter_map(|solid| {
        let (wood, long) = match solid.kind {
            Kind::Rail(_) => (Wood::Rail, RAIL),
            Kind::FieldGate(_) => (Wood::Gate, 6.0),
            Kind::Boards(_) => (Wood::Boards, 5.0),
            _ => return None,
        };
        let gate = plan.gates[usize::from(solid.kind.gate()?)];
        let way = place(gate.to, 0.0) - place(gate.from, 0.0);
        let at = Transform::from_translation(place(gate.middle(), 0.0))
            .with_rotation(Quat::from_rotation_y(-way.z.atan2(way.x)))
            .with_scale(Vec3::new(way.length() / long, 1.0, 1.0));
        Some((solid.kind, wood, at))
    });
    solids.collect()
}

/// Around its middle on the ground, along X. Whole, or what is left of it.
pub fn wood(p: &mut Part, wood: Wood, broken: bool) {
    let at = |x: f32, y: f32, z: f32| Transform::from_xyz(x, y, z);
    match (wood, broken) {
        (Wood::Rail, false) => {
            for i in 0..=4 {
                let x = (i as f32 / 4.0 - 0.5) * RAIL;
                p.block(DARK_BOARD, Vec3::new(0.15, 1.45, 0.15), at(x, 0.42, 0.0));
            }
            for (y, colour) in [(0.42, "9a7549"), (0.72, BOARD), (1.0, "a9814b")] {
                p.block(colour, Vec3::new(RAIL, 0.15, 0.06), at(0.0, y, 0.09));
            }
        }
        (Wood::Gate, false) => {
            for s in [-1.0, 1.0] {
                // Two wings that meet in the middle.
                for x in [0.1, 2.85] {
                    p.block(BOARD, Vec3::new(0.14, 1.1, 0.08), at(s * x, 0.65, 0.0));
                }
                for y in [0.2, 0.52, 0.84, 1.12] {
                    p.block(WHITE, Vec3::new(2.85, 0.13, 0.06), at(s * 1.48, y, 0.05));
                }
                let lean = at(s * 1.48, 0.66, 0.1).with_rotation(Quat::from_rotation_z(s * 0.32));
                p.block(WHITE, Vec3::new(2.85, 0.12, 0.05), lean);
            }
        }
        (Wood::Boards, false) => {
            for i in 0..10 {
                let x = (i as f32 + 0.5) * 0.5 - 2.5;
                let colour = [RED.0, "94362a"][i % 2];
                p.block(
                    (colour, Stuff::Wood),
                    Vec3::new(0.49, 3.18, 0.08),
                    at(x, 1.6, 0.0),
                );
            }
            for (y, turn) in [(0.6, 0.0), (2.6, 0.0), (1.6, 0.4)] {
                let bar = at(0.0, y, -0.07).with_rotation(Quat::from_rotation_z(turn));
                p.block(WHITE, Vec3::new(4.9, 0.18, 0.06), bar);
            }
        }
        (wood, true) => {
            let (long, colour) = match wood {
                Wood::Rail => (RAIL, BOARD),
                Wood::Gate => (6.0, WHITE),
                Wood::Boards => (5.0, RED.0),
            };
            // The posts at the ends, leaning, and boards on the ground.
            if wood != Wood::Boards {
                for s in [-1.0, 1.0] {
                    let post = at(s * long / 2.0, 0.35, 0.0).with_rotation(Quat::from_euler(
                        EulerRot::XYZ,
                        0.2 * s,
                        0.0,
                        -0.15 * s,
                    ));
                    p.block(DARK_BOARD, Vec3::new(0.15, 1.3, 0.15), post);
                }
            }
            for i in 0..7 {
                let r = |salt| random(i, long as i32, salt);
                let lies = at(
                    (r(1) - 0.5) * long * 0.8,
                    0.05 + 0.04 * r(5),
                    (r(2) - 0.5) * 4.0,
                )
                .with_rotation(Quat::from_rotation_y(r(3) * PI));
                p.block(
                    (colour, Stuff::Wood),
                    Vec3::new(0.7 + 1.3 * r(4), 0.06, 0.15),
                    lies,
                );
            }
        }
    }
}
