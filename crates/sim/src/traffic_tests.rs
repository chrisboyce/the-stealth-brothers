//! Strangers on the road, alone and as two.

use crate::autopilot;
use crate::car::Pedals;
use crate::fight::Noise;
use crate::fleet::{Car, DriverInput, Knocks, MySeat, Seat, SeatRequest};
use crate::highway_tests::Trip;
use crate::ride::{self, ride};
use crate::tests::Two;
use crate::traffic::{Civ, Honk, Horn, Traffic};
use crate::*;
use std::collections::HashMap;
use tsb_net::{MyView, Origin};

/// A car as a test sees it.
#[derive(Clone, Copy, Debug)]
struct Seen {
    entity: Entity,
    car: Car,
    at: Vec3,
    /// Metres along the road and off the middle of its own lane.
    along: f64,
    off: f32,
    velocity: Vec3,
    knocks: Knocks,
    held: bool,
}

impl Trip {
    fn seen(&mut self) -> Vec<Seen> {
        let world = self.0.world_mut();
        let origin = *world.resource::<Origin>();
        let land = world.resource::<Land>().clone();
        let mut cars = world.query::<(
            Entity,
            &Car,
            &Transform,
            &LinearVelocity,
            &Knocks,
            Has<RigidBodyDisabled>,
        )>();
        let cars = cars.iter(world);
        cars.map(|(entity, car, at, velocity, knocks, held)| {
            let along = origin.along(at.translation.x);
            let forwards = at.forward().x > 0.0;
            let way = if forwards { 1.0 } else { -1.0 };
            Seen {
                entity,
                car: *car,
                at: at.translation,
                along,
                off: way * (at.translation.z - land.lane(along, forwards)),
                velocity: velocity.0,
                knocks: *knocks,
                held,
            }
        })
        .collect()
    }

    fn strangers(&mut self) -> Vec<Seen> {
        let mut all = self.seen();
        all.retain(|c| c.car.stranger);
        all
    }

    fn one(&mut self, entity: Entity) -> Seen {
        let all = self.seen();
        *all.iter()
            .find(|c| c.entity == entity)
            .expect("still there")
    }

    /// Nobody but one, who comes along the road towards +X.
    fn only(&mut self, look: u8, along: f64) -> Entity {
        self.0.insert_resource(Traffic(0.0));
        for car in self.strangers() {
            self.0.world_mut().despawn(car.entity);
        }
        let world = self.0.world_mut();
        let origin = *world.resource::<Origin>();
        let land = world.resource::<Land>().clone();
        let entity = traffic::put_one(&mut world.commands(), &land, &origin, 99, look, along, true);
        world.flush();
        entity
    }

    fn stand_on_road(&mut self, along: f64) {
        let world = self.0.world_mut();
        let (land, origin) = (world.resource::<Land>(), world.resource::<Origin>());
        let at = land.on_ground(along, land.lane(along, true), origin) + Vec3::Y * 1.7;
        world.resource_mut::<MyView>().0.position = at;
    }

    /// Puts the player's car on the road, with the player at the wheel.
    fn at_the_wheel(&mut self, along: f64, forwards: bool, z: f32) -> Entity {
        let car = self.seen().into_iter().find(|c| !c.car.stranger).unwrap();
        self.0.world_mut().write_message(SeatRequest::Take {
            car: car.car.id,
            seat: Seat::Driver,
        });
        self.run(3);
        let world = self.0.world_mut();
        assert!(world.resource::<MySeat>().drives().is_some());
        let (land, origin) = (world.resource::<Land>(), world.resource::<Origin>());
        let z = land.lane(along, true) + z;
        let at = land.on_ground(along, z, origin) + Vec3::Y * 1.0;
        let way = if forwards { Vec3::X } else { Vec3::NEG_X };
        let turn = Transform::default().looking_to(way, Vec3::Y).rotation;
        world.resource_mut::<MyView>().0.position = at;
        world.entity_mut(car.entity).insert((
            Position(at),
            Rotation(turn),
            LinearVelocity(Vec3::ZERO),
        ));
        car.entity
    }

    /// One frame at the wheel, steering for this far off the lane of whoever
    /// drives towards +X.
    fn wheel(&mut self, forwards: bool, aside: f32, speed: f32) {
        let world = self.0.world_mut();
        let car = world.resource::<MySeat>().drives().expect("at the wheel");
        let at = *world.get::<Transform>(car).unwrap();
        let velocity = world.get::<LinearVelocity>(car).unwrap().0;
        world.resource_mut::<MyView>().0.position = at.translation + Vec3::Y;
        let (land, origin) = (world.resource::<Land>(), world.resource::<Origin>());
        let way = if forwards { 1.0 } else { -1.0 };
        let there =
            origin.along(at.translation.x) + way * (9.0 + f64::from(velocity.length()) / 2.0);
        let goal = Vec3::new(
            origin.local(there),
            at.translation.y,
            land.lane(there, true) + aside,
        );
        let pedals = autopilot::drive_to(&at, velocity, goal, speed);
        world.resource_mut::<DriverInput>().0 = pedals;
        self.run(1);
    }
}

/// Somebody watches the road for a while, in every kind of land.
#[test]
fn traffic_keeps_flowing() {
    let mut looks = std::collections::HashSet::new();
    let (mut passed, mut crashes, mut given_up) = (0, 0, 0);
    for (map, along) in [(7, 1200.0), (7, 5200.0), (7, 9200.0), (3, 13_000.0)] {
        let mut trip = Trip::on_foot(map, 1.0);
        for _ in 0..3 {
            trip.stand(along);
            trip.run(3);
        }
        let mut known: HashMap<Entity, Seen> = HashMap::new();
        for frame in 0..60 * 90 {
            trip.run(1);
            let all = trip.strangers();
            assert!(all.len() < 16, "{} cars", all.len());
            for car in all {
                looks.insert(car.car.look);
                // They come in and drive without jumps, on and off the
                // solid ground.
                if let Some(old) = known.get(&car.entity) {
                    let step = (car.along - old.along).abs() as f32;
                    assert!(step < 1.0, "{step} m at once: {car:?}");
                    let up = (car.at.y - old.at.y).abs();
                    assert!(up < 0.45, "{up} m up at once: {old:?} {car:?}");
                    if (old.along - along).signum() != (car.along - along).signum() {
                        passed += 1;
                    }
                    if old.knocks.count != car.knocks.count {
                        crashes += 1;
                        println!(
                            "{} bumps, {:.1}",
                            ride(car.car.look).name,
                            car.knocks.strength
                        );
                    }
                } else if frame > 10 {
                    assert!((car.along - along).abs() > 400.0, "out of nowhere: {car:?}");
                }
                assert!((-8.0..7.5).contains(&car.off), "off the road: {car:?}");
                known.insert(car.entity, car);
            }
        }
        given_up += trip
            .seen()
            .iter()
            .filter(|c| c.car.look >= ride::PICKUP && !c.car.stranger)
            .count();
    }
    println!("{passed} passed by, {crashes} bumps, {given_up} given up, looks {looks:?}");
    assert!(passed > 30, "only {passed}");
    assert!(crashes < 6 && given_up == 0);
    assert!(looks.len() >= 7, "{looks:?}");
}

#[test]
fn every_vehicle_can_be_driven_along_the_road() {
    let mut trip = Trip::on_foot(7, 0.0);
    for look in ride::PICKUP..ride::LOOKS as u8 {
        trip.stand(330.0);
        trip.run(5);
        let car = trip.only(look, 330.0);
        trip.run(1);
        let (mut top, mut least_up) = (0.0f32, 1.0f32);
        for _ in 0..60 * 25 {
            // Close by, so that it is all on solid ground.
            let along = trip.one(car).along;
            trip.stand(along);
            trip.run(1);
            let now = trip.one(car);
            top = top.max(now.velocity.length());
            let at = trip.0.world().get::<Transform>(car).unwrap();
            least_up = least_up.min(at.up().y);
        }
        let end = trip.one(car);
        let name = ride(look).name;
        println!(
            "{name}: top {top:.1} m/s, at {:.0}, off {:.1}, up {least_up:.2}",
            end.along, end.off
        );
        assert!(!end.held && end.car.stranger);
        assert!(
            end.along > 330.0 + f64::from(ride(look).pace) * 16.0,
            "{name}"
        );
        assert!(top > ride(look).pace * 0.85, "{name}: {top}");
        assert!(least_up > 0.8 && end.off.abs() < 2.5, "{name}: {end:?}");
    }
}

#[test]
fn they_stop_for_somebody_on_foot_who_can_borrow_the_car() {
    let mut trip = Trip::on_foot(7, 1.0);
    let car = trip.only(ride::PICKUP, 330.0);
    trip.stand_on_road(450.0);
    let mut horns = 0;
    for _ in 0..60 * 14 {
        trip.run(1);
        horns += trip
            .0
            .world()
            .resource::<Messages<Horn>>()
            .iter_current_update_messages()
            .count();
    }
    let there = trip.one(car);
    let gap = 450.0 - there.along;
    assert!((3.0..12.0).contains(&gap), "stopped {gap} m away");
    assert!(there.velocity.length() < 0.3);
    assert!(horns > 0, "without a word");
    let id = there.car.id;
    // Riding along is fine with them.
    let take = |trip: &mut Trip, seat| {
        trip.0
            .world_mut()
            .write_message(SeatRequest::Take { car: id, seat });
        trip.run(4);
    };
    take(&mut trip, Seat::Gunner);
    let now = trip.one(car).car;
    assert_eq!((now.gunner, now.stranger), (Some(0), true));
    trip.run(60 * 6);
    assert!(trip.one(car).velocity.length() > 8.0, "drives on");
    // And then we take over.
    take(&mut trip, Seat::Driver);
    let now = trip.one(car).car;
    assert_eq!((now.driver, now.stranger), (Some(0), false));
    trip.run(1);
    assert!(trip.0.world().get::<Civ>(car).is_none());
    let before = trip.one(car).velocity.length();
    for _ in 0..240 {
        trip.wheel(true, 0.0, 28.0);
    }
    let after = trip.one(car).velocity.length();
    assert!(after > before.max(18.0), "{before} to {after} m/s");
}

#[test]
fn nobody_gets_into_a_car_that_drives_by() {
    let mut trip = Trip::on_foot(7, 1.0);
    let car = trip.only(ride::SEDAN, 330.0);
    trip.run(60);
    assert!(trip.one(car).velocity.length() > 10.0);
    trip.0.world_mut().write_message(SeatRequest::Take {
        car: 99,
        seat: Seat::Driver,
    });
    trip.run(4);
    let now = trip.one(car).car;
    assert_eq!((now.driver, now.stranger), (None, true));
}

#[test]
fn they_swerve_for_somebody_on_the_wrong_side() {
    for look in [ride::SEDAN, ride::LOGGER, ride::TRACTOR] {
        let mut trip = Trip::on_foot(7, 1.0);
        let car = trip.only(look, 330.0);
        // Straight at them, in their lane.
        let mine = trip.at_the_wheel(620.0, false, 0.0);
        let mut most = 0.0f32;
        for _ in 0..60 * 14 {
            trip.wheel(false, 0.0, 24.0);
            let (them, me) = (trip.one(car), trip.one(mine));
            if them.along < me.along {
                most = most.max(them.off);
            }
            assert_eq!(them.knocks.count, 0, "hit: {them:?}");
        }
        assert!(trip.one(mine).along < trip.one(car).along);
        println!("{} went {most:.1} m aside", ride(look).name);
        assert!(most > 2.5, "only {most} m aside");
        // And back to where they belong.
        for _ in 0..60 * 6 {
            trip.wheel(false, 0.0, 0.0);
        }
        assert!(trip.one(car).off.abs() < 2.0);
    }
}

#[test]
fn they_let_a_horn_by() {
    let mut trip = Trip::on_foot(7, 1.0);
    let car = trip.only(ride::TRACTOR, 330.0);
    let mine = trip.at_the_wheel(290.0, true, 0.0);
    for i in 0..60 * 8 {
        trip.wheel(true, 0.0, 22.0);
        if i % 60 == 30 {
            trip.0.world_mut().write_message(Honk);
        }
    }
    let (them, me) = (trip.one(car), trip.one(mine));
    assert!(me.along > them.along + 20.0, "{me:?} {them:?}");
    assert_eq!(them.knocks.count, 0);
}

#[test]
fn they_overtake_whoever_is_slow() {
    let mut trip = Trip::on_foot(7, 1.0);
    let slow = trip.only(ride::TRACTOR, 330.0);
    let world = trip.0.world_mut();
    let origin = *world.resource::<Origin>();
    let land = world.resource::<Land>().clone();
    let quick = traffic::put_one(
        &mut world.commands(),
        &land,
        &origin,
        98,
        ride::RACER,
        290.0,
        true,
    );
    world.flush();
    trip.run(1);
    for _ in 0..60 * 25 {
        let along = trip.one(slow).along;
        trip.stand(along);
        trip.run(1);
    }
    let (slow, quick) = (trip.one(slow), trip.one(quick));
    assert!(quick.along > slow.along + 20.0, "{quick:?} {slow:?}");
    assert_eq!((slow.knocks.count, quick.knocks.count), (0, 0));
    assert!(quick.off.abs() < 2.0);
}

#[test]
fn shots_and_crashes_frighten_them() {
    let mut trip = Trip::on_foot(7, 1.0);
    let car = trip.only(ride::CAMPER, 330.0);
    let bang = |trip: &mut Trip, mood: f32| {
        trip.0
            .world_mut()
            .get_mut::<Civ>(car)
            .unwrap()
            .set_mood(mood);
        let at = trip.one(car).at;
        trip.0.world_mut().write_message(Noise { at, reach: 60.0 });
    };
    trip.run(120);
    // One who stops at the side of the road,
    bang(&mut trip, 0.2);
    trip.run(60 * 4);
    let there = trip.one(car);
    assert!(
        there.velocity.length() < 0.5 && there.off > 3.0,
        "{there:?}"
    );
    // calms down again,
    trip.run(60 * 12);
    assert!(trip.one(car).velocity.length() > 10.0);
    // and one who gets away from here.
    bang(&mut trip, 0.9);
    trip.run(60 * 4);
    let speed = trip.one(car).velocity.length();
    assert!(speed > ride(ride::CAMPER).pace * 1.15, "{speed}");
}

/// Flat out through everything, with the horn, as in the pictures.
#[test]
fn a_fast_drive_through_traffic() {
    let mut trip = Trip::on_foot(7, 1.0);
    let mine = trip.at_the_wheel(260.0, true, 0.0);
    let mut most = 0;
    let mut close = std::collections::HashSet::new();
    for i in 0..60 * 150 {
        let world = trip.0.world_mut();
        let car = world.resource::<MySeat>().drives().expect("at the wheel");
        let at = *world.get::<Transform>(car).unwrap();
        let velocity = world.get::<LinearVelocity>(car).unwrap().0;
        world.resource_mut::<MyView>().0.position = at.translation + Vec3::Y;
        let (land, origin) = (world.resource::<Land>(), world.resource::<Origin>());
        let pedals = autopilot::follow_highway(land, origin, &at, velocity, true, 45.0);
        world.resource_mut::<DriverInput>().0 = Pedals { ..pedals };
        if i % 45 == 0 {
            world.write_message(Honk);
        }
        trip.run(1);
        let all = trip.strangers();
        most = most.max(all.len());
        let me = trip.one(mine).at;
        close.extend(
            all.iter()
                .filter(|c| c.at.distance(me) < 40.0)
                .map(|c| c.entity),
        );
    }
    let me = trip.one(mine);
    println!(
        "{:.0} m, at most {most} strangers, {} close by, {} bumps",
        me.along - 260.0,
        close.len(),
        me.knocks.count
    );
    assert!(me.along > 2600.0, "{me:?}");
    assert!(close.len() > 12, "only {} close by", close.len());
    assert!(most < 14);
}

impl Two {
    fn stranger(&mut self, i: usize) -> Option<(Car, Transform, Vec3)> {
        self.cars(i).into_iter().find(|c| c.0.id == 99)
    }
}

/// The guest sees what the host drives, smoothly, and can borrow it.
#[test]
fn both_players_see_the_same_traffic() {
    let mut two = Two::on_map(31, 7);
    for _ in 0..3 {
        two.beside_road(0, 400.0);
        two.beside_road(1, 410.0);
        two.step();
    }
    let world = two.app(0).world_mut();
    let origin = *world.resource::<Origin>();
    let land = world.resource::<Land>().clone();
    traffic::put_one(
        &mut world.commands(),
        &land,
        &origin,
        99,
        ride::BUS,
        60.0,
        true,
    );
    world.flush();
    two.until(|t| t.stranger(1).is_some());
    for _ in 0..60 {
        two.step();
    }
    // On its way past the two of them, from beyond the solid ground.
    let (mut last, mut jumps, mut worst): (Option<Vec3>, u32, f32) = (None, 0, 0.0);
    for _ in 0..60 * 14 {
        two.step();
        let (_, at, velocity) = two.stranger(1).expect("still there");
        if let Some(last) = last {
            let step = at.translation.distance(last) * 60.0;
            let off = (step - velocity.length()).abs();
            worst = worst.max(off);
            jumps += u32::from(off > 5.0);
        }
        last = Some(at.translation);
        let (host, guest) = (two.stranger(0).unwrap().1, at);
        // A moment in the past.
        let behind = host.translation.distance(guest.translation);
        assert!(behind < 16.0, "{behind} m behind");
    }
    println!("{jumps} jumps, at worst {worst:.1} m/s off");
    assert!(jumps < 12, "{jumps} jumps");
    // The guest stands in the way, and gets in.
    let along = {
        let at = two.stranger(0).unwrap().1.translation;
        two.app(0).world().resource::<Origin>().along(at.x)
    };
    let on_road = |t: &mut Two| {
        let world = t.app(1).world_mut();
        let (land, origin) = (world.resource::<Land>(), world.resource::<Origin>());
        let there = along + 80.0;
        let at = land.on_ground(there, land.lane(there, true), origin) + Vec3::Y * 1.7;
        world.resource_mut::<MyView>().0.position = at;
    };
    on_road(&mut two);
    two.until(|t| t.stranger(0).unwrap().2.length() < 0.5);
    two.take(1, 99, Seat::Driver);
    two.until(|t| (0..2).all(|i| !t.stranger(i).unwrap().0.stranger));
    two.app(1).world_mut().resource_mut::<DriverInput>().0 = Pedals {
        gas: 1.0,
        ..default()
    };
    two.until(|t| (0..2).all(|i| t.stranger(i).unwrap().2.length() > 5.0));
}
