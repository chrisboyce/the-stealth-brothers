//! What our models are made of: simple solids with a colour, merged into one
//! mesh. Every solid comes in two versions from the same call: plain, with
//! flat faces, and fine, with more sides and rounded edges, for up close. Each
//! also remembers its own size, direction and stuff, which the surface shader
//! uses in place of painted textures.

use crate::surface::{FACING, PLACE, SIZE};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::PrimitiveTopology;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};
use tsb_sim::course;

/// What something is made of, which decides how it wears. The numbers are the
/// shader's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stuff {
    Paint = 0,
    Metal = 1,
    Wood = 2,
    Concrete = 3,
    Cloth = 4,
    Skin = 5,
    Rubber = 6,
    Glass = 7,
    Lamp = 8,
    Ground = 9,
    Camo = 10,
    Stone = 11,
    Road = 12,
    Leaf = 13,
    /// Ground with grass on it.
    Turf = 14,
    /// Its colour is how deep it is.
    Water = 15,
}

/// Colours that say what something is made of. Any other is paint.
const KNOWN: [(&str, Stuff); 19] = [
    ("2f3436", Stuff::Metal),
    ("3a3d3c", Stuff::Metal),
    ("646b69", Stuff::Metal),
    ("7b827f", Stuff::Metal),
    ("8d9391", Stuff::Metal),
    ("8f6a43", Stuff::Wood),
    ("6d4e31", Stuff::Wood),
    ("7a5b3c", Stuff::Wood),
    ("6b4d36", Stuff::Wood),
    ("a9814b", Stuff::Wood),
    ("26282a", Stuff::Rubber),
    ("2b2a28", Stuff::Rubber),
    ("4a3626", Stuff::Rubber),
    ("c99873", Stuff::Skin),
    ("a8705a", Stuff::Skin),
    ("2b3a42", Stuff::Glass),
    ("fff1c2", Stuff::Lamp),
    ("7a7a58", Stuff::Cloth),
    ("66664a", Stuff::Cloth),
];

pub fn paint(hex: &str) -> Color {
    Srgba::hex(hex).expect("a colour").into()
}

/// A colour, perhaps with what it is on.
#[derive(Clone, Copy)]
pub struct Dye<'a>(&'a str, Option<Stuff>);

impl<'a> From<&'a str> for Dye<'a> {
    fn from(colour: &'a str) -> Self {
        Self(colour, None)
    }
}

impl<'a> From<(&'a str, Stuff)> for Dye<'a> {
    fn from((colour, stuff): (&'a str, Stuff)) -> Self {
        Self(colour, Some(stuff))
    }
}

/// How the shader finds the edges of a solid.
#[derive(Clone, Copy)]
enum Shape {
    Box = 0,
    /// Around its own Y.
    Round = 1,
    Free = 2,
}

/// An outline to stretch a skin over: middle, half width, half depth, and how
/// square it is, from 2 (round) to 6.
#[derive(Clone, Copy)]
pub struct Ring(pub [f32; 3], pub f32, pub f32, pub f32);

#[derive(Default, Clone)]
pub struct Part {
    fine: bool,
    /// Of everything that follows, whatever its colour.
    stuff: Option<Stuff>,
    /// Sand gathers up to half a metre above this.
    foot: f32,
    /// Held in front of one's eyes, so with finer round parts.
    held: bool,
    solids: i32,
    points: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    /// With a random number for each solid.
    colours: Vec<[f32; 4]>,
    places: Vec<[f32; 4]>,
    sizes: Vec<[f32; 4]>,
    facings: Vec<[i8; 4]>,
}

fn facing(normal: Vec3, stuff: Stuff) -> [i8; 4] {
    let [x, y, z] = (normal * 127.0).round().to_array().map(|v| v as i8);
    [x, y, z, stuff as i8]
}

/// The direction of every corner of these triangles: straight out of its face,
/// or, for faces that meet at less than `crease` degrees, somewhere between
/// them. Big faces count for more, so they stay flat and only the narrow ones
/// at an edge look curved.
fn normals(corners: &[Vec3], crease: Option<f32>) -> Vec<Vec3> {
    let faces: Vec<Vec3> = corners
        .chunks_exact(3)
        .map(|c| (c[1] - c[0]).cross(c[2] - c[0]))
        .collect();
    let Some(crease) = crease else {
        return faces
            .iter()
            .flat_map(|f| [f.normalize_or(Vec3::Y); 3])
            .collect();
    };
    let least = crease.to_radians().cos();
    let key = |p: Vec3| (p * 5000.0).round().as_ivec3();
    let mut meet: HashMap<IVec3, Vec<usize>> = HashMap::default();
    for (i, corner) in corners.iter().enumerate() {
        meet.entry(key(*corner)).or_default().push(i / 3);
    }
    corners
        .iter()
        .enumerate()
        .map(|(i, corner)| {
            let own = faces[i / 3].normalize_or(Vec3::Y);
            meet[&key(*corner)]
                .iter()
                .map(|f| faces[*f])
                .filter(|f| f.normalize_or_zero().dot(own) > least)
                .sum::<Vec3>()
                .normalize_or(own)
        })
        .collect()
}

/// Triangles of a flat face with its corners in order around it.
fn fan(out: &mut Vec<Vec3>, corners: &[Vec3]) {
    for i in 1..corners.len() - 1 {
        out.extend([corners[0], corners[i], corners[i + 1]]);
    }
}

/// Outlines with the same number of corners, joined into a solid. They run
/// counter-clockwise as seen from outside the last one.
fn join(rings: &[Vec<Vec3>]) -> Vec<Vec3> {
    let mut out = Vec::new();
    for pair in rings.windows(2) {
        let n = pair[0].len();
        for i in 0..n {
            let j = (i + 1) % n;
            fan(&mut out, &[pair[0][i], pair[0][j], pair[1][j], pair[1][i]]);
        }
    }
    fan(&mut out, &rings[rings.len() - 1]);
    let back: Vec<_> = rings[0].iter().rev().copied().collect();
    fan(&mut out, &back);
    out
}

/// A circle around Y, for [`join`] from low to high.
fn circle(r: f32, y: f32, sides: u32) -> Vec<Vec3> {
    (0..sides)
        .map(|i| {
            let a = -(i as f32) / sides as f32 * TAU;
            Vec3::new(a.cos() * r, y, a.sin() * r)
        })
        .collect()
}

impl Part {
    pub fn new(fine: bool) -> Self {
        Self { fine, ..default() }
    }

    /// Something that never stands on the ground.
    pub fn in_the_air(fine: bool) -> Self {
        Self {
            held: fine,
            ..Self::standing_at(fine, -100.0)
        }
    }

    /// With its foot not at zero.
    pub fn standing_at(fine: bool, foot: f32) -> Self {
        Self {
            foot,
            ..Self::new(fine)
        }
    }

    pub fn is_fine(&self) -> bool {
        self.fine
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// What everything that follows is made of, whatever its colour.
    pub fn of(&mut self, stuff: impl Into<Option<Stuff>>) -> &mut Self {
        self.stuff = stuff.into();
        self
    }

    /// From corner to corner of what it fills.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let points = || self.points.iter().map(|p| Vec3::from(*p));
        let least = points().reduce(Vec3::min).unwrap_or_default();
        (least, points().reduce(Vec3::max).unwrap_or_default())
    }

    /// Another model, somewhere on this one.
    pub fn add(&mut self, other: &Part, at: Transform) -> &mut Self {
        let points = other.points.iter().map(|p| at * Vec3::from(*p));
        self.points.extend(points.map(|p| p.to_array()));
        let turn = |n: &[f32; 3]| at.rotation * (Vec3::from(*n) / at.scale).normalize_or(Vec3::Y);
        let normals = other.normals.iter().map(turn);
        self.normals.extend(normals.map(|n| n.to_array()));
        // No two of them look quite the same.
        let other_one = self.salt(at.translation);
        self.colours.extend(
            other
                .colours
                .iter()
                .map(|[r, g, b, a]| [*r, *g, *b, (a + other_one).fract()]),
        );
        self.places.extend(&other.places);
        self.sizes.extend(&other.sizes);
        self.facings.extend(&other.facings);
        self
    }

    /// Sand gathers at the foot of the whole, not of the pieces it was made of.
    pub fn stands(&mut self) {
        for (place, point) in self.places.iter_mut().zip(&self.points) {
            place[3] = point[1] - self.foot;
        }
    }

    /// A random number for the next solid.
    fn salt(&mut self, at: Vec3) -> f32 {
        self.solids += 1;
        let at = (at * 100.0).as_ivec3();
        course::random(at.x + self.solids * 7919, at.z, at.y as u32)
    }

    fn solid<'a>(
        &mut self,
        dye: impl Into<Dye<'a>>,
        corners: &[Vec3],
        at: Transform,
        shape: Shape,
        crease: f32,
    ) -> &mut Self {
        let Dye(hex, stuff) = dye.into();
        let known = || KNOWN.iter().find(|k| k.0 == hex).map(|k| k.1);
        let stuff = stuff.or(self.stuff).or_else(known);
        let stuff = stuff.unwrap_or(Stuff::Paint);
        let [r, g, b, _] = paint(hex).to_linear().to_f32_array();
        let salt = self.salt(at.translation);

        let least = corners.iter().copied().reduce(Vec3::min);
        let most = corners.iter().copied().reduce(Vec3::max);
        let (Some(least), Some(most)) = (least, most) else {
            return self;
        };
        let (middle, half) = ((least + most) / 2.0, (most - least) / 2.0);
        // Grain runs along a board, which is Y for the shader.
        let long = half.max_position();
        let board = stuff == Stuff::Wood && !matches!(shape, Shape::Round);
        let turned = |v: Vec3| match long {
            0 if board => v.yxz(),
            2 if board => v.xzy(),
            _ => v,
        };
        let size = turned(half).extend(shape as i32 as f32).to_array();
        let normals = normals(corners, self.fine.then_some(crease));
        for (corner, normal) in corners.iter().zip(normals) {
            let point = at * *corner;
            self.points.push(point.to_array());
            let out = at.rotation * (normal / at.scale).normalize_or(Vec3::Y);
            self.normals.push(out.to_array());
            self.colours.push([r, g, b, salt]);
            let place = turned(*corner - middle).extend(point.y - self.foot);
            self.places.push(place.to_array());
            self.sizes.push(size);
            self.facings.push(facing(turned(normal), stuff));
        }
        self
    }

    /// Ground or road, which takes its pattern from the place in the world.
    pub fn land(
        &mut self,
        stuff: Stuff,
        colours: [Color; 3],
        corners: [Vec3; 3],
        normals: [Vec3; 3],
    ) -> &mut Self {
        for i in 0..3 {
            self.points.push(corners[i].to_array());
            self.normals.push(normals[i].to_array());
            self.colours.push(colours[i].to_linear().to_f32_array());
            self.places.push([0.0, 0.0, 0.0, 100.0]);
            self.sizes.push([9.0, 9.0, 9.0, Shape::Free as i32 as f32]);
            self.facings.push(facing(normals[i], stuff));
        }
        self
    }

    /// The same, but flat.
    pub fn flat(&mut self, stuff: Stuff, colour: Color, corners: [Vec3; 3]) -> &mut Self {
        let [a, b, c] = corners;
        let up = (b - a).cross(c - a).normalize_or(Vec3::Y);
        self.land(stuff, [colour; 3], corners, [up; 3])
    }

    /// A flat face with its corners in order around it, seen from the side
    /// they run counter-clockwise on.
    pub fn face<'a>(&mut self, dye: impl Into<Dye<'a>>, corners: &[Vec3]) -> &mut Self {
        let mut out = Vec::new();
        fan(&mut out, corners);
        self.solid(dye, &out, Transform::default(), Shape::Free, 0.0)
    }

    /// A box with cut edges.
    pub fn block<'a>(&mut self, dye: impl Into<Dye<'a>>, size: Vec3, at: Transform) -> &mut Self {
        let cut = match self.held {
            true => size.min_element() * 0.18,
            false => 0.03,
        };
        self.soft(dye, size, cut, at)
    }

    /// A box with this much of its edges cut.
    pub fn soft<'a>(
        &mut self,
        dye: impl Into<Dye<'a>>,
        size: Vec3,
        cut: f32,
        at: Transform,
    ) -> &mut Self {
        let h = size / 2.0;
        if self.fine {
            let cut = cut.min(size.min_element() / 2.01);
            return self.solid(dye, &rounded(h, cut), at, Shape::Box, 52.0);
        }
        let cut = cut.min(size.min_element() / 4.0);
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
            .map(|(x, z)| Vec3::new(x, y, z))
            .to_vec()
        };
        let solid = join(&[
            ring(cut, -h.y),
            ring(0.0, -h.y + cut),
            ring(0.0, h.y - cut),
            ring(cut, h.y),
        ]);
        self.solid(dye, &solid, at, Shape::Box, 0.0)
    }

    pub fn cube<'a>(&mut self, dye: impl Into<Dye<'a>>, size: [f32; 3], at: [f32; 3]) -> &mut Self {
        self.block(dye, size.into(), Transform::from_translation(at.into()))
    }

    /// Standing on its end; `top` is the radius up there.
    pub fn cone<'a>(
        &mut self,
        dye: impl Into<Dye<'a>>,
        radius: f32,
        top: f32,
        height: f32,
        sides: u32,
        at: Transform,
    ) -> &mut Self {
        let y = height / 2.0;
        let most = radius.max(top);
        if !self.fine {
            let solid = join(&[circle(radius, -y, sides), circle(top, y, sides)]);
            return self.solid(dye, &solid, at, Shape::Round, 0.0);
        }
        let sides = match most {
            _ if sides < 5 => sides,
            _ if self.held => 24,
            r if r < 0.03 => 8,
            r if r < 0.12 => 16,
            _ => 32,
        };
        // A tiny rounded rim.
        let c = (most * 0.12).min(height * 0.2).min(0.012);
        let solid = join(&[
            circle((radius - c).max(0.001), -y, sides),
            circle(radius, -y + c, sides),
            circle(top, y - c, sides),
            circle((top - c).max(0.001), y, sides),
        ]);
        self.solid(dye, &solid, at, Shape::Round, 50.0)
    }

    /// Pointed and open below, standing on its foot, for trees: it leaves out
    /// what nobody sees.
    pub fn tent<'a>(
        &mut self,
        dye: impl Into<Dye<'a>>,
        radius: f32,
        height: f32,
        sides: u32,
        at: Transform,
    ) -> &mut Self {
        let foot = circle(radius, 0.0, sides);
        let mut corners = Vec::new();
        for i in 0..foot.len() {
            corners.extend([foot[i], foot[(i + 1) % foot.len()], Vec3::Y * height]);
        }
        self.solid(dye, &corners, at, Shape::Free, 0.0)
    }

    /// A leaf seen from both sides, with its corners in order around it. It is
    /// lit like the ground, so that a field of them does not flicker.
    pub fn blade(&mut self, colour: &str, corners: [Vec3; 4]) -> &mut Self {
        let [a, b, c, d] = corners;
        self.spike(paint(colour), [a, b, c]);
        if c != d {
            self.spike(paint(colour), [a, c, d]);
        }
        self
    }

    /// The same with three corners.
    pub fn spike(&mut self, colour: Color, corners: [Vec3; 3]) -> &mut Self {
        self.shaded(corners.map(|at| (colour, at)))
    }

    /// The same with a colour for each corner.
    pub fn shaded(&mut self, corners: [(Color, Vec3); 3]) -> &mut Self {
        let [a, b, c] = corners;
        let out = (b.1 - a.1).cross(c.1 - a.1).normalize_or_zero() * 0.3;
        for (way, corners) in [(out, [a, b, c]), (-out, [a, c, b])] {
            let normal = (way + Vec3::Y).normalize();
            let colours = corners.map(|corner| corner.0);
            let places = corners.map(|corner| corner.1);
            self.land(Stuff::Leaf, colours, places, [normal; 3]);
        }
        self
    }

    /// A round bar between two points.
    pub fn bar<'a>(
        &mut self,
        dye: impl Into<Dye<'a>>,
        from: [f32; 3],
        to: [f32; 3],
        radius: f32,
    ) -> &mut Self {
        let (at, long) = between(from, to);
        self.cone(dye, radius, radius, long, 6, at)
    }

    /// The same with round ends, such as a finger.
    pub fn capsule<'a>(
        &mut self,
        dye: impl Into<Dye<'a>>,
        from: [f32; 3],
        to: [f32; 3],
        radius: f32,
    ) -> &mut Self {
        let (at, long) = between(from, to);
        let end = |side: f32| {
            [0.1f32, 0.55, 1.0].map(move |t| {
                let a = t * PI / 2.0;
                (a.sin() * radius, side * (long / 2.0 + a.cos() * radius))
            })
        };
        let mut rings: Vec<_> = end(-1.0).into();
        rings.extend(end(1.0).into_iter().rev());
        let rings: Vec<_> = rings.iter().map(|(r, y)| circle(*r, *y, 10)).collect();
        self.solid(dye, &join(&rings), at, Shape::Free, 48.0)
    }

    /// A side view, given as (z, y) corners, pushed out to a width. The
    /// outline must be convex, or nearly.
    pub fn slab<'a>(
        &mut self,
        dye: impl Into<Dye<'a>>,
        outline: &[(f32, f32)],
        width: f32,
        x: f32,
    ) -> &mut Self {
        let points: Vec<Vec2> = outline.iter().map(|p| Vec2::new(p.0, p.1)).collect();
        let n = points.len();
        let area: f32 = (0..n)
            .map(|i| points[i].perp_dot(points[(i + 1) % n]))
            .sum();
        // Seen from +X, z runs to the left.
        let mut points = points;
        if area > 0.0 {
            points.reverse();
        }
        let side = |x: f32, inset: f32| -> Vec<Vec3> {
            (0..n)
                .map(|i| {
                    let (before, here) = (points[(i + n - 1) % n], points[i]);
                    let after = points[(i + 1) % n];
                    // To the inside of the outline, which runs clockwise.
                    let a = -(here - before).normalize_or_zero().perp();
                    let b = -(after - here).normalize_or_zero().perp();
                    let way = (a + b) / (1.0 + a.dot(b)).max(0.3);
                    let p = here + way * inset;
                    Vec3::new(x, p.y, p.x)
                })
                .collect()
        };
        let (from, to) = (x - width / 2.0, x + width / 2.0);
        let rings = if self.fine {
            let c = (width / 5.0).min(0.02);
            vec![
                side(from, c),
                side(from + c, 0.0),
                side(to - c, 0.0),
                side(to, c),
            ]
        } else {
            vec![side(from, 0.0), side(to, 0.0)]
        };
        self.solid(dye, &join(&rings), Transform::default(), Shape::Free, 52.0)
    }

    /// Skin over a stack of rounded outlines, from low to high. `fold` makes
    /// it crease like cloth.
    pub fn skin<'a>(
        &mut self,
        dye: impl Into<Dye<'a>>,
        rings: &[Ring],
        sides: u32,
        fold: (f32, f32),
        at: Transform,
    ) -> &mut Self {
        let last = rings.len() - 1;
        let mut rings: Vec<Vec<Vec3>> = rings
            .iter()
            .enumerate()
            .map(|(k, Ring([x, y, z], wide, deep, square))| {
                (0..sides)
                    .map(|i| {
                        let a = -(i as f32) / sides as f32 * TAU;
                        let crease = (y * 71.0 + a * 2.0 + fold.1).sin() * 0.6
                            + (y * 43.0 - a * 3.0 + fold.1 * 2.0).sin() * 0.4;
                        let fold = if k > 0 && k < last { fold.0 } else { 0.0 };
                        let q = 1.0 + fold * crease;
                        let bend = |v: f32| v.signum() * v.abs().powf(2.0 / square);
                        Vec3::new(
                            x + bend(a.cos()) * wide * q,
                            *y,
                            z + bend(a.sin()) * deep * q,
                        )
                    })
                    .collect()
            })
            .collect();
        if rings[0][0].y > rings[last][0].y {
            rings.reverse();
        }
        self.solid(dye, &join(&rings), at, Shape::Free, 58.0)
    }

    pub fn ball<'a>(&mut self, dye: impl Into<Dye<'a>>, r: f32, at: Vec3) -> &mut Self {
        let rings: Vec<_> = (0..=8)
            .map(|i| {
                let a = (i as f32 / 8.0).clamp(0.02, 0.98) * PI;
                circle(a.sin() * r, -a.cos() * r, 14)
            })
            .collect();
        let at = Transform::from_translation(at);
        self.solid(dye, &join(&rings), at, Shape::Free, 60.0)
    }

    /// A rough lump.
    pub fn lump<'a>(&mut self, dye: impl Into<Dye<'a>>, at: Transform, salt: u32) -> &mut Self {
        // Big ones need more faces to look round.
        let pieces = match () {
            _ if !self.fine => 1,
            _ if at.scale.x > 0.7 => 4,
            _ => 3,
        };
        let sphere = |pieces| {
            let sphere = Sphere::new(1.0).mesh().ico(pieces);
            sphere.expect("few enough faces")
        };
        let points = |sphere: &Mesh| -> Vec<Vec3> {
            let points = sphere.attribute(Mesh::ATTRIBUTE_POSITION);
            let points = points.and_then(|a| a.as_float3());
            let points = points.expect("a sphere has points").iter();
            points.map(|p| Vec3::from(*p)).collect()
        };
        let plain = |p: Vec3| {
            let key = (p * 50.0).round().as_ivec3();
            0.82 + 0.3 * course::random(key.x + key.y * 131, key.z, salt)
        };
        // The fine one has the plain one's bumps, so that swapping them does
        // not show, but smooth, and with smaller ones between.
        let bumps: Vec<_> = points(&sphere(1)).iter().map(|p| (*p, plain(*p))).collect();
        let k = salt as f32;
        let sphere = sphere(pieces);
        let points: Vec<Vec3> = points(&sphere)
            .into_iter()
            .map(|p| {
                if !self.fine {
                    return p * plain(p);
                }
                let near = bumps
                    .iter()
                    .map(|b| (((p.dot(b.0) - 1.0) * 18.0).exp(), b.1));
                let (all, far) = near.fold((0.0, 0.0), |s, (w, r)| (s.0 + w, s.1 + w * r));
                let wave = 0.02 * (p.z * 9.0 + p.x * 7.0 + k * 3.0).sin();
                p * (far / all + wave)
            })
            .collect();
        let corner = |i: usize| points[i];
        let faces = sphere.indices().expect("and faces");
        let corners: Vec<_> = faces.iter().map(corner).collect();
        self.solid(dye, &corners, at, Shape::Free, 50.0)
    }

    /// A corner of the sky.
    pub fn bare(&mut self, point: Vec3, colour: [f32; 4]) {
        self.points.push(point.to_array());
        self.normals.push([0.0, 1.0, 0.0]);
        self.colours.push(colour);
        self.places.push([0.0; 4]);
        self.sizes.push([0.0; 4]);
        self.facings.push([0; 4]);
    }

    pub fn build(&self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::all())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.points.clone())
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals.clone())
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colours.clone())
            .with_inserted_attribute(PLACE, self.places.clone())
            .with_inserted_attribute(SIZE, self.sizes.clone())
            .with_inserted_attribute(
                FACING,
                bevy::mesh::VertexAttributeValues::Snorm8x4(self.facings.clone()),
            )
    }
}

/// Along Y from one point to the other, and how long that is.
fn between(from: [f32; 3], to: [f32; 3]) -> (Transform, f32) {
    let (from, to) = (Vec3::from(from), Vec3::from(to));
    let along = to - from;
    let turn = Quat::from_rotation_arc(Vec3::Y, along.normalize_or(Vec3::Y));
    let at = Transform::from_translation((from + to) / 2.0).with_rotation(turn);
    (at, along.length())
}

/// A box of this half size with round edges.
fn rounded(h: Vec3, cut: f32) -> Vec<Vec3> {
    let inner = h - cut;
    let steps: &[f32] = if cut > 0.03 {
        &[0.0, 0.586, 1.0]
    } else {
        &[0.0, 1.0]
    };
    let mut out = Vec::new();
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let lines = |i: usize| -> Vec<f32> {
            let far = steps.iter().map(|s| inner[i] + cut * s);
            let near: Vec<_> = far.clone().rev().map(|x| -x).collect();
            near.into_iter().chain(far).collect()
        };
        let (across, along) = (lines(u), lines(v));
        for side in [-1.0, 1.0] {
            let point = |a: f32, b: f32| {
                let mut p = Vec3::ZERO;
                p[axis] = side * h[axis];
                p[u] = a;
                p[v] = b;
                let within = p.clamp(-inner, inner);
                within + (p - within).normalize_or_zero() * cut
            };
            for a in across.windows(2) {
                for b in along.windows(2) {
                    let mut face = [
                        point(a[0], b[0]),
                        point(a[1], b[0]),
                        point(a[1], b[1]),
                        point(a[0], b[1]),
                    ];
                    if side < 0.0 {
                        face.reverse();
                    }
                    fan(&mut out, &face);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Six times the volume inside. Negative if the faces look inwards.
    fn volume(part: &Part) -> f32 {
        part.points
            .chunks_exact(3)
            .map(|c| {
                let [a, b, c] = [c[0], c[1], c[2]].map(Vec3::from);
                a.dot(b.cross(c))
            })
            .sum()
    }

    fn samples(fine: bool) -> Vec<(&'static str, Part)> {
        let at = Transform::from_xyz(0.2, 1.0, 0.0);
        let one = |build: &dyn Fn(&mut Part)| {
            let mut p = Part::new(fine);
            build(&mut p);
            p
        };
        let ring = |y, r| Ring([0.0, y, 0.0], r, r, 2.4);
        vec![
            (
                "block",
                one(&|p| {
                    p.cube("bf4330", [1.0, 2.0, 0.5], [0.0; 3]);
                }),
            ),
            (
                "cone",
                one(&|p| {
                    p.cone("bf4330", 0.5, 0.3, 1.0, 10, at);
                }),
            ),
            (
                "lump",
                one(&|p| {
                    p.lump("8c877a", at, 2);
                }),
            ),
            (
                "ball",
                one(&|p| {
                    p.ball("8c877a", 0.5, Vec3::ONE);
                }),
            ),
            (
                "capsule",
                one(&|p| {
                    p.capsule("c99873", [0.0; 3], [0.0, 0.5, 0.2], 0.1);
                }),
            ),
            (
                "slab",
                one(&|p| {
                    let outline = [(0.0, 0.0), (0.0, 1.0), (1.0, 1.0), (1.2, 0.0)];
                    p.slab("bf4330", &outline, 1.0, 0.0);
                }),
            ),
            (
                "skin",
                one(&|p| {
                    let rings = [ring(0.0, 0.2), ring(0.5, 0.3), ring(1.0, 0.2)];
                    p.skin("bf4330", &rings, 18, (0.05, 1.0), at);
                }),
            ),
            (
                "skin downwards",
                one(&|p| {
                    let rings = [ring(1.0, 0.2), ring(0.5, 0.3), ring(0.0, 0.2)];
                    p.skin("bf4330", &rings, 18, (0.05, 1.0), at);
                }),
            ),
        ]
    }

    #[test]
    fn solids_look_outwards_and_are_complete() {
        for fine in [false, true] {
            for (name, part) in samples(fine) {
                assert!(volume(&part) > 0.0, "{name} is inside out, fine: {fine}");
                let n = part.points.len();
                assert_eq!(part.normals.len(), n);
                assert_eq!(part.colours.len(), n);
                assert_eq!(part.places.len(), n);
                assert_eq!(part.sizes.len(), n);
                assert_eq!(part.facings.len(), n);
                for (face, normals) in part.points.chunks(3).zip(part.normals.chunks(3)) {
                    let [a, b, c] = [face[0], face[1], face[2]].map(Vec3::from);
                    let out = (b - a).cross(c - a).normalize_or_zero();
                    for normal in normals.iter().map(|n| Vec3::from(*n)) {
                        assert!(normal.is_normalized(), "{name}: {normal}");
                        assert!(out == Vec3::ZERO || out.dot(normal) > 0.3, "{name}");
                    }
                }
            }
        }
    }

    /// Swapping one for the other must not be seen.
    #[test]
    fn fine_solids_are_as_big_as_plain_ones() {
        for ((name, plain), (_, fine)) in samples(false).iter().zip(&samples(true)) {
            let ((a, b), (c, d)) = (plain.bounds(), fine.bounds());
            assert!(
                a.distance(c) < 0.25 && b.distance(d) < 0.25,
                "{name}: {a} {b}, {c} {d}"
            );
        }
    }

    #[test]
    fn grain_runs_along_a_board() {
        for size in [[2.0, 0.1, 0.2], [0.1, 2.0, 0.2], [0.1, 0.2, 2.0]] {
            let mut p = Part::new(false);
            p.cube("8f6a43", size, [0.0; 3]);
            assert!(p.sizes.iter().all(|s| s[1] == 1.0), "{size:?}");
        }
    }
}
