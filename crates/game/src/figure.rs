//! People from close by: jointed bodies with faces, folds and fingers, and the
//! player's own hands. From further away `model.rs` has simpler ones. Built
//! looking along +Z and turned at the end.

use crate::model::{CANVAS, DARK, OLIVE_DARK, SAND_DARK, SKIN, STEEL};
use crate::part::{Dye, Part, Ring, Stuff};
use crate::vehicles::Hands;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI};

const LEATHER: &str = "2b2a28";
const WEB: (&str, Stuff) = (OLIVE_DARK, Stuff::Cloth);
const HAIR: &str = "4a3626";
const LIPS: &str = "a8705a";
const CLOTHES: (&str, Stuff) = ("57513f", Stuff::Camo);
const SLEEVE: (&str, Stuff) = ("6b7448", Stuff::Cloth);
const SCARF: (&str, Stuff) = (SAND_DARK, Stuff::Cloth);
const GLASS: &str = "33474d";

/// Bodies are built this much too big.
const SIZE: Vec3 = Vec3::new(0.96, 0.93, 0.96);

fn at(x: f32, y: f32, z: f32) -> Transform {
    Transform::from_xyz(x, y, z)
}

fn turned(place: Transform, x: f32, y: f32, z: f32) -> Transform {
    place * Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, x, y, z))
}

/// Round outlines around the middle: height, forward, half width, half depth.
fn rings(outlines: &[(f32, f32, f32, f32)], square: f32) -> Vec<Ring> {
    outlines
        .iter()
        .map(|(y, z, wide, deep)| Ring([0.0, *y, *z], *wide, *deep, square))
        .collect()
}

/// A part of the body with folds in it.
fn cloth<'a>(p: &mut Part, dye: impl Into<Dye<'a>>, seed: f32, outlines: &[(f32, f32, f32, f32)]) {
    p.skin(dye, &rings(outlines, 2.4), 22, (0.06, seed), default());
}

fn smooth<'a>(
    p: &mut Part,
    dye: impl Into<Dye<'a>>,
    square: f32,
    outlines: &[(f32, f32, f32, f32)],
    at: Transform,
) {
    p.skin(dye, &rings(outlines, square), 22, (0.0, 0.0), at);
}

fn soft<'a>(p: &mut Part, dye: impl Into<Dye<'a>>, size: [f32; 3], middle: [f32; 3], cut: f32) {
    let place = Transform::from_translation(middle.into());
    p.soft(dye, size.into(), cut, place);
}

/// A bone from its joint at zero, down along -Y.
fn thigh(s: f32) -> Part {
    let mut p = Part::new(true);
    let shape = [
        (0.06, 0.0, 0.098, 0.108),
        (0.0, 0.0, 0.1, 0.112),
        (-0.08, 0.004, 0.097, 0.108),
        (-0.16, 0.006, 0.091, 0.102),
        (-0.24, 0.006, 0.086, 0.096),
        (-0.32, 0.008, 0.082, 0.09),
        (-0.4, 0.008, 0.08, 0.088),
        (-0.46, 0.004, 0.076, 0.084),
    ];
    cloth(&mut p, CLOTHES, s, &shape);
    // A pocket with its flap.
    soft(
        &mut p,
        CLOTHES,
        [0.045, 0.17, 0.13],
        [s * 0.098, -0.23, 0.005],
        0.016,
    );
    soft(
        &mut p,
        CLOTHES,
        [0.05, 0.05, 0.137],
        [s * 0.1, -0.155, 0.005],
        0.014,
    );
    p
}

fn shin(s: f32) -> Part {
    let mut p = Part::new(true);
    let shape = [
        (0.04, 0.002, 0.076, 0.084),
        (-0.03, 0.0, 0.079, 0.086),
        (-0.1, -0.008, 0.078, 0.084),
        (-0.17, -0.012, 0.079, 0.086),
        (-0.225, -0.012, 0.083, 0.088),
        (-0.25, -0.01, 0.07, 0.075),
    ];
    cloth(&mut p, CLOTHES, s + 3.0, &shape);
    let pad = [
        (0.065, 0.06, 0.045, 0.02),
        (0.04, 0.072, 0.06, 0.034),
        (-0.02, 0.076, 0.062, 0.036),
        (-0.075, 0.066, 0.05, 0.026),
    ];
    smooth(&mut p, LEATHER, 3.0, &pad, default());
    soft(
        &mut p,
        LEATHER,
        [0.165, 0.018, 0.16],
        [0.0, -0.045, 0.0],
        0.008,
    );
    let boot = [
        (-0.215, -0.01, 0.066, 0.07),
        (-0.225, -0.01, 0.071, 0.076),
        (-0.3, -0.008, 0.067, 0.072),
        (-0.39, 0.0, 0.064, 0.078),
    ];
    smooth(&mut p, LEATHER, 2.4, &boot, default());
    p
}

fn foot() -> Part {
    let mut p = Part::new(true);
    let shoe = [
        (-0.085, 0.015, 0.05, 0.036),
        (-0.06, 0.016, 0.058, 0.05),
        (0.03, 0.014, 0.06, 0.056),
        (0.09, 0.002, 0.058, 0.045),
        (0.15, -0.012, 0.055, 0.032),
        (0.19, -0.018, 0.046, 0.024),
        (0.212, -0.024, 0.025, 0.014),
    ];
    let lying = turned(at(0.0, -0.035, 0.0), FRAC_PI_2, 0.0, 0.0);
    smooth(&mut p, LEATHER, 2.6, &shoe, lying);
    let sole = [
        (-0.095, -0.088),
        (-0.1, -0.066),
        (0.2, -0.066),
        (0.218, -0.074),
        (0.2, -0.088),
    ];
    p.slab("26282a", &sole, 0.118, 0.0);
    for i in 0..5 {
        let (y, z) = (0.034 - i as f32 * 0.013, 0.062 + i as f32 * 0.021);
        let lace = ("6b6354", Stuff::Cloth);
        p.bar(lace, [-0.026, y, z], [0.026, y, z], 0.0035);
    }
    p
}

fn finger(p: &mut Part, joints: &[[f32; 3]], radius: f32, place: Transform) {
    for pair in joints.windows(2) {
        let [a, b] = [pair[0], pair[1]].map(|j| (place * Vec3::from(j)).to_array());
        p.capsule(LEATHER, a, b, radius);
    }
}

/// A hand that hangs down, its palm towards +Z.
fn glove(p: &mut Part, place: Transform, s: f32) {
    let palm = [
        Ring([0.0, 0.01, 0.0], 0.034, 0.03, 2.4),
        Ring([0.0, -0.02, 0.0], 0.036, 0.028, 2.4),
        Ring([0.0, -0.05, 0.002], 0.043, 0.022, 3.0),
        Ring([0.0, -0.085, 0.004], 0.045, 0.02, 3.4),
        Ring([0.0, -0.1, 0.008], 0.04, 0.016, 3.0),
    ];
    p.skin(LEATHER, &palm, 14, (0.0, 0.0), place);
    let cuff = [
        (0.035, 0.0, 0.042, 0.04),
        (0.02, 0.0, 0.044, 0.042),
        (-0.002, 0.0, 0.04, 0.036),
    ];
    p.skin(WEB, &rings(&cuff, 2.4), 14, (0.0, 0.0), place);
    for i in 0..4 {
        let x = (i as f32 - 1.5) * 0.0215;
        let joints = [
            [x, -0.095, 0.004],
            [x, -0.13, 0.016],
            [x * 0.95, -0.142, 0.044],
            [x * 0.9, -0.122, 0.06],
        ];
        finger(p, &joints, 0.0105, place);
        let knuckle = place * at(x, -0.09, -0.017);
        let size = Vec3::new(0.015, 0.014, 0.01);
        p.soft(("1d1c1b", Stuff::Rubber), size, 0.004, knuckle);
    }
    let thumb = [
        [s * 0.036, -0.04, 0.008],
        [s * 0.054, -0.07, 0.026],
        [s * 0.044, -0.095, 0.048],
    ];
    finger(p, &thumb, 0.0125, place);
}

fn upper_arm(s: f32, band: Option<(&str, Stuff)>) -> Part {
    let mut p = Part::new(true);
    let shape = [
        (0.055, 0.0, 0.045, 0.05),
        (0.03, 0.0, 0.07, 0.075),
        (-0.02, 0.0, 0.078, 0.082),
        (-0.09, 0.0, 0.072, 0.078),
        (-0.16, 0.0, 0.066, 0.072),
        (-0.23, 0.0, 0.064, 0.068),
        (-0.3, 0.0, 0.058, 0.062),
    ];
    cloth(&mut p, CLOTHES, s + 5.0, &shape);
    if let Some(band) = band {
        let shape = [
            (-0.07, 0.0, 0.074, 0.08),
            (-0.074, 0.0, 0.0785, 0.0845),
            (-0.13, 0.0, 0.075, 0.081),
            (-0.134, 0.0, 0.07, 0.076),
        ];
        p.skin(band, &rings(&shape, 2.4), 22, (0.03, s), default());
    }
    p
}

fn lower_arm(s: f32) -> Part {
    let mut p = Part::new(true);
    let shape = [
        (0.03, 0.0, 0.058, 0.062),
        (-0.03, 0.0, 0.062, 0.066),
        (-0.1, 0.0, 0.056, 0.06),
        (-0.17, 0.0, 0.05, 0.053),
        (-0.215, 0.0, 0.05, 0.052),
        (-0.23, 0.0, 0.04, 0.042),
    ];
    cloth(&mut p, CLOTHES, s + 7.0, &shape);
    let pad = [
        (0.035, -0.034, 0.03, 0.02),
        (0.01, -0.045, 0.044, 0.028),
        (-0.05, -0.044, 0.04, 0.026),
        (-0.07, -0.036, 0.026, 0.016),
    ];
    smooth(&mut p, LEATHER, 3.0, &pad, default());
    glove(&mut p, turned(at(0.0, -0.235, 0.0), 0.0, s * 0.4, 0.0), s);
    p
}

fn hips(vest: (&str, Stuff)) -> Part {
    let mut p = Part::new(true);
    let shape = [
        (-0.13, 0.0, 0.15, 0.105),
        (-0.08, 0.0, 0.178, 0.122),
        (0.0, 0.0, 0.18, 0.122),
        (0.08, 0.0, 0.17, 0.115),
        (0.12, 0.0, 0.166, 0.112),
    ];
    cloth(&mut p, CLOTHES, 1.0, &shape);
    let belt = [
        (0.068, 0.0, 0.179, 0.124),
        (0.072, 0.0, 0.183, 0.128),
        (0.108, 0.0, 0.183, 0.128),
        (0.112, 0.0, 0.178, 0.123),
    ];
    smooth(&mut p, LEATHER, 2.4, &belt, default());
    soft(
        &mut p,
        STEEL,
        [0.052, 0.042, 0.012],
        [0.0, 0.09, 0.131],
        0.006,
    );
    soft(&mut p, vest, [0.09, 0.13, 0.06], [0.19, 0.01, 0.02], 0.018);
    soft(
        &mut p,
        LEATHER,
        [0.092, 0.045, 0.063],
        [0.19, 0.062, 0.021],
        0.014,
    );
    soft(
        &mut p,
        vest,
        [0.13, 0.12, 0.07],
        [-0.13, 0.02, -0.12],
        0.022,
    );
    p.cone(STEEL, 0.04, 0.04, 0.15, 12, at(-0.02, 0.02, -0.15));
    p
}

fn torso(vest: (&str, Stuff), band: Option<(&str, Stuff)>) -> Part {
    let mut p = Part::new(true);
    let shirt = [
        (-0.02, 0.0, 0.165, 0.112),
        (0.06, 0.0, 0.17, 0.118),
        (0.16, 0.0, 0.178, 0.124),
        (0.28, 0.0, 0.193, 0.13),
        (0.38, 0.0, 0.205, 0.128),
        (0.45, -0.005, 0.196, 0.115),
        (0.5, -0.01, 0.14, 0.095),
        (0.535, -0.01, 0.085, 0.08),
    ];
    cloth(&mut p, CLOTHES, 1.0, &shirt);
    let shape = [
        (0.1, 0.004, 0.18, 0.138),
        (0.108, 0.004, 0.192, 0.15),
        (0.26, 0.006, 0.2, 0.16),
        (0.38, 0.004, 0.2, 0.156),
        (0.452, 0.0, 0.17, 0.142),
        (0.46, 0.0, 0.15, 0.13),
    ];
    p.skin(vest, &rings(&shape, 3.6), 30, (0.012, 2.0), default());
    if let Some(band) = band {
        let shape = [
            (0.33, 0.005, 0.198, 0.156),
            (0.334, 0.005, 0.204, 0.164),
            (0.396, 0.004, 0.203, 0.162),
            (0.4, 0.004, 0.196, 0.152),
        ];
        smooth(&mut p, band, 3.7, &shape, default());
    }
    for s in [-1.0, 1.0] {
        soft(
            &mut p,
            vest,
            [0.062, 0.035, 0.25],
            [s * 0.125, 0.485, -0.005],
            0.014,
        );
        soft(
            &mut p,
            WEB,
            [0.02, 0.3, 0.012],
            [s * 0.125, 0.3, 0.163],
            0.004,
        );
    }
    for i in 0..4 {
        let up = 0.33 + i as f32 * 0.032;
        soft(&mut p, WEB, [0.33, 0.014, 0.008], [0.0, up, 0.164], 0.003);
    }
    // Pouches with their flaps and buttons.
    for x in [-0.115, 0.0, 0.115] {
        soft(&mut p, WEB, [0.088, 0.15, 0.05], [x, 0.205, 0.178], 0.015);
        soft(
            &mut p,
            vest,
            [0.092, 0.055, 0.056],
            [x, 0.262, 0.179],
            0.014,
        );
        let front = turned(at(x, 0.247, 0.209), FRAC_PI_2, 0.0, 0.0);
        p.cone(STEEL, 0.007, 0.007, 0.006, 8, front);
        soft(&mut p, DARK, [0.05, 0.03, 0.03], [x, 0.285, 0.172], 0.006);
    }
    // A radio.
    soft(
        &mut p,
        LEATHER,
        [0.062, 0.115, 0.036],
        [0.13, 0.41, 0.178],
        0.009,
    );
    p.cone(STEEL, 0.01, 0.01, 0.02, 8, at(0.145, 0.475, 0.178));
    p.bar(LEATHER, [0.148, 0.47, 0.178], [0.165, 0.69, 0.15], 0.0045);
    soft(
        &mut p,
        (GLASS, Stuff::Glass),
        [0.036, 0.022, 0.004],
        [0.13, 0.44, 0.197],
        0.002,
    );
    let badge = (SAND_DARK, Stuff::Cloth);
    soft(
        &mut p,
        badge,
        [0.1, 0.045, 0.006],
        [-0.1, 0.425, 0.167],
        0.002,
    );
    p.cone(
        (OLIVE_DARK, Stuff::Paint),
        0.024,
        0.024,
        0.075,
        12,
        at(-0.16, 0.33, 0.178),
    );
    // The pack, with a roll on top.
    let pack = [
        (0.13, -0.21, 0.13, 0.055),
        (0.15, -0.215, 0.145, 0.07),
        (0.32, -0.215, 0.15, 0.078),
        (0.47, -0.205, 0.13, 0.062),
        (0.49, -0.2, 0.1, 0.045),
    ];
    p.skin(WEB, &rings(&pack, 3.3), 24, (0.03, 0.0), default());
    let pocket = [
        (0.17, -0.295, 0.085, 0.025),
        (0.19, -0.3, 0.095, 0.034),
        (0.3, -0.3, 0.093, 0.032),
        (0.32, -0.29, 0.08, 0.02),
    ];
    p.skin(WEB, &rings(&pocket, 3.3), 18, (0.02, 0.0), default());
    let roll = [
        (-0.17, 0.0, 0.035, 0.035),
        (-0.165, 0.0, 0.055, 0.055),
        (0.0, 0.0, 0.06, 0.06),
        (0.165, 0.0, 0.055, 0.055),
        (0.17, 0.0, 0.035, 0.035),
    ];
    let across = turned(at(0.0, 0.545, -0.2), 0.0, 0.0, FRAC_PI_2);
    p.skin(CANVAS, &rings(&roll, 2.4), 20, (0.05, 0.0), across);
    for x in [-0.09, 0.09] {
        let strap = turned(at(x, 0.545, -0.2), 0.0, 0.0, FRAC_PI_2);
        p.cone(LEATHER, 0.063, 0.063, 0.016, 16, strap);
        soft(&mut p, LEATHER, [0.02, 0.3, 0.01], [x, 0.33, -0.298], 0.004);
    }
    p
}

fn head() -> Part {
    let mut p = Part::new(true);
    // From the neck up, then the features on top.
    let skull = [
        (-0.04, -0.012, 0.056, 0.06),
        (0.03, -0.006, 0.054, 0.06),
        (0.052, 0.016, 0.05, 0.066),
        (0.068, 0.026, 0.058, 0.078),
        (0.095, 0.022, 0.07, 0.087),
        (0.125, 0.014, 0.077, 0.094),
        (0.16, 0.008, 0.081, 0.097),
        (0.185, 0.004, 0.082, 0.1),
        (0.215, 0.0, 0.08, 0.101),
        (0.25, -0.008, 0.072, 0.09),
        (0.28, -0.014, 0.045, 0.058),
    ];
    p.skin(SKIN, &rings(&skull, 2.4), 30, (0.0, 0.0), default());
    let nose = [
        (0.118, 0.108, 0.017, 0.014),
        (0.127, 0.111, 0.0155, 0.018),
        (0.145, 0.107, 0.0095, 0.013),
        (0.175, 0.098, 0.008, 0.008),
    ];
    p.skin(SKIN, &rings(&nose, 2.4), 12, (0.0, 0.0), default());
    let brow = [
        (0.181, 0.082, 0.062, 0.014),
        (0.192, 0.087, 0.063, 0.016),
        (0.208, 0.083, 0.058, 0.013),
    ];
    p.skin(SKIN, &rings(&brow, 2.6), 20, (0.0, 0.0), default());
    soft(
        &mut p,
        LIPS,
        [0.042, 0.006, 0.01],
        [0.0, 0.098, 0.108],
        0.003,
    );
    soft(
        &mut p,
        LIPS,
        [0.036, 0.008, 0.01],
        [0.0, 0.09, 0.107],
        0.003,
    );
    for s in [-1.0, 1.0] {
        p.ball(
            ("cfc6b8", Stuff::Glass),
            0.0115,
            Vec3::new(s * 0.031, 0.166, 0.0885),
        );
        p.ball(
            ("2a1c12", Stuff::Glass),
            0.0066,
            Vec3::new(s * 0.031, 0.166, 0.0945),
        );
        let lid = [
            (0.17, 0.086, 0.012, 0.0115),
            (0.1725, 0.0865, 0.016, 0.0135),
            (0.186, 0.085, 0.017, 0.014),
        ];
        p.skin(
            SKIN,
            &rings(&lid, 2.4),
            12,
            (0.0, 0.0),
            at(s * 0.032, 0.0, 0.0),
        );
        let above = turned(at(s * 0.034, 0.196, 0.1025), 0.0, 0.0, -s * 0.1);
        p.soft(HAIR, Vec3::new(0.038, 0.009, 0.012), 0.003, above);
        let ear = [
            (0.125, 0.0, 0.005, 0.008),
            (0.142, -0.002, 0.008, 0.014),
            (0.168, -0.006, 0.009, 0.018),
            (0.182, -0.008, 0.005, 0.011),
        ];
        let side = turned(at(s * 0.081, 0.0, 0.0), 0.0, 0.0, -s * 0.12);
        p.skin(SKIN, &rings(&ear, 2.4), 12, (0.0, 0.0), side);
    }
    let scarf = [
        (-0.05, 0.0, 0.085, 0.09),
        (-0.03, 0.004, 0.098, 0.1),
        (0.0, 0.012, 0.092, 0.1),
        (0.022, 0.014, 0.086, 0.096),
        (0.044, 0.012, 0.072, 0.082),
    ];
    p.skin(SCARF, &rings(&scarf, 2.4), 26, (0.13, 3.0), default());
    p
}

/// A helmet with a rolled rim, a strap and goggles.
fn helmet(p: &mut Part, colour: (&str, Stuff)) {
    let back = turned(default(), -0.03, 0.0, 0.0);
    let shell = [
        (0.188, -0.012, 0.118, 0.138),
        (0.196, -0.012, 0.122, 0.143),
        (0.204, -0.012, 0.112, 0.131),
        (0.235, -0.013, 0.11, 0.129),
        (0.27, -0.014, 0.1, 0.117),
        (0.3, -0.015, 0.08, 0.094),
        (0.32, -0.016, 0.05, 0.06),
        (0.325, -0.016, 0.012, 0.015),
    ];
    p.skin(colour, &rings(&shell, 2.4), 32, (0.0, 0.0), back);
    let strap = [
        (0.22, -0.013, 0.1145, 0.1335),
        (0.223, -0.013, 0.117, 0.136),
        (0.243, -0.013, 0.1125, 0.1315),
        (0.246, -0.013, 0.11, 0.129),
    ];
    p.skin(LEATHER, &rings(&strap, 2.4), 32, (0.0, 0.0), back);
    for s in [-1.0, 1.0] {
        let frame = [
            (0.222, 0.118, 0.034, 0.014),
            (0.23, 0.121, 0.038, 0.019),
            (0.26, 0.112, 0.037, 0.018),
            (0.266, 0.106, 0.032, 0.013),
        ];
        let glass = [(0.23, 0.13, 0.03, 0.012), (0.256, 0.122, 0.029, 0.012)];
        let place = at(s * 0.038, 0.0, 0.0);
        p.skin(LEATHER, &rings(&frame, 3.0), 16, (0.0, 0.0), place);
        p.skin(
            (GLASS, Stuff::Glass),
            &rings(&glass, 3.0),
            14,
            (0.0, 0.0),
            place,
        );
        p.bar(
            LEATHER,
            [s * 0.094, 0.2, 0.0],
            [s * 0.074, 0.07, 0.05],
            0.005,
        );
        p.bar(LEATHER, [s * 0.074, 0.07, 0.05], [0.0, 0.045, 0.078], 0.005);
    }
}

/// The gun somebody carries, along +Z.
fn carried() -> Part {
    const STOCK: &str = "6d4e31";
    let grip = ("4a3a2c", Stuff::Wood);
    let mut p = Part::in_the_air(true);
    soft(&mut p, DARK, [0.05, 0.085, 0.34], [0.0, 0.0, 0.0], 0.012);
    soft(&mut p, DARK, [0.044, 0.035, 0.3], [0.0, 0.055, 0.0], 0.012);
    soft(
        &mut p,
        STOCK,
        [0.056, 0.07, 0.22],
        [0.0, 0.008, 0.27],
        0.016,
    );
    soft(&mut p, STOCK, [0.045, 0.04, 0.2], [0.0, 0.058, 0.26], 0.014);
    p.bar(DARK, [0.0, 0.012, 0.36], [0.0, 0.012, 0.64], 0.013);
    p.bar(DARK, [0.0, 0.012, 0.62], [0.0, 0.012, 0.7], 0.02);
    soft(&mut p, DARK, [0.012, 0.07, 0.02], [0.0, 0.045, 0.58], 0.003);
    soft(&mut p, DARK, [0.03, 0.025, 0.04], [0.0, 0.08, 0.13], 0.004);
    let magazine = [
        (0.03, -0.03),
        (0.115, -0.03),
        (0.15, -0.14),
        (0.2, -0.23),
        (0.125, -0.26),
        (0.07, -0.15),
    ];
    p.slab(DARK, &magazine, 0.034, 0.0);
    p.slab(
        grip,
        &[
            (-0.05, -0.03),
            (-0.12, -0.03),
            (-0.16, -0.15),
            (-0.1, -0.16),
        ],
        0.036,
        0.0,
    );
    let butt = [
        (-0.16, 0.035),
        (-0.16, -0.03),
        (-0.42, -0.13),
        (-0.45, -0.12),
        (-0.44, 0.02),
    ];
    p.slab(STOCK, &butt, 0.042, 0.0);
    // The bolt, pins, and the trigger in its guard.
    p.bar(STEEL, [0.03, 0.035, 0.02], [0.055, 0.035, 0.02], 0.006);
    for z in [-0.13, -0.06, 0.13] {
        p.bar(STEEL, [-0.027, 0.0, z], [0.027, 0.0, z], 0.0045);
    }
    soft(
        &mut p,
        DARK,
        [0.008, 0.006, 0.06],
        [0.0, -0.066, 0.0],
        0.002,
    );
    soft(
        &mut p,
        DARK,
        [0.008, 0.034, 0.006],
        [0.0, -0.052, 0.032],
        0.002,
    );
    soft(
        &mut p,
        DARK,
        [0.006, 0.026, 0.008],
        [0.0, -0.045, -0.004],
        0.002,
    );
    p
}

/// What sets one figure apart from another.
struct Outfit<'a> {
    vest: (&'a str, Stuff),
    band: Option<(&'a str, Stuff)>,
    helmet: (&'a str, Stuff),
    seated: bool,
}

fn figure(outfit: Outfit) -> Part {
    let Outfit {
        vest,
        band,
        helmet: hat,
        seated,
    } = outfit;
    let waist = at(0.0, 0.955, 0.0);
    let mut p = Part::new(true);
    p.add(&hips(vest), waist);
    if !seated {
        for s in [-1.0, 1.0] {
            let leg = waist * turned(at(s * 0.1, -0.06, 0.0), -0.03, 0.0, s * 0.09);
            let knee = leg * turned(at(0.0, -0.43, 0.0), 0.06, 0.0, 0.0);
            let ankle = knee * turned(at(0.0, -0.38, 0.0), -0.027, 0.0, -s * 0.09);
            p.add(&thigh(s), leg);
            p.add(&shin(s), knee);
            p.add(&foot(), ankle);
        }
    }
    let chest = waist * at(0.0, 0.08, 0.0);
    p.add(&torso(vest, band), chest);
    let mut top = head();
    helmet(&mut top, hat);
    p.add(&top, chest * at(0.0, 0.56, 0.0));

    // Each arm bends so that its hand lands on the gun, or on the wheel.
    let gun = turned(at(-0.1, 0.27, 0.33), 0.2, 0.4, 0.0);
    if !seated {
        p.add(&carried(), chest * gun);
    }
    for s in [-1.0f32, 1.0] {
        let hand = match (seated, s < 0.0) {
            (true, _) => Vec3::new(s * 0.18, 0.2, 0.42),
            (false, true) => gun * Vec3::new(0.0, -0.09, -0.1),
            (false, false) => gun * Vec3::new(0.0, -0.045, 0.17),
        };
        reach(&mut p, chest, s, hand, &upper_arm(s, band), &lower_arm(s));
    }
    turned_round(&p)
}

/// Looks along -Z, and is as tall as a person.
fn turned_round(p: &Part) -> Part {
    let mut out = Part::new(true);
    let turn = Quat::from_rotation_y(PI);
    out.add(p, Transform::from_rotation(turn).with_scale(SIZE));
    // Joints have been moved since they were made.
    out.stands();
    out
}

/// Adds an arm that bends so that its hand is there, as seen from the chest.
fn reach(p: &mut Part, chest: Transform, s: f32, hand: Vec3, upper: &Part, lower: &Part) {
    let shoulder = Vec3::new(s * 0.235, 0.46, 0.0);
    let (up, low) = (0.28, 0.27);
    let long = (hand - shoulder).length().min(up + low - 0.005);
    let way = (hand - shoulder).normalize();
    let bend = (up * up + long * long - low * low) / (2.0 * up * long);
    let out = Vec3::new(s * 0.75, -1.0, -0.25);
    let out = (out - way * out.dot(way)).normalize();
    let elbow = shoulder + way * up * bend + out * up * (1.0 - bend * bend).sqrt();
    let wrist = shoulder + way * long;
    let bone = |from: Vec3, to: Vec3| {
        let turn = Quat::from_rotation_arc(Vec3::NEG_Y, (to - from).normalize());
        chest * Transform::from_translation(from).with_rotation(turn)
    };
    p.add(upper, bone(shoulder, elbow));
    p.add(lower, bone(elbow, wrist));
}

/// Somebody who lives here, without legs, which are drawn apart.
pub fn stranger([shirt, trousers, hat]: [&str; 3], hands: Hands) -> Part {
    let [shirt, trousers, hat] = [shirt, trousers, hat].map(|c| (c, Stuff::Cloth));
    let mut p = Part::new(true);
    let waist = at(0.0, 0.955, 0.0);
    let mut hips = Part::new(true);
    let shape = [
        (-0.13, 0.0, 0.15, 0.105),
        (-0.08, 0.0, 0.178, 0.122),
        (0.0, 0.0, 0.18, 0.122),
        (0.1, 0.0, 0.168, 0.114),
    ];
    cloth(&mut hips, trousers, 1.0, &shape);
    p.add(&hips, waist);
    let chest = waist * at(0.0, 0.08, 0.0);
    let mut torso = Part::new(true);
    let shape = [
        (-0.04, 0.0, 0.176, 0.122),
        (0.06, 0.0, 0.178, 0.126),
        (0.16, 0.0, 0.18, 0.126),
        (0.28, 0.0, 0.193, 0.13),
        (0.38, 0.0, 0.205, 0.128),
        (0.45, -0.005, 0.196, 0.115),
        (0.5, -0.01, 0.14, 0.095),
        (0.535, -0.01, 0.085, 0.08),
    ];
    cloth(&mut torso, shirt, 1.0, &shape);
    for i in 0..5 {
        let button = [0.0, 0.08 + i as f32 * 0.08, 0.128];
        soft(&mut torso, DARK, [0.012, 0.012, 0.008], button, 0.003);
    }
    p.add(&torso, chest);
    let mut top = head();
    // A straw hat or a cap.
    let crown = [
        (0.2, -0.012, 0.094, 0.115),
        (0.25, -0.013, 0.092, 0.112),
        (0.3, -0.015, 0.078, 0.092),
        (0.32, -0.016, 0.03, 0.04),
    ];
    smooth(&mut top, hat, 2.4, &crown, default());
    let brim = [(0.2, 0.02, 0.15, 0.18), (0.21, 0.02, 0.15, 0.18)];
    smooth(&mut top, hat, 2.2, &brim, default());
    p.add(&top, chest * at(0.0, 0.56, 0.0));
    for s in [-1.0f32, 1.0] {
        let mut upper = Part::new(true);
        let sleeve = [
            (0.055, 0.0, 0.045, 0.05),
            (0.03, 0.0, 0.07, 0.075),
            (-0.02, 0.0, 0.074, 0.078),
            (-0.16, 0.0, 0.062, 0.066),
            (-0.3, 0.0, 0.054, 0.056),
        ];
        cloth(&mut upper, shirt, s + 5.0, &sleeve);
        let mut lower = Part::new(true);
        let skin = [
            (0.03, 0.0, 0.044, 0.046),
            (-0.08, 0.0, 0.044, 0.046),
            (-0.2, 0.0, 0.032, 0.034),
            (-0.26, 0.0, 0.034, 0.024),
            (-0.32, 0.004, 0.04, 0.022),
            (-0.4, 0.01, 0.03, 0.016),
        ];
        smooth(&mut lower, SKIN, 2.4, &skin, default());
        let hand = match hands {
            Hands::Wheel => Vec3::new(s * 0.18, 0.2, 0.42),
            Hands::Up => Vec3::new(s * 0.34, 0.9, 0.12),
        };
        reach(&mut p, chest, s, hand, &upper, &lower);
    }
    turned_round(&p)
}

pub fn person(vest: &str, seated: bool) -> Part {
    figure(Outfit {
        vest: (vest, Stuff::Cloth),
        band: None,
        helmet: (vest, Stuff::Paint),
        seated,
    })
}

pub fn guard(vest: &str, band: (&str, Stuff)) -> Part {
    figure(Outfit {
        vest: (vest, Stuff::Cloth),
        band: Some(band),
        helmet: (vest, Stuff::Paint),
        seated: false,
    })
}

/// The player's own arm: the hand is here, and the elbow there.
fn arm(p: &mut Part, hand: Vec3, elbow: Vec3, roll: f32, s: f32) {
    let turn = Quat::from_rotation_arc(Vec3::Y, (hand - elbow).normalize());
    let place = Transform::from_translation(hand).with_rotation(turn * Quat::from_rotation_y(roll));
    let sleeve = [
        (-0.5, 0.0, 0.07, 0.07),
        (-0.4, 0.0, 0.066, 0.068),
        (-0.3, 0.0, 0.062, 0.062),
        (-0.2, 0.0, 0.056, 0.058),
        (-0.12, 0.0, 0.05, 0.052),
        (-0.06, 0.0, 0.049, 0.05),
        (-0.045, 0.0, 0.042, 0.043),
    ];
    p.skin(SLEEVE, &rings(&sleeve, 2.4), 24, (0.07, 4.0), place);
    glove(p, place * turned(at(0.0, -0.03, 0.0), PI, 0.0, 0.0), s);
}

/// The player's own hands on something along -Z, seen from behind it.
pub fn hands(p: &mut Part, grip: f32, front: f32) {
    let left = Vec3::new(-0.045, -0.045, front);
    arm(p, left, left + Vec3::new(-0.255, -0.375, 0.39), 2.4, 1.0);
    right_hand(p, [0.045, -0.11, grip]);
}

pub fn right_hand(p: &mut Part, hand: [f32; 3]) {
    let hand = Vec3::from(hand);
    arm(p, hand, hand + Vec3::new(0.155, -0.29, 0.32), -0.7, 1.0);
}
