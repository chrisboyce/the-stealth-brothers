//! Our own low-poly models, written in code: simple solids with a colour,
//! merged into one flat-shaded mesh. Metres, forward is -Z, feet at y = 0.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, TAU};
use tsb_sim::course;

pub const OLIVE: &str = "66704a";
pub const OLIVE_DARK: &str = "4b5439";
pub const SAND: &str = "b89a62";
pub const SAND_DARK: &str = "8f7548";
const DARK: &str = "2f3436";
const STEEL: &str = "646b69";
const WOOD: &str = "8f6a43";
const WHITE: &str = "e9e4d6";
const RED: &str = "bf4330";
const RUBBER: &str = "26282a";
const SKIN: &str = "c99873";
const LAMP: &str = "fff1c2";
const CANVAS: &str = "7a7a58";

#[derive(Default)]
pub struct Part {
    points: Vec<[f32; 3]>,
    colours: Vec<[f32; 4]>,
}

impl Part {
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Another model, somewhere on this one.
    pub fn add(&mut self, other: &Part, at: Transform) -> &mut Self {
        let points = other.points.iter().map(|p| at * Vec3::from(*p));
        self.points.extend(points.map(|p| p.to_array()));
        self.colours.extend(&other.colours);
        self
    }

    pub fn triangle(&mut self, colour: Color, corners: [Vec3; 3]) -> &mut Self {
        self.points.extend(corners.map(|c| c.to_array()));
        self.colours.extend([colour.to_linear().to_f32_array(); 3]);
        self
    }

    /// A flat face with its corners in order around it, seen from the side
    /// they run counter-clockwise on.
    fn face(&mut self, colour: &str, corners: &[Vec3]) -> &mut Self {
        for i in 1..corners.len() - 1 {
            self.triangle(paint(colour), [corners[0], corners[i], corners[i + 1]]);
        }
        self
    }

    /// Two outlines with the same number of corners, joined into a solid. They
    /// run counter-clockwise as seen from outside the second one.
    fn loft(&mut self, colour: &str, from: &[Vec3], to: &[Vec3]) -> &mut Self {
        let n = from.len();
        for i in 0..n {
            let j = (i + 1) % n;
            self.face(colour, &[from[i], from[j], to[j], to[i]]);
        }
        self.face(colour, to);
        let back: Vec<_> = from.iter().rev().copied().collect();
        self.face(colour, &back)
    }

    /// A box with cut edges.
    pub fn block(&mut self, colour: &str, size: Vec3, at: Transform) -> &mut Self {
        let cut = 0.03f32.min(size.min_element() / 4.0);
        let h = size / 2.0;
        let ring = |inset: f32, y: f32| -> Vec<Vec3> {
            let (x, z) = (h.x - inset, h.z - inset);
            let c = cut;
            [
                (x, -z + c),
                (x - c, -z),
                (-x + c, -z),
                (-x, -z + c),
                (-x, z - c),
                (-x + c, z),
                (x - c, z),
                (x, z - c),
            ]
            .map(|(x, z)| at * Vec3::new(x, y, z))
            .to_vec()
        };
        let rings = [
            ring(cut, -h.y),
            ring(0.0, -h.y + cut),
            ring(0.0, h.y - cut),
            ring(cut, h.y),
        ];
        for pair in rings.windows(2) {
            for i in 0..8 {
                let j = (i + 1) % 8;
                self.face(colour, &[pair[0][i], pair[0][j], pair[1][j], pair[1][i]]);
            }
        }
        self.face(colour, &rings[3]);
        let bottom: Vec<_> = rings[0].iter().rev().copied().collect();
        self.face(colour, &bottom)
    }

    pub fn cube(&mut self, colour: &str, size: [f32; 3], at: [f32; 3]) -> &mut Self {
        self.block(colour, size.into(), Transform::from_translation(at.into()))
    }

    /// Standing on its end; `top` is the radius up there.
    pub fn cone(
        &mut self,
        colour: &str,
        radius: f32,
        top: f32,
        height: f32,
        sides: u32,
        at: Transform,
    ) -> &mut Self {
        let ring = |r: f32, y: f32| -> Vec<Vec3> {
            (0..sides)
                .map(|i| {
                    let a = -(i as f32) / sides as f32 * TAU;
                    at * Vec3::new(a.cos() * r, y, a.sin() * r)
                })
                .collect()
        };
        self.loft(
            colour,
            &ring(radius, -height / 2.0),
            &ring(top, height / 2.0),
        )
    }

    /// A round bar between two points.
    pub fn bar(&mut self, colour: &str, from: [f32; 3], to: [f32; 3], radius: f32) -> &mut Self {
        let (from, to) = (Vec3::from(from), Vec3::from(to));
        let along = to - from;
        let at = Transform::from_translation((from + to) / 2.0).with_rotation(
            Quat::from_rotation_arc(Vec3::Y, along.normalize_or(Vec3::Y)),
        );
        self.cone(colour, radius, radius, along.length(), 6, at)
    }

    /// A side view, given as (z, y) corners, pushed out to a width. The
    /// outline must be convex.
    fn slab(&mut self, colour: &str, outline: &[(f32, f32)], width: f32, x: f32) -> &mut Self {
        let area: f32 = (0..outline.len())
            .map(|i| {
                let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
                a.0 * b.1 - b.0 * a.1
            })
            .sum();
        // Seen from +X, z runs to the left.
        let mut outline = outline.to_vec();
        if area > 0.0 {
            outline.reverse();
        }
        let side =
            |x: f32| -> Vec<Vec3> { outline.iter().map(|(z, y)| Vec3::new(x, *y, *z)).collect() };
        self.loft(colour, &side(x - width / 2.0), &side(x + width / 2.0))
    }

    /// A rough lump.
    fn lump(&mut self, colour: &str, at: Transform, salt: u32) -> &mut Self {
        let sphere = Sphere::new(1.0).mesh().ico(1).expect("few enough faces");
        let points = sphere
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .and_then(|a| a.as_float3())
            .expect("a sphere has points");
        let corner = |i: usize| {
            let p = Vec3::from(points[i]);
            let key = (p * 50.0).round().as_ivec3();
            let wobble = course::random(key.x + key.y * 131, key.z, salt);
            at * (p * (0.82 + 0.3 * wobble))
        };
        let faces: Vec<_> = sphere.indices().expect("and faces").iter().collect();
        for face in faces.chunks(3) {
            self.triangle(
                paint(colour),
                [corner(face[0]), corner(face[1]), corner(face[2])],
            );
        }
        self
    }

    pub fn build(&self) -> Mesh {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        );
        // The normals need the points on this side.
        mesh.asset_usage |= RenderAssetUsages::MAIN_WORLD;
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.points.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colours.clone());
        mesh.compute_flat_normals();
        mesh
    }
}

pub fn paint(hex: &str) -> Color {
    Srgba::hex(hex).expect("a colour").into()
}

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
pub fn car(body: &str, trim: &str) -> Mesh {
    let mut p = Part::default();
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
    let wheel = at(-0.4, 1.27, -0.36).with_rotation(Quat::from_rotation_x(-1.05));
    for i in 0..10 {
        let point = |i: i32| {
            let a = i as f32 / 10.0 * TAU;
            (wheel * Vec3::new(a.cos() * 0.17, 0.0, a.sin() * 0.17)).to_array()
        };
        p.bar(RUBBER, point(i), point(i + 1), 0.018);
    }
    p.bar(DARK, [-0.4, 1.27, -0.36], [-0.4, 1.17, -0.55], 0.025);
    // The bed, with a post for the gun, a box and a can.
    p.cube(trim, [1.66, 0.05, 1.46], [0.0, 1.13, 1.47]);
    p.cube(body, [1.78, 0.34, 0.07], [0.0, 1.3, 2.2]);
    p.bar(STEEL, [0.0, 1.13, 0.78], [0.0, 2.02, 0.78], 0.06);
    p.cube(WOOD, [0.5, 0.3, 0.4], [-0.5, 1.3, 1.92]);
    p.cube(RED, [0.2, 0.42, 0.32], [0.62, 1.36, 1.95]);
    p.build()
}

/// The gun's middle on its post, above the ground under the car.
pub const GUN: Vec3 = Vec3::new(0.0, 2.1, 0.78);
/// The end of the barrel from there.
pub const MUZZLE: Vec3 = Vec3::new(0.0, 0.04, -1.25);

/// Turns around its middle.
pub fn gun() -> Mesh {
    let mut p = Part::default();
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
    p.build()
}

/// Around its own axle, which lies along X.
pub fn wheel() -> Mesh {
    let mut p = Part::default();
    let r = tsb_sim::car::WHEEL_RADIUS;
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
    p.build()
}

/// Feet at 0, looking along -Z. `seated` has no legs.
pub fn person(vest: &str, seated: bool) -> Mesh {
    let mut p = Part::default();
    body(&mut p, vest, seated);
    if !seated {
        held(&mut p);
    }
    p.build()
}

fn body(p: &mut Part, vest: &str, seated: bool) {
    if !seated {
        for s in [-1.0, 1.0] {
            p.cube("57513f", [0.17, 0.8, 0.2], [s * 0.11, 0.44, 0.0]);
            p.cube(DARK, [0.18, 0.12, 0.3], [s * 0.11, 0.06, -0.04]);
        }
    }
    p.cube(vest, [0.46, 0.58, 0.28], [0.0, 1.12, 0.0]);
    p.cube("57513f", [0.42, 0.14, 0.25], [0.0, 0.82, 0.0]);
    p.cube(OLIVE_DARK, [0.32, 0.4, 0.14], [0.0, 1.16, 0.19]);
    for s in [-1.0, 1.0] {
        p.bar(
            "57513f",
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

/// A guard: like a player, but in dark clothes, with a gun in both hands.
pub fn guard() -> Mesh {
    let mut p = Part::default();
    body(&mut p, "4a4f58", false);
    p.cube("7a2f2a", [0.47, 0.09, 0.29], [0.0, 1.3, 0.0]);
    held(&mut p);
    p.build()
}

/// What a person on foot carries, as others see it.
fn held(p: &mut Part) {
    p.cube(DARK, [0.07, 0.12, 0.62], [0.1, 1.16, -0.42]);
    p.bar(DARK, [0.1, 1.18, -0.7], [0.1, 1.18, -1.0], 0.02);
    p.cube(DARK, [0.05, 0.2, 0.08], [0.1, 1.04, -0.42]);
}

/// Hands that hold something along -Z, seen from behind it.
fn hands(p: &mut Part, grip: f32, front: f32) {
    p.bar(
        OLIVE_DARK,
        [0.12, -0.26, 0.34],
        [0.03, -0.09, grip + 0.05],
        0.045,
    );
    p.cube(SKIN, [0.07, 0.09, 0.09], [0.015, -0.08, grip]);
    p.bar(
        OLIVE_DARK,
        [-0.26, -0.28, 0.2],
        [-0.05, -0.08, front + 0.06],
        0.045,
    );
    p.cube(SKIN, [0.08, 0.07, 0.1], [-0.01, -0.05, front]);
}

pub fn automatic(in_hand: bool) -> Mesh {
    let mut p = Part::default();
    p.cube(DARK, [0.055, 0.09, 0.42], [0.0, 0.0, 0.0]);
    p.cube(STEEL, [0.05, 0.05, 0.2], [0.0, 0.0, -0.28]);
    p.bar(DARK, [0.0, 0.015, -0.36], [0.0, 0.015, -0.5], 0.013);
    p.cube(DARK, [0.035, 0.17, 0.06], [0.0, -0.11, -0.1]);
    p.cube(DARK, [0.035, 0.1, 0.045], [0.0, -0.08, 0.1]);
    p.cube(OLIVE_DARK, [0.045, 0.08, 0.18], [0.0, -0.02, 0.28]);
    // Open sights, to look over.
    for s in [-1.0, 1.0] {
        p.cube(DARK, [0.008, 0.035, 0.02], [s * 0.017, 0.065, 0.1]);
    }
    p.cube(RED, [0.007, 0.03, 0.01], [0.0, 0.062, -0.34]);
    if in_hand {
        hands(&mut p, 0.1, -0.26);
    }
    p.build()
}

pub fn rifle(in_hand: bool) -> Mesh {
    let mut p = Part::default();
    p.cube(WOOD, [0.055, 0.08, 0.7], [0.0, -0.02, 0.0]);
    p.cube(DARK, [0.04, 0.05, 0.4], [0.0, 0.035, -0.05]);
    p.bar(DARK, [0.0, 0.035, -0.2], [0.0, 0.035, -0.62], 0.014);
    // The quiet part.
    p.bar(DARK, [0.0, 0.035, -0.6], [0.0, 0.035, -0.84], 0.025);
    p.bar(DARK, [0.0, 0.1, 0.13], [0.0, 0.1, -0.17], 0.026);
    p.bar(STEEL, [0.0, 0.1, -0.12], [0.0, 0.1, -0.2], 0.036);
    p.cube(DARK, [0.02, 0.05, 0.03], [0.0, 0.07, 0.0]);
    if in_hand {
        hands(&mut p, 0.16, -0.24);
    }
    p.build()
}

/// Only ever in one's own hand.
pub fn pistol() -> Mesh {
    let mut p = Part::default();
    p.cube(DARK, [0.035, 0.045, 0.22], [0.0, 0.0, -0.1]);
    p.cube(STEEL, [0.03, 0.02, 0.2], [0.0, 0.03, -0.1]);
    p.cube(DARK, [0.032, 0.12, 0.05], [0.0, -0.07, 0.0]);
    p.cube(RED, [0.007, 0.02, 0.01], [0.0, 0.05, -0.19]);
    p.cube(SKIN, [0.07, 0.09, 0.08], [0.0, -0.08, 0.02]);
    p.bar(OLIVE_DARK, [0.0, -0.1, 0.05], [0.05, -0.26, 0.4], 0.045);
    p.build()
}

pub fn knife() -> Mesh {
    let mut p = Part::default();
    p.cube(STEEL, [0.012, 0.04, 0.2], [0.0, 0.0, -0.16]);
    p.cube(DARK, [0.03, 0.045, 0.12], [0.0, 0.0, 0.0]);
    p.cube(SKIN, [0.08, 0.09, 0.09], [0.0, -0.01, 0.01]);
    p.bar(OLIVE_DARK, [0.0, -0.02, 0.04], [0.02, -0.2, 0.36], 0.045);
    p.build()
}

/// The guards' truck: on the jeep's wheels, but boxy, with an open bed.
pub fn truck() -> Mesh {
    let (body, trim) = ("5d6670", "444b54");
    let mut p = Part::default();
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
    p.build()
}

/// A round board on two legs, facing -Z. Falls over backwards.
pub fn target() -> Mesh {
    use tsb_sim::range::{BOARD, BOARD_RADIUS};
    let mut p = Part::default();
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
    p.build()
}

pub fn pine() -> Part {
    let mut p = Part::default();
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
        p.cone(colour, r, 0.03, h, 7, at(0.0, y, 0.0).with_rotation(turn));
    }
    p
}

pub fn rock() -> Part {
    let mut p = Part::default();
    p.lump(
        "8c877a",
        at(0.0, 0.35, 0.0).with_scale(Vec3::new(1.15, 0.8, 1.0)),
        1,
    );
    p.lump("7d786c", at(0.8, 0.15, 0.4).with_scale(Vec3::splat(0.5)), 2);
    p
}

pub fn bush() -> Part {
    let mut p = Part::default();
    p.lump(
        "5f7a45",
        at(0.0, 0.3, 0.0).with_scale(Vec3::new(0.5, 0.42, 0.5)),
        3,
    );
    p.lump(
        "6c874b",
        at(0.45, 0.22, 0.2).with_scale(Vec3::splat(0.34)),
        4,
    );
    p
}

pub fn ramp(ramp: &course::Ramp) -> Mesh {
    let mut p = Part::default();
    let [a, b, c, d, e, f] = ramp.points();
    p.face(WOOD, &[a, b, d, c]);
    p.face("6d4e31", &[c, d, f, e]);
    p.face("6d4e31", &[a, c, e]);
    p.face("6d4e31", &[b, f, d]);
    // A stripe near the edge, to see it coming.
    let stripe = |t: f32| [a.lerp(c, t), b.lerp(d, t)].map(|p| p + Vec3::Y * 0.02);
    let ([l0, r0], [l1, r1]) = (stripe(0.86), stripe(0.94));
    p.face(WHITE, &[l0, r0, r1, l1]);
    p.build()
}

/// The same shape as a ramp, but of earth.
pub fn dirt_bank(ramp: &course::Ramp) -> Part {
    let mut p = Part::default();
    let [a, b, c, d, e, f] = ramp.points();
    p.face("b08d5b", &[a, b, d, c]);
    p.face("8f7146", &[c, d, f, e]);
    p.face("997a4c", &[a, c, e]);
    p.face("997a4c", &[b, f, d]);
    p
}

/// The ground, coloured by what is there: track, yard, grass or rim.
pub fn ground() -> Mesh {
    let mut p = Part::default();
    for (i, corners) in course::triangles().enumerate() {
        let middle = (corners[0] + corners[1] + corners[2]) / 3.0;
        let pick = |colours: [&str; 3]| {
            let r = course::random(i as i32, 0, 55);
            paint(colours[(r * 3.0) as usize % 3])
        };
        let r = middle.x.hypot(middle.z);
        let normal = (corners[1] - corners[0])
            .cross(corners[2] - corners[0])
            .normalize_or(Vec3::Y);
        let track = course::track_distance(middle.x, middle.z);
        let colour = if track < course::TRACK_HALF_WIDTH + 0.5 {
            pick(["b5a27c", "ab9871", "b8a681"])
        } else if r < 25.0 {
            pick(["a08d69", "a99671", "988562"])
        } else if normal.y < 0.86 {
            pick(["8c877a", "817c70", "948f82"])
        } else {
            pick(["76834b", "808b51", "6d7b45"])
        };
        p.triangle(colour, corners);
    }
    p.build()
}

/// A dome around the viewer, from the horizon's colour up to the sky's.
pub fn sky() -> Mesh {
    let mut p = Part::default();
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
                p.points.push((v * 700.0).to_array());
                p.colours.push(shade(v));
            }
        }
    }
    p.build()
}

pub const HORIZON: &str = "d9e4e4";
