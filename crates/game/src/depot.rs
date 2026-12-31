//! The fuel depot as seen: its land, buildings and guards, made of plain
//! blocks for now, and the local player's hands and guns.

use crate::cars::Shake;
use crate::model::{self, Part};
use crate::player::{EYE_HEIGHT, FirstPerson};
use crate::scene::Paint;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use tsb_net::{LocalPlayer, Origin};
use tsb_sim::course::{Plant, random};
use tsb_sim::depot::{self, Depot, Kind, Of};
use tsb_sim::fight::{Arms, Gun, Life, Slash};
use tsb_sim::guards::{Guard, Mood};
use tsb_sim::land::{SECTION, split};
use tsb_sim::{Fired, Land, MySeat};

/// A depot is drawn when it is this close. The fog hides the rest.
const SEEN: f32 = 480.0;
const SEEN_KEEP: f32 = 560.0;

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, (setup, make_hands))
        .add_systems(
            Update,
            (draw_depots, show_what_stands, dress_guards, pose_guards).chain(),
        )
        .add_systems(Update, move_hands.after(tsb_sim::fight::FightSystems));
}

/// Shown while this part of the depot stands, or once it is broken.
#[derive(Component, Clone, Copy)]
struct Shows {
    kind: Kind,
    broken: bool,
}

/// All depots look the same.
#[derive(Resource)]
struct DepotLook {
    /// With whether it casts a shadow.
    always: Vec<(Mesh3d, bool)>,
    parts: Vec<(Shows, Mesh3d)>,
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    let mut look = DepotLook {
        always: vec![(Mesh3d(meshes.add(ground())), false)],
        parts: Vec::new(),
    };
    let (mut standing, mut bushes) = (Part::default(), Part::default());
    let bank = depot::bank();
    standing.add(&model::dirt_bank(&bank), bank.at);
    let [pine, rock, bush] = [model::pine(), model::rock(), model::bush()];
    for (plant, at) in depot::plants() {
        match plant {
            Plant::Pine => standing.add(&pine, at),
            Plant::Rock => standing.add(&rock, at),
            Plant::Bush => bushes.add(&bush, at),
        };
    }
    look.always
        .push((Mesh3d(meshes.add(bushes.build())), false));
    for solid in depot::solids() {
        let mut own = Part::default();
        let breaks = matches!(solid.kind, Kind::Gate | Kind::Tank(_) | Kind::Tower);
        let part = if breaks { &mut own } else { &mut standing };
        build(part, solid.kind, solid.at, solid.size);
        if breaks {
            let shows = Shows {
                kind: solid.kind,
                broken: false,
            };
            look.parts.push((shows, Mesh3d(meshes.add(own.build()))));
        }
    }
    trimmings(&mut standing);
    look.always
        .push((Mesh3d(meshes.add(standing.build())), true));

    let mut ladder = Part::default();
    let foot = depot::place(depot::TOWER, 0.0);
    let (x, z) = (foot.x, foot.z);
    for s in [-0.3, 0.3] {
        ladder.bar(DARK, [x + s, 0.0, z - 2.6], [x + s, 5.8, z - 2.6], 0.04);
    }
    for i in 1..14 {
        let y = i as f32 * 0.4;
        ladder.bar(DARK, [x - 0.3, y, z - 2.6], [x + 0.3, y, z - 2.6], 0.03);
    }
    for (a, b) in [
        ((-2.4, -2.4), (2.4, -2.4)),
        ((2.4, -2.4), (2.4, 2.4)),
        ((2.4, 2.4), (-2.4, 2.4)),
        ((-2.4, 2.4), (-2.4, -2.4)),
    ] {
        for up in [5.45, 5.9] {
            ladder.bar(STEEL, [x + a.0, up, z + a.1], [x + b.0, up, z + b.1], 0.03);
        }
        ladder.bar(
            STEEL,
            [x + a.0, 5.0, z + a.1],
            [x + a.0, 5.9, z + a.1],
            0.04,
        );
    }
    let mut spawn = |part: &Part, kind, broken| {
        let mesh = Mesh3d(meshes.add(part.build()));
        look.parts.push((Shows { kind, broken }, mesh));
    };
    spawn(&ladder, Kind::Tower, false);

    // What is left of things.
    let mut fallen = Part::default();
    for i in 0..9 {
        let r = |salt| random(i, 5, salt);
        let at = Transform::from_xyz(
            x + (r(1) - 0.5) * 6.0,
            0.12 + r(2) * 0.3,
            z + (r(3) - 0.5) * 6.0,
        )
        .with_rotation(Quat::from_euler(EulerRot::YXZ, r(4) * 6.0, 0.2, r(5) * 0.4));
        fallen.block(WOOD, Vec3::new(0.3, 0.25, 2.0 + 2.5 * r(6)), at);
    }
    spawn(&fallen, Kind::Tower, true);
    for (i, at) in depot::TANKS.into_iter().enumerate() {
        let p = depot::place(at, 0.0);
        let mut wreck = Part::default();
        let flat = Transform::from_translation(p + Vec3::Y * 0.04);
        wreck.cone("35302b", 5.5, 5.5, 0.08, 14, flat);
        for k in 0..9 {
            let a = k as f32 / 9.0 * std::f32::consts::TAU;
            let tall = 0.3 + random(k, i as i32, 9) * 1.1;
            let at = Transform::from_translation(
                p + Vec3::new(a.cos(), 0.0, a.sin()) * 2.4 + Vec3::Y * tall / 2.0,
            )
            .with_rotation(Quat::from_euler(EulerRot::YXZ, -a, 0.0, -0.25));
            wreck.block("4a3a30", Vec3::new(0.08, tall, 1.5), at);
        }
        spawn(&wreck, Kind::Tank(i as u8), true);
    }
    let mut bent = Part::default();
    for s in [-1.0, 1.0] {
        let at = Transform::from_translation(depot::place(Vec2::new(75.0 + s * 4.9, 100.5), 0.75))
            .with_rotation(Quat::from_euler(EulerRot::YXZ, s * 1.2, 0.9, 0.0));
        bent.block(RED, Vec3::new(0.12, 2.0, 0.12), at);
        bent.block(STEEL, Vec3::new(3.4, 0.1, 0.1), at);
    }
    spawn(&bent, Kind::Gate, true);
    commands.insert_resource(look);
}

fn draw_depots(
    mut commands: Commands,
    look: Res<DepotLook>,
    paint: Res<Paint>,
    land: Res<Land>,
    origin: Res<Origin>,
    camera: Query<&Transform, With<Camera3d>>,
    old: Query<(Entity, &Of), With<Drawn>>,
    mut seed: Local<u32>,
) {
    let Ok(camera) = camera.single() else { return };
    let at = camera.translation;
    let new_map = std::mem::replace(&mut *seed, land.seed) != land.seed;
    let mut there = Vec::new();
    for (entity, of) in &old {
        let site = land.site(of.0, &origin);
        if new_map || site.is_none_or(|s| s.distance(at) > SEEN_KEEP) {
            commands.entity(entity).despawn();
        } else {
            there.push(of.0);
        }
    }
    let along = origin.along(at.x);
    let (from, _) = split(along - f64::from(SECTION));
    for k in from..from + 3 {
        let site = land.site(k, &origin);
        let Some(site) = site.filter(|s| s.distance(at) < SEEN && !there.contains(&k)) else {
            continue;
        };
        let paint = MeshMaterial3d(paint.0.clone());
        commands
            .spawn((Drawn, Of(k), site.transform(), Visibility::default()))
            .with_children(|c| {
                for (mesh, shadow) in &look.always {
                    let mut part = c.spawn((mesh.clone(), paint.clone()));
                    if !shadow {
                        part.insert(NotShadowCaster);
                    }
                }
                for (shows, mesh) in &look.parts {
                    c.spawn((*shows, Of(k), mesh.clone(), paint.clone()));
                }
            });
    }
}

/// The root of a drawn depot.
#[derive(Component)]
struct Drawn;

const DARK: &str = "2f3436";
const STEEL: &str = "7b827f";
const WOOD: &str = "8f6a43";
const WHITE: &str = "e9e4d6";
const RED: &str = "bf4330";
const YELLOW: &str = "e3b23c";

fn build(p: &mut Part, kind: Kind, at: Vec3, size: Vec3) {
    let place = Transform::from_translation(at);
    let mut block = |colour: &str| {
        p.block(colour, size, place);
    };
    match kind {
        Kind::Office => block("a4785f"),
        Kind::Garage => block("76836d"),
        Kind::Blue => block("44709a"),
        Kind::Red => block("a8553d"),
        Kind::Crate => block("a9814b"),
        Kind::Tower => block(WOOD),
        Kind::Concrete => block("b7b3a6"),
        Kind::Asphalt => block("55565a"),
        Kind::Stash(_) => {
            block("55613f");
            let lid = Vec3::new(size.x + 0.06, 0.1, size.z + 0.06);
            p.block(
                YELLOW,
                lid,
                place * Transform::from_xyz(0.0, size.y / 2.0, 0.0),
            );
        }
        Kind::AlarmBox => {
            block(YELLOW);
            let lamp = Transform::from_translation(at + Vec3::Y * (size.y / 2.0 + 0.1));
            p.cone(RED, 0.12, 0.08, 0.22, 8, lamp);
        }
        Kind::Tank(_) => {
            let r = depot::TANK_RADIUS;
            p.cone(WHITE, r, r, size.y, 18, place);
            for y in [-1.2, 0.9] {
                let band = place * Transform::from_xyz(0.0, y, 0.0);
                p.cone(RED, r + 0.03, r + 0.03, 0.5, 18, band);
            }
        }
        // See-through: posts and wires.
        Kind::Fence | Kind::Gate => {
            let long = if size.x > size.z { Vec3::X } else { Vec3::Z };
            let half = size.dot(long) / 2.0;
            let foot = at.with_y(0.0);
            let (post, wire) = if kind == Kind::Gate {
                (RED, RED)
            } else {
                (DARK, "8d9391")
            };
            let posts = (half * 2.0 / 3.0).round().max(1.0) as i32;
            for i in 0..=posts {
                let to = foot + long * (i as f32 / posts as f32 * 2.0 - 1.0) * half;
                let thick = Vec3::new(0.09, 2.3, 0.09);
                p.block(
                    post,
                    thick,
                    Transform::from_translation(to + Vec3::Y * 1.15),
                );
            }
            for i in 0..6 {
                let up = Vec3::Y * (0.25 + i as f32 * 0.39);
                let (a, b) = (foot - long * half + up, foot + long * half + up);
                let thick = if kind == Kind::Gate { 0.035 } else { 0.014 };
                p.bar(wire, a.to_array(), b.to_array(), thick);
            }
        }
    }
}

/// What nobody can bump into: lines on the road, and a sign.
fn trimmings(p: &mut Part) {
    for i in -20..80 {
        let at = Vec2::new(i as f32 * 6.0 + 60.0, 74.0);
        if !(-56.0..264.0).contains(&at.x) {
            continue;
        }
        let ends = [-1.3, 1.3].map(|d| depot::on_ground(at + Vec2::X * d));
        let level = |v: Vec3| Vec3::new(v.x, v.y.max(0.0), v.z);
        let ends = ends.map(level);
        let line = Transform::from_translation((ends[0] + ends[1]) / 2.0 + Vec3::Y * 0.03)
            .looking_to(ends[1] - ends[0], Vec3::Y);
        p.block("e6d9a8", Vec3::new(0.18, 0.03, 2.6), line);
    }
    let sign = depot::place(Vec2::new(66.0, 90.0), 0.0);
    for s in [-1.4, 1.4] {
        let (x, z) = (sign.x + s, sign.z);
        p.bar(DARK, [x, 0.0, z], [x, 3.4, z], 0.07);
    }
    let board = Transform::from_translation(sign + Vec3::Y * 2.8);
    p.block(RED, Vec3::new(3.4, 1.3, 0.12), board);
    p.block(WHITE, Vec3::new(2.9, 0.25, 0.16), board);
}

fn ground() -> Mesh {
    let mut p = Part::default();
    for (i, corners) in depot::triangles().into_iter().enumerate() {
        let middle = (corners[0] + corners[1] + corners[2]) / 3.0;
        let at = Vec2::new(middle.x, -middle.z);
        let pick = |colours: [&str; 3]| {
            let r = random(i as i32, 0, 56);
            model::paint(colours[(r * 3.0) as usize % 3])
        };
        let normal = (corners[1] - corners[0])
            .cross(corners[2] - corners[0])
            .normalize_or(Vec3::Y);
        let colour = if (depot::ROAD.0..depot::ROAD.1).contains(&at.y) && depot::in_gully(at) < 0.05
        {
            pick(["55565a", "525357", "58595d"])
        } else if depot::in_gully(at) > 0.1 {
            pick(["9c7c52", "94754d", "a48458"])
        } else if depot::YARD.contains(at) {
            pick(["cbbd9c", "c6b796", "d0c2a2"])
        } else if (71.0..79.0).contains(&at.x) && (80.0..98.0).contains(&at.y) {
            pick(["bfa474", "b99e6e", "c4a97a"])
        } else if normal.y < 0.8 {
            pick(["a78a5c", "9f8356", "ae9163"])
        } else {
            pick(["d6bf8f", "d0b988", "dbc596"])
        };
        p.triangle(colour, corners);
    }
    p.build()
}

fn show_what_stands(depots: Query<&Depot>, mut parts: Query<(&Shows, &Of, &mut Visibility)>) {
    for (shows, of, mut visible) in &mut parts {
        let depot = depots.iter().find(|d| d.section == of.0);
        let depot = depot.copied().unwrap_or_default();
        visible.set_if_neq(if depot.stands(shows.kind) != shows.broken {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[derive(Component)]
struct GuardBody;

/// Over a guard's head: yellow while they wonder, red once they know.
#[derive(Component)]
struct Mark;

#[derive(Resource)]
struct GuardLook {
    body: Handle<Mesh>,
    mark: Handle<Mesh>,
    wonders: Handle<StandardMaterial>,
    knows: Handle<StandardMaterial>,
    runs: Handle<StandardMaterial>,
}

fn dress_guards(
    mut commands: Commands,
    paint: Res<Paint>,
    look: Res<GuardLook>,
    new: Query<Entity, (With<Guard>, With<Transform>, Without<Visibility>)>,
) {
    for guard in &new {
        commands
            .entity(guard)
            .insert(Visibility::default())
            .with_children(|c| {
                c.spawn((
                    GuardBody,
                    Mesh3d(look.body.clone()),
                    MeshMaterial3d(paint.0.clone()),
                ));
                c.spawn((
                    Mark,
                    Mesh3d(look.mark.clone()),
                    MeshMaterial3d(look.wonders.clone()),
                    NotShadowCaster,
                    Visibility::Hidden,
                    Transform::from_xyz(0.0, 2.25, 0.0),
                ));
            });
    }
}

fn pose_guards(
    time: Res<Time>,
    look: Res<GuardLook>,
    guards: Query<(&Guard, &Children)>,
    mut bodies: Query<&mut Transform, (With<GuardBody>, Without<Mark>)>,
    mut marks: Query<
        (
            &mut Transform,
            &mut Visibility,
            &mut MeshMaterial3d<StandardMaterial>,
        ),
        With<Mark>,
    >,
) {
    for (guard, children) in &guards {
        for child in children {
            if let Ok(mut at) = bodies.get_mut(*child) {
                let dead = guard.mood == Mood::Dead;
                let goal = if dead {
                    // On the back, not half in the ground.
                    Transform::from_xyz(0.0, 0.2, 0.6)
                        .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2))
                } else {
                    Transform::default()
                };
                if *at != goal {
                    let ease = 1.0 - (-9.0 * time.delta_secs()).exp();
                    at.rotation = at.rotation.slerp(goal.rotation, ease);
                    at.translation = at.translation.lerp(goal.translation, ease);
                }
            }
            if let Ok((mut at, mut visible, mut material)) = marks.get_mut(*child) {
                let (size, colour) = match guard.mood {
                    Mood::Dead | Mood::Riding => (0.0, &look.wonders),
                    Mood::Fighting => (1.0, &look.knows),
                    Mood::Alarm => (1.2, &look.runs),
                    _ => (f32::from(guard.notice) / 10.0, &look.wonders),
                };
                visible.set_if_neq(if size > 0.05 {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
                at.scale = Vec3::splat(0.35 + 0.65 * size);
                at.rotate_y(time.delta_secs() * 2.0);
                if material.0 != *colour {
                    material.0 = colour.clone();
                }
            }
        }
    }
}

/// The local player's gun, in front of the camera.
#[derive(Component)]
struct InHand(Gun);

#[derive(Component)]
struct Knife;

fn make_hands(
    mut commands: Commands,
    paint: Res<Paint>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    cameras: Query<Entity, With<FirstPerson>>,
) {
    let mut glow = |hex| {
        materials.add(StandardMaterial {
            unlit: true,
            fog_enabled: false,
            ..StandardMaterial::from(model::paint(hex))
        })
    };
    let mut mark = Part::default();
    mark.cone("ffffff", 0.02, 0.13, 0.26, 4, Transform::default());
    commands.insert_resource(GuardLook {
        body: meshes.add(model::guard()),
        mark: meshes.add(mark.build()),
        wonders: glow("ffd23c"),
        knows: glow("ff3a24"),
        runs: glow("ff8a1e"),
    });
    let paint = MeshMaterial3d(paint.0.clone());
    for camera in &cameras {
        commands
            .entity(camera)
            .insert(Visibility::default())
            .with_children(|c| {
                for (gun, mesh) in [
                    (Gun::Auto, model::automatic(true)),
                    (Gun::Rifle, model::rifle(true)),
                    (Gun::Pistol, model::pistol()),
                ] {
                    c.spawn((
                        InHand(gun),
                        Mesh3d(meshes.add(mesh)),
                        paint.clone(),
                        NotShadowCaster,
                        NotShadowReceiver,
                        Visibility::Hidden,
                    ));
                }
                c.spawn((
                    Knife,
                    Mesh3d(meshes.add(model::knife())),
                    paint.clone(),
                    NotShadowCaster,
                    NotShadowReceiver,
                    Visibility::Hidden,
                ));
            });
    }
}

fn move_hands(
    time: Res<Time>,
    arms: Res<Arms>,
    seat: Res<MySeat>,
    me: Query<Option<&Life>, With<LocalPlayer>>,
    eyes: Query<&FirstPerson>,
    mut fired: MessageReader<Fired>,
    mut slashes: MessageReader<Slash>,
    mut shake: ResMut<Shake>,
    mut kick: Local<f32>,
    mut swing: Local<f32>,
    mut hands: Query<(&InHand, &mut Transform, &mut Visibility), Without<Knife>>,
    mut knife: Query<(&mut Transform, &mut Visibility), With<Knife>>,
) {
    let dt = time.delta_secs();
    for shot in fired.read().filter(|f| f.gun != Gun::Car) {
        let strong = if shot.gun == Gun::Rifle { 1.0 } else { 0.35 };
        *kick = (*kick + strong).min(1.2);
        shake.0 = shake.0.max(strong * 0.2);
    }
    *kick *= (-11.0 * dt).exp();
    if slashes.read().count() > 0 {
        *swing = 1.0;
    }
    *swing = (*swing - dt * 3.2).max(0.0);
    let Ok(eyes) = eyes.single() else { return };
    let life = me.single().ok().flatten();
    let on_foot = seat.0.is_none() && life.is_some();
    for (gun, mut at, mut visible) in &mut hands {
        let zoom = eyes.zoom();
        let held = gun.0 == arms.held;
        // Nothing but the scope once looking through it.
        let scoped = gun.0 == Gun::Rifle && zoom > 0.7;
        visible.set_if_neq(if on_foot && held && !scoped {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        let hip = Vec3::new(0.2, -0.2, -0.42);
        let aimed = Vec3::new(0.0, -0.127, -0.36);
        let reload = if arms.reloading > 0.0 {
            (arms.reloading / arms.held.reload() * std::f32::consts::PI).sin()
        } else {
            (arms.wait * 0.5).min(0.15) * f32::from(arms.held == Gun::Auto)
        };
        let bob = eyes.stride().sin() * 0.008 * (1.0 - zoom);
        at.translation = hip.lerp(aimed, zoom)
            + Vec3::new(bob, bob.abs() - 0.16 * reload - 0.1 * *swing, 0.05 * *kick);
        at.rotation = Quat::from_rotation_x(0.07 * *kick - 0.7 * reload)
            * Quat::from_rotation_z(0.4 * reload);
    }
    for (mut at, mut visible) in &mut knife {
        visible.set_if_neq(if on_foot && *swing > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        let t = 1.0 - *swing;
        at.translation = Vec3::new(-0.35 + 0.6 * t, -0.18 + 0.1 * (t * 3.0).sin(), -0.55);
        at.rotation = Quat::from_rotation_y(0.9 - 1.8 * t);
    }
}

/// Where somebody lies who is down, given their eyes.
pub fn lying(eyes: Vec3, yaw: f32) -> Transform {
    let turn = Quat::from_rotation_y(yaw);
    Transform::from_translation(eyes - Vec3::Y * 0.2 + turn * Vec3::Z * EYE_HEIGHT)
        .with_rotation(turn * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
}
