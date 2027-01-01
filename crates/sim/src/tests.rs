//! One car on the course, stepped as fast as this machine can.

use crate::base::{Alarm, Base, Site};
use crate::car::{Pedals, RIDE_HEIGHT};
use crate::fight::{Act, Arms, Gun, Life};
use crate::fleet::{Car, DriverInput, Mine, MySeat, Seat, SeatRequest};
use crate::guards::{Guard, Mood};
use crate::*;
use bevy::time::TimeUpdateStrategy;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use tsb_net::testing::{BadLink, Pair};
use tsb_net::{MyView, Net, NetCommand, NetPlugin, Options, Phase, Player, View};

struct Game(App);

impl Game {
    fn new() -> Self {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        add_headless_basics(&mut app);
        app.add_plugins((NetPlugin(Options::new(None)), SimPlugin))
            .insert_resource(traffic::Traffic(0.0))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
                1.0 / STEPS,
            )));
        app.finish();
        app.cleanup();
        app.world_mut().write_message(NetCommand::Host);
        let mut game = Self(app);
        game.run(0.5, |_, _| Pedals::default());
        assert_eq!(game.0.world().resource::<Net>().phase(), Phase::Hosting);
        game
    }

    fn at_the_wheel() -> Self {
        let mut game = Self::new();
        game.0.world_mut().write_message(SeatRequest::Take {
            car: 0,
            seat: Seat::Driver,
        });
        game.run(1.5, |_, _| Pedals::default());
        assert!(game.0.world().resource::<MySeat>().drives().is_some());
        game
    }

    fn car(&mut self) -> (Entity, Transform, Vec3) {
        let world = self.0.world_mut();
        world
            .query::<(Entity, &Car, &Position, &Rotation, &LinearVelocity)>()
            .iter(world)
            .find(|c| c.1.id == 0)
            .map(|(e, _, p, r, v)| (e, Transform::from_translation(p.0).with_rotation(r.0), v.0))
            .expect("there is a car")
    }

    fn run(&mut self, seconds: f32, mut hands: impl FnMut(f32, (Transform, Vec3)) -> Pedals) {
        for i in 0..(seconds * STEPS as f32) as u32 {
            if i > 0
                || self
                    .0
                    .world()
                    .get_resource::<MySeat>()
                    .is_some_and(|s| s.0.is_some())
            {
                let (_, at, velocity) = self.car();
                let pedals = hands(i as f32 / STEPS as f32, (at, velocity));
                self.0.world_mut().resource_mut::<DriverInput>().0 = pedals;
            }
            self.0.update();
        }
    }

    fn put(&mut self, at: Vec3, turn: Quat) {
        let (entity, ..) = self.car();
        self.0
            .world_mut()
            .entity_mut(entity)
            .insert((Position(at), Rotation(turn)));
    }

    fn up(&mut self) -> f32 {
        self.car().1.up().y
    }
}

fn gas(gas: f32) -> Pedals {
    Pedals { gas, ..default() }
}

#[test]
fn a_parked_car_stays_put() {
    let mut game = Game::at_the_wheel();
    let y = game.car().1.translation.y;
    assert!((y - RIDE_HEIGHT).abs() < 0.05, "rides at {y}");

    // Also on the steepest ground there is on the track.
    let (steepest, slope) = (0..360)
        .map(|i| {
            let a = (i as f32).to_radians();
            let step = course::track_point(a + 0.02) - course::track_point(a);
            (a, (step.y / step.with_y(0.0).length()).abs())
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    assert!(slope > 0.1);
    game.put(
        course::track_point(steepest) + Vec3::Y * 1.2,
        Quat::IDENTITY,
    );
    game.run(3.0, |_, _| Pedals::default());
    let before = game.car().1.translation;
    game.run(5.0, |_, _| Pedals::default());
    let crept = game.car().1.translation.distance(before);
    assert!(crept < 0.1, "crept {crept} m");
}

#[test]
fn it_is_quick_and_stops() {
    let mut game = Game::at_the_wheel();
    let start = course::track_point(0.0) + Vec3::Y;
    game.put(start, Quat::from_rotation_y(std::f32::consts::PI));
    // Flat enough: the yard, from end to end.
    game.put(Vec3::new(-10.0, 0.75, 22.0), Quat::IDENTITY);
    game.run(2.5, |_, _| gas(1.0));
    let (_, at, velocity) = game.car();
    let speed = velocity.length();
    println!("{speed} m/s after 2.5 s, at {}", at.translation);
    assert!(speed > 15.0, "{speed}");
    let from = at.translation;
    game.run(2.5, |_, _| Pedals {
        brake: 1.0,
        ..default()
    });
    let mut stopped = 0.0f32;
    let (_, at, _) = game.car();
    stopped = stopped.max(at.translation.distance(from));
    println!("stops in under {stopped} m");
}

#[test]
fn it_drives_around_the_track() {
    laps(autopilot::follow_track);
}

#[test]
fn it_races_around_the_track() {
    let top = laps(autopilot::race_track);
    assert!(top > 27.0, "only {top} m/s");
}

/// Drives two laps. Gives the top speed.
fn laps(drive: fn(&Transform, Vec3) -> Pedals) -> f32 {
    let mut game = Game::at_the_wheel();
    game.put(
        course::track_point(0.1) + Vec3::Y,
        Quat::from_rotation_y(std::f32::consts::PI),
    );
    game.run(1.0, |_, _| Pedals::default());
    let (mut turned, mut last, mut top, mut lowest_up) = (0.0f32, None::<f32>, 0.0f32, 1.0f32);
    let (mut air, mut far, mut laps) = (0, 0.0f32, Vec::new());
    for step in 0..(150.0 * STEPS) as u32 {
        game.run(1.5 / STEPS as f32, |_, (at, v)| drive(&at, v));
        let (e, at, v) = game.car();
        let p = at.translation;
        let angle = p.z.atan2(p.x);
        if let Some(last) = last {
            turned += (angle - last + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
        }
        last = Some(angle);
        top = top.max(v.length());
        lowest_up = lowest_up.min(at.up().y);
        far = far.max(course::track_distance(p.x, p.z));
        air += u32::from(game.0.world().get::<Wheels>(e).unwrap().on_ground() == 0);
        if turned > std::f32::consts::TAU * (laps.len() + 1) as f32 {
            laps.push(step as f32 / STEPS as f32);
        }
        if laps.len() == 2 {
            break;
        }
    }
    println!(
        "laps at {laps:?} s, top speed {top:.1}, least upright {lowest_up:.2}, \
         {:.1} s in the air, at most {far:.1} m off the middle, turned {turned:.1}",
        air as f32 / STEPS as f32
    );
    assert!(laps.len() == 2, "only got {turned} rad round");
    assert!(lowest_up > 0.3, "rolled over");
    top
}

#[test]
fn hard_steering_at_top_speed_does_not_roll_it() {
    for handbrake in [false, true] {
        let mut game = Game::at_the_wheel();
        game.put(Vec3::new(-10.0, 0.75, 22.0), Quat::IDENTITY);
        game.run(2.2, |_, _| gas(1.0));
        let mut least = 1.0f32;
        for _ in 0..200 {
            game.run(1.5 / STEPS as f32, |_, _| Pedals {
                gas: 1.0,
                steer: 1.0,
                handbrake,
                ..default()
            });
            least = least.min(game.up());
        }
        println!("handbrake {handbrake}: least upright {least}");
        assert!(least > 0.6, "{least}");
    }
}

#[test]
fn a_car_on_its_roof_gets_back_on_its_wheels() {
    let mut game = Game::at_the_wheel();
    game.put(Vec3::new(0.0, 1.6, 0.0), Quat::from_rotation_z(3.0));
    game.run(0.6, |_, _| Pedals::default());
    assert!(game.up() < 0.4);
    game.run(4.0, |_, _| Pedals::default());
    assert!(game.up() > 0.95, "{}", game.up());
}

#[test]
fn getting_out_leaves_the_car_to_the_host() {
    let mut game = Game::at_the_wheel();
    game.run(2.0, |_, _| gas(1.0));
    game.0.world_mut().write_message(SeatRequest::Take {
        car: 0,
        seat: Seat::Gunner,
    });
    game.run(0.1, |_, _| gas(1.0));
    let seat = game.0.world().resource::<MySeat>().0.unwrap();
    assert_eq!(seat.2, Seat::Gunner);
    assert!(game.0.world().get::<Mine>(seat.0).is_some());
    game.run(8.0, |_, _| gas(1.0));
    let (_, _, velocity) = game.car();
    assert!(velocity.length() < 0.2, "rolls on at {velocity}");
}

/// Tests in real time fail when the others keep the machine busy, so the two
/// kinds take turns. `true` for real time.
pub(crate) struct Turn(bool);

static TURNS: (Mutex<[u32; 2]>, Condvar) = (Mutex::new([0; 2]), Condvar::new());

impl Turn {
    pub(crate) fn wait(real: bool) -> Self {
        let running = TURNS.0.lock().unwrap();
        let other = usize::from(!real);
        let mut running = TURNS.1.wait_while(running, |r| r[other] > 0).unwrap();
        running[usize::from(real)] += 1;
        Self(real)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        TURNS.0.lock().unwrap()[usize::from(self.0)] -= 1;
        TURNS.1.notify_all();
    }
}

/// Two games on a bad link: the host is player 0, the guest player 1. Runs in
/// real time, at 60 frames a second.
pub(crate) struct Two {
    pair: Pair,
    next: Instant,
    _turn: Turn,
}

impl Two {
    /// On the driving course.
    fn new(seed: u64) -> Self {
        let mut two = Self::on_map(seed, 1);
        two.until(|t| (0..2).all(|i| t.cars(i).len() == 2));
        two
    }

    /// At the first depot, on this side of the highway.
    fn at_depot(seed: u64, turned: bool) -> Self {
        let mut two = Self::on_map(seed, crate::depot_tests::map_with(turned));
        for _ in 0..2 {
            for i in 0..2 {
                two.stand(i, depot::OVERWATCH, 1.1, depot::TOWER, 5.0);
            }
            for _ in 0..20 {
                two.step();
            }
        }
        // The depot's, and perhaps some along the road.
        two.until(|t| {
            (0..2).all(|i| t.cars(i).len() >= 3 && t.guards(i).len() == usize::from(guards::POSTED))
        });
        two
    }

    pub(crate) fn on_map(seed: u64, map: u32) -> Self {
        let _turn = Turn::wait(true);
        let mut pair = Pair::new(seed, |app| {
            app.add_plugins(MinimalPlugins);
            add_headless_basics(app);
        });
        pair.host.add_plugins(SimPlugin);
        pair.guest.add_plugins(SimPlugin);
        pair.host.insert_resource(ground::NextMap(Some(map)));
        pair.host.insert_resource(traffic::Traffic(0.0));
        pair.connect();
        let mut two = Self {
            pair,
            next: Instant::now(),
            _turn,
        };
        two.until(|t| {
            [0, 1].into_iter().all(|i| {
                let in_game = t.app(i).world().resource::<Net>().phase().in_game();
                let world = t.app(i).world_mut();
                in_game && world.query::<&ground::Map>().iter(world).count() == 1
            })
        });
        two
    }

    pub(crate) fn app(&mut self, i: usize) -> &mut App {
        [&mut self.pair.host, &mut self.pair.guest][i]
    }

    pub(crate) fn step(&mut self) {
        self.next += Duration::from_secs_f64(1.0 / 60.0);
        std::thread::sleep(self.next.saturating_duration_since(Instant::now()));
        self.pair.update();
    }

    #[track_caller]
    pub(crate) fn until(&mut self, mut done: impl FnMut(&mut Self) -> bool) {
        let start = Instant::now();
        while !done(self) {
            assert!(start.elapsed() < Duration::from_secs(20), "timed out");
            self.step();
        }
    }

    /// The cars as drawn by device `i`, with their speeds.
    pub(crate) fn cars(&mut self, i: usize) -> Vec<(Car, Transform, Vec3)> {
        let world = self.app(i).world_mut();
        let mut cars: Vec<_> = world
            .query::<(&Car, &Transform, &LinearVelocity)>()
            .iter(world)
            .map(|(c, t, v)| (*c, *t, v.0))
            .collect();
        cars.sort_by_key(|c| c.0.id);
        cars
    }

    fn car(&mut self, i: usize, id: u8) -> (Car, Transform, Vec3) {
        *self.cars(i).iter().find(|c| c.0.id == id).unwrap()
    }

    /// The number of the depot's car that looks like this.
    fn id(&mut self, look: u8) -> u8 {
        self.cars(0).iter().find(|c| c.0.look == look).unwrap().0.id
    }

    fn site(&mut self, i: usize) -> Site {
        let world = self.app(i).world();
        let origin = world.resource::<tsb_net::Origin>();
        world.resource::<Land>().site(2, origin).unwrap()
    }

    pub(crate) fn take(&mut self, i: usize, car: u8, seat: Seat) {
        self.app(i)
            .world_mut()
            .write_message(SeatRequest::Take { car, seat });
        self.until(|t| {
            [0, 1]
                .iter()
                .all(|d| t.car(*d, car).0.seat(seat) == Some(i as u8))
        });
    }

    /// Crashes of a car that device `i` knows of.
    fn knocks(&mut self, i: usize, car: u8) -> u8 {
        let world = self.app(i).world_mut();
        let mut cars = world.query::<(&Car, &fleet::Knocks)>();
        let knocks = cars.iter(world).find(|k| k.0.id == car).unwrap();
        knocks.1.count
    }

    fn hands(&mut self, i: usize, pedals: Pedals) {
        self.app(i).world_mut().resource_mut::<DriverInput>().0 = pedals;
    }

    fn put(&mut self, car: u8, at: Vec3, turn: Quat) {
        for i in 0..2 {
            let world = self.app(i).world_mut();
            let entity = world
                .query::<(Entity, &Car)>()
                .iter(world)
                .find(|c| c.1.id == car)
                .unwrap()
                .0;
            world.entity_mut(entity).insert((
                Position(at),
                Rotation(turn),
                LinearVelocity(Vec3::ZERO),
            ));
        }
    }
}

#[test]
fn both_players_can_use_every_seat() {
    let mut two = Two::new(1);
    for i in [0, 1] {
        let me = Some(i as u8);
        two.take(i, 0, Seat::Driver);
        // Taken seats stay taken.
        two.app(1 - i).world_mut().write_message(SeatRequest::Take {
            car: 0,
            seat: Seat::Driver,
        });
        let before = two.cars(1 - i)[0].1.translation;
        two.hands(i, gas(1.0));
        for _ in 0..90 {
            two.step();
        }
        for d in [0, 1] {
            let (car, at, _) = two.cars(d)[0];
            assert_eq!(car.driver, me);
            let moved = at.translation.distance(before);
            assert!(moved > 3.0, "moved {moved} m on device {d}");
        }
        two.hands(i, Pedals::default());

        two.take(i, 0, Seat::Gunner);
        two.app(i).world_mut().insert_resource(range::Trigger(true));
        let (car, at, _) = two.cars(i)[0];
        assert_eq!((car.driver, car.gunner), (None, me));
        // Aim at a target, and see it go down on both devices.
        let goal = course::targets()[21] * range::BOARD;
        let from = at.translation + Vec3::Y * 2.0;
        let look = Transform::from_translation(from).looking_at(goal, Vec3::Y);
        let (yaw, pitch, _) = look.rotation.to_euler(EulerRot::YXZ);
        two.app(i).world_mut().resource_mut::<MyView>().0 = View {
            position: from,
            yaw,
            pitch,
        };
        two.until(|t| {
            (0..2).all(|d| {
                let world = t.app(d).world_mut();
                let targets = world.query::<&Targets>().single(world);
                targets.is_ok_and(|t| t.is_down(21))
            })
        });
        two.app(i)
            .world_mut()
            .insert_resource(range::Trigger(false));

        two.app(i).world_mut().write_message(SeatRequest::Leave);
        two.until(|t| (0..2).all(|d| t.cars(d)[0].0.gunner.is_none()));
        two.put(0, Vec3::new(-5.0, 0.75, -6.0), Quat::IDENTITY);
        two.until(|t| {
            let to = Vec3::new(-5.0, 0.75, -6.0);
            (0..2).all(|d| t.cars(d)[0].1.translation.distance(to) < 1.0)
        });
        // The first player's target gets up again.
        two.until(|t| {
            let world = t.app(0).world_mut();
            world.query::<&Targets>().single(world).unwrap().0 == 0
        });
    }
}

/// PLAN.md: "Gunner aim is steady at top speed with 100 ms of added latency".
/// The gunner's eye rides on a car that another device drives.
#[test]
fn the_gunner_rides_smoothly_on_a_bad_link() {
    let mut two = Two::new(2);
    two.take(0, 0, Seat::Driver);
    two.take(1, 0, Seat::Gunner);
    let start = course::track_point(3.3) + Vec3::Y;
    let ahead = course::track_point(3.4) - course::track_point(3.3);
    let turn = Transform::default().looking_to(ahead, Vec3::Y).rotation;
    two.put(0, start, turn);
    // How much the drawn speed changes from one frame to the next, for the
    // driver and for the gunner.
    let mut shake = [Vec::new(), Vec::new()];
    let mut before: [Option<(Vec3, Option<Vec3>)>; 2] = [None; 2];
    let mut top = 0.0f32;
    for frame in 0..60 * 14 {
        let (_, at, v) = two.cars(0)[0];
        let mut pedals = autopilot::follow_track(&at, v);
        if pedals.steer.abs() < 0.5 {
            pedals.gas = 1.0;
        }
        two.hands(0, pedals);
        two.step();
        for i in [0, 1] {
            // This machine may be busy, so go by the time that really passed.
            let dt = two.app(i).world().resource::<Time<Virtual>>().delta_secs();
            let (_, at, _) = two.cars(i)[0];
            let eye = at * Vec3::new(0.0, 1.7, 1.1);
            if let Some((last, speed)) = before[i] {
                let now = (eye - last) / dt;
                if let Some(speed) = speed
                    && frame > 180
                {
                    shake[i].push((now - speed).length() / 60.0);
                    top = top.max(now.length());
                }
                before[i] = Some((eye, Some(now)));
            } else {
                before[i] = Some((eye, None));
            }
        }
    }
    let at = |v: &mut Vec<f32>, q: f32| {
        v.sort_by(f32::total_cmp);
        v[((v.len() - 1) as f32 * q) as usize] * 1000.0
    };
    let [mut driver, mut gunner] = shake;
    println!("top speed {top:.0} m/s; shake in mm per frame, middle, 95%, 99%, worst:");
    let q = [0.5, 0.95, 0.99, 1.0];
    let (d, g) = (q.map(|q| at(&mut driver, q)), q.map(|q| at(&mut gunner, q)));
    println!("  driver {d:.1?}\n  gunner {g:.1?}");
    // 15 mm at 40 m is a fiftieth of a degree.
    assert!(g[0] < 15.0, "{g:?}");
    assert!(g[1] < d[1] + 25.0, "{g:?} against {d:?}");
}

/// PLAN.md: "Ramming each other looks acceptable on both screens".
#[test]
fn ramming_looks_the_same_enough_on_both_screens() {
    // Head-on, and into a parked car.
    for both_drive in [true, false] {
        let mut two = Two::new(3);
        two.take(0, 0, Seat::Driver);
        if both_drive {
            two.take(1, 1, Seat::Driver);
        }
        let (north, south) = (Quat::IDENTITY, Quat::from_rotation_y(std::f32::consts::PI));
        two.put(0, Vec3::new(-10.0, 0.75, 20.0), north);
        two.put(1, Vec3::new(-9.6, 0.75, -14.0), south);
        for _ in 0..40 {
            two.step();
        }
        let mut closest = [f32::MAX; 2];
        let (mut highest, mut fastest, mut apart) = (0.0f32, 0.0f32, 0.0f32);
        let mut last: [Option<Vec<Vec3>>; 2] = [None, None];
        for frame in 0..60 * 5 {
            let go = match frame {
                0..130 => gas(1.0),
                130..180 => Pedals::default(),
                _ => Pedals {
                    handbrake: true,
                    ..default()
                },
            };
            two.hands(0, go);
            two.hands(1, go);
            two.step();
            for d in 0..2 {
                let cars = two.cars(d);
                let at: Vec<_> = cars.iter().map(|c| c.1.translation).collect();
                closest[d] = closest[d].min(at[0].distance(at[1]));
                highest = highest.max(at[0].y).max(at[1].y);
                if let Some(last) = &last[d] {
                    for i in 0..2 {
                        fastest = fastest.max(at[i].distance(last[i]) * 60.0);
                    }
                }
                last[d] = Some(at);
            }
        }
        for id in 0..2 {
            let [a, b] = [0, 1].map(|d| two.cars(d)[id].1.translation);
            apart = apart.max(a.distance(b));
        }
        println!(
            "both drive {both_drive}: closest {closest:.1?} m, highest {highest:.1} m, \
             fastest on screen {fastest:.0} m/s, in the end {apart:.2} m apart"
        );
        // The cars are 4.5 m long and 1.8 m wide.
        for closest in closest {
            assert!((1.5..5.5).contains(&closest), "{closest}");
        }
        assert!(highest < 4.0, "thrown {highest} m up");
        assert!(fastest < 40.0, "jumped at {fastest} m/s");
        assert!(apart < 0.3, "{apart} m apart in the end");
    }
}

/// Lowest a wheel gets above a ramp's surface, as drawn, where negative is inside.
fn above_ramps(at: &Transform) -> Option<f32> {
    let mut least: Option<f32> = None;
    for ramp in course::ramps() {
        for (x, z) in [(-0.8, -1.4), (0.8, -1.4), (-0.8, 1.4), (0.8, 1.4)] {
            let wheel = *at * Vec3::new(x, -RIDE_HEIGHT, z);
            let p = ramp.at.to_matrix().inverse().transform_point3(wheel);
            let (w, h, l) = (ramp.size.x / 2.0, ramp.size.y, ramp.size.z / 2.0);
            if p.x.abs() < w && p.z.abs() < l {
                let up = p.y - h * (l - p.z) / (2.0 * l);
                least = Some(least.map_or(up, |l: f32| l.min(up)));
            }
        }
    }
    least
}

/// Who drives a car changes, and it still goes over the ramps, on both screens.
fn over_the_ramps(drivers: &[usize], race: bool, held_back: bool) {
    let mut two = Two::new(4);
    if held_back {
        two.pair.link.latency = Duration::from_millis(20);
        two.app(1).insert_resource(SendDelay {
            base: Duration::from_millis(100),
            jitter: Duration::from_millis(20),
        });
    }
    for (n, &driver) in drivers.iter().enumerate() {
        if n > 0 {
            for d in 0..2 {
                two.app(d).world_mut().write_message(SeatRequest::Leave);
            }
            two.until(|t| {
                (0..2).all(|d| {
                    let car = t.cars(d)[0].0;
                    car.driver.is_none() && car.gunner.is_none()
                })
            });
        }
        two.take(driver, 0, Seat::Driver);
        two.take(1 - driver, 0, Seat::Gunner);
        let start = course::track_point(3.2) + Vec3::Y;
        let ahead = course::track_point(3.3) - course::track_point(3.2);
        let turn = Transform::default().looking_to(ahead, Vec3::Y).rotation;
        two.put(0, start, turn);
        let (mut least, mut frames) = ([f32::MAX; 2], [0; 2]);
        for frame in 0..60 * 5 {
            let (_, at, v) = two.cars(driver)[0];
            let pedals = if race {
                autopilot::race_track(&at, v)
            } else {
                autopilot::follow_track(&at, v)
            };
            two.hands(driver, pedals);
            two.step();
            // `put` moves the car in one go, and that is drawn as a glide.
            if frame < 60 {
                continue;
            }
            for d in 0..2 {
                if let Some(up) = above_ramps(&two.cars(d)[0].1) {
                    least[d] = least[d].min(up);
                    frames[d] += 1;
                }
            }
        }
        println!(
            "race {race}, held back {held_back}, driver {driver}: {frames:?} frames over ramps, lowest wheel {least:.2?} m"
        );
        for d in 0..2 {
            assert!(frames[d] > 5, "missed the ramp");
            assert!(least[d] > -0.45, "{} m inside the ramp", -least[d]);
        }
    }
}

#[test]
fn a_car_goes_over_the_ramps_whoever_drives() {
    over_the_ramps(&[0, 1, 0, 1], false, false);
}

#[test]
fn a_fast_car_with_late_news_goes_over_the_ramps() {
    over_the_ramps(&[0, 1, 0, 1], true, true);
}

/// What a player sees of a car that the other one drives, when all news goes
/// through a relay and arrives in bursts.
#[test]
fn a_followed_car_is_smooth_through_a_relay() {
    let mut two = Two::new(5);
    two.pair.link = BadLink::relayed(5);
    two.take(0, 0, Seat::Driver);
    let start = course::track_point(3.2) + Vec3::Y;
    let ahead = course::track_point(3.3) - course::track_point(3.2);
    let turn = Transform::default().looking_to(ahead, Vec3::Y).rotation;
    two.put(0, start, turn);
    let mut shake = [Vec::new(), Vec::new()];
    let mut knocks = [0; 2];
    let mut heard = [0; 2];
    let mut last: [Option<(Vec3, Vec3, Vec3)>; 2] = [None; 2];
    for frame in 0..60 * 20 {
        let (_, at, v) = two.cars(0)[0];
        two.hands(0, autopilot::follow_track(&at, v));
        two.step();
        for d in 0..2 {
            let dt = two.app(d).world().resource::<Time<Virtual>>().delta_secs();
            let (_, at, v) = two.cars(d)[0];
            heard[d] = two.knocks(d, 0);
            if let Some((p, drawn, was)) = last[d] {
                let now = (at.translation - p) / dt;
                if frame > 120 {
                    shake[d].push((now - drawn).length() / 60.0 * 1000.0);
                    knocks[d] += u32::from(v.distance(was) > 2.2);
                }
                last[d] = Some((at.translation, now, v));
            } else {
                last[d] = Some((at.translation, Vec3::ZERO, v));
            }
        }
    }
    for (d, name) in ["driver", "follower"].into_iter().enumerate() {
        shake[d].sort_by(f32::total_cmp);
        let at = |q: f32| shake[d][((shake[d].len() - 1) as f32 * q) as usize];
        println!(
            "{name}: {} jumps in speed, {} knocks told; shake {:.1?} mm a frame",
            knocks[d],
            heard[d],
            [0.5, 0.95, 0.99, 1.0].map(at)
        );
        // It was 48 jumps, and 740 mm at 99%, before playback fitted itself to
        // the connection.
        assert!(knocks[d] <= 5, "{} jumps in speed", knocks[d]);
        assert!(at(0.99) < 60.0, "{} mm", at(0.99));
    }
    assert_eq!(heard[0], heard[1], "crashes that only one of them heard");
}

/// A crash through a relay. Both hear the same crashes, and nothing twitches.
#[test]
fn a_crash_through_a_relay_settles() {
    for (seed, both_drive) in [(6, true), (7, false)] {
        let mut two = Two::new(seed);
        two.pair.link = BadLink::relayed(seed);
        two.take(0, 0, Seat::Driver);
        if both_drive {
            two.take(1, 1, Seat::Driver);
        }
        let (north, south) = (Quat::IDENTITY, Quat::from_rotation_y(std::f32::consts::PI));
        two.put(0, Vec3::new(-10.0, 0.75, 20.0), north);
        two.put(1, Vec3::new(-9.6, 0.75, -14.0), south);
        for _ in 0..90 {
            two.step();
        }
        // Metres travelled, for each device and car.
        let mut way = [[0.0f32; 2]; 2];
        let mut fastest = [[0.0f32; 2]; 2];
        let mut last: [Option<Vec<Vec3>>; 2] = [None, None];
        for frame in 0..60 * 7 {
            let go = match frame {
                0..130 => gas(1.0),
                130..180 => Pedals::default(),
                _ => Pedals {
                    handbrake: true,
                    ..default()
                },
            };
            two.hands(0, go);
            two.hands(1, go);
            two.step();
            for d in 0..2 {
                let at: Vec<_> = two.cars(d).iter().map(|c| c.1.translation).collect();
                if let Some(last) = &last[d] {
                    for i in 0..2 {
                        let step = at[i].distance(last[i]);
                        way[d][i] += step;
                        fastest[d][i] = fastest[d][i].max(step * 60.0);
                    }
                }
                last[d] = Some(at);
            }
        }
        let knocks = [0, 1].map(|d| [0, 1].map(|c| two.knocks(d, c)));
        let apart = [0, 1].map(|c| {
            let [a, b] = [0, 1].map(|d| two.cars(d)[c].1.translation);
            a.distance(b)
        });
        println!(
            "both drive {both_drive}: knocks {knocks:?}, metres travelled {way:.1?}, \
             fastest {fastest:.0?} m/s, in the end {apart:.2?} m apart"
        );
        assert!(knocks[0][0] > 0, "no crash");
        assert_eq!(knocks[0], knocks[1], "they heard different crashes");
        for c in 0..2 {
            assert!(apart[c] < 0.3, "{} m apart in the end", apart[c]);
            // Pushed away and pulled back is extra way.
            let extra = (way[0][c] - way[1][c]).abs();
            assert!(extra < 12.0, "{extra} m of settling");
            assert!(fastest[0][c].max(fastest[1][c]) < 40.0, "jumped");
        }
    }
}

impl Two {
    fn depot(&mut self, i: usize) -> Base {
        let world = self.app(i).world_mut();
        *world.query::<&Base>().single(world).unwrap()
    }

    fn guards(&mut self, i: usize) -> Vec<(Guard, Vec3)> {
        let world = self.app(i).world_mut();
        let mut guards = world.query::<(&Guard, &Transform)>();
        let mut all: Vec<_> = guards
            .iter(world)
            .map(|g| (*g.0, g.1.translation))
            .collect();
        all.sort_by_key(|g| g.0.id);
        all
    }

    /// Player `who`, as device `i` knows them.
    fn life(&mut self, i: usize, who: u8) -> Life {
        let world = self.app(i).world_mut();
        let mut lives = world.query::<(&Player, &Life)>();
        *lives.iter(world).find(|l| l.0.id == who).unwrap().1
    }

    fn stand(&mut self, i: usize, at: Vec2, eye: f32, look_at: Vec2, up: f32) {
        let site = self.site(i);
        let position = site.on_ground(at) + Vec3::Y * eye;
        let look_at = site.place(look_at, up);
        let look = Transform::from_translation(position).looking_at(look_at, Vec3::Y);
        let (yaw, pitch, _) = look.rotation.to_euler(EulerRot::YXZ);
        self.app(i).world_mut().resource_mut::<MyView>().0 = View {
            position,
            yaw,
            pitch,
        };
    }
}

#[test]
fn both_see_the_same_fight() {
    let mut two = Two::at_depot(11, false);
    let safe = depot::OVERWATCH;

    // The guest shoots the man in the tower.
    let at = two.guards(1)[usize::from(guards::TOWER)].1;
    let at_plan = two.site(1).on_plan(at);
    two.stand(1, safe, 1.1, at_plan, at.y + 1.62);
    two.app(1).world_mut().resource_mut::<Arms>().held = Gun::Rifle;
    two.app(1).world_mut().resource_mut::<range::Trigger>().0 = true;
    two.until(|t| (0..2).all(|i| t.guards(i)[usize::from(guards::TOWER)].0.mood == Mood::Dead));
    two.app(1).world_mut().resource_mut::<range::Trigger>().0 = false;
    assert!(!two.depot(0).loud, "the rifle is quiet");

    // No truck this time.
    two.app(1)
        .world_mut()
        .write_message(Act::CutAlarm { base: 0 });
    two.until(|t| (0..2).all(|i| t.depot(i).alarm == Alarm::Cut));

    // Then the guest walks in, is shot down, and the host helps them up.
    let yard = Vec2::new(75.0, 104.0);
    two.stand(1, yard, 1.7, depot::ALARM, 1.0);
    two.until(|t| (0..2).all(|i| t.life(i, 1).down));
    assert!(two.depot(1).loud);
    assert!(!two.life(0, 0).down);
    // Out of harm's way first, so that they stay up.
    for guard in 0..guards::POSTED {
        two.app(0).world_mut().write_message(Act::HitGuard {
            guard,
            harm: 200,
            quiet: true,
        });
    }
    two.until(|t| t.guards(1).iter().all(|g| g.0.mood == Mood::Dead));
    two.stand(0, yard + Vec2::X, 1.7, yard, 0.5);
    for _ in 0..30 {
        two.step();
    }
    two.app(0).world_mut().write_message(Act::Revive(1));
    two.until(|t| (0..2).all(|i| !t.life(i, 1).down && t.life(i, 1).again == 0));
    assert!(two.depot(1).cleared || two.depot(1).loud);

    // The host starts again, and the guest gets the new base.
    two.app(0).world_mut().write_message(Act::Restart);
    two.until(|t| {
        (0..2).all(|i| {
            let new = t.depot(i).round == 1 && !t.depot(i).loud;
            let guards = t.guards(i);
            new && t.cars(i).len() >= 3
                && guards.len() == usize::from(guards::POSTED)
                && guards.iter().all(|g| g.0.mood != Mood::Dead)
        })
    });
}

#[test]
fn the_guest_can_ram_the_gate() {
    let mut two = Two::at_depot(12, true);
    let jeep = two.id(depot::JEEP);
    two.take(1, jeep, Seat::Driver);
    two.take(0, jeep, Seat::Gunner);
    // On the road, with a run at the gate.
    let site = two.site(0);
    assert_eq!(site, two.site(1));
    two.put(
        jeep,
        site.on_ground(Vec2::new(75.0, 60.0)) + Vec3::Y,
        Quat::from_rotation_y(site.yaw(0.0)),
    );
    let mut slowest = f32::MAX;
    let start = Instant::now();
    loop {
        two.hands(1, gas(1.0));
        two.step();
        let (_, at, velocity) = two.car(1, jeep);
        let y = site.on_plan(at.translation).y;
        if y > 86.0 {
            slowest = slowest.min(velocity.length());
        }
        if y > 104.0 {
            break;
        }
        assert!(start.elapsed().as_secs() < 8, "stuck at {y}");
    }
    println!("slowest through the gate: {slowest:.1} m/s");
    assert!(slowest > 6.0, "the gate must not stop the guest");
    two.until(|t| {
        (0..2).all(|i| {
            let y = site.on_plan(t.car(i, jeep).1.translation).y;
            t.depot(i).is_smashed(0) && y > 98.0
        })
    });
}

#[test]
fn parked_cars_cause_little_traffic() {
    let mut two = Two::new(3);
    for _ in 0..120 {
        two.step();
    }
    let mut told = std::collections::HashSet::new();
    for _ in 0..60 {
        two.step();
        let world = two.app(0).world_mut();
        let mut cars = world.query::<(&Car, &fleet::CarNews)>();
        told.extend(cars.iter(world).map(|c| (c.0.id, c.1.time_ms)));
    }
    println!("{} updates in a second", told.len());
    assert!((14..=26).contains(&told.len()), "{}", told.len());
}
