//! Driving along the endless highway, alone and as two.

use crate::car::Pedals;
use crate::depot::Depot;
use crate::fleet::{Car, DriverInput, MySeat, Seat, SeatRequest};
use crate::ground::{Ground, NextMap};
use crate::guards::Guard;
use crate::land::{SECTION, section_start, split};
use crate::tests::{Turn, Two};
use crate::*;
use bevy::ecs::system::RunSystemOnce;
use bevy::time::TimeUpdateStrategy;
use std::time::Duration;
use tsb_net::{MyView, NetCommand, NetPlugin, Options, Origin, View};

pub(crate) struct Trip(pub(crate) App, #[allow(dead_code)] Turn);

impl Trip {
    /// Player 0 at the wheel of the first car.
    fn new(map: u32) -> Self {
        let mut trip = Self::on_foot(map, 0.0);
        let nearest = |trip: &mut Self| {
            let here = trip.0.world().resource::<MyView>().0.position;
            let world = trip.0.world_mut();
            let mut cars = world.query::<(&Car, &Transform)>();
            let far = |c: &(&Car, &Transform)| c.1.translation.distance(here);
            let nearest = cars.iter(world).min_by(|a, b| far(a).total_cmp(&far(b)));
            nearest.unwrap().0.id
        };
        let car = nearest(&mut trip);
        trip.0.world_mut().write_message(SeatRequest::Take {
            car,
            seat: Seat::Driver,
        });
        trip.run(3);
        assert!(trip.0.world().resource::<MySeat>().drives().is_some());
        trip
    }

    /// Beside the start of the highway.
    pub(crate) fn on_foot(map: u32, busy: f32) -> Self {
        let turn = Turn::wait(false);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        add_headless_basics(&mut app);
        app.add_plugins((NetPlugin(Options::new(None)), SimPlugin))
            .insert_resource(traffic::Traffic(busy))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
                1.0 / STEPS,
            )))
            .insert_resource(NextMap(Some(map)));
        app.finish();
        app.cleanup();
        app.world_mut().write_message(NetCommand::Host);
        let mut trip = Self(app, turn);
        trip.run(3);
        trip.stand(208.0);
        trip.run(60);
        trip
    }

    pub(crate) fn run(&mut self, frames: u32) {
        for _ in 0..frames {
            self.0.update();
        }
    }

    /// Beside the road.
    pub(crate) fn stand(&mut self, along: f64) {
        let world = self.0.world_mut();
        let (land, origin) = (world.resource::<Land>(), world.resource::<Origin>());
        let z = land.lane(along, true) + 9.0;
        let at = land.on_ground(along, z, origin) + Vec3::Y * 1.7;
        world.resource_mut::<MyView>().0.position = at;
    }

    pub(crate) fn along(&self) -> f64 {
        let x = self.0.world().resource::<MyView>().0.position.x;
        self.0.world().resource::<Origin>().along(x)
    }

    /// One frame at the wheel. Gives the car's height above the ground before
    /// it, and its speed.
    fn drive(&mut self, forwards: bool, speed: f32) -> (f32, Vec3) {
        let world = self.0.world_mut();
        let car = world.resource::<MySeat>().drives().expect("at the wheel");
        let at = *world.get::<Transform>(car).unwrap();
        let velocity = world.get::<LinearVelocity>(car).unwrap().0;
        world.resource_mut::<MyView>().0.position = at * Vec3::new(-0.4, 1.0, 0.2);
        let (land, origin) = (world.resource::<Land>(), world.resource::<Origin>());
        let pedals = autopilot::follow_highway(land, origin, &at, velocity, forwards, speed);
        let along = origin.along(at.translation.x);
        let up = at.translation.y - land.height(along, at.translation.z);
        world.resource_mut::<DriverInput>().0 = pedals;
        self.0.update();
        (up, velocity)
    }

    fn count<C: Component>(&mut self) -> usize {
        let world = self.0.world_mut();
        world.query::<&C>().iter(world).count()
    }
}

/// Six kilometres, flat out, and back the way we came.
#[test]
fn a_car_can_drive_on_and_on_and_turn_back() {
    let mut trip = Trip::new(3);
    trip.drive(true, 45.0);
    trip.drive(true, 45.0);
    let (mut frames, mut top, mut rough) = (0, 0.0f32, 0u32);
    let (mut most_cars, mut most_bodies, mut woken) = (0, 0, std::collections::HashSet::new());
    let mut before: Option<(f64, Vec3)> = None;
    let far = 6_500.0;
    while trip.along() < far {
        let along = trip.along();
        let (up, velocity) = trip.drive(true, 45.0);
        frames += 1;
        assert!(frames < 60 * 420, "stuck at {along}");
        // The odd jump over a crest is fine.
        assert!(
            (-0.5..9.0).contains(&up),
            "{up} m above the ground at {along}"
        );
        top = top.max(velocity.length());
        if let Some((old, was)) = before {
            // Also over the moments when the zero moves.
            assert!((along - old).abs() < 1.5, "jumped from {old} to {along}");
            rough += u32::from(velocity.distance(was) > 3.0);
        }
        before = Some((along, velocity));
        if frames % 30 == 0 {
            most_cars = most_cars.max(trip.count::<Car>());
            most_bodies = most_bodies.max(trip.count::<Collider>());
            let world = trip.0.world_mut();
            woken.extend(world.query::<&Depot>().iter(world).map(|d| d.section));
            assert!(world.resource::<MyView>().0.position.x.abs() < 1600.0);
        }
    }
    let average = far as f32 / (frames as f32 / 60.0);
    println!(
        "top speed {top:.0} m/s, average {average:.0}, {rough} hard knocks, bases {woken:?}, \
         at most {most_cars} cars and {most_bodies} solid things"
    );
    assert!(top > 30.0 && average > 18.0);
    assert!(rough < 6, "{rough} hard knocks");
    assert!((2..=4).contains(&woken.len()), "{woken:?}");
    assert!(most_cars < 14 && most_bodies < 900);
    // And back: the same road is there again.
    let turn = trip.along();
    let (mut still, mut back_off) = (0, 0);
    for _ in 0..60 * 60 {
        // Backs off from what stands in the way, as anybody would.
        if back_off > 0 {
            back_off -= 1;
            trip.0.world_mut().resource_mut::<DriverInput>().0 = Pedals {
                brake: 1.0,
                steer: 1.0,
                ..default()
            };
            trip.run(1);
            continue;
        }
        let (_, velocity) = trip.drive(false, 40.0);
        still = if velocity.length() < 1.0 {
            still + 1
        } else {
            0
        };
        if still > 60 {
            (still, back_off) = (0, 90);
        }
        if trip.along() < turn - 900.0 {
            return;
        }
    }
    panic!("did not get back: at {}", trip.along());
}

/// Somewhere that takes months to reach.
#[test]
fn the_road_is_the_same_very_far_away() {
    let mut trip = Trip::new(5);
    let world = trip.0.world_mut();
    world.write_message(SeatRequest::Leave);
    trip.run(3);
    let goal = section_start(150_000) + 300.0;
    trip.stand(goal);
    trip.run(5);
    trip.stand(goal);
    trip.run(5);
    let at = trip.0.world().resource::<MyView>().0.position;
    assert!(at.x.abs() < 1600.0);
    assert!((trip.along() - goal).abs() < 0.01);
    let ready = move |ground: Ground| ground.is_ready(at);
    assert!(trip.0.world_mut().run_system_once(ready).unwrap());
    let hit = move |space: SpatialQuery| {
        let filter = SpatialQueryFilter::from_mask(Layer::Ground);
        space.cast_ray(at, Dir3::NEG_Y, 10.0, true, &filter)
    };
    let hit = trip.0.world_mut().run_system_once(hit).unwrap();
    assert!((hit.unwrap().distance - 1.7).abs() < 0.5);
}

/// What the ground under every wheel is made of may not have holes.
#[test]
fn there_is_ground_everywhere_around_the_player() {
    let mut trip = Trip::new(9);
    trip.0.world_mut().write_message(SeatRequest::Leave);
    for k in [1, 2, 7] {
        for _ in 0..2 {
            trip.stand(section_start(k) + 384.0);
            trip.run(20);
        }
        let at = trip.0.world().resource::<MyView>().0.position;
        let rays = move |space: SpatialQuery, land: Res<Land>, origin: Res<Origin>| {
            let filter = SpatialQueryFilter::from_mask(Layer::Ground);
            let mut worst = 0.0f32;
            for i in -28..28 {
                for j in -28..28 {
                    let from = at + Vec3::new(i as f32 * 3.1, 0.0, j as f32 * 3.1);
                    let from = from.with_y(300.0);
                    let hit = space.cast_ray(from, Dir3::NEG_Y, 400.0, true, &filter);
                    let up = 300.0 - hit.expect("a hole").distance;
                    let spot = land.spot(origin.along(from.x), from.z);
                    if spot.off_road < 0.0 {
                        worst = worst.max((up - spot.height).abs());
                    }
                }
            }
            worst
        };
        let worst = trip.0.world_mut().run_system_once(rays).unwrap();
        // On the road, apart from jumps.
        assert!(worst < 3.0, "{worst} m off in section {k}");
    }
}

impl Two {
    pub(crate) fn beside_road(&mut self, i: usize, along: f64) {
        let world = self.app(i).world_mut();
        let (land, origin) = (world.resource::<Land>(), world.resource::<Origin>());
        let z = land.lane(along, true) + 9.0;
        let position = land.on_ground(along, z, origin) + Vec3::Y * 1.7;
        world.resource_mut::<MyView>().0 = View {
            position,
            ..default()
        };
    }

    fn bases(&mut self, i: usize) -> Vec<(i32, u8, usize)> {
        let world = self.app(i).world_mut();
        let mut out = Vec::new();
        for depot in world
            .query::<&Depot>()
            .iter(world)
            .copied()
            .collect::<Vec<_>>()
        {
            let mut guards = world.query::<&Guard>();
            let own = guards.iter(world).filter(|g| g.base() == depot.slot);
            out.push((depot.section, depot.slot, own.count()));
        }
        out.sort();
        out
    }

    /// Where the host's land and the guest's have the other one's player.
    fn friend(&mut self, i: usize) -> Option<(f64, f32)> {
        let world = self.app(i).world_mut();
        let at = world
            .query::<&tsb_net::Shown>()
            .single(world)
            .ok()?
            .0
            .position;
        Some((world.resource::<Origin>().along(at.x), at.y))
    }
}

/// PLAN.md: "two players who drive apart, and turn back".
#[test]
fn two_players_can_be_at_different_bases() {
    let mut two = Two::on_map(21, 4);
    let world = land::World::new(4);
    let first = world.next_depot(0);
    let other = world.next_depot(first + 9);
    let places = [first, other].map(|k| section_start(k) + f64::from(SECTION) / 2.0);
    for _ in 0..3 {
        for (i, along) in places.into_iter().enumerate() {
            two.beside_road(i, along);
            two.step();
        }
    }
    // Both see both bases, with their own guards.
    two.until(|t| {
        (0..2).all(|i| {
            let bases = t.bases(i);
            bases.len() == 2 && bases.iter().all(|b| b.2 == 6) && bases[1].0 == other
        })
    });
    assert_eq!(two.bases(0), two.bases(1));
    for i in 0..2 {
        assert_eq!(two.app(i).world().resource::<Land>().seed, 4);
    }
    // Each has the other one in the right place, though their zeros differ.
    let origins = [0, 1].map(|i| two.app(i).world().resource::<Origin>().0);
    assert!(origins[1] - origins[0] > 5, "{origins:?}");
    two.until(|t| {
        (0..2).all(|i| {
            let there = t.friend(i);
            there.is_some_and(|f| (f.0 - places[1 - i]).abs() < 0.1)
        })
    });
    // The guards at the other base are drawn at the other base.
    let world = two.app(0).world_mut();
    let along = world.resource::<Origin>().along(0.0);
    let mut guards = world.query::<(&Guard, &Transform)>();
    for (guard, at) in guards.iter(world) {
        let (k, _) = split(along + f64::from(at.translation.x));
        assert!([first, other].contains(&k), "{guard:?} in section {k}");
    }
    // The guest gets in a car there, and the host sees it.
    let origin = *two.app(1).world().resource::<Origin>();
    let there = |c: &Car, at: &Transform| {
        c.look == depot::JEEP && split(origin.along(at.translation.x)).0 == other
    };
    let cars = two.cars(1);
    let car = cars.iter().find(|c| there(&c.0, &c.1));
    let car = car.expect("the jeep of the other base").0.id;
    two.take(1, car, Seat::Driver);
    // Then they come back together: only one base is left.
    two.app(1).world_mut().write_message(SeatRequest::Leave);
    for _ in 0..3 {
        two.beside_road(1, places[0] + 5.0);
        two.step();
    }
    two.until(|t| (0..2).all(|i| t.bases(i).len() == 1 && t.bases(i)[0].0 == first));
    // They see each other where they are, and can share a car.
    let apart = [places[0], places[0] + 5.0];
    two.until(|t| {
        (0..2).all(|i| {
            let there = t.friend(i);
            there.is_some_and(|f| (f.0 - apart[1 - i]).abs() < 0.1)
        })
    });
    let origins = [0, 1].map(|i| two.app(i).world().resource::<Origin>().0);
    assert!((origins[1] - origins[0]).abs() < 2, "{origins:?}");
    let jeep = |t: &mut Two, i: usize| {
        let cars = t.cars(i);
        cars.iter()
            .find(|c| c.0.look == depot::JEEP)
            .map(|c| c.0.id)
    };
    two.until(|t| jeep(t, 0).is_some() && jeep(t, 0) == jeep(t, 1));
    let car = jeep(&mut two, 0).unwrap();
    two.take(0, car, Seat::Driver);
    two.take(1, car, Seat::Gunner);
}
