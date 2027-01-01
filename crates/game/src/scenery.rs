//! Models of what belongs to the biomes along the highway: trees, crops,
//! grass, and buildings and other things to see from the road.

use crate::model::{DARK, OLIVE, RED, STEEL};
use crate::part::{Part, Stuff, paint};
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use tsb_sim::course::{Plant, random};
use tsb_sim::land::{Field, LooseKind, PropKind};

const BOARD: &str = "8f6a43";
const BOARD_DARK: &str = "6d4e31";
const WHITE: &str = "e9e4d6";
const GLASS: (&str, Stuff) = ("2b3a42", Stuff::Glass);
const CONCRETE: (&str, Stuff) = ("a9a598", Stuff::Concrete);

fn at(x: f32, y: f32, z: f32) -> Transform {
    Transform::from_xyz(x, y, z)
}

/// Lying along X.
fn lying(x: f32, y: f32, z: f32) -> Transform {
    at(x, y, z).with_rotation(Quat::from_rotation_z(FRAC_PI_2))
}

/// Lying along Z.
fn ahead(x: f32, y: f32, z: f32) -> Transform {
    at(x, y, z).with_rotation(Quat::from_rotation_x(-FRAC_PI_2))
}

fn leaf(colour: &str) -> (&str, Stuff) {
    (colour, Stuff::Leaf)
}

pub fn plant(plant: Plant, fine: bool) -> Part {
    match plant {
        Plant::Pine => crate::model::pine(fine),
        Plant::Rock => crate::model::rock(fine),
        Plant::Bush => crate::model::bush(fine),
        Plant::Oak => oak(fine),
        Plant::Palm => palm(fine),
    }
}

/// For so far away that only the outline can be seen.
pub fn far_plant(kind: Plant) -> Part {
    let mut p = Part::new(false);
    match kind {
        Plant::Pine => {
            p.tent(leaf("3f6340"), 1.6, 4.4, 4, at(0.0, 0.8, 0.0));
            let turned = at(0.0, 3.7, 0.0).with_rotation(Quat::from_rotation_y(0.7));
            p.tent(leaf("4f7449"), 0.95, 3.4, 4, turned);
        }
        Plant::Oak => {
            p.cone("6e5540", 0.4, 0.3, 3.0, 4, at(0.0, 1.3, 0.0));
            let crown = at(0.0, 4.7, 0.0).with_scale(Vec3::new(2.9, 2.3, 2.9));
            p.lump(leaf("5f8742"), crown, 9);
        }
        kind => return plant(kind, false),
    }
    p
}

fn oak(fine: bool) -> Part {
    let mut p = Part::new(fine);
    p.cone("6e5540", 0.42, 0.28, 3.4, 6, at(0.0, 1.4, 0.0));
    let lumps = [
        (2.3, 4.6, 0.0, 0.0, "5d8540"),
        (1.8, 4.0, 1.5, 0.5, "527a39"),
        (1.7, 4.2, -1.4, -0.6, "689147"),
        (1.6, 5.9, 0.3, -0.3, "739c50"),
        (1.4, 4.1, 0.1, 1.6, "588040"),
    ];
    for (i, (r, y, x, z, colour)) in lumps.into_iter().enumerate() {
        let place = at(x, y, z).with_scale(Vec3::new(r, r * 0.8, r));
        p.lump(leaf(colour), place, 20 + i as u32);
    }
    p
}

fn palm(fine: bool) -> Part {
    let mut p = Part::new(fine);
    let trunk = |t: f32| [(t * 1.4).sin() * 1.5, t * 7.0, 0.0];
    for i in 0..4 {
        let [from, to] = [i, i + 1].map(|i| trunk(i as f32 / 4.0));
        let colour = ["8d7352", "9a8060"][i % 2];
        p.bar((colour, Stuff::Wood), from, to, 0.2 - i as f32 * 0.025);
    }
    let top = Vec3::from(trunk(1.0));
    for i in 0..9 {
        let out = Quat::from_rotation_y(i as f32 * 0.7) * Vec3::X;
        let across = out.cross(Vec3::Y);
        let rib = [
            (0.1, 0.05, 0.1),
            (1.4, 0.75, 0.42),
            (2.5, 0.2, 0.32),
            (3.3, -0.9, 0.03),
        ]
        .map(|(far, up, wide)| {
            let middle = top + out * far + Vec3::Y * up;
            [middle - across * wide, middle + across * wide]
        });
        for pair in rib.windows(2) {
            let ([a, b], [d, c]) = (pair[0], pair[1]);
            p.blade(["5f8a44", "6d9a4c"][i % 2], [a, b, c, d]);
        }
    }
    for i in 0..3 {
        let a = i as f32 * 2.1;
        let nut = top + Vec3::new(a.cos() * 0.24, -0.15, a.sin() * 0.24);
        p.lump(
            ("6b4a2c", Stuff::Wood),
            Transform::from_translation(nut).with_scale(Vec3::splat(0.17)),
            30 + i,
        );
    }
    p
}

/// White, to be given the colour of the place.
pub fn tuft(colour: Color) -> Part {
    let mut p = Part::new(false);
    for i in 0..5 {
        let a = i as f32 * 1.26;
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let across = Vec3::new(-out.z, 0.0, out.x) * 0.05;
        let foot = out * (0.05 + 0.05 * i as f32);
        let tip = foot + out * 0.14 + Vec3::Y * (0.4 + (i % 3) as f32 * 0.13);
        p.spike(colour, [foot - across, foot + across, tip]);
    }
    p
}

/// A square of crops, this wide, with its middle at the foot: up close, from
/// further off, and as rows, with how close each must be.
pub fn crop(field: Field, wide: f32) -> Vec<(Part, f32)> {
    vec![
        (stalks(field, wide, true), 38.0),
        (stalks(field, wide, false), 95.0),
        (rows(field, wide, (wide / 2.0) as i32, 1.0), f32::MAX),
    ]
}

/// Every stalk on its own. All of them stand at the same places if they are
/// plain, and are as tall.
fn stalks(field: Field, wide: f32, fine: bool) -> Part {
    let mut p = Part::new(fine);
    let half = wide / 2.0;
    let mut stand = |step: f32, plant: &dyn Fn(&mut Part, Vec3, f32, f32)| {
        let n = (wide / step).round() as i32;
        let step = wide / n as f32;
        for (i, j) in (0..n).flat_map(|i| (0..n).map(move |j| (i, j))) {
            let r = |salt| random(i, j, salt);
            let foot = Vec3::new(
                (i as f32 + 0.5) * step - half + (r(1) - 0.5) * 0.25,
                -0.15,
                (j as f32 + 0.5) * step - half + (r(2) - 0.5) * 0.25,
            );
            plant(&mut p, foot, r(3), r(4) * TAU);
        }
    };
    match field {
        Field::Wheat if !fine => stand(1.0, &|p, foot, size, turn| {
            let side = Vec3::new(turn.cos(), 0.0, turn.sin()) * 0.5;
            let [low, high] = [foot, foot + Vec3::Y * (1.05 + size * 0.2)];
            let colour = if size > 0.5 { "d9b24c" } else { "c79d3c" };
            p.blade(
                colour,
                [low - side * 0.5, low + side * 0.5, high + side, high - side],
            );
        }),
        Field::Corn if !fine => stand(0.9, &|p, foot, size, turn| {
            let tall = 2.2 + size * 0.45;
            let up = |y: f32| foot + Vec3::Y * y;
            for (k, y) in [1.0 + size * 0.3, 1.45].into_iter().enumerate() {
                let a = turn + k as f32 * FRAC_PI_2;
                let side = Vec3::new(a.cos(), 0.0, a.sin()) * 0.5;
                // Leaves to both sides, and the stalk above them.
                let light = paint(CORN_LIGHT[k]);
                for side in [side, -side] {
                    let low = (paint(CORN_DARK), up(0.0));
                    p.shaded([low, (light, up(y) + side), (light, up(tall))]);
                }
            }
            tassel(p, up(tall - 0.1), turn, 1);
        }),
        Field::Sunflowers if !fine => stand(1.1, &|p, foot, size, turn| {
            let tall = 1.6 + size * 0.3;
            let up = |y: f32| foot + Vec3::Y * y;
            let side = Vec3::new(turn.cos(), 0.0, turn.sin()) * 0.4;
            p.blade(
                "5f8a3a",
                [up(0.0), up(0.95) + side, up(tall), up(0.95) - side],
            );
            let lean = Quat::from_rotation_x(0.35);
            let on = |x: f32, y: f32| up(tall) + lean * Vec3::new(x, y, 0.0);
            p.blade(
                "f0b92c",
                [on(0.0, -0.36), on(0.36, 0.0), on(0.0, 0.36), on(-0.36, 0.0)],
            );
        }),
        Field::Wheat => stand(0.6, &|p, foot, size, turn| {
            let up = Vec3::Y * (1.05 + size * 0.2);
            for (k, colour) in ["d9b24c", "c79d3c"].into_iter().enumerate() {
                let a = turn + k as f32 * FRAC_PI_2;
                let side = Vec3::new(a.cos(), 0.0, a.sin()) * 0.3;
                let [low, high] = [foot, foot + up];
                p.blade(
                    colour,
                    [low - side * 0.4, low + side * 0.4, high + side, high - side],
                );
            }
        }),
        Field::Corn => stand(0.9, &|p, foot, size, turn| {
            let tall = 2.2 + size * 0.45;
            let up = |y: f32| foot + Vec3::Y * y;
            let dark = paint(CORN_DARK);
            for k in 0..2 {
                let a = turn + k as f32 * FRAC_PI_2;
                let thin = Vec3::new(a.cos(), 0.0, a.sin()) * 0.04;
                let light = paint(CORN_LIGHT[1]);
                p.shaded([(dark, foot - thin), (dark, foot + thin), (light, up(tall))]);
            }
            // The leaves take turns on both sides, rise, and hang over.
            const LEAVES: i32 = 7;
            for k in 0..LEAVES {
                let on = k as f32 / (LEAVES - 1) as f32;
                let a = turn + k as f32 * PI + (size * 7.0 + k as f32 * 1.9).sin() * 0.7;
                let out = Vec3::new(a.cos(), 0.0, a.sin());
                let wide = Vec3::new(-out.z, 0.0, out.x) * 0.075;
                let y = 0.35 + on * (tall - 0.75);
                let long = 0.75 - 0.3 * (on - 0.45).abs();
                let bend = up(y + 0.32) + out * long * 0.55;
                let tip = up(y + 0.32 - 0.38 * (1.0 - on * 0.6)) + out * long;
                let light = paint(CORN_LIGHT[k as usize % 2]);
                let start = dark.mix(&light, on * 0.6);
                p.shaded([(start, up(y)), (light, bend + wide), (light, bend - wide)]);
                p.shaded([(light, bend + wide), (light, tip), (light, bend - wide)]);
            }
            let out = Vec3::new(turn.sin(), 0.0, turn.cos());
            let cob = |y: f32, x: f32| up(1.05 + size * 0.3 + y) + out * x;
            p.blade(
                "a9b45c",
                [
                    cob(0.0, 0.03),
                    cob(0.12, 0.16),
                    cob(0.34, 0.15),
                    cob(0.2, 0.05),
                ],
            );
            tassel(p, up(tall - 0.12), turn, 3);
        }),
        Field::Sunflowers => stand(1.1, &|p, foot, size, turn| {
            let tall = 1.6 + size * 0.3;
            let up = |y: f32| foot + Vec3::Y * y;
            let side = Vec3::new(turn.cos(), 0.0, turn.sin());
            let thin = side * 0.04;
            p.blade("6f8f3f", [foot - thin, foot + thin, up(tall), up(tall)]);
            p.blade(
                "5f8a3a",
                [
                    up(0.7),
                    up(0.95) + side * 0.45,
                    up(1.1),
                    up(0.95) - side * 0.45,
                ],
            );
            // All look the same way.
            for (r, colour, z) in [(0.34, "f0b92c", 0.0), (0.15, "5b3a1e", -0.03)] {
                let ring = |k: i32| {
                    let a = k as f32 / 8.0 * TAU;
                    let on = Vec3::new(a.cos() * r, a.sin() * r, z);
                    up(tall) + Quat::from_rotation_x(0.35) * on
                };
                p.blade(colour, [ring(0), ring(1), ring(2), ring(3)]);
                p.blade(colour, [ring(0), ring(3), ring(4), ring(7)]);
                p.blade(colour, [ring(4), ring(5), ring(6), ring(7)]);
            }
        }),
        Field::Ploughed | Field::Pasture => {}
    }
    p
}

const CORN_DARK: &str = "3c5f2a";
const CORN_LIGHT: [&str; 2] = ["5a8536", "6f9742"];

/// What stands on top of corn.
fn tassel(p: &mut Part, foot: Vec3, turn: f32, count: i32) {
    let straw = paint("cdb469");
    for k in 0..count {
        let a = turn + k as f32 * TAU / 3.0;
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let (lean, thin) = if count == 1 {
            (0.0, 0.08)
        } else {
            (0.16, 0.035)
        };
        let top = foot + Vec3::Y * 0.46 + out * lean;
        let side = Vec3::new(-out.z, 0.0, out.x) * thin;
        let middle = foot.lerp(top, 0.55);
        p.shaded([(straw, foot), (straw, middle + side), (straw, top)]);
        p.shaded([(straw, foot), (straw, top), (straw, middle - side)]);
    }
}

/// The same from further off: a few ragged rows, both ways.
pub fn rows(field: Field, wide: f32, count: i32, long: f32) -> Part {
    let mut p = Part::new(false);
    let (tall, low, colours) = match field {
        Field::Wheat => (1.0, "b98f38", ["d2aa48", "c79d3c"]),
        Field::Corn => (2.2, CORN_DARK, CORN_LIGHT),
        Field::Sunflowers => (1.75, "5f8a3a", ["dcae34", "6f8f3f"]),
        _ => return p,
    };
    let half = wide / 2.0;
    let pieces = (wide / long) as i32;
    for turned in [false, true] {
        let rows = if turned { (count + 1) / 2 } else { count };
        for i in 0..rows {
            let z = (i as f32 + 0.5) * wide / rows as f32 - half;
            for j in 0..pieces {
                let up = |j: i32| tall * (0.86 + 0.2 * random(i, j, 41 + u32::from(turned)));
                let place = |x: f32, y: f32| match turned {
                    false => Vec3::new(x, y, z),
                    true => Vec3::new(z, y, x),
                };
                let (from, to) = (j as f32 * long - half, (j + 1) as f32 * long - half);
                let colour = colours[(i + j) as usize % 2];
                let (light, dark) = (paint(colour), paint(low));
                let [a, b] = [(dark, place(from, -0.3)), (dark, place(to, -0.3))];
                let [c, d] = [(light, place(to, up(j + 1))), (light, place(from, up(j)))];
                p.shaded([a, b, c]).shaded([a, c, d]);
                if field == Field::Corn {
                    let middle = (from + to) / 2.0;
                    let y = (up(j) + up(j + 1)) / 2.0;
                    let thin = long * 0.17;
                    let foot = [
                        place(middle - thin, y - 0.06),
                        place(middle + thin, y - 0.06),
                    ];
                    p.spike(paint("cdb469"), [foot[0], foot[1], place(middle, y + 0.42)]);
                }
            }
        }
    }
    p
}

/// A square of crops that a car has driven over.
pub fn pressed(field: Field, wide: f32) -> Part {
    let mut p = Part::new(false);
    let colours = match field {
        Field::Wheat => ["c9a243", "b78f36"],
        Field::Corn => ["5d7d36", "6f8d43"],
        _ => ["6b7d30", "c49a30"],
    };
    for i in 0..(wide * 7.0) as i32 {
        let r = |salt| random(i, 3, salt) - 0.5;
        let middle = Vec3::new(r(1) * wide, 0.06 + 0.08 * (r(2) + 0.5), r(3) * wide);
        let along = Vec3::new(0.6 + 0.4 * r(4), r(5) * 0.1, r(6) * 0.7) * 0.7;
        let side = Vec3::new(-along.z, 0.0, along.x) * 0.16;
        let [a, b] = [middle - along, middle + along];
        p.blade(
            colours[i as usize % 2],
            [a - side, a + side, b + side, b - side],
        );
    }
    p
}

/// Something to drive through, standing along X.
pub fn loose(kind: LooseKind, fine: bool) -> Part {
    let mut p = Part::new(fine);
    match kind {
        LooseKind::Rail => {
            for x in [-1.45, 0.0] {
                p.cube(BOARD, [0.16, 1.5, 0.16], [x, 0.45, 0.0]);
            }
            for y in [0.5, 0.95] {
                p.cube("a9814b", [3.0, 0.16, 0.07], [0.0, y, -0.1]);
            }
        }
        LooseKind::Bale => {
            let straw = ("d3ab52", Stuff::Cloth);
            p.cone(straw, 0.95, 0.95, 1.5, 12, lying(0.0, 0.93, 0.0));
            let ends = ("b98f3e", Stuff::Cloth);
            p.cone(ends, 0.6, 0.6, 1.54, 12, lying(0.0, 0.93, 0.0));
        }
        LooseKind::Scarecrow => {
            let shirt = ("8a4b3a", Stuff::Cloth);
            p.bar(BOARD_DARK, [0.0, -0.2, 0.0], [0.0, 2.0, 0.0], 0.05);
            p.bar(BOARD, [-0.9, 1.45, 0.0], [0.9, 1.45, 0.0], 0.045);
            p.cube(shirt, [0.6, 0.8, 0.3], [0.0, 1.25, 0.0]);
            p.cube(shirt, [1.4, 0.22, 0.24], [0.0, 1.48, 0.0]);
            let head = at(0.0, 1.95, 0.0).with_scale(Vec3::splat(0.24));
            p.lump(("dcc07c", Stuff::Cloth), head, 6);
            let hat = ("c9a552", Stuff::Cloth);
            p.cone(hat, 0.42, 0.42, 0.05, 9, at(0.0, 2.1, 0.0));
            p.cone(hat, 0.22, 0.12, 0.26, 9, at(0.0, 2.24, 0.0));
        }
        LooseKind::Stand => {
            p.cube(BOARD, [2.2, 0.7, 1.2], [0.0, 0.5, 0.0]);
            for x in [-1.0, 1.0] {
                p.bar(BOARD_DARK, [x, 0.0, 0.5], [x, 2.3, 0.5], 0.05);
                p.bar(BOARD_DARK, [x, 0.0, -0.5], [x, 2.0, -0.5], 0.05);
            }
            for i in 0..5 {
                let colour = ([RED, WHITE][i % 2], Stuff::Cloth);
                let place =
                    at(-1.0 + i as f32 * 0.5, 2.2, 0.0).with_rotation(Quat::from_rotation_x(-0.19));
                p.block(colour, Vec3::new(0.5, 0.06, 1.6), place);
            }
            for i in 0..14 {
                let z = if i < 7 { 0.25 } else { -0.2 };
                let place = at(-0.9 + (i % 7) as f32 * 0.3, 0.98, z);
                let colour = ["e8902c", "c8402f", "d9b52f"][i % 3];
                let fruit = place.with_scale(Vec3::splat(0.15));
                p.lump((colour, Stuff::Rubber), fruit, i as u32);
            }
        }
        LooseKind::Log => {
            let bark = ("7a5638", Stuff::Wood);
            p.cone(bark, 0.26, 0.26, 3.6, 8, lying(0.0, 0.24, 0.0));
            let ends = ("cfa672", Stuff::Wood);
            p.cone(ends, 0.2, 0.2, 3.64, 8, lying(0.0, 0.24, 0.0));
        }
        LooseKind::Boxes => {
            let boxes = [
                (0.0, 0.4, 0.0, 0.8, "b98d5a"),
                (0.75, 0.3, 0.2, 0.6, "c79b66"),
                (0.2, 1.1, 0.05, 0.62, "a97f4e"),
            ];
            for (i, (x, y, z, wide, colour)) in boxes.into_iter().enumerate() {
                let place = at(x, y, z).with_rotation(Quat::from_rotation_y(i as f32 * 0.4));
                p.block((colour, Stuff::Cloth), Vec3::splat(wide), place);
            }
        }
        LooseKind::Cone => {
            p.cube(DARK, [0.5, 0.06, 0.5], [0.0, 0.05, 0.0]);
            p.cone(
                ("e8662a", Stuff::Rubber),
                0.19,
                0.04,
                0.72,
                9,
                at(0.0, 0.42, 0.0),
            );
            let band = at(0.0, 0.45, 0.0);
            p.cone((WHITE, Stuff::Rubber), 0.16, 0.12, 0.16, 9, band);
        }
        LooseKind::Parasol => {
            p.bar(WHITE, [0.0, 0.0, 0.0], [0.2, 2.4, 0.0], 0.04);
            let top = Vec3::new(0.22, 2.75, 0.0);
            for i in 0..8 {
                let rim = |i: i32| {
                    let a = i as f32 * PI / 4.0;
                    top + Vec3::new(a.cos() * 1.7, -0.75, a.sin() * 1.7)
                };
                let colour = ["efeadc", "d2553a"][i as usize % 2];
                p.blade(colour, [top, rim(i + 1), rim(i), rim(i)]);
            }
            p.cube(("3f8f94", Stuff::Cloth), [0.9, 0.05, 2.0], [1.6, 0.06, 0.3]);
        }
        LooseKind::Tumbleweed => {
            for i in 0..16 {
                let a = i as f32 * 2.4;
                let y = 1.0 - i as f32 / 7.5;
                let on = |a: f32, y: f32| {
                    let r = (1.0 - y * y).max(0.02).sqrt() * 0.65;
                    [a.cos() * r, 0.62 + y * 0.6, a.sin() * r]
                };
                let colour = (["a5824f", "8d6c3f"][i % 2], Stuff::Wood);
                p.bar(colour, on(a, y), on(a + 1.6, -y * 0.6), 0.028);
            }
        }
    }
    p
}

/// What flies off a thing that is hit: two colours, and how many bits.
pub fn bits(kind: LooseKind) -> ([&'static str; 2], i32) {
    match kind {
        LooseKind::Rail => (["a37d52", "8f6a43"], 5),
        LooseKind::Bale => (["d3ab52", "e0bf6e"], 16),
        LooseKind::Scarecrow => (["dcc07c", "8a4b3a"], 8),
        LooseKind::Stand => (["e8902c", "c8402f"], 14),
        LooseKind::Log => (["cfa672", "7a5638"], 5),
        LooseKind::Boxes => (["c79b66", "a97f4e"], 7),
        LooseKind::Cone => (["e8662a", "e9e4d6"], 1),
        LooseKind::Parasol => (["d2553a", "efeadc"], 5),
        LooseKind::Tumbleweed => (["a5824f", "8d6c3f"], 6),
    }
}

/// A broken board.
pub fn plank(colour: &str) -> Part {
    let mut p = Part::in_the_air(false);
    p.cube((colour, Stuff::Wood), [1.6, 0.06, 0.15], [0.0; 3]);
    p
}

pub fn bit(colour: &str) -> Part {
    let mut p = Part::in_the_air(false);
    p.cube((colour, Stuff::Cloth), [0.2, 0.07, 0.13], [0.0; 3]);
    p
}

/// A house with a pointed roof, its front to -Z.
pub fn house(p: &mut Part, size: Vec3, wall: (&str, Stuff), roof: (&str, Stuff)) {
    let Vec3 { x: w, y: h, z: d } = size;
    p.cube(CONCRETE, [w + 0.6, 2.4, d + 0.6], [0.0, -1.0, 0.0]);
    let side = [
        (-d / 2.0, 0.1),
        (-d / 2.0, h),
        (0.0, h + 1.6),
        (d / 2.0, h),
        (d / 2.0, 0.1),
    ];
    p.slab(wall, &side, w, 0.0);
    for s in [-1.0, 1.0] {
        let slope = (1.6f32).atan2(d / 2.0);
        let long = (d / 2.0).hypot(1.6) + 0.7;
        let turn = Quat::from_rotation_x(s * slope);
        let middle = Vec3::new(0.0, h + 0.8 + 0.1, s * d / 4.0) + turn * Vec3::Z * s * 0.25;
        p.block(
            roof,
            Vec3::new(w + 0.9, 0.16, long),
            Transform::from_translation(middle).with_rotation(turn),
        );
    }
}

/// Everything about a kind of thing beside the road that does not move, around
/// its foot. `None` for those that are not from here.
pub fn landmark(kind: PropKind, fine: bool) -> Option<Part> {
    let mut p = Part::new(fine);
    match kind {
        PropKind::Barn => barn(&mut p),
        PropKind::Silo => {
            p.cone(CONCRETE, 2.4, 2.4, 11.0, 14, at(0.0, 4.0, 0.0));
            let roof = at(0.0, 10.4, 0.0);
            p.cone(("7d5a48", Stuff::Metal), 2.5, 0.4, 1.8, 14, roof);
            for y in [2.0, 4.5, 7.0] {
                p.cone(STEEL, 2.46, 2.46, 0.16, 14, at(0.0, y, 0.0));
            }
        }
        PropKind::Turbine => {
            p.cone(WHITE, 1.1, 0.55, 42.0, 10, at(0.0, 18.0, 0.0));
            p.cube(WHITE, [1.5, 1.6, 4.0], [0.0, 39.4, -0.4]);
        }
        PropKind::Cabin => {
            let logs = ("7a5638", Stuff::Wood);
            house(
                &mut p,
                Vec3::new(9.0, 2.9, 7.0),
                logs,
                ("7d4a35", Stuff::Wood),
            );
            for i in 0..6 {
                let y = 0.55 + i as f32 * 0.42;
                p.cube(BOARD_DARK, [9.12, 0.1, 7.12], [0.0, y, 0.0]);
            }
            p.cube(CONCRETE, [1.1, 4.4, 1.1], [3.0, 3.6, 1.6]);
            p.cube(BOARD_DARK, [1.1, 2.1, 0.1], [0.0, 1.3, -3.54]);
            for x in [-2.7, 2.7] {
                p.cube(WHITE, [1.9, 1.35, 0.08], [x, 1.75, -3.56]);
                p.cube(GLASS, [1.6, 1.05, 0.1], [x, 1.75, -3.58]);
            }
            let porch = at(0.0, 2.75, -4.4).with_rotation(Quat::from_rotation_x(-0.1));
            p.block(BOARD_DARK, Vec3::new(9.4, 0.14, 2.2), porch);
            for x in [-4.4, 0.0, 4.4] {
                p.cube(BOARD, [0.14, 3.6, 0.14], [x, 0.85, -5.3]);
            }
        }
        PropKind::Lookout => lookout(&mut p),
        PropKind::Logs => {
            for (n, y) in [(4, 0.35), (3, 0.92), (2, 1.5)] {
                for i in 0..n {
                    let z = (i as f32 - (n - 1) as f32 / 2.0) * 0.68;
                    let bark = (["7a5638", "87603f"][i % 2], Stuff::Wood);
                    p.cone(bark, 0.34, 0.34, 6.0, 8, lying(0.0, y, z));
                    p.cone(
                        ("cfa672", Stuff::Wood),
                        0.27,
                        0.27,
                        6.04,
                        8,
                        lying(0.0, y, z),
                    );
                }
            }
        }
        PropKind::Lighthouse => {
            p.cone(CONCRETE, 3.8, 3.8, 4.4, 10, at(0.0, -1.0, 0.0));
            for i in 0..6 {
                let r = 2.7 - i as f32 * 0.17;
                let colour = ["efeadc", "c04634"][i % 2];
                let y = 2.6 + i as f32 * 3.1;
                p.cone(
                    (colour, Stuff::Concrete),
                    r,
                    r - 0.17,
                    3.1,
                    14,
                    at(0.0, y, 0.0),
                );
            }
            p.cone(DARK, 2.4, 2.4, 0.3, 14, at(0.0, 19.8, 0.0));
            p.cone(
                ("fff1c2", Stuff::Lamp),
                1.05,
                1.05,
                1.9,
                10,
                at(0.0, 20.9, 0.0),
            );
            p.cone(RED, 1.7, 0.1, 1.4, 12, at(0.0, 22.5, 0.0));
            p.cube(BOARD_DARK, [1.1, 2.1, 0.3], [0.0, 2.2, -2.7]);
        }
        PropKind::Boat => {}
        PropKind::Stop => {
            // A warning: guards with a barrier ahead.
            for x in [-0.95, 0.95] {
                p.bar(DARK, [x, -0.6, 0.0], [x, 3.4, 0.0], 0.06);
            }
            p.cube(WHITE, [2.6, 2.0, 0.1], [0.0, 2.7, 0.0]);
            let turn = Quat::from_rotation_x(FRAC_PI_2);
            let face = |up: f32, z: f32| at(0.0, up, z).with_rotation(turn);
            p.cone(RED, 0.72, 0.72, 0.06, 8, face(2.85, 0.07));
            p.cube(WHITE, [1.05, 0.24, 0.08], [0.0, 2.85, 0.08]);
            for i in 0..6 {
                let x = -1.05 + i as f32 * 0.42;
                p.cube([RED, WHITE][i % 2], [0.42, 0.2, 0.06], [x, 1.86, 0.04]);
            }
        }
        PropKind::Pole | PropKind::Billboard | PropKind::Sign { .. } => return None,
    }
    Some(p)
}

fn barn(p: &mut Part) {
    let red = ("a03a2c", Stuff::Wood);
    p.cube(CONCRETE, [11.4, 2.4, 15.4], [0.0, -1.1, 0.0]);
    // Side views run along Z, but the barn's outline is seen from the front.
    let mut long = Part::new(p.is_fine());
    let wall = [
        (-5.5, 0.0),
        (-5.5, 5.0),
        (-3.6, 7.6),
        (0.0, 9.0),
        (3.6, 7.6),
        (5.5, 5.0),
        (5.5, 0.0),
    ];
    long.slab(red, &wall, 15.0, 0.0);
    for s in [-1.0f32, 1.0] {
        for (a, b) in [((6.0, 4.6), (3.6, 7.75)), ((3.75, 7.7), (-0.05, 9.2))] {
            let (from, to) = (Vec2::from(a), Vec2::from(b));
            let way = to - from;
            let middle = (from + to) / 2.0;
            let turn = Quat::from_rotation_x(-s * way.y.atan2(way.x));
            long.block(
                ("4d4744", Stuff::Metal),
                Vec3::new(16.0, 0.16, way.length()),
                at(0.0, middle.y + 0.05, s * middle.x).with_rotation(turn),
            );
        }
    }
    p.add(
        &long,
        Transform::from_rotation(Quat::from_rotation_y(FRAC_PI_2)),
    );
    for s in [-1.0, 1.0] {
        p.cube(
            ("7d2c21", Stuff::Wood),
            [4.4, 4.0, 0.1],
            [0.0, 2.0, s * 7.55],
        );
        for x in [-2.3, 0.0, 2.3] {
            p.cube(WHITE, [0.2, 4.1, 0.16], [x, 2.05, s * 7.55]);
        }
        p.cube(WHITE, [4.8, 0.2, 0.16], [0.0, 4.1, s * 7.55]);
        p.cube(WHITE, [1.5, 1.5, 0.12], [0.0, 6.4, s * 7.55]);
        p.cube(DARK, [1.1, 1.1, 0.16], [0.0, 6.4, s * 7.55]);
    }
}

fn lookout(p: &mut Part) {
    for x in [-1.0, 1.0] {
        for z in [-1.0, 1.0] {
            p.bar(
                BOARD_DARK,
                [x * 2.3, -2.0, z * 2.3],
                [x * 2.0, 11.0, z * 2.0],
                0.16,
            );
            p.cube(BOARD_DARK, [0.2, 1.4, 0.2], [x * 1.9, 12.7, z * 1.9]);
        }
        for y in [3.0, 7.0] {
            let (low, high) = (y - 1.6, y + 1.6);
            p.bar(BOARD, [-2.1, low, x * 2.1], [2.1, high, x * 2.1], 0.07);
            p.bar(BOARD, [x * 2.1, low, -2.1], [x * 2.1, high, 2.1], 0.07);
        }
        p.bar(
            BOARD_DARK,
            [-3.0, 12.0, x * 3.0],
            [3.0, 12.0, x * 3.0],
            0.05,
        );
        p.bar(
            BOARD_DARK,
            [x * 3.0, 12.0, -3.0],
            [x * 3.0, 12.0, 3.0],
            0.05,
        );
    }
    p.cube(BOARD, [6.0, 0.2, 6.0], [0.0, 11.0, 0.0]);
    p.cube(BOARD, [4.0, 1.0, 4.0], [0.0, 11.6, 0.0]);
    p.cube(GLASS, [3.8, 1.2, 3.8], [0.0, 12.7, 0.0]);
    let roof = at(0.0, 14.2, 0.0).with_rotation(Quat::from_rotation_y(PI / 4.0));
    p.cone(("6f3f2c", Stuff::Wood), 4.2, 0.05, 1.7, 4, roof);
}

/// What turns on a turbine, around its middle, facing -Z.
pub fn rotor(fine: bool) -> Part {
    let mut p = Part::in_the_air(fine);
    p.cone(WHITE, 0.9, 0.5, 1.2, 10, ahead(0.0, 0.0, 0.0));
    for i in 0..3 {
        let turn = Transform::from_rotation(Quat::from_rotation_z(i as f32 * TAU / 3.0));
        let blade = turn * at(0.0, 9.4, 0.0).with_scale(Vec3::new(1.0, 1.0, 0.22));
        p.cone(WHITE, 0.95, 0.12, 18.0, 4, blade);
    }
    p
}
/// Where it is on the turbine.
pub const ROTOR: Vec3 = Vec3::new(0.0, 39.4, -2.9);

/// A fishing boat, its foot on the water.
pub fn boat(fine: bool) -> Part {
    let mut p = Part::standing_at(fine, -20.0);
    let hull = [(4.6, -0.6), (4.8, 1.3), (-5.8, 2.3), (-4.2, -0.6)];
    p.slab(WHITE, &hull, 3.4, 0.0);
    let low = [(4.62, -0.7), (4.68, 0.1), (-4.75, 0.2), (-4.1, -0.7)];
    p.slab("9e3b30", &low, 3.45, 0.0);
    p.cube(WHITE, [2.2, 2.0, 2.4], [0.0, 2.6, 1.4]);
    p.cube(GLASS, [2.24, 0.7, 1.8], [0.0, 3.0, 1.2]);
    p.cube("3f6f78", [2.5, 0.16, 2.8], [0.0, 3.7, 1.4]);
    p.bar(BOARD, [0.0, 1.4, -1.6], [0.0, 6.8, -1.4], 0.08);
    p.bar(STEEL, [0.0, 6.6, -1.4], [0.0, 2.0, -5.4], 0.02);
    p.bar(STEEL, [0.0, 6.6, -1.4], [0.0, 1.6, 4.4], 0.02);
    p.cube(OLIVE, [1.2, 0.5, 1.0], [0.0, 1.9, -2.9]);
    p
}
