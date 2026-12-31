//! Our own low-poly models, written in code from the solids in `part.rs`. Most
//! come in two versions, plain and fine. Metres, forward is -Z, feet at y = 0.

use crate::figure;
pub use crate::part::{Part, Stuff, paint};
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, TAU};
use tsb_sim::course;

pub const OLIVE: &str = "66704a";
pub const OLIVE_DARK: &str = "4b5439";
pub const SAND: &str = "b89a62";
pub const SAND_DARK: &str = "8f7548";
pub const DARK: &str = "2f3436";
pub const STEEL: &str = "646b69";
const WOOD: &str = "8f6a43";
const WHITE: &str = "e9e4d6";
pub const RED: &str = "bf4330";
const RUBBER: &str = "26282a";
pub const SKIN: &str = "c99873";
const LAMP: &str = "fff1c2";
const TROUSERS: (&str, Stuff) = ("57513f", Stuff::Camo);
const PACK: (&str, Stuff) = (OLIVE_DARK, Stuff::Cloth);
pub const CANVAS: &str = "7a7a58";

fn at(x: f32, y: f32, z: f32) -> Transform {
    Transform::from_xyz(x, y, z)
}

/// Lying on its side, across the car.
fn across(x: f32, y: f32, z: f32) -> Transform {
    at(x, y, z).with_rotation(Quat::from_rotation_z(FRAC_PI_2))
}

fn along(x: f32, y: f32, z: f32) -> Transform {
    at(x, y, z).with_rotation(Quat::from_rotation_x(-FRAC_PI_2))
}

/// An open jeep: two seats in front, room to stand behind them.
pub fn car(body: &str, trim: &str, fine: bool) -> Part {
    let mut p = Part::new(fine);
    // Lower body, in pieces that leave room for the wheels.
    p.cube(DARK, [1.4, 0.34, 4.2], [0.0, 0.74, 0.0]);
    p.slab(
        body,
        &[(-0.78, 0.62), (-0.78, 1.2), (0.72, 1.2), (0.72, 0.62)],
        1.78,
        0.0,
    );
    p.slab(
        body,
        &[
            (-2.2, 0.72),
            (-2.2, 1.08),
            (-2.08, 1.16),
            (-0.7, 1.24),
            (-0.7, 0.72),
        ],
        1.16,
        0.0,
    );
    p.slab(
        body,
        &[(0.7, 0.72), (0.7, 1.12), (2.2, 1.12), (2.2, 0.72)],
        1.16,
        0.0,
    );
    for s in [-1.0, 1.0] {
        // Mudguards over each wheel.
        for z in [-1.42, 1.36] {
            p.slab(
                trim,
                &[
                    (z - 0.68, 0.98),
                    (z - 0.4, 1.17),
                    (z + 0.4, 1.17),
                    (z + 0.68, 0.98),
                    (z + 0.4, 1.1),
                    (z - 0.4, 1.1),
                ],
                0.36,
                s * 0.76,
            );
        }
        // Low doors, step, lamps, sides of the bed.
        p.cube(trim, [0.07, 0.26, 1.1], [s * 0.87, 1.26, 0.05]);
        p.cube(STEEL, [0.14, 0.06, 1.4], [s * 0.96, 0.58, 0.0]);
        p.cone(DARK, 0.15, 0.15, 0.08, 10, along(s * 0.42, 0.95, -2.21));
        p.cone(LAMP, 0.115, 0.1, 0.1, 10, along(s * 0.42, 0.95, -2.23));
        p.cube(RED, [0.12, 0.16, 0.05], [s * 0.48, 0.98, 2.21]);
        p.cube(body, [0.07, 0.34, 1.46], [s * 0.86, 1.3, 1.47]);
        // Roll bar and windscreen posts.
        p.bar(DARK, [s * 0.74, 1.15, 0.62], [s * 0.66, 1.98, 0.52], 0.04);
        p.bar(DARK, [s * 0.66, 1.95, 0.52], [s * 0.78, 1.3, 1.5], 0.03);
        p.bar(DARK, [s * 0.76, 1.2, -0.72], [s * 0.7, 1.64, -0.6], 0.032);
        // Mirrors.
        p.bar(
            DARK,
            [s * 0.76, 1.32, -0.68],
            [s * 0.98, 1.42, -0.66],
            0.018,
        );
        p.cube(DARK, [0.17, 0.13, 0.05], [s * 1.02, 1.46, -0.66]);
        // Seats.
        p.cube(CANVAS, [0.48, 0.14, 0.5], [s * 0.4, 1.0, 0.12]);
        p.block(
            CANVAS,
            Vec3::new(0.48, 0.6, 0.12),
            at(s * 0.4, 1.3, 0.42).with_rotation(Quat::from_rotation_x(0.15)),
        );
    }
    p.bar(DARK, [-0.66, 1.98, 0.52], [0.66, 1.98, 0.52], 0.04);
    p.bar(DARK, [-0.7, 1.64, -0.6], [0.7, 1.64, -0.6], 0.028);
    p.bar(DARK, [-0.76, 1.24, -0.71], [0.76, 1.24, -0.71], 0.028);
    // Bonnet, grille, bumpers and winch.
    p.block(
        trim,
        Vec3::new(0.86, 0.05, 1.2),
        at(0.0, 1.21, -1.42).with_rotation(Quat::from_rotation_x(0.058)),
    );
    p.cube(DARK, [0.56, 0.26, 0.06], [0.0, 0.94, -2.2]);
    for i in -2..=2 {
        p.cube(trim, [0.05, 0.26, 0.05], [i as f32 * 0.11, 0.94, -2.22]);
    }
    p.cube(DARK, [1.76, 0.2, 0.2], [0.0, 0.66, -2.28]);
    p.cube(STEEL, [0.4, 0.15, 0.14], [0.0, 0.8, -2.3]);
    p.cube(DARK, [1.76, 0.18, 0.16], [0.0, 0.66, 2.26]);
    // Dashboard and steering wheel.
    p.cube(DARK, [1.5, 0.16, 0.18], [0.0, 1.18, -0.62]);
    p.cube(LAMP, [0.14, 0.09, 0.02], [-0.4, 1.2, -0.525]);
    steering_wheel(&mut p, Vec3::new(-0.4, 1.27, -0.36));
    // The bed, with a post for the gun, a box and a can.
    p.cube(trim, [1.66, 0.05, 1.46], [0.0, 1.13, 1.47]);
    p.cube(body, [1.78, 0.34, 0.07], [0.0, 1.3, 2.2]);
    p.bar(STEEL, [0.0, 1.13, 0.78], [0.0, 2.02, 0.78], 0.06);
    p.cube(WOOD, [0.5, 0.3, 0.4], [-0.5, 1.3, 1.92]);
    p.cube(RED, [0.2, 0.42, 0.32], [0.62, 1.36, 1.95]);
    p
}

pub fn steering_wheel(p: &mut Part, middle: Vec3) {
    let wheel = Transform::from_translation(middle).with_rotation(Quat::from_rotation_x(-1.05));
    for i in 0..10 {
        let point = |i: i32| {
            let a = i as f32 / 10.0 * TAU;
            (wheel * Vec3::new(a.cos() * 0.17, 0.0, a.sin() * 0.17)).to_array()
        };
        p.bar(RUBBER, point(i), point(i + 1), 0.018);
    }
    let behind = middle + Vec3::new(0.0, -0.1, -0.19);
    p.bar(DARK, middle.to_array(), behind.to_array(), 0.025);
}

/// The gun's middle on its post, above the ground under the car.
pub const GUN: Vec3 = Vec3::new(0.0, 2.1, 0.78);
/// The end of the barrel from there.
pub const MUZZLE: Vec3 = Vec3::new(0.0, 0.04, -1.25);

/// Turns around its middle.
pub fn gun(fine: bool) -> Part {
    let mut p = Part::in_the_air(fine);
    p.cube(DARK, [0.13, 0.17, 0.72], [0.0, 0.02, 0.0]);
    p.cube(STEEL, [0.09, 0.05, 0.6], [0.0, 0.12, 0.02]);
    p.bar(DARK, [0.0, 0.04, -0.3], [0.0, 0.04, -1.2], 0.03);
    p.bar(DARK, [0.0, 0.04, -0.4], [0.0, 0.04, -0.85], 0.05);
    p.bar(DARK, [0.0, 0.04, -1.08], [0.0, 0.04, -1.22], 0.045);
    p.cube(OLIVE_DARK, [0.2, 0.24, 0.3], [-0.18, -0.02, -0.02]);
    p.cube(DARK, [0.025, 0.09, 0.025], [0.0, 0.16, -0.24]);
    for s in [-1.0, 1.0] {
        p.bar(DARK, [s * 0.05, 0.0, 0.34], [s * 0.12, 0.0, 0.46], 0.02);
        p.bar(WOOD, [s * 0.12, -0.07, 0.46], [s * 0.12, 0.1, 0.46], 0.026);
    }
    p
}

/// Of the wheel's model, which is drawn larger or smaller to fit.
pub const WHEEL: f32 = 0.47;

/// Around its own axle, which lies along X.
pub fn wheel(fine: bool) -> Part {
    let r = WHEEL;
    let mut p = Part::standing_at(fine, -r);
    let axle = across(0.0, 0.0, 0.0);
    p.cone(RUBBER, r - 0.03, r - 0.03, 0.3, 14, axle);
    p.cone(STEEL, 0.25, 0.25, 0.32, 10, axle);
    p.cone(SAND_DARK, 0.18, 0.18, 0.335, 8, axle);
    p.cone(DARK, 0.07, 0.07, 0.36, 6, axle);
    for i in 0..14 {
        let turn = Quat::from_rotation_x(i as f32 / 14.0 * TAU);
        let x = if i % 2 == 0 { 0.07 } else { -0.07 };
        let place = Transform::from_rotation(turn) * at(x, r - 0.03, 0.0);
        p.block(RUBBER, Vec3::new(0.18, 0.06, 0.1), place);
    }
    p
}

/// Feet at 0, looking along -Z. `seated` has no legs.
pub fn person(vest: &str, seated: bool, fine: bool) -> Part {
    if fine {
        return figure::person(vest, seated);
    }
    let mut p = Part::new(false);
    body(&mut p, vest, seated);
    if !seated {
        held(&mut p);
    }
    p
}

fn body(p: &mut Part, vest: &str, seated: bool) {
    let vest = (vest, Stuff::Cloth);
    if !seated {
        for s in [-1.0, 1.0] {
            p.cube(TROUSERS, [0.17, 0.8, 0.2], [s * 0.11, 0.44, 0.0]);
            p.cube(DARK, [0.18, 0.12, 0.3], [s * 0.11, 0.06, -0.04]);
        }
    }
    p.cube(vest, [0.46, 0.58, 0.28], [0.0, 1.12, 0.0]);
    p.cube(TROUSERS, [0.42, 0.14, 0.25], [0.0, 0.82, 0.0]);
    p.cube(PACK, [0.32, 0.4, 0.14], [0.0, 1.16, 0.19]);
    for s in [-1.0, 1.0] {
        p.bar(
            TROUSERS,
            [s * 0.27, 1.34, 0.0],
            [s * 0.3, 1.08, -0.1],
            0.065,
        );
        p.bar(SKIN, [s * 0.3, 1.08, -0.1], [s * 0.18, 1.12, -0.42], 0.05);
    }
    p.cube(SKIN, [0.22, 0.26, 0.24], [0.0, 1.58, 0.0]);
    p.cube(DARK, [0.23, 0.07, 0.05], [0.0, 1.62, -0.11]);
    p.cube(vest, [0.26, 0.1, 0.28], [0.0, 1.73, 0.01]);
    p.cube(vest, [0.24, 0.03, 0.12], [0.0, 1.69, -0.18]);
}

const GUARD: &str = "4a4f58";
const BAND: (&str, Stuff) = ("7a2f2a", Stuff::Cloth);

/// A guard: like a player, but in dark clothes, with a gun in both hands.
pub fn guard(fine: bool) -> Part {
    if fine {
        return figure::guard(GUARD, BAND);
    }
    let mut p = Part::new(false);
    body(&mut p, GUARD, false);
    p.cube(BAND, [0.47, 0.09, 0.29], [0.0, 1.3, 0.0]);
    held(&mut p);
    p
}

/// What a person on foot carries, as others see it.
fn held(p: &mut Part) {
    p.cube(DARK, [0.07, 0.12, 0.62], [0.1, 1.16, -0.42]);
    p.bar(DARK, [0.1, 1.18, -0.7], [0.1, 1.18, -1.0], 0.02);
    p.cube(DARK, [0.05, 0.2, 0.08], [0.1, 1.04, -0.42]);
}

/// Things that only somebody close by sees on a gun: pins, a trigger in its
/// guard, and the port on the side.
fn gun_details(p: &mut Part, half: f32, trigger: f32, port: f32) {
    if !p.is_fine() {
        return;
    }
    p.cube("1c1f20", [0.004, 0.024, 0.07], [half, 0.018, port]);
    for z in [port + 0.09, trigger - 0.03] {
        p.bar(
            STEEL,
            [-half - 0.002, 0.0, z],
            [half + 0.002, 0.0, z],
            0.0045,
        );
    }
    p.cube(DARK, [0.008, 0.005, 0.06], [0.0, -0.085, trigger]);
    p.cube(DARK, [0.008, 0.04, 0.005], [0.0, -0.066, trigger - 0.03]);
    p.cube(DARK, [0.006, 0.026, 0.008], [0.0, -0.06, trigger]);
}

pub fn automatic(in_hand: bool, fine: bool) -> Part {
    let mut p = Part::in_the_air(fine);
    p.cube(DARK, [0.055, 0.09, 0.42], [0.0, 0.0, 0.0]);
    p.cube(STEEL, [0.05, 0.05, 0.2], [0.0, 0.0, -0.28]);
    p.bar(DARK, [0.0, 0.015, -0.36], [0.0, 0.015, -0.5], 0.013);
    p.cube(DARK, [0.035, 0.17, 0.06], [0.0, -0.11, -0.1]);
    p.cube(DARK, [0.035, 0.1, 0.045], [0.0, -0.08, 0.1]);
    p.cube(
        (OLIVE_DARK, Stuff::Rubber),
        [0.045, 0.08, 0.18],
        [0.0, -0.02, 0.28],
    );
    // Open sights, to look over.
    for s in [-1.0, 1.0] {
        p.cube(DARK, [0.008, 0.035, 0.02], [s * 0.017, 0.065, 0.1]);
    }
    p.cube(
        (RED, Stuff::Paint),
        [0.007, 0.03, 0.01],
        [0.0, 0.062, -0.34],
    );
    gun_details(&mut p, 0.0275, 0.04, -0.06);
    if in_hand {
        figure::hands(&mut p, 0.1, -0.26);
    }
    p
}

pub fn rifle(in_hand: bool, fine: bool) -> Part {
    let mut p = Part::in_the_air(fine);
    p.cube(WOOD, [0.055, 0.08, 0.7], [0.0, -0.02, 0.0]);
    p.cube(DARK, [0.04, 0.05, 0.4], [0.0, 0.035, -0.05]);
    p.bar(DARK, [0.0, 0.035, -0.2], [0.0, 0.035, -0.62], 0.014);
    // The quiet part.
    p.bar(DARK, [0.0, 0.035, -0.6], [0.0, 0.035, -0.84], 0.025);
    p.bar(DARK, [0.0, 0.1, 0.13], [0.0, 0.1, -0.17], 0.026);
    p.bar(STEEL, [0.0, 0.1, -0.12], [0.0, 0.1, -0.2], 0.036);
    if p.is_fine() {
        // The glass, and the wheels that set it.
        p.bar(DARK, [0.0, 0.1, 0.1], [0.0, 0.1, 0.16], 0.032);
        p.bar(
            ("10161c", Stuff::Rubber),
            [0.0, 0.1, 0.15],
            [0.0, 0.1, 0.1615],
            0.024,
        );
        p.bar(STEEL, [0.0, 0.1, 0.0], [0.0, 0.138, 0.0], 0.013);
        p.bar(STEEL, [0.0, 0.1, 0.0], [0.038, 0.1, 0.0], 0.013);
    }
    p.cube(DARK, [0.02, 0.05, 0.03], [0.0, 0.07, 0.0]);
    gun_details(&mut p, 0.021, 0.1, 0.02);
    if in_hand {
        figure::hands(&mut p, 0.16, -0.24);
    }
    p
}

/// Only ever in one's own hand.
pub fn pistol(fine: bool) -> Part {
    let mut p = Part::in_the_air(fine);
    p.cube(DARK, [0.035, 0.045, 0.22], [0.0, 0.0, -0.1]);
    p.cube(STEEL, [0.03, 0.02, 0.2], [0.0, 0.03, -0.1]);
    p.cube(DARK, [0.032, 0.12, 0.05], [0.0, -0.07, 0.0]);
    p.cube(RED, [0.007, 0.02, 0.01], [0.0, 0.05, -0.19]);
    figure::right_hand(&mut p, [0.045, -0.13, 0.05]);
    p
}

pub fn knife(fine: bool) -> Part {
    let mut p = Part::in_the_air(fine);
    p.cube(STEEL, [0.012, 0.04, 0.2], [0.0, 0.0, -0.16]);
    p.cube(DARK, [0.03, 0.045, 0.12], [0.0, 0.0, 0.0]);
    figure::right_hand(&mut p, [0.04, -0.06, 0.06]);
    p
}

/// The guards' truck: on the jeep's wheels, but boxy, with an open bed.
pub fn truck(fine: bool) -> Part {
    let (body, trim) = ("5d6670", "444b54");
    let mut p = Part::new(fine);
    p.cube(DARK, [1.4, 0.34, 4.4], [0.0, 0.74, 0.0]);
    p.cube(body, [1.8, 0.62, 1.5], [0.0, 1.2, -1.5]);
    p.cube(trim, [1.7, 0.1, 1.3], [0.0, 1.55, -1.5]);
    p.cube(body, [1.8, 0.5, 0.9], [0.0, 1.15, -0.3]);
    for s in [-1.0, 1.0] {
        p.bar(trim, [s * 0.82, 1.4, -0.72], [s * 0.76, 2.0, -0.55], 0.05);
        p.bar(trim, [s * 0.8, 1.4, 0.12], [s * 0.76, 2.0, 0.1], 0.05);
        p.cone(LAMP, 0.13, 0.12, 0.08, 10, along(s * 0.62, 1.2, -2.28));
        p.cube(RED, [0.14, 0.14, 0.05], [s * 0.75, 1.05, 2.28]);
        p.cube(body, [0.08, 0.5, 2.1], [s * 0.88, 1.32, 1.2]);
    }
    p.cube(trim, [1.66, 0.08, 0.8], [0.0, 2.02, -0.22]);
    p.cube(trim, [1.8, 0.08, 2.1], [0.0, 1.05, 1.2]);
    p.cube(DARK, [1.0, 0.3, 0.06], [0.0, 1.15, -2.27]);
    p.cube(DARK, [1.84, 0.24, 0.2], [0.0, 0.7, -2.35]);
    p.bar(STEEL, [0.0, 1.05, 0.78], [0.0, 2.02, 0.78], 0.06);
    p
}

/// A round board on two legs, facing -Z. Falls over backwards.
pub fn target(fine: bool) -> Part {
    use tsb_sim::range::{BOARD, BOARD_RADIUS};
    let mut p = Part::new(fine);
    for s in [-0.45, 0.45] {
        p.cube(WOOD, [0.08, 1.5, 0.08], [s, 0.75, 0.08]);
    }
    for (i, (colour, share)) in [(WHITE, 1.0), (RED, 0.72), (WHITE, 0.45), (RED, 0.2)]
        .into_iter()
        .enumerate()
    {
        let r = BOARD_RADIUS * share;
        let z = -0.012 * i as f32;
        p.cone(colour, r, r, 0.05, 16, along(BOARD.x, BOARD.y, z));
    }
    p
}

pub fn pine(fine: bool) -> Part {
    let mut p = Part::new(fine);
    p.cone("6b4d36", 0.2, 0.15, 1.6, 5, at(0.0, 0.7, 0.0));
    for (i, (r, h, y)) in [
        (1.7, 2.6, 2.2),
        (1.35, 2.4, 3.6),
        (0.95, 2.2, 4.9),
        (0.5, 1.6, 6.1),
    ]
    .into_iter()
    .enumerate()
    {
        let colour = ["3a5b3c", "436743", "4d7249", "587d50"][i];
        let turn = Quat::from_euler(EulerRot::YXZ, i as f32 * 0.7, 0.04, 0.0);
        let place = at(0.0, y, 0.0).with_rotation(turn);
        if fine {
            p.cone((colour, Stuff::Leaf), r, 0.03, h, 7, place);
        } else {
            // A forest has very many.
            let foot = place * at(0.0, -h / 2.0, 0.0);
            p.tent((colour, Stuff::Leaf), r, h, 7, foot);
        }
    }
    p
}

pub fn rock(fine: bool) -> Part {
    let mut p = Part::new(fine);
    p.lump(
        ("8c877a", Stuff::Stone),
        at(0.0, 0.35, 0.0).with_scale(Vec3::new(1.15, 0.8, 1.0)),
        1,
    );
    p.lump(
        ("7d786c", Stuff::Stone),
        at(0.8, 0.15, 0.4).with_scale(Vec3::splat(0.5)),
        2,
    );
    p
}

pub fn bush(fine: bool) -> Part {
    let mut p = Part::new(fine);
    p.lump(
        ("5f7a45", Stuff::Leaf),
        at(0.0, 0.3, 0.0).with_scale(Vec3::new(0.5, 0.42, 0.5)),
        3,
    );
    p.lump(
        ("6c874b", Stuff::Leaf),
        at(0.45, 0.22, 0.2).with_scale(Vec3::splat(0.34)),
        4,
    );
    p
}

pub fn ramp(ramp: &course::Ramp) -> Part {
    let mut p = Part::new(false);
    let [a, b, c, d, e, f] = ramp.points();
    p.face(WOOD, &[a, b, d, c]);
    p.face("6d4e31", &[c, d, f, e]);
    p.face("6d4e31", &[a, c, e]);
    p.face("6d4e31", &[b, f, d]);
    // A stripe near the edge, to see it coming.
    let stripe = |t: f32| [a.lerp(c, t), b.lerp(d, t)].map(|p| p + Vec3::Y * 0.02);
    let ([l0, r0], [l1, r1]) = (stripe(0.86), stripe(0.94));
    p.face(WHITE, &[l0, r0, r1, l1]);
    p
}

/// The same shape as a ramp, but of earth.
pub fn dirt_bank(ramp: &course::Ramp) -> Part {
    let mut p = Part::new(false);
    let [a, b, c, d, e, f] = ramp.points();
    p.of(Stuff::Ground);
    p.face("b08d5b", &[a, b, d, c]);
    p.face("8f7146", &[c, d, f, e]);
    p.face("997a4c", &[a, c, e]);
    p.face("997a4c", &[b, f, d]);
    p
}

/// One of three shades for a corner of the ground, always the same there.
pub fn shade(at: Vec2, colours: &[Color; 3]) -> Color {
    let at = (at * 4.0).round().as_ivec2();
    colours[(course::random(at.x, at.y, 55) * 3.0) as usize % 3]
}

/// Which way the ground faces, from its height in places around.
pub fn slope(at: Vec2, height: impl Fn(Vec2) -> f32) -> Vec3 {
    let side = |d: Vec2| height(at - d) - height(at + d);
    Vec3::new(side(Vec2::X), 2.0, side(Vec2::Y)).normalize()
}

/// The ground, coloured by what is there: track, yard, grass or rim.
pub fn ground() -> Part {
    let mut p = Part::new(false);
    let track = ["b5a27c", "ab9871", "b8a681"].map(paint);
    let yard = ["a08d69", "a99671", "988562"].map(paint);
    let steep = ["8c877a", "817c70", "948f82"].map(paint);
    let grass = ["76834b", "808b51", "6d7b45"].map(paint);
    for corners in course::triangles() {
        let normals = corners.map(|c| slope(c.xz(), |at| course::height(at.x, at.y)));
        let colours = std::array::from_fn(|i| {
            let at = corners[i].xz();
            let off = course::track_distance(at.x, at.y) - course::TRACK_HALF_WIDTH;
            let kind = if off < 1.0 {
                &track
            } else if at.length() < 26.0 {
                &yard
            } else if normals[i].y < 0.86 {
                &steep
            } else {
                &grass
            };
            shade(at, kind)
        });
        p.land(Stuff::Ground, colours, corners, normals);
    }
    p
}

/// A dome around the viewer, from the horizon's colour up to the sky's.
pub fn sky() -> Part {
    let mut p = Part::new(false);
    let (low, high) = (paint(HORIZON).to_linear(), paint("5b9cc6").to_linear());
    const RINGS: i32 = 8;
    const SIDES: i32 = 24;
    let point = |ring: i32, side: i32| {
        let up = (ring as f32 / RINGS as f32 * 1.7 - 0.13).min(FRAC_PI_2);
        let round = side as f32 / SIDES as f32 * TAU;
        Vec3::new(up.cos() * round.cos(), up.sin(), up.cos() * round.sin())
    };
    let shade = |v: Vec3| low.mix(&high, (v.y * 1.8).clamp(0.0, 1.0)).to_f32_array();
    for ring in 0..RINGS {
        for side in 0..SIDES {
            let [a, b, c, d] =
                [(0, 0), (0, 1), (1, 1), (1, 0)].map(|(i, j)| point(ring + i, side + j));
            for v in [a, b, c, a, c, d] {
                p.bare(v * 700.0, shade(v));
            }
        }
    }
    p
}

pub const HORIZON: &str = "d9e4e4";
