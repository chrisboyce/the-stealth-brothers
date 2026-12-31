//! The depot played by a machine, as fast as it can.

use crate::base::{Alarm, Base, BaseKind, Site};
use crate::depot;
use crate::fight::{Act, Arms, Gun, Life, Slash};
use crate::fleet::{AutoPilot, Car, DriverInput, Mine, MySeat, Seat, SeatRequest};
use crate::ground::NextMap;
use crate::guards::{Guard, Mood, POSTED};
use crate::range::Trigger;
use crate::tests::Turn;
use crate::*;
use bevy::time::TimeUpdateStrategy;
use std::cell::Cell;
use std::time::Duration;
use tsb_net::{MyView, NetCommand, NetPlugin, Options, Origin, View};

pub(crate) const EYE: f32 = 1.7;
pub(crate) const LOW: f32 = 1.0;

/// One player at one base.
pub(crate) struct Play(pub App, #[allow(dead_code)] Turn);

thread_local! {
    /// Where the depot of this test is.
    static HERE: Cell<Option<Site>> = const { Cell::new(None) };
}

pub(crate) fn here() -> Site {
    HERE.get().expect("a base")
}

pub(crate) fn place(at: Vec2, up: f32) -> Vec3 {
    here().place(at, up)
}

fn on_ground(at: Vec2) -> Vec3 {
    here().on_ground(at)
}

pub(crate) fn on_plan(at: Vec3) -> Vec2 {
    here().on_plan(at)
}

/// The number of a map whose first depot, in section 2, is on this side.
pub(crate) fn map_with(turned: bool) -> u32 {
    let turns = |map: &u32| {
        let site = land::World::new(*map).site(2, &Origin(0));
        site.is_some_and(|s| s.turned == turned)
    };
    (1..).find(turns).unwrap()
}

impl Play {
    fn new() -> Self {
        Self::on_side(true)
    }

    fn on_side(turned: bool) -> Self {
        Self::at(map_with(turned), 2)
    }

    /// At the base in this section.
    pub(crate) fn at(map: u32, section: i32) -> Self {
        let turn = Turn::wait(false);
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
        app.insert_resource(NextMap(Some(map)));
        let mut base = Self(app, turn);
        base.run(0.1);
        // This moves the zero, and with it the site.
        for _ in 0..2 {
            let world = base.0.world();
            let origin = world.resource::<Origin>();
            let site = world.resource::<Land>().site(section, origin);
            HERE.set(site);
            base.stand((here().plan().start)(0), EYE);
            base.run(0.3);
        }
        base.until(5.0, |b| !b.guards().is_empty());
        base.run(0.3);
        assert_eq!(base.guards().len(), here().plan().posts.len());
        base
    }

    pub(crate) fn run(&mut self, seconds: f32) {
        for _ in 0..(seconds * STEPS as f32) as u32 {
            self.0.update();
        }
    }

    /// Run until something happens. Gives the seconds it took.
    #[track_caller]
    pub(crate) fn until(&mut self, most: f32, mut done: impl FnMut(&mut Self) -> bool) -> f32 {
        for i in 0..(most * STEPS as f32) as u32 {
            if done(self) {
                return i as f32 / STEPS as f32;
            }
            self.0.update();
        }
        panic!("not within {most} s: {:?} {:?}", self.base(), self.guards());
    }

    pub(crate) fn stand(&mut self, at: Vec2, eye: f32) {
        let ground = self.ground(at);
        let mut view = self.0.world_mut().resource_mut::<MyView>();
        view.0.position = ground + Vec3::Y * eye;
    }

    pub(crate) fn ground(&self, at: Vec2) -> Vec3 {
        let site = here();
        if site.kind == BaseKind::Depot {
            return site.on_ground(at);
        }
        let world = self.0.world();
        let (land, origin) = (world.resource::<Land>(), world.resource::<Origin>());
        let at = site.place(at, 0.0);
        land.on_ground(origin.along(at.x), at.z, origin)
    }

    fn aim(&mut self, at: Vec3) {
        let mut view = self.0.world_mut().resource_mut::<MyView>();
        let look = Transform::from_translation(view.0.position).looking_at(at, Vec3::Y);
        let (yaw, pitch, _) = look.rotation.to_euler(EulerRot::YXZ);
        view.0 = View {
            yaw,
            pitch,
            ..view.0
        };
    }

    pub(crate) fn guards(&mut self) -> Vec<(Guard, Transform)> {
        let world = self.0.world_mut();
        let mut all: Vec<_> = world
            .query::<(&Guard, &Transform)>()
            .iter(world)
            .map(|(g, t)| (*g, *t))
            .collect();
        all.sort_by_key(|g| g.0.id);
        all
    }

    pub(crate) fn guard(&mut self, id: u8) -> (Guard, Transform) {
        self.guards()[usize::from(id)]
    }

    pub(crate) fn base(&mut self) -> Base {
        let world = self.0.world_mut();
        *world.query::<&Base>().single(world).unwrap()
    }

    fn life(&mut self) -> Life {
        let world = self.0.world_mut();
        *world.query::<&Life>().single(world).unwrap()
    }

    pub(crate) fn act(&mut self, act: Act) {
        self.0.world_mut().write_message(act);
        self.run(0.05);
    }

    pub(crate) fn kill(&mut self, guard: u8) {
        self.act(Act::HitGuard {
            guard,
            harm: 200,
            quiet: true,
        });
        assert_eq!(self.guard(guard).0.mood, Mood::Dead);
    }

    /// The number of the base's car that looks like this.
    pub(crate) fn id(&mut self, look: u8) -> u8 {
        let world = self.0.world_mut();
        let mut cars = world.query::<&Car>();
        cars.iter(world).find(|c| c.look == look).unwrap().id
    }

    pub(crate) fn car(&mut self, look: u8) -> (Entity, Transform, Vec3) {
        let world = self.0.world_mut();
        world
            .query::<(Entity, &Car, &Position, &Rotation, &LinearVelocity)>()
            .iter(world)
            .find(|c| c.1.look == look)
            .map(|(e, _, p, r, v)| (e, Transform::from_translation(p.0).with_rotation(r.0), v.0))
            .expect("there is such a car")
    }

    /// Nothing but fences between two points.
    pub(crate) fn clear(&mut self, from: Vec3, to: Vec3) -> bool {
        self.0
            .world_mut()
            .run_system_cached_with(ray, (from, to))
            .unwrap()
    }

    /// Get in the jeep and drive it by these points of the plan.
    fn drive(&mut self, by: &[(f32, f32, f32)], each: impl FnMut(&mut Self, Transform, Vec3)) {
        self.drive_a(depot::JEEP, by, each);
    }

    pub(crate) fn drive_a(
        &mut self,
        look: u8,
        by: &[(f32, f32, f32)],
        mut each: impl FnMut(&mut Self, Transform, Vec3),
    ) {
        let car = self.id(look);
        self.0.world_mut().write_message(SeatRequest::Take {
            car,
            seat: Seat::Driver,
        });
        self.run(0.2);
        assert!(self.0.world().resource::<MySeat>().drives().is_some());
        for (x, y, speed) in by {
            let goal = place(Vec2::new(*x, *y), 0.0);
            let mut left = 45.0 * STEPS as f32;
            loop {
                let (_, at, velocity) = self.car(look);
                if (at.translation - goal).with_y(0.0).length() < 5.0 {
                    break;
                }
                left -= 1.0;
                assert!(
                    left > 0.0,
                    "stuck at {} for {x} {y}",
                    on_plan(at.translation)
                );
                let pedals = autopilot::drive_to(&at, velocity, goal, *speed);
                self.0.world_mut().resource_mut::<DriverInput>().0 = pedals;
                self.0.update();
                each(self, at, velocity);
            }
        }
        self.0.world_mut().resource_mut::<DriverInput>().0 = Default::default();
    }
}

fn ray(In((from, to)): In<(Vec3, Vec3)>, space: SpatialQuery) -> bool {
    let filter = SpatialQueryFilter::from_mask(Layer::Ground);
    let way = to - from;
    let towards = Dir3::new(way).unwrap();
    space
        .cast_ray(from, towards, way.length(), true, &filter)
        .is_none()
}

/// The checks that were made on paper, again on the real ground.
#[test]
fn sight_lines_are_as_planned() {
    let mut base = Play::new();
    let ridge = on_ground(depot::OVERWATCH) + Vec3::Y * 1.2;
    let rock = on_ground(depot::ROCK) + Vec3::Y * 1.2;
    let chest = |at: Transform| at.translation + Vec3::Y * 1.3;
    let mut seen = [[0u32; 6]; 2];
    let mut all = 0;
    for _ in 0..240 {
        base.run(0.4);
        all += 1;
        for (guard, at) in base.guards() {
            assert_eq!(guard.mood, Mood::Calm, "guard {}", guard.id);
            for (i, from) in [ridge, rock].into_iter().enumerate() {
                seen[i][usize::from(guard.id)] += u32::from(base.clear(from, chest(at)));
            }
        }
    }
    let share = seen.map(|s| s.map(|n| n * 100 / all));
    println!("seen from the ridge and the rock, in percent: {share:?}");
    let [from_ridge, from_rock] = share;
    for guard in [0, 1, 4] {
        assert_eq!(from_ridge[guard], 100, "guard {guard}");
    }
    assert!(from_ridge[2] > 60);
    assert_eq!(from_ridge[5], 0, "the garage should be out of sight");
    let alarm = place(depot::ALARM, 1.3);
    assert!(!base.clear(ridge, alarm), "the ridge sees the alarm box");
    assert!(
        base.clear(rock, alarm),
        "the rock does not see the alarm box"
    );
    assert!(from_rock[2] < 60);
}

/// Guards must not notice anybody who takes their time in the good places.
#[test]
fn the_ridge_the_start_and_the_gully_are_safe() {
    let mut base = Play::new();
    for (at, eye) in [
        (depot::OVERWATCH, EYE),
        (depot::start(1), EYE),
        (Vec2::new(28.5, 30.0), EYE),
        (Vec2::new(29.6, 74.0), EYE),
        (Vec2::new(30.3, 100.0), LOW),
        (Vec2::new(30.9, 120.0), LOW),
    ] {
        base.stand(at, eye);
        base.run(16.0);
        let noticed: Vec<_> = base.guards().iter().map(|g| g.0.notice).collect();
        assert!(noticed.iter().all(|n| *n < 3), "at {at}: {noticed:?}");
    }
    // The road is not.
    base.stand(Vec2::new(70.0, 74.0), EYE);
    let took = base.until(5.0, |b| b.base().loud);
    println!("seen on the road and shouted after {took} s");
}

/// The quiet way in: along the gully, through the hole, past the guard at the
/// back, to the alarm box.
#[test]
fn somebody_can_sneak_in_and_cut_the_alarm() {
    for turned in [false, true] {
        sneak_in(turned);
    }
}

fn sneak_in(turned: bool) {
    let mut base = Play::on_side(turned);
    let way = [(30.9, 122.0), (36.5, 133.5), (45.0, 137.0), (48.5, 137.5)].map(Vec2::from);
    base.stand(way[0], LOW);
    // Wait until the one at the back walks away.
    base.until(90.0, |b| {
        let (_, at) = b.guard(3);
        let here = on_plan(at.translation);
        let along = on_plan(at.translation + *at.forward()) - here;
        along.x > 0.8 && here.x > 60.0 && here.x < 64.0
    });
    let creep = |base: &mut Play, to: Vec2| {
        for _ in 0..3000 {
            let here = on_plan(base.0.world().resource::<MyView>().0.position);
            let step = (to - here).clamp_length_max(2.2 / STEPS as f32);
            base.stand(here + step, LOW);
            base.run(1.01 / STEPS as f32);
            for (g, at) in base.guards() {
                if g.notice > 2 {
                    println!("at {here}: {g:?} at {}", on_plan(at.translation));
                }
            }
            if here.distance(to) < 0.1 {
                return;
            }
        }
        panic!("never got to {to}");
    };
    for next in &way[1..] {
        creep(&mut base, *next);
    }
    let noticed = base.guards().iter().map(|g| g.0.notice).max();
    println!("inside; at most {noticed:?} of 10 noticed");
    assert!(!base.base().loud);
    // The guard comes back. Stab from behind once past.
    creep(&mut base, Vec2::new(49.0, 140.5));
    let (guard, at) = base.guard(3);
    println!("guard 4 is {:?} at {}", guard.mood, on_plan(at.translation));
    creep(&mut base, Vec2::new(63.0, 142.0));
    base.act(Act::CutAlarm { base: 0 });
    assert_eq!(base.base().alarm, Alarm::Cut);
    // Now as loud as you like: no truck.
    base.stand(depot::OVERWATCH, EYE);
    base.act(Act::HitTank {
        base: 0,
        tank: 0,
        harm: 200,
    });
    base.run(20.0);
    assert_eq!(base.base().alarm, Alarm::Cut);
    assert_eq!(base.base().round, 0, "shot down on the ridge");
    assert_eq!(base.guards().len(), usize::from(POSTED));
}

#[test]
fn the_knife_is_deadly_only_from_behind() {
    let mut base = Play::new();
    for (side, deadly) in [(-1.0, false), (1.0, true)] {
        let (guard, at) = base.guard(4);
        assert_ne!(guard.mood, Mood::Dead);
        let from = at.translation + at.back() * side * 1.3;
        base.stand(on_plan(from), LOW);
        base.aim(at.translation + Vec3::Y);
        base.0.world_mut().write_message(Slash);
        base.run(0.05);
        assert_eq!(base.guard(4).0.mood == Mood::Dead, deadly);
        // Start again, to forget it.
        base.act(Act::Restart);
        base.run(0.2);
    }
}

#[test]
fn the_rifle_is_quiet_and_the_automatic_is_not() {
    for (gun, wakes) in [(Gun::Rifle, false), (Gun::Auto, true)] {
        let mut base = Play::new();
        // Beside the ridge's end, within earshot of a loud gun.
        base.stand(
            if wakes {
                Vec2::new(60.0, 60.0)
            } else {
                depot::OVERWATCH
            },
            LOW,
        );
        base.0.world_mut().resource_mut::<Arms>().held = gun;
        base.run(1.0);
        let (_, at) = base.guard(1);
        base.aim(at.translation + Vec3::Y * 1.62);
        base.0.world_mut().resource_mut::<Trigger>().0 = true;
        base.run(0.3);
        base.0.world_mut().resource_mut::<Trigger>().0 = false;
        base.run(0.5);
        if !wakes {
            assert_eq!(base.guard(1).0.mood, Mood::Dead);
        }
        let woken = base
            .guards()
            .iter()
            .filter(|g| !matches!(g.0.mood, Mood::Dead | Mood::Calm))
            .count();
        assert_eq!(woken > 0, wakes, "{gun:?} woke {woken}");
    }
}

#[test]
fn a_loud_attack_brings_the_alarm_and_one_truck() {
    let mut base = Play::new();
    base.stand(Vec2::new(70.0, 74.0), EYE);
    let shout = base.until(6.0, |b| b.base().loud);
    // Out of sight again, but they know.
    base.stand(Vec2::new(29.6, 74.0), EYE);
    let runner = base.until(6.0, |b| b.guards().iter().any(|g| g.0.mood == Mood::Alarm));
    let ring = base.until(20.0, |b| b.base().alarm == Alarm::Ringing);
    let there = base.until(40.0, |b| {
        let all = b.guards();
        all.len() == 9 && all.iter().all(|g| g.0.mood != Mood::Riding)
    });
    println!("shout {shout:.1}, runner +{runner:.1}, alarm +{ring:.1}, truck +{there:.1} s");
    assert!(ring > 2.0, "no time to stop the runner");
    let (_, truck, _) = base.car(depot::TRUCK);
    let truck = on_plan(truck.translation);
    println!("the truck stands at {truck}");
    assert!((70.0..110.0).contains(&truck.x) && (66.0..82.0).contains(&truck.y));
    // The guards get off the road and look for whoever it was.
    let before = base.guards();
    base.run(6.0);
    let after = base.guards();
    for i in 6..9 {
        let moved = before[i].1.translation.distance(after[i].1.translation);
        assert!(moved > 3.0, "guard {i} moved {moved} m");
    }
    assert_eq!(base.guards().len(), 9, "only once");
}

#[test]
fn stopping_the_runner_wins_time() {
    let mut base = Play::new();
    base.stand(Vec2::new(70.0, 74.0), EYE);
    base.until(6.0, |b| b.base().loud);
    base.stand(Vec2::new(29.6, 74.0), EYE);
    let runner = |b: &mut Play| {
        let all = b.guards();
        all.iter().find(|g| g.0.mood == Mood::Alarm).map(|g| g.0.id)
    };
    base.until(6.0, |b| runner(b).is_some());
    let first = runner(&mut base).unwrap();
    base.kill(first);
    let again = base.until(10.0, |b| runner(b).is_some());
    println!("another one tries after {again:.1} s");
    assert!(again > 3.0);
}

#[test]
fn without_the_truck_no_help_comes() {
    let mut base = Play::new();
    let car = base.id(depot::TRUCK);
    base.0.world_mut().write_message(SeatRequest::Take {
        car,
        seat: Seat::Driver,
    });
    base.run(0.5);
    base.stand(Vec2::new(70.0, 74.0), EYE);
    assert!(base.0.world().resource::<MySeat>().drives().is_some());
    let world = base.0.world_mut();
    world.query::<&mut Base>().single_mut(world).unwrap().alarm = Alarm::Ringing;
    base.run(5.0);
    assert_eq!(base.guards().len(), 6);
}

#[test]
fn being_shot_down_alone_starts_the_base_again() {
    let mut base = Play::new();
    base.kill(4);
    base.stand(Vec2::new(75.0, 104.0), EYE);
    let down = base.until(25.0, |b| b.life().down);
    println!("down after {down:.1} s in the open");
    assert!(down > 2.5, "no chance to react");
    // Still good for a few shots.
    let eye = base.0.world().resource::<MyView>().0.position;
    let near = |g: &(Guard, Transform)| g.1.translation.distance(eye);
    let up = base.guards().into_iter().filter(|g| g.0.mood != Mood::Dead);
    let (guard, _) = up.min_by(|a, b| near(a).total_cmp(&near(b))).unwrap();
    base.0.world_mut().resource_mut::<Trigger>().0 = true;
    let shot = base.until(3.5, |b| {
        let (now, at) = b.guard(guard.id);
        b.aim(at.translation + Vec3::Y * 1.62);
        now.mood == Mood::Dead
    });
    println!("shot one with the pistol after {shot:.1} s");
    assert_eq!(base.0.world().resource::<Arms>().held, Gun::Pistol);
    base.0.world_mut().resource_mut::<Trigger>().0 = false;
    base.until(8.0, |b| b.life().again == 1);
    base.run(0.3);
    assert_eq!(base.life().points, 100);
    assert_eq!(base.0.world().resource::<Arms>().held, Gun::Auto);
    assert_eq!(base.base().round, 1);
    assert!(!base.base().loud);
    assert!(base.guards().iter().all(|g| g.0.mood != Mood::Dead));
    assert_eq!(base.guards().len(), 6);
}

/// Down the ridge, over the road, through the gate, and into the fuel.
#[test]
fn the_jeep_can_ram_the_gate_and_the_tanks() {
    let mut base = Play::new();
    let mut at_gate = 0.0f32;
    base.drive(
        &[(75.0, 30.0, 30.0), (75.0, 62.0, 30.0), (75.0, 97.0, 30.0)],
        |_, _, v| at_gate = v.length(),
    );
    println!("{at_gate} m/s at the gate");
    assert!(at_gate > 14.0);
    let mut after = f32::MAX;
    base.drive(&[(81.0, 106.0, 20.0)], |_, _, v| {
        after = after.min(v.length())
    });
    assert!(base.base().smashed[0]);
    assert!(after > 9.0, "the gate stopped it: {after} m/s");
    base.act(Act::HitTank {
        base: 0,
        tank: 0,
        harm: 200,
    });
    base.run(2.0);
    assert_eq!(base.base().blown, [true, true]);
    assert_eq!(base.guard(1).0.mood, Mood::Dead);
    let (_, tower) = base.guard(1);
    assert!(tower.translation.y < 0.5, "still up there");
    // Behind the wreck there is room to drive.
    assert!(base.clear(
        place(Vec2::new(80.0, 107.0), 1.0),
        place(Vec2::new(97.0, 107.0), 1.0)
    ));
}

#[test]
fn the_jeep_can_jump_the_fence() {
    let mut base = Play::new();
    let mut highest = 0.0f32;
    let (jeep, ..) = base.car(depot::JEEP);
    base.0.world_mut().entity_mut(jeep).insert((
        Position(place(Vec2::new(160.0, 119.0), 0.9)),
        Rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
    ));
    base.drive(&[(122.0, 119.0, 20.0), (96.0, 119.0, 20.0)], |_, at, _| {
        let here = on_plan(at.translation);
        if (103.0..107.0).contains(&here.x) {
            highest = highest.max(at.translation.y);
        }
    });
    println!("over the fence at {highest} m");
    assert!(!base.base().smashed[0]);
    base.run(1.0);
    let (_, at, _) = base.car(depot::JEEP);
    assert!(at.up().y > 0.8, "landed badly");
}

/// Also how fences look from below: a car does not get through one.
#[test]
fn fences_stop_cars() {
    let mut base = Play::new();
    let (jeep, ..) = base.car(depot::JEEP);
    base.0.world_mut().entity_mut(jeep).insert((
        Position(place(Vec2::new(55.0, 84.0), 0.9)),
        Rotation(Quat::IDENTITY),
        LinearVelocity(Vec3::NEG_Z * 15.0),
    ));
    base.run(2.0);
    let (_, at, _) = base.car(depot::JEEP);
    assert!(on_plan(at.translation).y < 98.0);
}

#[test]
fn killing_everyone_clears_the_base() {
    let mut base = Play::new();
    for id in 0..POSTED {
        base.kill(id);
    }
    base.run(0.2);
    let now = base.base();
    assert!(now.cleared && !now.loud);
}

/// Ramming the truck on its way.
#[test]
fn the_truck_can_be_stopped() {
    let mut base = Play::on_side(false);
    let world = base.0.world_mut();
    world.query::<&mut Base>().single_mut(world).unwrap().alarm = Alarm::Ringing;
    base.run(1.0);
    let world = base.0.world_mut();
    let mut busy = world.query::<(&Car, &AutoPilot)>();
    assert_eq!(busy.single(world).unwrap().0.look, depot::TRUCK);
    // Nobody gets in while it drives.
    let car = base.id(depot::TRUCK);
    base.0.world_mut().write_message(SeatRequest::Take {
        car,
        seat: Seat::Driver,
    });
    base.run(0.2);
    assert!(base.0.world().resource::<MySeat>().0.is_none());
    base.until(20.0, |b| {
        on_plan(b.car(depot::TRUCK).1.translation).x < 150.0
    });
    let (truck, at, _) = base.car(depot::TRUCK);
    let (jeep, ..) = base.car(depot::JEEP);
    let along = place(Vec2::X, 0.0) - place(Vec2::ZERO, 0.0);
    assert!(base.0.world().get::<Mine>(truck).is_some());
    base.0.world_mut().entity_mut(jeep).insert((
        Position(at.translation - along * 7.0 + Vec3::Y * 0.3),
        LinearVelocity(along * 15.0),
        Rotation(Transform::default().looking_to(along, Vec3::Y).rotation),
    ));
    base.run(1.0);
    let all = base.guards();
    assert_eq!(all.len(), 9);
    assert!(all.iter().all(|g| g.0.mood != Mood::Riding), "{all:?}");
}
