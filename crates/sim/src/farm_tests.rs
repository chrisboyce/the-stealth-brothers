//! A farm played by a machine: the sight lines, and every way in.

use crate::base::{Alarm, BaseKind, Kind, Site};
use crate::depot_tests::{EYE, LOW, Play, here, on_plan, place};
use crate::farm::*;
use crate::fight::Act;
use crate::guards::Mood;
use crate::*;
use tsb_net::{MyView, Origin};

/// At the first farm on this side of the highway.
fn play(turned: bool) -> Play {
    let (map, section) = (1..)
        .find_map(|map| {
            let land = land::World::new(map);
            let on_side = |k: &i32| {
                let site = land.site(*k, &Origin(0));
                site.is_some_and(|s| s.kind == BaseKind::Farm && s.turned == turned)
            };
            Some((map, (0..8).find(on_side)?))
        })
        .unwrap();
    Play::at(map, section)
}

/// Every farm on the first stretch of these maps.
fn each_farm(maps: u32, mut check: impl FnMut(&land::World, Site)) -> u32 {
    let mut count = 0;
    for map in 1..maps {
        let land = land::World::new(map);
        for k in (0..60).filter(|k| land.has_farm(*k)) {
            check(&land, land.site(k, &Origin(0)).unwrap());
            count += 1;
        }
    }
    count
}

/// From the eyes of somebody on the hill, over the corn and the ground.
#[test]
fn every_farm_has_level_land_corn_and_a_clear_hill() {
    let origin = Origin(0);
    let mut first = Vec::new();
    for map in 1..40 {
        let land = land::World::new(map);
        first.push((0..200).find(|k| land.has_farm(*k)).unwrap_or(999));
    }
    println!("sections to the first farm: {first:?}");
    let count = each_farm(25, |land, site| {
        let site = &site;
        let name = format!("map {}, {}", land.seed, site.section);
        for at in [Vec2::new(-75.0, -9.0), Vec2::new(70.0, 120.0), Vec2::ZERO] {
            let up = land.on_site(site, at, &origin).y;
            assert!((up - site.y).abs() < 0.05, "{name}: {up} {}", site.y);
        }
        // The track gets to the gate.
        let at = site.place(Vec2::new(-60.0, TRACK), 0.0);
        let spot = land.spot(f64::from(at.x), at.z);
        assert!(spot.off_road < -2.0, "{name}: {}", spot.off_road);
        let from = land.on_site(site, HILL, &origin) + Vec3::Y * 1.2;
        assert!(from.y - site.y > 11.0, "{name}: {}", from.y - site.y);
        for (to, up) in [
            (Vec2::new(-5.0, 37.3), 1.3),
            (LOOKOUT, LOOKOUT_TALL + 1.3),
            (Vec2::new(0.0, 58.0), 1.3),
            (Vec2::new(-14.6, 51.0), 1.3),
            (Vec2::new(24.0, 53.5), 1.3),
        ] {
            let to = site.place(to, up);
            assert!(!land.is_screened(from, to, &origin), "{name}: {to}");
            assert!(!land.is_screened(to, from, &origin), "{name}: {to}");
            for i in 1..60 {
                let at = from.lerp(to, i as f32 / 60.0);
                let ground = land.height(f64::from(at.x), at.z);
                assert!(ground < at.y, "{name}: the ground at {at}");
            }
        }
        // Corn hides those beside the fence from the guards on the ground.
        let guard = site.place(Vec2::new(-34.0, 60.0), 1.65);
        let hides = site.place(Vec2::new(-56.0, 50.0), 1.0);
        assert!(land.is_screened(guard, hides, &origin), "{name}");
    });
    assert!(count > 20, "{count}");
}

#[test]
fn guards_can_get_everywhere() {
    let plan = BaseKind::Farm.plan();
    let to = [ALARM].into_iter().chain(STASHES);
    let posts = plan.posts.iter().enumerate();
    let walks = posts
        .filter(|p| p.0 != usize::from(ON_SILO))
        .flat_map(|p| p.1.walk.clone());
    let help = Vec2::new(-46.0, TRACK);
    for goal in to.chain(walks).chain([help, Vec2::new(-60.0, 60.0)]) {
        let way = plan.nav.path(Vec2::new(0.0, 60.0), goal);
        let end = *way.last().unwrap_or_else(|| panic!("no way to {goal}"));
        assert!(end.distance(goal) < 1.0, "{goal}: ends at {end}");
    }
    let rails = plan
        .solids
        .iter()
        .filter(|s| matches!(s.kind, Kind::Rail(_)));
    assert!(rails.count() > 20);
    assert!(plan.gates.len() < 64);
}

#[test]
fn the_hill_sees_most_guards_but_not_the_alarm() {
    for turned in [false, true] {
        let mut play = play(turned);
        play.stand(HILL, LOW);
        let from = play.ground(HILL) + Vec3::Y * 1.2;
        let mut seen = [0; 7];
        for _ in 0..200 {
            play.run(0.5);
            for (i, (guard, at)) in play.guards().into_iter().enumerate() {
                assert!(guard.notice < 3, "guard {i} noticed");
                let chest = at.translation + Vec3::Y * 1.3;
                seen[i] += i32::from(play.clear(from, chest));
            }
        }
        println!("seen from the hill, of 200: {seen:?}");
        for guard in [0, 1, 4, 5] {
            assert_eq!(seen[guard], 200, "guard {guard}");
        }
        assert!(seen[2] > 120 && seen[3] < 120);
        assert!(!play.clear(from, place(ALARM, 1.3)));
        play.stand((here().plan().start)(1), EYE);
        play.run(8.0);
        assert!(play.guards().iter().all(|g| g.0.notice < 3));
    }
}

/// In the corn nobody notices, and close to the silo somebody does.
#[test]
fn corn_hides_people_except_from_the_silo() {
    let mut play = play(false);
    for at in [(-60.0, 30.0), (-58.0, 50.0), (-58.0, 90.0), (-50.0, 112.0)] {
        play.stand(at.into(), LOW);
        play.run(12.0);
        let noticed: Vec<_> = play.guards().iter().map(|g| g.0.notice).collect();
        assert!(noticed.iter().all(|n| *n < 4), "at {at:?}: {noticed:?}");
    }
    let lookout = place(LOOKOUT, LOOKOUT_TALL + 1.65);
    let world = play.0.world();
    let (land, origin) = (world.resource::<Land>(), world.resource::<Origin>());
    let hidden = |at: Vec2| land.is_screened(lookout, place(at, 1.0), origin);
    assert!(hidden(Vec2::new(-60.0, 50.0)));
    assert!(!hidden(Vec2::new(12.0, 104.0)), "right behind the silos");
}

/// The quiet way: the friend shoots the one on the silo, then through the gap
/// in the fence and the small door of the barn.
#[test]
fn somebody_can_sneak_to_the_alarm() {
    for turned in [false, true] {
        let mut play = play(turned);
        play.stand(Vec2::new(-56.0, 92.0), LOW);
        play.kill(ON_SILO);
        play.run(1.0);
        // Until the one in the back is at the far end, and the one on this
        // side too.
        play.until(160.0, |p| {
            let at = [3, 6].map(|g| on_plan(p.guard(g).1.translation));
            let back = p.guard(3).1.forward().x * if here().turned { -1.0 } else { 1.0 };
            let side = -p.guard(6).1.forward().z * if here().turned { -1.0 } else { 1.0 };
            at[0].x > -8.0 && back > 0.5 && at[1].y < 72.0 && side < -0.5
        });
        let inside = Vec2::new(-4.5, 88.0);
        let way = [
            GAP,
            Vec2::new(-14.0, 93.0),
            Vec2::new(-4.5, 91.5),
            inside,
            ALARM,
        ];
        let mut from = Vec2::new(-44.0, 94.5);
        for to in way {
            let steps = (from.distance(to) / 0.1).ceil();
            for i in 1..=steps as i32 {
                play.stand(from.lerp(to, i as f32 / steps), LOW);
                play.0.update();
                play.0.update();
            }
            from = to;
            println!(
                "at {to}: {:?}",
                play.guards().iter().map(|g| g.0.notice).collect::<Vec<_>>()
            );
        }
        assert!(!play.base().loud, "they noticed");
        play.act(Act::CutAlarm { base: 0 });
        assert_eq!(play.base().alarm, Alarm::Cut);
    }
}

/// The ground is made around the eyes, which go along with the car.
fn look_from(play: &mut Play, car: Transform) {
    let mut view = play.0.world_mut().resource_mut::<MyView>();
    view.0.position = car.translation + Vec3::Y;
}

/// Through the gate, the barn and the boards, and out through the fence.
#[test]
fn a_car_goes_through_the_barn_and_out() {
    for turned in [false, true] {
        let mut play = play(turned);
        let mut least = f32::MAX;
        play.drive_a(
            depot::JEEP,
            &[
                (15.0, -66.0, 10.0),
                (1.0, -40.0, 12.0),
                (0.0, 0.0, 16.0),
                (0.0, 60.0, 18.0),
                (0.0, 84.0, 18.0),
                (0.0, 110.0, 18.0),
            ],
            |p, at, v| {
                look_from(p, at);
                if on_plan(at.translation).y > 20.0 {
                    least = least.min(v.length());
                }
            },
        );
        let base = play.base();
        println!("never under {least} m/s, {:b}", base.smashed);
        assert!(least > 9.0);
        assert!(base.is_smashed(GATE) && base.is_smashed(BOARDS));
        let rails = (BOARDS + 1..here().plan().gates.len() as u8).filter(|i| base.is_smashed(*i));
        assert!((1..=2).contains(&rails.count()));
        assert!(base.loud);
    }
}

/// Straight out of the corn.
#[test]
fn a_car_breaks_in_through_the_fence() {
    let mut play = play(false);
    play.drive_a(
        depot::JEEP,
        &[
            (15.0, -66.0, 10.0),
            (1.0, -40.0, 12.0),
            (-20.0, -2.0, 14.0),
            (-56.0, 20.0, 14.0),
            (-58.0, 44.0, 10.0),
            (-30.0, 56.0, 16.0),
        ],
        |p, at, _| look_from(p, at),
    );
    let base = play.base();
    assert!(base.smashed != 0 && !base.is_smashed(GATE), "{base:?}");
}

/// Somebody rings, and three more come up the track and get out.
#[test]
fn the_alarm_brings_help_through_the_corn() {
    for turned in [false, true] {
        let mut play = play(turned);
        play.stand(HILL, LOW);
        play.run(0.5);
        // In front of the gate until they shout, and away again.
        play.stand(Vec2::new(-2.0, 24.0), EYE);
        play.until(6.0, |p| p.base().loud);
        play.stand(HILL + Vec2::new(0.0, -14.0), LOW);
        let rang = play.until(40.0, |p| p.base().alarm == Alarm::Ringing);
        let came = play.until(20.0, |p| {
            let all = p.guards();
            all.len() == 10 && all[7..].iter().all(|g| g.0.mood != Mood::Riding)
        });
        for (guard, at) in &play.guards()[7..] {
            let at = on_plan(at.translation);
            assert!(
                at.distance(Vec2::new(-46.0, TRACK)) < 14.0,
                "{guard:?} {at}"
            );
        }
        println!("rang after {rang} s, help after {came} s");
        // They get into the yard.
        play.until(30.0, |p| {
            let all = p.guards();
            let inside = all[7..]
                .iter()
                .filter(|g| YARD.contains(on_plan(g.1.translation)));
            inside.count() >= 2
        });
    }
}

#[test]
fn the_tank_leaves_the_silo_standing() {
    let mut play = play(false);
    play.stand(HILL, LOW);
    play.act(Act::HitTank {
        base: 0,
        tank: 0,
        harm: 200,
    });
    play.run(3.0);
    assert!(play.base().blown[0]);
    let (guard, at) = play.guard(ON_SILO);
    assert!(guard.mood != Mood::Dead);
    assert!((at.translation.y - here().y - LOOKOUT_TALL).abs() < 0.1);
    for stash in 0..3 {
        play.act(Act::OpenStash { base: 0, stash });
    }
    assert_eq!(play.base().opened, [true; 3]);
}
