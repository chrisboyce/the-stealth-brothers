//! `tsb --pictures DIR [KIND or NAME]`: play a short scene by itself, without a window, and
//! save pictures of it. For looking at models and views on a machine without a
//! screen (there, set VK_ICD_FILENAMES to $TSB_SOFTWARE_VULKAN). It also says
//! how long the frames took, which on a Deck hints at how the game will run.

use crate::player::{FirstPerson, GoTo, Options, Place};
use crate::{cars, depot, detail, fade, highway, hud, menu, perf, player, scene, surface, update};
use avian3d::prelude::{LinearVelocity, Position, Rotation};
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
use tsb_sim::base::BaseKind;
use tsb_sim::biome::Biome;
use tsb_sim::car::{Pedals, RIDE_HEIGHT};
use tsb_sim::checkpoint;
use tsb_sim::course::Plant;
use tsb_sim::depot as plan;
use tsb_sim::fight::{Act, Arms, Gun};
use tsb_sim::ground::NextMap;
use tsb_sim::guards::Guard;
use tsb_sim::land::{
    Field, LooseKind, PATCH, PropKind, TILE, World, section_start, split, tile_at,
};
use tsb_sim::range::Trigger;
use tsb_sim::ride;
use tsb_sim::traffic::{self, Honk, Traffic};
use tsb_sim::{
    Car, DriverInput, Land, MySeat, Seat, SeatRequest, SimPlugin, autopilot, course, fleet,
};

/// Frame number, file name, and what happens before it.
const SCRIPT: [(u32, &str, Scene); 110] = [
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
    // Every biome: beside the road, from above, and where it turns into the next.
    (6500, "biome-farm-1", Scene::Biome(Biome::Farm, View::Road)),
    (6600, "biome-farm-2", Scene::Biome(Biome::Farm, View::Above)),
    (
        6700,
        "biome-farm-3",
        Scene::Biome(Biome::Farm, View::Change),
    ),
    (
        6800,
        "biome-farm-4",
        Scene::Biome(Biome::Farm, View::Beside(PropKind::Barn)),
    ),
    (
        6900,
        "biome-mountain-1",
        Scene::Biome(Biome::Mountain, View::Road),
    ),
    (
        7000,
        "biome-mountain-2",
        Scene::Biome(Biome::Mountain, View::Above),
    ),
    (
        7100,
        "biome-mountain-3",
        Scene::Biome(Biome::Mountain, View::Change),
    ),
    (
        7200,
        "biome-mountain-4",
        Scene::Biome(Biome::Mountain, View::Beside(PropKind::Cabin)),
    ),
    (
        7300,
        "biome-coast-1",
        Scene::Biome(Biome::Coast, View::Road),
    ),
    (
        7400,
        "biome-coast-2",
        Scene::Biome(Biome::Coast, View::Above),
    ),
    (
        7500,
        "biome-coast-3",
        Scene::Biome(Biome::Coast, View::Change),
    ),
    (
        7600,
        "biome-coast-4",
        Scene::Biome(Biome::Coast, View::Beside(PropKind::Lighthouse)),
    ),
    // A car goes through things.
    (7700, "smash-1-corn", Scene::Smash(None)),
    (7800, "smash-2-bales", Scene::Smash(Some(LooseKind::Bale))),
    (7900, "smash-3-stand", Scene::Smash(Some(LooseKind::Stand))),
    (8000, "smash-4-logs", Scene::Smash(Some(LooseKind::Log))),
    // Over the corn, from this far before it, and halfway into a change.
    (8020, "smash-5-field-a", Scene::Corn(12.0)),
    (8050, "smash-5-field-b", Scene::Corn(60.0)),
    // What strangers drive: from close by, and out of the driver's seat.
    (8060, "traffic-1-pickup-a", Scene::Vehicle(5, Side::Front)),
    (8092, "traffic-1-pickup-b", Scene::Vehicle(5, Side::Seat)),
    (8140, "traffic-2-car-a", Scene::Vehicle(6, Side::Front)),
    (8172, "traffic-2-car-b", Scene::Vehicle(6, Side::Seat)),
    (8220, "traffic-3-camper-a", Scene::Vehicle(7, Side::Front)),
    (8252, "traffic-3-camper-b", Scene::Vehicle(7, Side::Seat)),
    (8300, "traffic-4-tractor-a", Scene::Vehicle(8, Side::Front)),
    (8332, "traffic-4-tractor-b", Scene::Vehicle(8, Side::Seat)),
    (8380, "traffic-5-logger-a", Scene::Vehicle(9, Side::Front)),
    (8412, "traffic-5-logger-b", Scene::Vehicle(9, Side::Seat)),
    (8460, "traffic-6-tanker-a", Scene::Vehicle(10, Side::Front)),
    (8492, "traffic-6-tanker-b", Scene::Vehicle(10, Side::Seat)),
    (8540, "traffic-7-bus-a", Scene::Vehicle(11, Side::Front)),
    (8572, "traffic-7-bus-b", Scene::Vehicle(11, Side::Seat)),
    (8620, "traffic-8-ice-a", Scene::Vehicle(12, Side::Front)),
    (8652, "traffic-8-ice-b", Scene::Vehicle(12, Side::Seat)),
    (8700, "traffic-9-racer-a", Scene::Vehicle(13, Side::Front)),
    (8732, "traffic-9-racer-b", Scene::Vehicle(13, Side::Seat)),
    (8780, "traffic-91-behind", Scene::Vehicle(9, Side::Behind)),
    (8860, "traffic-92-out", Scene::Vehicle(6, Side::Out)),
    (8940, "traffic-93-all", Scene::Vehicle(0, Side::All)),
    // A depot in every biome: from the air, from the ridge, and at the gate.
    (9040, "base-1-desert-a", Scene::Base(Biome::Desert, 0)),
    (9080, "base-1-desert-b", Scene::Base(Biome::Desert, 1)),
    (9120, "base-1-desert-c", Scene::Base(Biome::Desert, 2)),
    (9240, "base-2-farm-a", Scene::Base(Biome::Farm, 0)),
    (9280, "base-2-farm-b", Scene::Base(Biome::Farm, 1)),
    (9320, "base-2-farm-c", Scene::Base(Biome::Farm, 2)),
    (9440, "base-3-mountain-a", Scene::Base(Biome::Mountain, 0)),
    (9480, "base-3-mountain-b", Scene::Base(Biome::Mountain, 1)),
    (9520, "base-3-mountain-c", Scene::Base(Biome::Mountain, 2)),
    (9640, "base-4-coast-a", Scene::Base(Biome::Coast, 0)),
    (9680, "base-4-coast-b", Scene::Base(Biome::Coast, 1)),
    (9720, "base-4-coast-c", Scene::Base(Biome::Coast, 2)),
    // The first checkpoint. Cars are waiting at it in some of them.
    (9840, "stop-1-above", Scene::Checkpoint(0)),
    (9880, "stop-2-ridge", Scene::Checkpoint(1)),
    (9920, "stop-3-road", Scene::Checkpoint(2)),
    (9960, "stop-4-booth", Scene::Checkpoint(3)),
    (10000, "stop-5-track", Scene::Checkpoint(4)),
    (10060, "stop-6-broken", Scene::Checkpoint(5)),
    (10200, "stop-7-desert", Scene::Lookout(Biome::Desert)),
    (10320, "stop-8-mountain", Scene::Lookout(Biome::Mountain)),
    (10440, "stop-9-coast", Scene::Lookout(Biome::Coast)),
    // The first farm.
    (10540, "farm-01-above", Scene::Farm(0)),
    (10580, "farm-02-hill", Scene::Farm(1)),
    (10620, "farm-03-road", Scene::Farm(2)),
    (10660, "farm-04-corn", Scene::Farm(3)),
    (10700, "farm-05-gate", Scene::Farm(4)),
    (10740, "farm-06-yard", Scene::Farm(5)),
    (10780, "farm-07-barn", Scene::Farm(6)),
    (10820, "farm-08-alarm", Scene::Farm(7)),
    (10860, "farm-09-silo", Scene::Farm(8)),
    (10900, "farm-10-shed", Scene::Farm(9)),
    (10940, "farm-11-house", Scene::Farm(10)),
    (10980, "farm-12-west", Scene::Farm(11)),
    (11080, "farm-13-broken", Scene::Farm(12)),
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
    Biome(Biome, View),
    /// The first depot there, from one of [`BASE_VIEWS`].
    Base(Biome, usize),
    /// From one of [`STOP_VIEWS`].
    Checkpoint(usize),
    /// From one of [`FARM_VIEWS`].
    Farm(usize),
    /// Down from the ridge at the first one there.
    Lookout(Biome),
    /// A car through one of these, or through corn.
    Smash(Option<LooseKind>),
    Corn(f32),
    /// Something with a stranger in it, that stands on the road.
    Vehicle(u8, Side),
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Front,
    Behind,
    /// At the wheel.
    Seat,
    /// Its driver gets out.
    Out,
    /// Not one but all of them, in a row.
    All,
}

/// On the depot's plan: from where, how high up, and what to look at.
const BASE_VIEWS: [(Vec2, f32, Vec2); 3] = [
    (Vec2::new(10.0, -20.0), 45.0, Vec2::new(85.0, 90.0)),
    (Vec2::new(44.0, 12.0), 0.0, Vec2::new(75.0, 110.0)),
    (Vec2::new(78.0, 70.0), 0.0, Vec2::new(66.0, 108.0)),
];

/// The same on the checkpoint's.
const STOP_VIEWS: [(Vec2, f32, Vec2); 6] = [
    (Vec2::new(-70.0, -60.0), 45.0, Vec2::new(0.0, 30.0)),
    (checkpoint::OVERWATCH, 0.0, Vec2::ZERO),
    (Vec2::new(-34.0, -4.0), 0.0, Vec2::new(0.0, 2.0)),
    (Vec2::new(-5.0, -9.5), 0.0, Vec2::new(4.0, 8.0)),
    (Vec2::new(-60.0, 108.0), 0.0, Vec2::new(20.0, 100.0)),
    (Vec2::new(-19.0, -8.0), 0.0, Vec2::new(2.0, 0.0)),
];

/// The same on the farm's.
const FARM_VIEWS: [(Vec2, f32, Vec2); 13] = [
    (Vec2::new(-70.0, -35.0), 42.0, Vec2::new(5.0, 70.0)),
    (Vec2::new(54.0, -37.0), 0.0, Vec2::new(0.0, 72.0)),
    (Vec2::new(-32.0, 3.0), 0.5, Vec2::new(5.0, 60.0)),
    (Vec2::new(-55.0, 50.0), 0.0, Vec2::new(-20.0, 62.0)),
    (Vec2::new(5.0, 26.0), 0.0, Vec2::new(0.0, 70.0)),
    (Vec2::new(-10.0, 45.0), 0.0, Vec2::new(18.0, 75.0)),
    (Vec2::new(0.0, 60.0), 0.0, Vec2::new(0.0, 92.0)),
    (Vec2::new(-3.0, 78.0), 0.0, Vec2::new(4.0, 89.0)),
    (Vec2::new(2.0, 66.0), 0.0, Vec2::new(13.0, 77.0)),
    (Vec2::new(21.0, 48.0), 0.0, Vec2::new(28.0, 62.0)),
    (Vec2::new(-4.0, 42.0), 0.0, Vec2::new(-20.0, 52.0)),
    (Vec2::new(-52.0, 66.5), 0.0, Vec2::new(-10.0, 70.0)),
    (Vec2::new(5.0, 28.0), 0.0, Vec2::new(-4.0, 42.0)),
];

/// Where [`Scene::Vehicle`] is along the road.
const PARKED: f64 = 420.0;

#[derive(Clone, Copy, PartialEq)]
enum View {
    /// Along the road, from the verge.
    Road,
    Above,
    /// The same, halfway into the next biome.
    Change,
    /// In front of a thing.
    Beside(PropKind),
}

/// Where to stand for a picture of a biome, and what to look at.
fn view_of(land: &World, biome: Biome, view: View) -> Option<(f64, f32, f32, Vec3)> {
    let found = |along: &f64| {
        let share = land.mix(*along).share(biome);
        let later = land.mix(*along + 50.0).share(biome);
        match view {
            View::Change => share < 0.6 && share > later,
            _ => share == 1.0 && land.mix(*along + 400.0).share(biome) == 1.0,
        }
    };
    let mut places = (10..4000).map(|i| f64::from(i) * 50.0).filter(found);
    let above = Vec3::new(90.0, -28.0, 0.0);
    match view {
        View::Road => places.next().map(|along| {
            let z = land.lane(along, true) + 5.5;
            (along, z, 0.0, Vec3::new(40.0, 0.5, -3.0))
        }),
        View::Above | View::Change => places.next().map(|along| {
            let z = land.lane(along, true);
            (along, z, 32.0, above)
        }),
        View::Beside(kind) => places.find_map(|along| {
            let (k, _) = split(along);
            let prop = *land.section(k).props.iter().find(|p| p.kind == kind)?;
            let front = Quat::from_rotation_y(prop.yaw) * Vec3::new(9.0, 0.0, -24.0);
            let along = section_start(k) + f64::from(prop.at.x + front.x);
            Some((along, prop.at.y + front.z, 0.0, -front + Vec3::Y * 4.0))
        }),
    }
}

/// The first of these things along the road, or the first corn: how far along
/// it is, and its Z.
fn first_of(land: &World, kind: Option<LooseKind>) -> Option<(f64, f32)> {
    (1..400).find_map(|k| {
        let start = section_start(k);
        if let Some(kind) = kind {
            let thing = land.section(k).loose.iter().find(|l| l.kind == kind)?.at;
            return Some((start + f64::from(thing.x), thing.y));
        }
        if land.site(k, &Origin::default()).is_some() {
            return None;
        }
        // Tiles near the road, and three patches of corn in a row.
        (0..20).find_map(|i| {
            let along = start + f64::from(i) * f64::from(TILE);
            let tile = tile_at(along, land.lane(along, true));
            (-1..=1).find_map(|j| {
                let tile = tile + IVec2::Y * j;
                let corn = land.crops(tile).into_iter();
                let corn: Vec<_> = corn
                    .filter(|c| c.0 == Field::Corn)
                    .map(|c| c.1.translation)
                    .collect();
                let first = corn.iter().find(|a| {
                    let next = |far: f32| Vec2::new(a.x + far, a.z);
                    let there = |at: Vec2| corn.iter().any(|b| b.xz().distance(at) < 1.0);
                    there(next(PATCH)) && there(next(PATCH * 2.0))
                })?;
                let start = f64::from(tile.x) * f64::from(TILE);
                let z = tile.y as f32 * TILE + first.z;
                Some((start + f64::from(first.x + PATCH), z))
            })
        })
    })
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
        (surface::plugin, detail::plugin, fade::plugin, scene::plugin),
        player::plugin,
        cars::plugin,
        depot::plugin,
        (highway::plugin, crate::smash::plugin),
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
    mut cars: Query<(&mut Car, &Transform, Entity)>,
    guards: Query<(&Guard, &Transform)>,
    mut busy: ResMut<Traffic>,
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
            let start = frame as usize - took.len();
            let mut slow: Vec<_> = took.iter().enumerate().filter(|t| *t.1 > 16.0).collect();
            slow.sort_by(|a, b| b.1.total_cmp(a.1));
            let slow = slow.iter().take(12);
            let slow: Vec<_> = slow.map(|(i, ms)| (start + i, ms.round())).collect();
            info!("slow frames, by number: {slow:?}");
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
    // Nobody drives through a picture, except of the road.
    busy.0 = f32::from(matches!(scene, Scene::Road { .. }));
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
                    let rocks = plan::plants(site.biome)
                        .into_iter()
                        .filter(|p| p.0 == Plant::Rock);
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
                acts.write(Act::SmashGate { base: 0, gate: 0 });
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
        Scene::Biome(biome, view) => {
            if seat.0.is_some() {
                requests.write(SeatRequest::Leave);
            }
            if let Some((along, z, up, look)) = view_of(&land, *biome, *view) {
                let at = land.on_ground(along, z, &origin) + Vec3::Y * up;
                for mut fp in &mut players {
                    fp.put(at, at + Vec3::Y * 1.7 + look);
                }
            }
            None
        }
        Scene::Base(biome, view) => {
            if seat.0.is_some() {
                requests.write(SeatRequest::Leave);
            }
            let site = (0..400)
                .filter_map(|k| land.site(k, &origin))
                .find(|s| s.kind == BaseKind::Depot && s.biome == *biome);
            let (from, up, to) = BASE_VIEWS[*view];
            for mut fp in &mut players {
                if let Some(site) = site {
                    fp.put(site.on_ground(from) + Vec3::Y * up, site.on_ground(to));
                }
            }
            None
        }
        Scene::Checkpoint(_) | Scene::Lookout(_) | Scene::Farm(_) => {
            if seat.0.is_some() {
                requests.write(SeatRequest::Leave);
            }
            let (biome, view) = match scene {
                Scene::Lookout(biome) => (Some(*biome), 1),
                Scene::Checkpoint(view) | Scene::Farm(view) => (None, *view),
                _ => unreachable!(),
            };
            let (kind, views, broken): (_, &[_], &[u8]) = match scene {
                Scene::Farm(_) => (BaseKind::Farm, &FARM_VIEWS, &[0, 5, 6, 7]),
                _ => (BaseKind::Checkpoint, &STOP_VIEWS, &[0, 1]),
            };
            let mut sites = (0..400).filter_map(|k| land.site(k, &origin));
            let site = sites.find(|s| s.kind == kind && biome.is_none_or(|b| s.biome == b));
            let (from, up, to) = views[view];
            if view + 1 == views.len() && frame + 25 == *due {
                for gate in broken {
                    acts.write(Act::SmashGate {
                        base: 0,
                        gate: *gate,
                    });
                }
            }
            for mut fp in &mut players {
                if let Some(site) = site {
                    let on = |at: Vec2| land.on_site(&site, at, &origin);
                    fp.put(on(from) + Vec3::Y * up, on(to) + Vec3::Y);
                }
            }
            None
        }
        Scene::Smash(kind) => {
            if seat.0.is_some() {
                requests.write(SeatRequest::Leave);
            }
            if let Some((along, z)) = first_of(&land, *kind) {
                let at = land.on_ground(along, z, &origin);
                for mut fp in &mut players {
                    let from = land.on_ground(along + 7.0, z + 6.0, &origin) + Vec3::Y * 2.0;
                    fp.put(from, at + Vec3::Y * 0.7);
                }
                const SPEED: f32 = 22.0;
                let car = cars.iter().find(|c| !course::is_here(c.1.translation));
                if frame + 38 == *due
                    && let Some((_, _, car)) = car
                {
                    let from = land.on_ground(along - 13.0, z, &origin);
                    let way = (at - from).normalize();
                    commands.entity(car).insert((
                        Position(from + Vec3::Y * (RIDE_HEIGHT + 0.1)),
                        Rotation(Transform::default().looking_to(way, Vec3::Y).rotation),
                        LinearVelocity(way * SPEED),
                    ));
                }
            }
            None
        }
        Scene::Corn(far) => {
            if seat.0.is_some() {
                requests.write(SeatRequest::Leave);
            }
            if let Some((along, z)) = first_of(&land, None) {
                // Moves until the end, so that something always changes.
                let along = along - f64::from(*far + (*due - frame).min(30) as f32 * 0.5);
                let from = land.on_ground(along, z, &origin) + Vec3::Y * 3.0;
                for mut fp in &mut players {
                    fp.put(from, from + Vec3::new(20.0, -1.5, 6.0));
                }
            }
            None
        }
        Scene::Vehicle(look, side) => {
            let there = cars.iter().find(|c| c.0.id >= 100).map(|c| c.0.look);
            let sits = seat.0.is_some_and(|s| s.1.look == *look);
            if seat.0.is_some() && !(sits && *side == Side::Seat) {
                requests.write(SeatRequest::Leave);
            }
            if *side == Side::Seat && !sits && there == Some(*look) {
                options.chase = false;
                requests.write(SeatRequest::Take {
                    car: 100 + look,
                    seat: Seat::Driver,
                });
            }
            let looks: Vec<u8> = match side {
                Side::All => (ride::PICKUP..ride::LOOKS as u8).collect(),
                _ => vec![*look],
            };
            // Another one than before, once the ground is there.
            let fresh = *side == Side::All && cars.iter().filter(|c| c.0.id >= 100).count() < 9;
            if frame + 50 > *due && (there != Some(looks[0]) || fresh) && frame.is_multiple_of(4) {
                for car in cars.iter().filter(|c| c.0.id >= 100 || c.0.stranger) {
                    commands.entity(car.2).despawn();
                }
                for (i, look) in looks.iter().enumerate() {
                    let along = PARKED + i as f64 * 9.0;
                    let id = 100 + look;
                    let car =
                        traffic::put_one(&mut commands, &land, &origin, id, *look, along, true);
                    // Stands still.
                    commands
                        .entity(car)
                        .remove::<fleet::AutoPilot>()
                        .insert(LinearVelocity(Vec3::ZERO));
                }
            }
            let at = cars.iter().find(|c| c.0.id >= 100).map(|c| *c.1);
            if *side == Side::Out && frame + 34 == *due {
                for (mut car, ..) in &mut cars {
                    car.stranger &= car.id < 100;
                }
            }
            for mut fp in &mut players {
                let Some(at) = at else {
                    let near = land.on_ground(PARKED, land.lane(PARKED, true) + 6.0, &origin);
                    fp.put(near, near + Vec3::X);
                    continue;
                };
                let ride = ride::ride(looks[0]);
                let long = ride.half.y;
                let place = |x: f32, y: f32, z: f32| at * Vec3::new(x, y - RIDE_HEIGHT, z);
                let (from, to) = match side {
                    Side::Front => (
                        place(-2.6 - long * 0.45, 0.2, -long - 2.0),
                        place(0.0, ride.height * 0.45, -long * 0.15),
                    ),
                    Side::Behind => (
                        place(2.6 + long * 0.45, 0.6, long + 2.0),
                        place(0.0, ride.height * 0.45, long * 0.15),
                    ),
                    // Only until the seat is taken.
                    Side::Seat => (place(-3.0, 0.2, 0.0), Vec3::ZERO),
                    Side::Out => (place(-9.0, 1.0, -7.0), place(-2.0, 0.8, 0.0)),
                    Side::All => (place(-13.0, 4.0, -6.0), place(0.0, 0.0, -26.0)),
                };
                fp.put(from, to);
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
        if let Some((car, ..)) = car {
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
    cars: Query<(&Transform, &LinearVelocity), With<Car>>,
    mut input: ResMut<DriverInput>,
    mut trigger: ResMut<Trigger>,
    mut honks: MessageWriter<Honk>,
    mut count: Local<u32>,
) {
    // So that everybody on the highway makes way.
    *count += 1;
    if seat.drives().is_some() && count.is_multiple_of(45) {
        honks.write(Honk);
    }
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
