//! `tsb --pictures DIR`: play a short scene by itself, without a window, and
//! save pictures of it. For looking at models and views on a machine without a
//! screen (there, set VK_ICD_FILENAMES to $TSB_SOFTWARE_VULKAN). It also says
//! how long the frames took, which on a Deck hints at how the game will run.

use crate::player::Options;
use crate::{cars, menu, perf, player, scene};
use bevy::app::ScheduleRunnerPlugin;
use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::time::TimeUpdateStrategy;
use bevy::winit::WinitPlugin;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tsb_net::{NetCommand, NetPlugin};
use tsb_sim::range::Trigger;
use tsb_sim::{Car, DriverInput, MySeat, Seat, SeatRequest, SimPlugin, autopilot, fleet};

/// Frame number, file name, and what happens before it.
const SCRIPT: [(u32, &str, Scene); 7] = [
    (90, "1-yard", Scene::Walk),
    (150, "2-driver", Scene::Drive { chase: false }),
    (420, "3-driving", Scene::Drive { chase: false }),
    (600, "4-behind", Scene::Drive { chase: true }),
    (760, "5-behind", Scene::Drive { chase: true }),
    (860, "6-gunner", Scene::Gun),
    (960, "7-gunner", Scene::Gun),
];

#[derive(Clone, Copy, PartialEq)]
enum Scene {
    Walk,
    Drive { chase: bool },
    Gun,
}

#[derive(Resource)]
struct Studio {
    folder: PathBuf,
    image: Handle<Image>,
    frame: u32,
    /// How long each frame took, in milliseconds.
    took: Vec<f32>,
    last: Instant,
}

pub fn run(folder: &str) -> AppExit {
    let _ = std::fs::create_dir_all(folder);
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: bevy::window::ExitCondition::DontExit,
                ..default()
            })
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
        image,
        frame: 0,
        took: Vec::new(),
        last: Instant::now(),
    })
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_micros(
        16_667,
    )))
    .init_resource::<menu::Menu>()
    .add_plugins((
        NetPlugin(tsb_net::Options::new(None)),
        SimPlugin,
        scene::plugin,
        player::plugin,
        cars::plugin,
        perf::plugin,
    ))
    .add_systems(PostStartup, aim_camera)
    .add_systems(Update, act.before(fleet::CarSystems))
    .add_systems(PreUpdate, steer)
    .run()
}

fn aim_camera(mut commands: Commands, studio: Res<Studio>, cameras: Query<Entity, With<Camera3d>>) {
    for camera in &cameras {
        commands
            .entity(camera)
            .insert(RenderTarget::Image(studio.image.clone().into()));
    }
    commands.write_message(NetCommand::Host);
}

fn act(
    mut commands: Commands,
    mut studio: ResMut<Studio>,
    seat: Res<MySeat>,
    mut options: ResMut<Options>,
    mut requests: MessageWriter<SeatRequest>,
    mut exit: MessageWriter<AppExit>,
) {
    studio.frame += 1;
    let took = studio.last.elapsed().as_secs_f32() * 1000.0;
    studio.last = Instant::now();
    studio.took.push(took);
    let frame = studio.frame;
    let Some((due, name, scene)) = SCRIPT.iter().find(|s| s.0 >= frame) else {
        // The last picture takes a moment to arrive.
        if frame > SCRIPT[SCRIPT.len() - 1].0 + 60 {
            // Without the start, when everything is still being loaded.
            let mut took = studio.took.split_off(120);
            took.sort_by(f32::total_cmp);
            let at = |q: f32| took[((took.len() - 1) as f32 * q) as usize];
            info!(
                "frames: {:.1} ms median, {:.1} ms 95%, {:.1} ms 99%",
                at(0.5),
                at(0.95),
                at(0.99)
            );
            exit.write(AppExit::Success);
        }
        return;
    };
    let wanted = match scene {
        Scene::Walk => None,
        Scene::Drive { chase } => {
            options.chase = *chase;
            Some(Seat::Driver)
        }
        Scene::Gun => Some(Seat::Gunner),
    };
    if let Some(wanted) = wanted
        && seat.0.map(|s| s.2) != Some(wanted)
    {
        requests.write(SeatRequest::Take {
            car: 0,
            seat: wanted,
        });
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
    cars: Query<(&Transform, &avian3d::prelude::LinearVelocity), With<Car>>,
    mut input: ResMut<DriverInput>,
    mut trigger: ResMut<Trigger>,
) {
    if let Some((at, velocity)) = seat.drives().and_then(|c| cars.get(c).ok()) {
        input.0 = autopilot::follow_track(at, velocity.0);
    }
    trigger.0 = false;
}
