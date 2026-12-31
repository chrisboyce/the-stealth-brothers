//! The first checkpoint played by a machine: every way past it.

use crate::checkpoint::{BAR, OVERWATCH, STOP, TRACK};
use crate::depot_tests::{EYE, LOW, Play, here, on_plan, place};
use crate::fleet::{Car, Knocks};
use crate::guards::Mood;
use crate::*;
use tsb_net::{MyView, Origin};

/// A car that strangers drive.
const BORROWED: u8 = ride::PICKUP;

/// The first one is always in this section.
fn play(map: u32) -> Play {
    Play::at(map, 3)
}

/// A map where the barrier for those who drive towards +X is the first.
fn plain() -> u32 {
    (1..)
        .find(|map| {
            let site = land::World::new(*map).site(3, &Origin(0));
            site.is_some_and(|s| !s.turned)
        })
        .unwrap()
}

/// Leaves somebody's car on the first lane, this far before the middle.
fn leave_car(play: &mut Play, look: u8, x: f32) -> Entity {
    let world = play.0.world_mut();
    let origin = *world.resource::<Origin>();
    let land = world.resource::<Land>().clone();
    let along = origin.along(place(Vec2::new(x, 0.0), 0.0).x);
    let forwards = !here().turned;
    let car = traffic::put_one(
        &mut world.commands(),
        &land,
        &origin,
        90,
        look,
        along,
        forwards,
    );
    world.flush();
    play.run(0.05);
    let world = play.0.world_mut();
    world.get_mut::<Car>(car).unwrap().stranger = false;
    world.get_mut::<LinearVelocity>(car).unwrap().0 = Vec3::ZERO;
    car
}

#[test]
fn there_is_one_after_the_first_depot_on_every_map() {
    for map in 1..60 {
        let land = land::World::new(map);
        let site = land.site(3, &Origin(0)).expect("a base");
        assert_eq!(site.kind, base::BaseKind::Checkpoint);
        // The road is where the plan has it, and level.
        for x in [-36.0, -8.0, 0.0, 8.0, 36.0] {
            let at = site.place(Vec2::new(x, 0.0), 0.0);
            let middle = [true, false].map(|f| land.lane(f64::from(at.x), f));
            let middle = (middle[0] + middle[1]) / 2.0;
            assert!((middle - at.z).abs() < 0.3, "map {map}: {middle} {}", at.z);
            let up = land.height(f64::from(at.x), at.z);
            assert!((up - at.y).abs() < 0.25, "map {map}: {up} {}", at.y);
        }
    }
}

/// Neither crops nor trees are in the way up there.
#[test]
fn the_ridge_looks_down_on_the_barriers() {
    let origin = Origin(0);
    for map in 1..80 {
        let land = land::World::new(map);
        for k in (0..24).filter(|k| land.has_checkpoint(*k)) {
            let site = land.site(k, &origin).unwrap();
            let ground = |at: Vec2| {
                let at = site.place(at, 0.0);
                land.on_ground(f64::from(at.x), at.z, &origin)
            };
            let from = ground(OVERWATCH) + Vec3::Y * 1.2;
            for x in [-BAR, 0.0, BAR] {
                let to = site.place(Vec2::new(x, 0.0), 1.3);
                assert!(!land.is_screened(from, to, &origin), "map {map}, {k}");
                assert!(!land.is_screened(to, from, &origin), "map {map}, {k}");
                for i in 1..50 {
                    let at = from.lerp(to, i as f32 / 50.0);
                    let up = land.height(f64::from(at.x), at.z);
                    assert!(up < at.y, "map {map}, {k}: the ground at {at}");
                }
            }
        }
    }
}

#[test]
fn the_ridge_the_track_and_the_start_are_safe() {
    let mut play = play(plain());
    for (at, eye) in [
        (OVERWATCH, LOW),
        ((here().plan().start)(1), EYE),
        (Vec2::new(-60.0, TRACK), EYE),
        (Vec2::new(60.0, TRACK), EYE),
    ] {
        play.stand(at, eye);
        play.run(12.0);
        let noticed: Vec<_> = play.guards().iter().map(|g| g.0.notice).collect();
        assert!(noticed.iter().all(|n| *n < 3), "at {at}: {noticed:?}");
    }
    // Each of them can be seen from somewhere up there.
    let spots: Vec<Vec3> = (-5..=5)
        .map(|i| play.ground(OVERWATCH + Vec2::X * 5.0 * i as f32) + Vec3::Y * 1.2)
        .collect();
    let mut seen = [[0; 5]; 11];
    for _ in 0..40 {
        play.run(0.5);
        for (i, (_, at)) in play.guards().into_iter().enumerate() {
            for (spot, seen) in spots.iter().zip(&mut seen) {
                seen[i] += i32::from(play.clear(*spot, at.translation + Vec3::Y * 1.3));
            }
        }
    }
    println!("seen along the ridge, of 40: {seen:?}");
    assert!((0..5).all(|i| seen.iter().any(|s| s[i] > 20)));
    let most = |s: &[i32; 5]| s.iter().filter(|n| **n > 10).count();
    assert!(seen.iter().map(most).max().unwrap() >= 4);
    // Nobody walks up to a barrier unseen.
    play.stand(Vec2::new(-26.0, -3.0), EYE);
    let took = play.until(6.0, |p| p.base().loud);
    println!("seen on the road and shouted after {took} s");
}

#[test]
fn a_fast_car_goes_through_both_barriers() {
    let mut play = play(plain());
    leave_car(&mut play, BORROWED, -110.0);
    play.run(0.3);
    let mut least = f32::MAX;
    play.drive_a(
        BORROWED,
        &[(-45.0, -3.0, 30.0), (-1.0, -3.3, 30.0), (30.0, -3.3, 30.0)],
        |_, at, v| {
            if on_plan(at.translation).x > -14.0 {
                least = least.min(v.length());
            }
        },
    );
    let base = play.base();
    println!("never under {least} m/s; {base:?}");
    assert_eq!(base.smashed, [true, false], "only the one on its lane");
    assert!(least > 12.0, "the barrier stopped it");
    assert!(base.loud);
}

/// Slowly, in a stranger's car, and the guards lift the barrier.
#[test]
fn a_stranger_s_car_is_waved_through() {
    let mut play = play(plain());
    leave_car(&mut play, BORROWED, -70.0);
    play.run(0.3);
    play.drive_a(BORROWED, &[(-25.0, -3.0, 9.0)], |_, _, _| {});
    // Up to the barrier, and wait.
    play.drive_a(BORROWED, &[(-BAR - STOP, -3.0, 4.0)], |_, _, _| {});
    let took = play.until(12.0, |p| p.base().lifted[0]);
    println!("lifted after {took} s");
    assert!(took > 1.0);
    play.drive_a(
        BORROWED,
        &[(0.0, -3.2, 8.0), (30.0, -3.2, 9.0), (90.0, -3.0, 12.0)],
        |_, _, _| {},
    );
    let base = play.base();
    assert!(!base.loud, "they noticed");
    assert_eq!(base.smashed, [false; 2]);
    play.run(6.0);
    assert_eq!(play.base().lifted, [false; 2], "down again");
}

/// The jeep has a gun on it: no disguise.
#[test]
fn an_armed_car_is_no_disguise() {
    let mut play = play(plain());
    let car = leave_car(&mut play, depot::SPARE, -60.0);
    assert!(play.0.world().get::<Car>(car).unwrap().ride().armed);
    play.run(0.3);
    play.drive_a(depot::SPARE, &[(-24.0, -3.0, 9.0)], |_, _, _| {});
    let took = play.until(8.0, |p| p.base().loud);
    println!("known after {took} s");
}

#[test]
fn without_guards_the_barriers_stay_up() {
    let mut play = play(plain());
    for id in 0..here().plan().posts.len() as u8 {
        play.kill(id);
    }
    play.run(0.3);
    let base = play.base();
    assert!(base.cleared);
    assert_eq!(base.lifted, [true; 2]);
}

/// Strangers wait in line, are let through one after the other, and hit
/// nothing.
#[test]
fn traffic_queues_and_gets_through() {
    for turned in [false, true] {
        let map = (1..)
            .find(|map| {
                let site = land::World::new(*map).site(3, &Origin(0));
                site.is_some_and(|s| s.turned == turned)
            })
            .unwrap();
        let mut play = play(map);
        play.stand(OVERWATCH, LOW);
        let world = play.0.world_mut();
        let origin = *world.resource::<Origin>();
        let land = world.resource::<Land>().clone();
        let mut cars = Vec::new();
        for (i, look) in [5, 7, 9, 6, 8, 10].into_iter().enumerate() {
            let forwards = i % 2 == 0;
            let way = if forwards { 1.0 } else { -1.0 };
            let far = 120.0 + 45.0 * (i / 2) as f32;
            let along = origin.along(here().x) - f64::from(way * far);
            let id = 90 + i as u8;
            let commands = &mut world.commands();
            cars.push((
                traffic::put_one(commands, &land, &origin, id, look, along, forwards),
                way,
            ));
        }
        world.flush();
        play.run(0.05);
        let mut stood = 0;
        let past = |p: &Play, (car, way): (Entity, f32)| {
            let at = p.0.world().get::<Transform>(car);
            at.is_none_or(|at| (at.translation.x - here().x) * way > 30.0)
        };
        let took = play.until(90.0, |p| {
            for (car, _) in &cars {
                if let Some(v) = p.0.world().get::<LinearVelocity>(*car) {
                    stood += u32::from(v.length() < 0.3);
                }
            }
            cars.iter().all(|c| past(p, *c))
        });
        println!("all six through after {took} s; stood {} s", stood / 60);
        assert!(stood > 6 * 60, "nobody waited");
        for (car, _) in &cars {
            if let Some(knocks) = play.0.world().get::<Knocks>(*car) {
                assert!(knocks.strength < 3.0, "{knocks:?}");
            }
        }
        let base = play.base();
        assert!(!base.loud && base.smashed == [false; 2], "{base:?}");
        assert!(play.guards().iter().all(|g| g.0.mood == Mood::Calm));
        let _ = play.0.world().resource::<MyView>();
    }
}
