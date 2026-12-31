//! `tsb --pictures DIR [KIND or NAME]`: play a short scene by itself, without a window, and
//! save pictures of it. For looking at models and views on a machine without a
//! screen (there, set VK_ICD_FILENAMES to $TSB_SOFTWARE_VULKAN). It also says
//! how long the frames took, which on a Deck hints at how the game will run.

use crate::player::{FirstPerson, GoTo, Options, Place};
use crate::{cars, depot, detail, highway, hud, menu, perf, player, scene, surface, update};
use bevy::app::ScheduleRunnerPlugin;
use bevy::camera::RenderTarget;
use bevy::diagnostic::FrameTimeDiagnosticsPlugin;
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::time::TimeUpdateStrategy;
use bevy::winit::WinitPlugin;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tsb_net::{NetCommand, NetPlugin, Origin};
use tsb_sim::car::Pedals;
use tsb_sim::course::Plant;
use tsb_sim::depot as plan;
use tsb_sim::fight::{Act, Arms, Gun};
use tsb_sim::ground::NextMap;
use tsb_sim::guards::Guard;
use tsb_sim::range::Trigger;
use tsb_sim::{
    Car, DriverInput, Land, MySeat, Seat, SeatRequest, SimPlugin, autopilot, course, fleet,
};

/// Frame number, file name, and what happens before it.
const SCRIPT: [(u32, &str, Scene); 37] = [
    (90, "1-yard", Scene::Walk),
    (150, "2-driver", Scene::Drive { chase: false }),
    (420, "3-driving", Scene::Drive { chase: false }),
    (600, "4-behind", Scene::Drive { chase: true }),
    (760, "5-behind", Scene::Drive { chase: true }),
    (860, "6-gunner", Scene::Gun),
    (960, "7-gunner", Scene::Gun),
    // The fuel depot, by places on its plan: where from, and what to look at.
    (
        1020,
        "depot-1-start",
        Scene::Stand((71.5, 1.0), (76.0, 60.0, 9.0), Hold::Auto),
    ),
    (
        1080,
        "depot-2-ridge",
        Scene::Stand((48.0, 15.0), (76.0, 118.0, 0.0), Hold::Auto),
    ),
    (
        1140,
        "depot-3-scope",
        Scene::Stand((48.0, 15.0), (69.0, 95.5, 1.4), Hold::Scope),
    ),
    (
        1200,
        "depot-4-gully",
        Scene::Stand((28.6, 46.0), (29.5, 74.0, -0.9), Hold::Rifle),
    ),
    (
        1260,
        "depot-5-hole",
        Scene::Stand((38.0, 134.5), (60.0, 138.0, 1.0), Hold::Auto),
    ),
    (
        1320,
        "depot-6-alarm",
        Scene::Stand((72.0, 144.0), (65.0, 140.0, 1.2), Hold::Auto),
    ),
    (
        1380,
        "depot-7-gate",
        Scene::Stand((82.0, 84.0), (80.0, 110.0, 2.0), Hold::Auto),
    ),
    (
        1440,
        "depot-8-bank",
        Scene::Stand((140.0, 112.0), (100.0, 119.0, 1.0), Hold::Auto),
    ),
    (
        1500,
        "depot-9-yard",
        Scene::Stand((62.0, 114.0), (88.0, 118.0, 2.0), Hold::Auto),
    ),
    (
        1520,
        "depot-9b-west",
        Scene::Stand((58.0, 101.0), (48.0, 126.0, 1.0), Hold::Auto),
    ),
    (
        1540,
        "depot-9c-garage",
        Scene::Stand((80.0, 128.5), (88.0, 140.0, 1.0), Hold::Auto),
    ),
    (1590, "depot-10-boom", Scene::Boom),
    // Things from close by.
    (1660, "close-1-guard", Scene::Guard(1.5)),
    (1700, "close-2-guard", Scene::Guard(5.0)),
    (
        1740,
        "close-3-barrels",
        Scene::Stand((81.2, 108.6), (83.5, 110.5, 0.5), Hold::Rifle),
    ),
    (
        1780,
        "close-4-sandbags",
        Scene::Stand((67.6, 98.9), (67.2, 100.8, 0.6), Hold::Auto),
    ),
    (
        1820,
        "close-5-lorry",
        Scene::Stand((51.5, 100.5), (48.2, 104.0, 1.2), Hold::Auto),
    ),
    (
        1860,
        "close-6-office",
        Scene::Stand((63.5, 137.8), (66.0, 140.0, 1.2), Hold::Auto),
    ),
    (
        1900,
        "close-7-tanks",
        Scene::Stand((84.0, 104.5), (88.0, 114.0, 1.6), Hold::Auto),
    ),
    (1940, "close-8-jeep", Scene::Near(Near::Jeep)),
    (1980, "close-9-rock", Scene::Near(Near::Rock)),
    // The highway: at the start, then flat out, and from above.
    (2100, "highway-0-start", Scene::Start),
    (2300, "highway-1", Scene::Road { chase: false }),
    (2800, "highway-2", Scene::Road { chase: true }),
    (3400, "highway-3", Scene::Road { chase: false }),
    (4000, "highway-4", Scene::Road { chase: true }),
    (4600, "highway-5", Scene::Road { chase: false }),
    (5200, "highway-6", Scene::Road { chase: true }),
    (5800, "highway-7", Scene::Road { chase: false }),
    (6400, "highway-8", Scene::Road { chase: true }),
];

#[derive(Clone, Copy, PartialEq)]
enum Near {
    Jeep,
    Rock,
}

enum Scene {
    Walk,
    Drive {
        chase: bool,
    },
    Gun,
    Stand((f32, f32), (f32, f32, f32), Hold),
    Near(Near),
    /// This far in front of one of the guards.
    Guard(f32),
    Boom,
    Start,
    Road {
        chase: bool,
    },
}

#[derive(Clone, Copy, PartialEq)]
enum Hold {
    Auto,
    Rifle,
    Scope,
}

#[derive(Resource)]
struct Studio {
    folder: PathBuf,
    /// Leave out the pictures before the first whose name starts with this.
    from: String,
    image: Handle<Image>,
    frame: u32,
    /// How long each frame took, in milliseconds.
    took: Vec<f32>,
    last: Instant,
}

pub fn run(folder: &str, from: &str) -> AppExit {
    let _ = std::fs::create_dir_all(folder);
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: bevy::window::ExitCondition::DontExit,
                ..default()
            })
            // Nothing to hear, and without a sound card its errors never end.
            .disable::<bevy::audio::AudioPlugin>()
            .disable::<WinitPlugin>(),
        ScheduleRunnerPlugin::run_loop(Duration::ZERO),
    ));
    let image = app.world_mut().resource_mut::<Assets<Image>>().add({
        let mut image = Image::new_target_texture(1280, 800, TextureFormat::Rgba8UnormSrgb, None);
        image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        image
    });
    app.insert_resource(Studio {
        folder: folder.into(),
        from: from.into(),
        image,
        frame: 0,
        took: Vec::new(),
        last: Instant::now(),
    })
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_micros(
        16_667,
    )))
    .insert_resource(NextMap(Some(7)))
    .init_resource::<menu::Menu>()
    .init_resource::<update::Update>()
    .add_plugins((
        NetPlugin(tsb_net::Options::new(None)),
        SimPlugin,
        (surface::plugin, detail::plugin, scene::plugin),
        player::plugin,
        cars::plugin,
        depot::plugin,
        highway::plugin,
        hud::plugin,
        perf::plugin,
        FrameTimeDiagnosticsPlugin::default(),
    ))
    .add_systems(PostStartup, aim_camera)
    .add_systems(Update, act.before(fleet::CarSystems))
    .add_systems(PreUpdate, steer)
    .run()
}

fn aim_camera(mut commands: Commands, studio: Res<Studio>, cameras: Query<Entity, With<Camera3d>>) {
    for camera in &cameras {
        commands.entity(camera).insert((
            RenderTarget::Image(studio.image.clone().into()),
            IsDefaultUiCamera,
        ));
    }
    commands.write_message(NetCommand::Host);
}

fn act(
    mut commands: Commands,
    mut studio: ResMut<Studio>,
    seat: Res<MySeat>,
    mut options: ResMut<Options>,
    mut requests: MessageWriter<SeatRequest>,
    mut trips: MessageWriter<GoTo>,
    mut acts: MessageWriter<Act>,
    mut arms: ResMut<Arms>,
    mut players: Query<&mut FirstPerson>,
    land: Res<Land>,
    origin: Res<Origin>,
    cars: Query<(&Car, &Transform)>,
    guards: Query<(&Guard, &Transform)>,
    mut exit: MessageWriter<AppExit>,
) {
    studio.frame += 1;
    let took = studio.last.elapsed().as_secs_f32() * 1000.0;
    studio.last = Instant::now();
    studio.took.push(took);
    if studio.frame == 29
        && let Some(first) = SCRIPT.iter().find(|s| s.1.starts_with(&studio.from))
    {
        studio.frame = first.0.saturating_sub(60).max(29);
    }
    let frame = studio.frame;
    // A kind of picture that was asked for ends with the next kind.
    let kind = studio.from.split('-').next().unwrap_or_default().to_owned();
    let only = SCRIPT.iter().any(|s| s.1 == studio.from);
    let from = studio.from.clone();
    let wanted = |name: &str| match only {
        true => name == from,
        false => kind.is_empty() || name.starts_with(&kind),
    };
    let last = SCRIPT.iter().rfind(|s| wanted(s.1)).map_or(0, |s| s.0);
    let Some((due, name, scene)) = SCRIPT.iter().find(|s| s.0 >= frame && wanted(s.1)) else {
        // The last picture takes a moment to arrive.
        if frame > last + 60 {
            // Without the start, when everything is still being loaded.
            let mut took = studio.took.split_off(120);
            took.sort_by(f32::total_cmp);
            let at = |q: f32| took[((took.len() - 1) as f32 * q) as usize];
            info!(
                "frames: {:.1} ms median, {:.1} ms 95%, {:.1} ms 99%, worst {:.1?}",
                at(0.5),
                at(0.95),
                at(0.99),
                &took[took.len() - 6..],
            );
            exit.write(AppExit::Success);
        }
        return;
    };
    // The first depot, as it is on its plan.
    let site = land.site(land.next_depot(0), &origin).expect("a depot");
    let wanted = match scene {
        Scene::Walk => {
            if frame == 30 {
                trips.write(GoTo(Place::Course));
            }
            None
        }
        Scene::Stand(from, to, hold) => {
            if seat.0.is_some() {
                requests.write(SeatRequest::Leave);
            }
            let gun = match hold {
                Hold::Auto => Gun::Auto,
                _ => Gun::Rifle,
            };
            if arms.held != gun {
                arms.swap();
            }
            for mut fp in &mut players {
                fp.force_zoom = *hold == Hold::Scope;
                let ground = site.on_ground(Vec2::from(*from));
                fp.put(ground, site.place(Vec2::new(to.0, to.1), to.2));
            }
            None
        }
        Scene::Near(what) => {
            if seat.0.is_some() {
                requests.write(SeatRequest::Leave);
            }
            let (at, far) = match what {
                Near::Jeep => (plan::CARS[0].1, Vec2::new(3.0, 2.6)),
                Near::Rock => {
                    let rocks = plan::plants().into_iter().filter(|p| p.0 == Plant::Rock);
                    let near = rocks.map(|p| Vec2::new(p.1.translation.x, -p.1.translation.z));
                    let gate = Vec2::new(80.0, 60.0);
                    let first = near.min_by(|a, b| a.distance(gate).total_cmp(&b.distance(gate)));
                    (first.expect("a rock"), Vec2::new(2.2, 1.2))
                }
            };
            for mut fp in &mut players {
                fp.put(site.on_ground(at + far), site.on_ground(at) + Vec3::Y * 0.7);
            }
            None
        }
        Scene::Guard(far) => {
            if seat.0.is_some() {
                requests.write(SeatRequest::Leave);
            }
            let guard = guards.iter().min_by_key(|g| g.0.id);
            for mut fp in &mut players {
                let Some((_, at)) = guard else {
                    // Close enough for them to be there.
                    fp.put(
                        site.on_ground(Vec2::new(66.0, 82.0)),
                        site.place(Vec2::ZERO, 0.0),
                    );
                    continue;
                };
                let beside = at.forward() * *far + at.right() * *far * 0.5;
                fp.put(at.translation + beside, at.translation + Vec3::Y * 1.2);
            }
            None
        }
        Scene::Boom => {
            if frame + 40 == *due {
                acts.write(Act::SmashGate { base: 0 });
                acts.write(Act::HitTank {
                    base: 0,
                    tank: 0,
                    harm: 200,
                });
            }
            for mut fp in &mut players {
                let from = site.on_ground(Vec2::new(66.0, 82.0));
                fp.put(from, site.place(Vec2::new(90.0, 110.0), 4.0));
            }
            None
        }
        Scene::Drive { chase } => {
            options.chase = *chase;
            Some(Seat::Driver)
        }
        Scene::Gun => Some(Seat::Gunner),
        Scene::Start => {
            if frame + 80 == *due {
                trips.write(GoTo(Place::Highway));
            }
            if frame + 20 == *due {
                for mut fp in &mut players {
                    let start = land.start(0, &origin);
                    fp.put(start, start + Vec3::new(30.0, 1.0, -8.0));
                }
            }
            None
        }
        Scene::Road { chase } => {
            options.chase = *chase;
            Some(Seat::Driver)
        }
    };
    if let Some(wanted) = wanted
        && seat.0.map(|s| s.2) != Some(wanted)
    {
        let here = land.start(0, &origin);
        let on_course = !matches!(scene, Scene::Road { .. });
        let car = cars
            .iter()
            .filter(|c| course::is_here(c.1.translation) == on_course)
            .min_by(|a, b| {
                let far = |t: &Transform| t.translation.distance(here);
                far(a.1).total_cmp(&far(b.1))
            });
        if let Some((car, _)) = car {
            requests.write(SeatRequest::Take {
                car: car.id,
                seat: wanted,
            });
        }
    }
    if frame == *due {
        let path = studio.folder.join(format!("{name}.png"));
        commands
            .spawn(Screenshot::image(studio.image.clone()))
            .observe(save_to_disk(path));
    }
}

/// After `player` has set the pedals from a gamepad that is not there.
fn steer(
    seat: Res<MySeat>,
    land: Res<Land>,
    origin: Res<Origin>,
    cars: Query<(&Transform, &avian3d::prelude::LinearVelocity), With<Car>>,
    mut input: ResMut<DriverInput>,
    mut trigger: ResMut<Trigger>,
) {
    if let Some((at, velocity)) = seat.drives().and_then(|c| cars.get(c).ok()) {
        input.0 = if course::is_here(at.translation) {
            autopilot::follow_track(at, velocity.0)
        } else {
            Pedals {
                // As fast as it goes.
                gas: 1.0,
                ..autopilot::follow_highway(&land, &origin, at, velocity.0, true, 60.0)
            }
        };
    }
    trigger.0 = false;
}
