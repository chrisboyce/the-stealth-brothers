//! What strangers drive, in the same low-poly style as `model.rs`. Forward is
//! -Z and the ground is at y = 0; the wheels are drawn apart. Cabins have
//! posts and no glass, because players look out of them.

use crate::model::{CANVAS, DARK, RED, STEEL, steering_wheel};
use crate::part::{Part, Stuff};
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI};
use tsb_sim::ride::{self, Ride, ride};

const GLASS: (&str, Stuff) = ("2b3a42", Stuff::Glass);
const LAMP: &str = "fff1c2";
const CREAM: &str = "ece6d6";
const WOOD: &str = "8f6a43";
const RAIL: &str = "8d9391";

/// How many colours each one comes in.
pub const PAINTS: usize = 3;

/// The body of something in `ride`'s list, from [`ride::PICKUP`] on.
pub fn vehicle(look: u8, paint: usize, fine: bool) -> Part {
    let pick = |colours: [&'static str; PAINTS]| colours[paint % PAINTS];
    let r = ride(look);
    let mut p = Part::new(fine);
    let p = &mut p;
    match look {
        ride::PICKUP => pickup(p, r, pick(["4f7385", "a8452f", "d9d2bf"])),
        ride::SEDAN => sedan(p, r, pick(["8f3b34", "d6cdb4", "50708a"])),
        ride::CAMPER => camper(p, r, pick(["c4642f", "4f7d7a", "b8892f"])),
        ride::TRACTOR => tractor(p, r, pick(["b23a2a", "3f7a3c", "2f6f9a"])),
        ride::LOGGER => logger(p, r, pick(["3d6a72", "b8892f", "8f3b34"])),
        ride::TANKER => tanker(p, r, pick(["d9d2bf", "a8452f", "3f6f78"])),
        ride::BUS => bus(p, r, pick(["4f7d7a", "d8a326", "d9d2bf"])),
        ride::ICE_CREAM => ice_cream(p, r, pick(["e58fa5", "7fb8b0", "e8b04a"])),
        _ => racer(p, r, pick(["d8a326", "b3372a", "e4e0d2"])),
    }
    std::mem::take(p)
}

fn at(x: f32, y: f32, z: f32) -> Transform {
    Transform::from_xyz(x, y, z)
}

fn along(x: f32, y: f32, z: f32) -> Transform {
    at(x, y, z).with_rotation(Quat::from_rotation_x(-FRAC_PI_2))
}

/// Dark hollows with a rim over the wheels, wide enough to show at the sides.
fn arches(p: &mut Part, r: &Ride, rim: &str) {
    let third = r.extra.map(|z| ride::Axle { z, ..r.rear });
    for axle in [Some(r.front), Some(r.rear), third].into_iter().flatten() {
        let arc = |radius: f32, from: i32, to: i32| {
            (from..=to).map(move |i| {
                let a = i as f32 / 6.0 * PI;
                (axle.z - a.cos() * radius, axle.radius + a.sin() * radius)
            })
        };
        let hollow: Vec<_> = arc(axle.radius + 0.06, 0, 6).collect();
        for s in [-1.0, 1.0] {
            p.slab(DARK, &hollow, 0.36, s * (r.half.x - 0.17));
        }
        for i in 0..6 {
            let mut piece: Vec<_> = arc(axle.radius + 0.12, i, i + 1).collect();
            piece.extend(
                arc(axle.radius + 0.05, i, i + 1)
                    .collect::<Vec<_>>()
                    .iter()
                    .rev(),
            );
            for s in [-1.0, 1.0] {
                p.slab(rim, &piece, 0.1, s * (r.half.x - 0.01));
            }
        }
    }
}

/// Lamps in front and behind, at this height and this far from the middle, and
/// the bumpers.
fn ends(p: &mut Part, r: &Ride, x: f32, y: f32, low: f32) {
    let long = r.half.y;
    for s in [-1.0, 1.0] {
        p.cube(DARK, [0.36, 0.2, 0.06], [s * x, y, -long + 0.02]);
        p.cube(LAMP, [0.29, 0.14, 0.06], [s * x, y, -long]);
        p.cube(RED, [0.16, 0.24, 0.06], [s * (x + 0.08), y, long]);
    }
    let wide = r.half.x * 2.0 - 0.06;
    p.cube(DARK, [wide, 0.17, 0.16], [0.0, low, -long - 0.02]);
    p.cube(DARK, [wide, 0.17, 0.16], [0.0, low, long + 0.02]);
}

fn plates(p: &mut Part, r: &Ride, y: f32) {
    for s in [-1.0, 1.0] {
        p.cube(CREAM, [0.4, 0.11, 0.03], [0.0, y, s * (r.half.y + 0.11)]);
    }
}

/// Where a cabin is open: posts from the sill up to the roof.
struct Cabin<'a> {
    paint: &'a str,
    sill: f32,
    roof: f32,
    /// Half as wide as this, below and above.
    wide: (f32, f32),
    /// Where the front posts stand and end, and the rear ones.
    front: (f32, f32),
    rear: (f32, f32),
    /// Posts between them.
    between: &'a [f32],
}

fn cabin(p: &mut Part, r: &Ride, c: &Cabin) {
    let Cabin {
        paint, sill, roof, ..
    } = *c;
    let (low, high) = c.wide;
    // What one sees below the sill, instead of the paint.
    let floor = c.rear.0 - c.front.0 - 0.1;
    let middle = (c.rear.0 + c.front.0) / 2.0;
    p.cube(DARK, [low * 2.0 - 0.14, 0.04, floor], [0.0, sill, middle]);
    for s in [-1.0, 1.0] {
        for (foot, top) in [c.front, c.rear] {
            p.bar(
                paint,
                [s * low, sill - 0.03, foot],
                [s * high, roof + 0.03, top],
                0.04,
            );
        }
        for z in c.between {
            p.bar(
                paint,
                [s * low, sill - 0.03, *z],
                [s * high, roof + 0.03, *z],
                0.035,
            );
        }
        // Along the top of the windows, and a mirror.
        let z = c.front.0 + 0.2;
        p.bar(
            DARK,
            [s * low, sill + 0.05, z],
            [s * (r.half.x + 0.08), sill + 0.2, z],
            0.016,
        );
        p.cube(
            DARK,
            [0.15, 0.17, 0.05],
            [s * (r.half.x + 0.12), sill + 0.25, z],
        );
    }
    p.cube(
        paint,
        [high * 2.0 + 0.1, 0.07, c.rear.1 - c.front.1 + 0.14],
        [0.0, roof + 0.045, (c.rear.1 + c.front.1) / 2.0],
    );
    inside(p, r, sill, c.front.0, low);
}

/// Seats, the dashboard and the wheel, by where the driver's eyes are.
fn inside(p: &mut Part, r: &Ride, sill: f32, front: f32, wide: f32) {
    let eye = r.driver;
    for x in [eye.x, -eye.x] {
        p.cube(CANVAS, [0.5, 0.14, 0.5], [x, eye.y - 0.76, eye.z - 0.1]);
        p.block(
            CANVAS,
            Vec3::new(0.48, 0.62, 0.12),
            at(x, eye.y - 0.46, eye.z + 0.24).with_rotation(Quat::from_rotation_x(0.12)),
        );
        if eye.x == 0.0 {
            break;
        }
    }
    let top = (eye.y - 0.56).max(sill + 0.05);
    let z = (eye.z - 0.8).max(front + 0.12);
    p.cube(DARK, [wide * 2.0 - 0.16, 0.2, 0.24], [0.0, top - 0.05, z]);
    p.cube(LAMP, [0.16, 0.08, 0.02], [eye.x, top - 0.01, z + 0.125]);
    let wheel = Vec3::new(eye.x, (eye.y - 0.49).max(sill + 0.13), z + 0.24);
    steering_wheel(p, wheel);
}

fn pickup(p: &mut Part, r: &Ride, paint: &str) {
    p.cube(DARK, [1.4, 0.3, 4.6], [0.0, 0.6, 0.0]);
    let front = [
        (-2.4, 0.5),
        (-2.42, 0.96),
        (-2.2, 1.04),
        (-0.85, 1.12),
        (0.68, 1.12),
        (0.68, 0.5),
    ];
    p.slab(paint, &front, 1.86, 0.0);
    arches(p, r, paint);
    cabin(
        p,
        r,
        &Cabin {
            paint,
            sill: 1.12,
            roof: 1.77,
            wide: (0.86, 0.74),
            front: (-0.85, -0.42),
            rear: (0.62, 0.52),
            between: &[],
        },
    );
    // The bed, with something for the farm on it.
    p.cube(STEEL, [1.7, 0.08, 1.74], [0.0, 0.78, 1.55]);
    for s in [-1.0, 1.0] {
        p.cube(paint, [0.09, 0.6, 1.76], [s * 0.89, 0.86, 1.55]);
        p.cube(DARK, [0.12, 0.05, 1.76], [s * 0.89, 1.17, 1.55]);
        p.cube(STEEL, [0.3, 0.2, 0.94], [s * 0.71, 0.9, 1.5]);
    }
    p.cube(paint, [1.86, 0.6, 0.09], [0.0, 0.86, 2.4]);
    p.cube(WOOD, [0.6, 0.36, 0.36], [-0.3, 1.0, 0.92]);
    p.cone(RED, 0.15, 0.15, 0.42, 10, at(0.3, 1.03, 0.92));
    p.cube(DARK, [1.0, 0.2, 0.05], [0.0, 0.84, -2.43]);
    ends(p, r, 0.68, 0.84, 0.54);
    plates(p, r, 0.56);
}

fn sedan(p: &mut Part, r: &Ride, paint: &str) {
    p.cube(DARK, [1.3, 0.24, 4.3], [0.0, 0.42, 0.0]);
    let body = [
        (-2.24, 0.36),
        (-2.27, 0.72),
        (-2.1, 0.82),
        (-0.9, 0.95),
        (1.55, 0.97),
        (2.2, 0.92),
        (2.27, 0.8),
        (2.26, 0.36),
    ];
    p.slab(paint, &body, 1.76, 0.0);
    arches(p, r, paint);
    cabin(
        p,
        r,
        &Cabin {
            paint,
            sill: 0.95,
            roof: 1.52,
            wide: (0.8, 0.66),
            front: (-0.92, -0.28),
            rear: (1.55, 0.95),
            between: &[0.42],
        },
    );
    // The bench behind, and a strip of chrome.
    p.block(
        CANVAS,
        Vec3::new(1.3, 0.5, 0.14),
        at(0.0, 1.05, 1.15).with_rotation(Quat::from_rotation_x(0.2)),
    );
    for s in [-1.0, 1.0] {
        p.cube(RAIL, [0.03, 0.05, 3.9], [s * 0.89, 0.66, 0.0]);
        p.cube(RAIL, [0.03, 0.04, 0.16], [s * 0.89, 0.84, 0.3]);
    }
    p.cube(RAIL, [0.8, 0.14, 0.05], [0.0, 0.66, -2.28]);
    ends(p, r, 0.64, 0.66, 0.44);
    plates(p, r, 0.46);
}

fn camper(p: &mut Part, r: &Ride, paint: &str) {
    p.cube(DARK, [1.5, 0.3, 5.1], [0.0, 0.5, 0.0]);
    let low = [
        (-2.63, 0.42),
        (-2.65, 1.1),
        (-2.5, 1.28),
        (-2.0, 1.45),
        (2.64, 1.45),
        (2.66, 0.42),
    ];
    p.slab(CREAM, &low, 2.06, 0.0);
    arches(p, r, paint);
    cabin(
        p,
        r,
        &Cabin {
            paint: CREAM,
            sill: 1.45,
            roof: 2.5,
            wide: (0.96, 0.92),
            front: (-1.98, -1.7),
            rear: (-0.42, -0.42),
            between: &[],
        },
    );
    // Where they sleep.
    p.cube(CREAM, [2.06, 1.2, 3.04], [0.0, 2.02, 1.12]);
    for s in [-1.0, 1.0] {
        p.cube(paint, [0.04, 0.24, 5.0], [s * 1.03, 1.2, 0.0]);
        p.cube(paint, [0.04, 0.07, 3.0], [s * 1.03, 1.5, 1.1]);
        for (z, long) in [(0.35, 0.8), (1.7, 1.1)] {
            p.cube(paint, [0.04, 0.6, long + 0.1], [s * 1.03, 2.05, z]);
            p.cube(GLASS, [0.05, 0.5, long], [s * 1.035, 2.05, z]);
        }
    }
    p.cube(GLASS, [1.2, 0.5, 0.05], [0.0, 2.05, 2.65]);
    // On the roof: a box, a window, and a board for the sea.
    p.cube(STEEL, [0.7, 0.14, 0.7], [-0.45, 2.68, 0.35]);
    p.cube(paint, [0.36, 0.07, 1.9], [0.62, 2.72, 1.4]);
    p.bar(RAIL, [0.35, 2.66, 0.8], [0.9, 2.66, 0.8], 0.025);
    p.bar(RAIL, [0.35, 2.66, 2.0], [0.9, 2.66, 2.0], 0.025);
    p.cube(DARK, [1.0, 0.18, 0.05], [0.0, 0.86, -2.66]);
    ends(p, r, 0.76, 0.92, 0.5);
    plates(p, r, 0.52);
}

fn tractor(p: &mut Part, r: &Ride, paint: &str) {
    let (front, rear) = (r.front, r.rear);
    p.cube(DARK, [0.56, 0.5, 3.3], [0.0, 0.85, -0.2]);
    let bonnet = [
        (-2.0, 0.92),
        (-2.05, 1.46),
        (-1.9, 1.54),
        (-0.2, 1.66),
        (-0.2, 0.92),
    ];
    p.slab(paint, &bonnet, 0.78, 0.0);
    p.cube(DARK, [0.62, 0.46, 0.05], [0.0, 1.2, -2.05]);
    for i in 0..4 {
        p.cube(DARK, [0.8, 0.03, 0.9], [0.0, 1.1 + i as f32 * 0.09, -1.2]);
    }
    p.bar(
        DARK,
        [-front.x, front.radius, front.z],
        [front.x, front.radius, front.z],
        0.08,
    );
    p.bar(
        DARK,
        [-rear.x, rear.radius, rear.z],
        [rear.x, rear.radius, rear.z],
        0.13,
    );
    // Mudguards over the big wheels.
    for i in 0..5 {
        let point = |i: i32, far: f32| {
            let a = 0.5 + i as f32 * 0.46;
            (rear.z - a.cos() * far, rear.radius + a.sin() * far)
        };
        let piece = [
            point(i, 0.9),
            point(i + 1, 0.9),
            point(i + 1, 0.96),
            point(i, 0.96),
        ];
        for s in [-1.0, 1.0] {
            p.slab(paint, &piece, 0.46, s * 0.9);
        }
    }
    for s in [-1.0, 1.0] {
        p.cube(LAMP, [0.17, 0.15, 0.06], [s * 0.26, 1.38, -2.07]);
        p.cube(RED, [0.14, 0.14, 0.06], [s * 0.9, 1.5, 1.8]);
        p.bar(paint, [s * 0.62, 1.2, -0.12], [s * 0.6, 2.56, -0.02], 0.04);
        p.bar(paint, [s * 0.62, 1.2, 1.28], [s * 0.6, 2.56, 1.24], 0.04);
        p.cube(STEEL, [0.3, 0.05, 0.4], [s * 0.72, 0.62, -0.1]);
    }
    p.cube(paint, [1.5, 0.09, 1.7], [0.0, 2.6, 0.6]);
    p.cube(DARK, [1.24, 0.08, 1.4], [0.0, 1.2, 0.58]);
    p.bar(DARK, [0.27, 1.5, -1.1], [0.27, 2.35, -1.1], 0.045);
    inside(p, r, 1.4, -0.4, 0.4);
    // To stand on, behind.
    p.cube(WOOD, [1.2, 0.08, 0.72], [0.0, 1.11, 1.82]);
    p.bar(STEEL, [-0.6, 1.1, 1.5], [-0.6, 1.9, 1.5], 0.03);
    p.bar(STEEL, [0.6, 1.1, 1.5], [0.6, 1.9, 1.5], 0.03);
    p.bar(STEEL, [-0.6, 1.9, 1.5], [0.6, 1.9, 1.5], 0.03);
    p.cube(STEEL, [0.3, 0.12, 0.3], [0.0, 0.7, 2.05]);
}

/// The front of a lorry, from here to 2.3 metres behind it.
fn lorry(p: &mut Part, r: &Ride, paint: &str) {
    let z = -r.half.y;
    let low = [
        (z + 0.03, 0.62),
        (z, 1.5),
        (z + 0.1, 1.72),
        (z + 2.25, 1.72),
        (z + 2.25, 0.62),
    ];
    p.slab(paint, &low, 2.24, 0.0);
    cabin(
        p,
        r,
        &Cabin {
            paint,
            sill: 1.72,
            roof: 2.74,
            wide: (1.06, 1.02),
            front: (z + 0.14, z + 0.36),
            rear: (z + 2.2, z + 2.2),
            between: &[],
        },
    );
    p.cube(paint, [2.16, 1.06, 0.08], [0.0, 2.24, z + 2.22]);
    p.cube(GLASS, [1.1, 0.4, 0.1], [0.0, 2.4, z + 2.22]);
    p.cube(STEEL, [1.3, 0.6, 0.06], [0.0, 1.24, z]);
    for i in 0..4 {
        p.cube(DARK, [1.2, 0.05, 0.08], [0.0, 1.05 + i as f32 * 0.13, z]);
    }
    for s in [-1.0, 1.0] {
        p.cube(STEEL, [0.24, 0.07, 0.4], [s * 1.12, 0.72, z + 2.0]);
        p.cone(STEEL, 0.28, 0.28, 0.9, 12, along(s * 0.88, 0.75, z + 2.95));
        p.cone(LAMP, 0.06, 0.05, 0.1, 8, along(s * 0.6, 2.86, z + 0.4));
        p.bar(
            RAIL,
            [s * 1.0, 1.0, z + 2.36],
            [s * 1.0, 3.05, z + 2.36],
            0.07,
        );
    }
    p.cube(DARK, [1.0, 0.32, r.half.y * 2.0 - 1.0], [0.0, 0.84, 0.4]);
    p.cube(RED, [1.9, 0.14, 0.06], [0.0, 1.0, r.half.y - 0.04]);
    arches(p, r, DARK);
    ends(p, r, 0.86, 0.98, 0.62);
    plates(p, r, 0.64);
}

fn logger(p: &mut Part, r: &Ride, paint: &str) {
    lorry(p, r, paint);
    p.cube(STEEL, [2.1, 0.1, 6.1], [0.0, 1.06, 1.25]);
    for z in [-1.4, 1.1, 3.6] {
        for s in [-1.0, 1.0] {
            p.cube(STEEL, [0.12, 1.7, 0.14], [s * 1.11, 1.85, z]);
        }
    }
    // A pile that is flat enough on top to stand on.
    for (row, count) in [(0, 4), (1, 3), (2, 2)] {
        for i in 0..count {
            let x = (i as f32 - (count - 1) as f32 / 2.0) * 0.54;
            let y = 1.38 + row as f32 * 0.5;
            let bark = ["7a5b3c", "6b4d36"][(i + row) as usize % 2];
            let long = 6.2 - 0.3 * ((i * 2 + row) % 3) as f32;
            p.cone(bark, 0.27, 0.27, long, 8, along(x, y, 1.25));
            p.cone("cfa672", 0.21, 0.21, long + 0.04, 8, along(x, y, 1.25));
        }
    }
    for z in [-0.4, 2.4] {
        for s in [-1.0, 1.0] {
            p.bar(DARK, [s * 1.1, 1.5, z], [s * 0.5, 2.68, z], 0.02);
        }
        p.bar(DARK, [-0.5, 2.68, z], [0.5, 2.68, z], 0.02);
    }
}

fn tanker(p: &mut Part, r: &Ride, paint: &str) {
    lorry(p, r, paint);
    let tank = |z: f32| along(0.0, 2.14, z);
    p.cone("d5d8d4", 0.94, 0.94, 6.3, 16, tank(1.2));
    p.cone(paint, 0.965, 0.965, 0.6, 16, tank(1.2));
    for z in [-1.6, 4.0] {
        p.cone(STEEL, 0.96, 0.96, 0.1, 16, tank(z));
    }
    for z in [-1.0, 1.2, 3.4] {
        p.cube(DARK, [1.5, 0.4, 0.2], [0.0, 1.18, z]);
    }
    // A way to walk on top, with lids.
    p.cube(STEEL, [0.62, 0.06, 5.6], [0.0, 3.1, 1.2]);
    for z in [-0.9, 1.9, 3.3] {
        p.cone(STEEL, 0.24, 0.24, 0.14, 10, at(0.0, 3.17, z));
    }
    for s in [-1.0, 1.0] {
        p.bar(RAIL, [s * 0.32, 1.0, 4.4], [s * 0.32, 3.1, 4.4], 0.03);
        // What it carries, for whoever shoots at it.
        let sign = at(s * 0.965, 2.14, -0.4)
            .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_4));
        p.block(RED, Vec3::new(0.05, 0.6, 0.6), sign);
    }
    for i in 0..6 {
        let y = 1.2 + i as f32 * 0.35;
        p.bar(RAIL, [-0.32, y, 4.4], [0.32, y, 4.4], 0.022);
    }
}

fn bus(p: &mut Part, r: &Ride, paint: &str) {
    p.cube(DARK, [1.7, 0.3, 8.4], [0.0, 0.5, 0.0]);
    let low = [
        (-4.36, 0.45),
        (-4.38, 1.4),
        (-4.28, 1.56),
        (4.36, 1.56),
        (4.36, 0.45),
    ];
    p.slab(paint, &low, 2.3, 0.0);
    arches(p, r, DARK);
    cabin(
        p,
        r,
        &Cabin {
            paint,
            sill: 1.56,
            roof: 2.92,
            wide: (1.08, 1.05),
            front: (-4.26, -4.08),
            rear: (-2.6, -2.6),
            between: &[],
        },
    );
    p.cube(paint, [2.28, 1.46, 6.96], [0.0, 2.28, 0.88]);
    p.cube(CREAM, [2.2, 0.12, 8.3], [0.0, 3.06, 0.1]);
    for s in [-1.0, 1.0] {
        for i in 0..5 {
            let z = -1.86 + i as f32 * 1.33;
            p.cube(GLASS, [0.05, 0.86, 1.14], [s * 1.135, 2.28, z]);
        }
        p.cube(CREAM, [0.04, 0.2, 8.2], [s * 1.15, 1.42, 0.0]);
        p.bar(RAIL, [s * 0.85, 3.32, -0.6], [s * 0.85, 3.32, 3.9], 0.025);
        for z in [-0.6, 1.6, 3.9] {
            p.bar(RAIL, [s * 0.85, 3.1, z], [s * 0.85, 3.32, z], 0.025);
        }
    }
    p.cube(GLASS, [1.8, 0.7, 0.05], [0.0, 2.3, 4.37]);
    // Luggage.
    for (x, z, size, colour) in [
        (-0.4, 2.7, 0.5, WOOD),
        (0.35, 3.2, 0.62, CANVAS),
        (-0.35, 3.5, 0.45, "8f3b34"),
    ] {
        p.cube(colour, [size * 1.3, 0.3, size], [x, 3.28, z]);
    }
    p.cube(DARK, [1.4, 0.3, 0.05], [0.0, 0.95, -4.39]);
    ends(p, r, 0.88, 1.0, 0.56);
    plates(p, r, 0.58);
}

fn ice_cream(p: &mut Part, r: &Ride, paint: &str) {
    p.cube(DARK, [1.4, 0.28, 4.4], [0.0, 0.46, 0.0]);
    let low = [
        (-2.33, 0.4),
        (-2.36, 0.96),
        (-2.2, 1.12),
        (-1.62, 1.34),
        (2.34, 1.34),
        (2.36, 0.4),
    ];
    p.slab(CREAM, &low, 1.94, 0.0);
    arches(p, r, paint);
    cabin(
        p,
        r,
        &Cabin {
            paint: CREAM,
            sill: 1.34,
            roof: 2.36,
            wide: (0.9, 0.86),
            front: (-1.6, -1.3),
            rear: (-0.1, -0.1),
            between: &[],
        },
    );
    p.cube(CREAM, [1.94, 1.1, 2.44], [0.0, 1.87, 1.12]);
    p.cube(paint, [1.98, 0.09, 2.5], [0.0, 2.43, 1.12]);
    for s in [-1.0, 1.0] {
        p.cube(paint, [0.04, 0.42, 4.5], [s * 0.97, 0.82, 0.0]);
        p.cube(DARK, [0.05, 0.62, 1.4], [s * 0.965, 1.84, 1.1]);
        p.cube(STEEL, [0.22, 0.05, 1.5], [s * 1.02, 1.5, 1.1]);
        for i in 0..5 {
            let place = at(s * 1.17, 2.14, 0.5 + i as f32 * 0.3)
                .with_rotation(Quat::from_rotation_z(-s * 0.45));
            let colour = if i % 2 == 0 { paint } else { CREAM };
            p.block(colour, Vec3::new(0.46, 0.05, 0.3), place);
        }
    }
    // The biggest one there is.
    let cone = at(0.0, 2.92, 0.62).with_rotation(Quat::from_rotation_x(PI));
    p.cone("d29a55", 0.36, 0.05, 0.96, 10, cone);
    p.ball(CREAM, 0.42, Vec3::new(0.0, 3.5, 0.62));
    p.ball(paint, 0.32, Vec3::new(0.0, 3.92, 0.62));
    p.ball(RED, 0.1, Vec3::new(0.0, 4.26, 0.62));
    p.cube(DARK, [0.8, 0.14, 0.05], [0.0, 0.72, -2.37]);
    ends(p, r, 0.7, 0.8, 0.48);
    plates(p, r, 0.5);
}

fn racer(p: &mut Part, r: &Ride, paint: &str) {
    p.cube(DARK, [1.4, 0.2, 4.2], [0.0, 0.32, 0.0]);
    let body = [
        (-2.17, 0.27),
        (-2.2, 0.5),
        (-0.9, 0.82),
        (1.3, 0.88),
        (2.12, 0.84),
        (2.18, 0.34),
    ];
    p.slab(paint, &body, 1.82, 0.0);
    arches(p, r, paint);
    cabin(
        p,
        r,
        &Cabin {
            paint,
            sill: 0.84,
            roof: 1.37,
            wide: (0.76, 0.62),
            front: (-0.88, -0.16),
            rear: (1.3, 0.72),
            between: &[],
        },
    );
    // Two stripes, over everything.
    let slope = (0.32f32 / 1.3).atan();
    let stripe = if paint == "e4e0d2" { "b3372a" } else { CREAM };
    for s in [-1.0, 1.0] {
        let place = at(s * 0.2, 0.665, -1.55).with_rotation(Quat::from_rotation_x(slope));
        p.block(stripe, Vec3::new(0.24, 0.02, 1.3), place);
        p.cube(stripe, [0.24, 0.02, 0.98], [s * 0.2, 1.452, 0.28]);
        p.cube(stripe, [0.24, 0.02, 0.8], [s * 0.2, 0.872, 1.74]);
        p.cube(DARK, [0.05, 0.28, 0.16], [s * 0.62, 0.98, 1.98]);
        p.cone(RAIL, 0.05, 0.05, 0.14, 10, along(s * 0.4, 0.34, 2.24));
        p.cube(DARK, [0.05, 0.1, 0.5], [s * 0.91, 0.62, 0.7]);
    }
    p.cube(DARK, [1.62, 0.05, 0.34], [0.0, 1.14, 2.02]);
    p.cube(DARK, [0.9, 0.1, 0.05], [0.0, 0.4, -2.2]);
    ends(p, r, 0.66, 0.48, 0.28);
}

/// What a stranger wears: shirt, trousers and hat.
pub const CLOTHES: [[&str; 3]; 4] = [
    ["a8452f", "4a5568", "d3b679"],
    ["4f7d7a", "6b5a44", "3f4a52"],
    ["d6cdb4", "57606b", "b5532e"],
    ["7a5a7f", "4b4640", "c9b48a"],
];

/// What a stranger does with their hands.
#[derive(Clone, Copy, PartialEq)]
pub enum Hands {
    Wheel,
    Up,
}

/// A stranger down to the waist, with their feet at 0, looking along -Z. The
/// legs are drawn apart, because they run.
pub fn stranger(clothes: [&str; 3], hands: Hands, fine: bool) -> Part {
    let [shirt, trousers, hat] = clothes;
    if fine {
        return crate::figure::stranger(clothes, hands);
    }
    let shirt = (shirt, Stuff::Cloth);
    let mut p = Part::new(false);
    p.cube(shirt, [0.42, 0.56, 0.26], [0.0, 1.12, 0.0]);
    p.cube(
        (trousers, Stuff::Cloth),
        [0.38, 0.14, 0.25],
        [0.0, 0.82, 0.0],
    );
    for s in [-1.0, 1.0] {
        let shoulder = [s * 0.25, 1.34, 0.0];
        let (elbow, hand) = match hands {
            Hands::Wheel => ([s * 0.3, 1.08, -0.1], [s * 0.18, 1.12, -0.42]),
            Hands::Up => ([s * 0.42, 1.52, -0.06], [s * 0.34, 1.84, -0.1]),
        };
        p.bar(shirt, shoulder, elbow, 0.062);
        p.bar(crate::model::SKIN, elbow, hand, 0.045);
    }
    p.cube(crate::model::SKIN, [0.21, 0.26, 0.23], [0.0, 1.58, 0.0]);
    p.cube((hat, Stuff::Cloth), [0.25, 0.09, 0.26], [0.0, 1.74, 0.01]);
    p.cube((hat, Stuff::Cloth), [0.22, 0.025, 0.12], [0.0, 1.7, -0.17]);
    p
}

/// How high a stranger's legs begin.
pub const HIP: f32 = 0.84;

/// One leg, down from its hip.
pub fn leg(trousers: &str, fine: bool) -> Part {
    let mut p = Part::standing_at(fine, -HIP);
    let cloth = (trousers, Stuff::Cloth);
    if fine {
        p.capsule(cloth, [0.0, -0.04, 0.0], [0.0, -0.4, 0.0], 0.085);
        p.capsule(cloth, [0.0, -0.4, 0.0], [0.0, -0.7, 0.01], 0.07);
    } else {
        p.cube(cloth, [0.16, 0.76, 0.18], [0.0, -0.4, 0.0]);
    }
    p.cube("2b2a28", [0.11, 0.09, 0.27], [0.0, -0.79, -0.05]);
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever drives must be able to look out, whatever is painted there.
    #[test]
    fn every_vehicle_fits_its_numbers() {
        for look in ride::PICKUP..ride::LOOKS as u8 {
            let r = ride(look);
            for fine in [false, true] {
                let (from, to) = vehicle(look, 0, fine).bounds();
                let name = r.name;
                assert!(from.y > 0.05, "{name} scrapes: {from}");
                let long = to.z.max(-from.z);
                assert!((long - r.half.y).abs() < 0.25, "{name} long: {long}");
                let wide = to.x.max(-from.x);
                assert!((-0.1..0.5).contains(&(wide - r.half.x)), "{name}: {wide}");
            }
        }
    }
}
