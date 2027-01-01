//! Things along the road to drive through, and crops to drive over. All of it
//! is only for show: nothing here slows a car down, and every device works it
//! out for itself from where the cars are.

use crate::detail::Detail;
use crate::highway::CROPS;
use crate::scenery;
use crate::surface::{Paint, Surface};
use bevy::light::NotShadowCaster;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use tsb_net::{MyView, Origin, Player, Shown};
use tsb_sim::base::{Base, Kind, Site};
use tsb_sim::car::RIDE_HEIGHT;
use tsb_sim::course::random;
use tsb_sim::fleet::CarSystems;
use tsb_sim::land::{Field, LooseKind, PATCH, TILE};
use tsb_sim::{Car, GRAVITY, MySeat, Wheels, course};

/// Slower than this, a car only leans on things.
const FAST: f32 = 2.5;
/// A car reaches this much further than it is wide and long.
const MORE: f32 = 0.1;
/// Crops are pressed flat in squares of this size.
const SQUARE: f32 = 2.0;
const MOST_BITS: usize = 160;
/// Forget what happened this many tiles away, and further.
const FORGET: i32 = 12;

pub fn plugin(app: &mut App) {
    app.add_message::<Smash>()
        .add_systems(Startup, load)
        .add_systems(
            Update,
            (hit, splinter, press, fly, forget_far)
                .chain()
                .after(CarSystems),
        );
}

/// Something was driven through, for the ears.
#[derive(Message, Clone, Copy)]
pub struct Smash {
    pub at: Vec3,
    /// From 0 to 1.
    pub hard: f32,
}

/// A tile and the number of a thing on it, or of a square of crops.
type Place = (IVec2, usize);

/// What has been hit, for as long as it is near, and the models.
#[derive(Resource)]
pub struct Smashed {
    gone: HashSet<Place>,
    /// Which small squares of which patch are flat, as bits.
    pressed: HashMap<Place, u16>,
    loose: [Detail; LooseKind::ALL.len()],
    bits: [[Handle<Mesh>; 2]; LooseKind::ALL.len()],
    /// In the order of [`CROPS`].
    patches: [Detail; 3],
    squares: [Detail; 3],
    flat: [Handle<Mesh>; 3],
    straw: [Handle<Mesh>; 3],
    /// Long pieces of a fence.
    planks: [Handle<Mesh>; 2],
}

/// Still standing.
#[derive(Component)]
struct Loose {
    place: Place,
    kind: LooseKind,
}

/// A patch of crops, whole or in small squares.
#[derive(Component)]
struct Patch {
    place: Place,
    field: usize,
}

/// Through the air, over ground at this height.
#[derive(Component)]
struct Flying {
    velocity: Vec3,
    spin: Vec3,
    ground: f32,
    /// Seconds left.
    left: f32,
    size: f32,
}

fn load(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    let loose =
        LooseKind::ALL.map(|kind| Detail::new(&mut meshes, |fine| scenery::loose(kind, fine)));
    let mut crop = |wide| CROPS.map(|field| Detail::of(&mut meshes, scenery::crop(field, wide)));
    let (patches, squares) = (crop(PATCH), crop(SQUARE));
    let mut mesh = |part: crate::part::Part| meshes.add(part.build());
    commands.insert_resource(Smashed {
        gone: default(),
        pressed: default(),
        loose,
        bits: LooseKind::ALL.map(|kind| {
            scenery::bits(kind)
                .0
                .map(|colour| mesh(scenery::bit(colour)))
        }),
        patches,
        squares,
        flat: CROPS.map(|field| mesh(scenery::pressed(field, SQUARE))),
        planks: ["a37d52", "9a7549"].map(|colour| mesh(scenery::plank(colour))),
        straw: ["d9b24c", "6f9440", "dcae34"].map(|colour| mesh(scenery::bit(colour))),
    });
}

impl Smashed {
    /// For another map.
    pub fn forget(&mut self) {
        self.gone.clear();
        self.pressed.clear();
    }

    /// Puts something on a new tile, unless it was hit before.
    pub fn stand(
        &self,
        commands: &mut Commands,
        paint: &MeshMaterial3d<Surface>,
        tile: Entity,
        place: Place,
        kind: LooseKind,
        at: Transform,
    ) {
        if !self.gone.contains(&place) {
            let mesh = self.loose[kind as usize].mesh();
            commands.spawn((
                Loose { place, kind },
                mesh,
                paint.clone(),
                at,
                ChildOf(tile),
            ));
        }
    }

    /// The same for a patch of crops.
    pub fn plant(
        &self,
        commands: &mut Commands,
        paint: &MeshMaterial3d<Surface>,
        tile: Entity,
        on: IVec2,
        field: Field,
        at: Transform,
    ) {
        let Some(field) = CROPS.iter().position(|f| *f == field) else {
            return;
        };
        let [i, j] = [at.translation.x, at.translation.z].map(|v| (v / PATCH) as usize);
        let place = (on, j * (TILE / PATCH) as usize + i);
        let patch = commands
            .spawn((Patch { place, field }, at, ChildOf(tile)))
            .id();
        self.dress(commands, paint, patch, place, field);
    }

    /// Draws a patch: as a whole, or in small squares once some are flat.
    fn dress(
        &self,
        commands: &mut Commands,
        paint: &MeshMaterial3d<Surface>,
        patch: Entity,
        place: Place,
        field: usize,
    ) {
        let mut entity = commands.entity(patch);
        let Some(flat) = self.pressed.get(&place) else {
            let mesh = self.patches[field].mesh();
            entity.insert((mesh, paint.clone(), NotShadowCaster));
            return;
        };
        entity
            .remove::<(Mesh3d, Detail)>()
            .insert(Visibility::default())
            .despawn_children();
        for n in 0..16 {
            let at = Transform::from_translation(square_at(n));
            let mut square = commands.spawn((paint.clone(), at, NotShadowCaster, ChildOf(patch)));
            if flat & (1 << n) == 0 {
                square.insert(self.squares[field].mesh());
            } else {
                square.insert(Mesh3d(self.flat[field].clone()));
            }
        }
    }
}

/// The middle of one of the 16 small squares of a patch.
fn square_at(n: usize) -> Vec3 {
    let line = |i: usize| (i as f32 + 0.5) * SQUARE - PATCH / 2.0;
    Vec3::new(line(n % 4), 0.0, line(n / 4))
}

/// The small squares of a patch that a car stands on, as bits. `car` is the
/// car as seen from the patch, and `half` its half width and length.
fn squares_under(car: &GlobalTransform, half: Vec2) -> u16 {
    let mut out = 0;
    let (wide, long) = (half.x - 0.1, half.y - 0.45);
    // Close enough together to find every square.
    let steps = (long / SQUARE).ceil() as i32;
    for step in -steps..=steps {
        let ahead = step as f32 / steps as f32 * long;
        for side in [-wide, wide] {
            let at = car.transform_point(Vec3::new(side, -RIDE_HEIGHT, ahead));
            let [i, j] = [at.x, at.z].map(|v| ((v + PATCH / 2.0) / SQUARE).floor() as i32);
            if (0..4).contains(&i) && (0..4).contains(&j) && at.y.abs() < 2.0 {
                out |= 1 << (j * 4 + i);
            }
        }
    }
    out
}

/// Cars that move, how fast, and half of their width and length.
fn rolling<'a>(
    cars: impl Iterator<Item = (&'a Car, &'a Wheels, &'a Transform)>,
) -> Vec<(Transform, Vec3, Vec2)> {
    cars.filter(|(_, wheels, at)| wheels.speed.abs() > FAST && !course::is_here(at.translation))
        .map(|(car, wheels, at)| (*at, at.forward() * wheels.speed, car.ride().half))
        .collect()
}

fn hit(
    mut commands: Commands,
    mut smashed: ResMut<Smashed>,
    paint: Res<Paint>,
    cars: Query<(&Car, &Wheels, &Transform)>,
    mine: Res<MyView>,
    seat: Res<MySeat>,
    friends: Query<&Shown, With<Player>>,
    standing: Query<(Entity, &Loose, &Transform, &GlobalTransform, &ChildOf)>,
    flying: Query<(), With<Flying>>,
    mut smashes: MessageWriter<Smash>,
) {
    let cars = rolling(cars.iter());
    // Whoever walks into something knocks it over.
    let mut people: Vec<Vec3> = friends.iter().map(|s| s.0.position).collect();
    if seat.0.is_none() {
        people.push(mine.0.position);
    }
    let mut room = MOST_BITS.saturating_sub(flying.iter().len());
    for (entity, loose, place, there, tile) in &standing {
        let at = there.translation();
        let wide = loose.kind.radius();
        let by_car = cars.iter().find_map(|(car, velocity, half)| {
            let to = car.rotation.inverse() * (at - car.translation);
            let touches = to.x.abs() < half.x + MORE + wide * 0.8
                && to.z.abs() < half.y + MORE + wide * 0.8
                && (-2.6..1.2).contains(&to.y);
            touches.then_some(*velocity)
        });
        let push = by_car.or_else(|| {
            let person = people.iter().find(|p| {
                let to = at - **p;
                to.xz().length() < 0.35 + wide * 0.5 && to.y.abs() < 2.4
            })?;
            Some((at - *person).with_y(0.0).normalize_or(Vec3::X) * 2.6)
        });
        let Some(push) = push else { continue };
        smashed.gone.insert(loose.place);
        let speed = push.length();
        smashes.write(Smash {
            at,
            hard: (speed / 25.0).min(1.0),
        });
        let salt = loose.place.1 as i32 + loose.place.0.x * 31;
        let r = |n: i32| random(salt, n, 91);
        commands.entity(entity).remove::<Loose>().insert(Flying {
            velocity: push * (0.75 + 0.4 * r(1))
                + Vec3::new(r(2) - 0.5, 0.0, r(3) - 0.5) * speed * 0.35
                + Vec3::Y * (1.0 + speed * (0.1 + 0.14 * r(4))),
            spin: Vec3::new(r(5) - 0.5, r(6) - 0.5, r(7) - 0.5) * (2.0 + speed * 0.7),
            ground: place.translation.y,
            left: 2.6,
            size: place.scale.x,
        });
        let (_, count) = scenery::bits(loose.kind);
        let count = if by_car.is_some() { count } else { count / 4 };
        for i in 0..(count as usize).min(room) {
            let r = |n: i32| random(salt + i as i32 * 7, n, 92);
            let out = Vec3::new(r(1) - 0.5, r(2) * 0.8, r(3) - 0.5);
            let mesh = smashed.bits[loose.kind as usize][i % 2].clone();
            commands.spawn((
                Mesh3d(mesh),
                MeshMaterial3d(paint.plain.clone()),
                NotShadowCaster,
                Transform::from_translation(place.translation + out + Vec3::Y * 0.4),
                Flying {
                    velocity: push * (0.3 + 0.8 * r(4)) + out * (3.0 + speed * 0.35),
                    spin: out * 24.0,
                    ground: place.translation.y,
                    left: 1.0 + r(5),
                    size: 0.7 + 0.8 * r(6),
                },
                ChildOf(tile.parent()),
            ));
        }
        room = room.saturating_sub(count as usize);
    }
}

fn press(
    mut commands: Commands,
    mut smashed: ResMut<Smashed>,
    paint: Res<Paint>,
    cars: Query<(&Car, &Wheels, &Transform)>,
    patches: Query<(Entity, &Patch, &Transform, &GlobalTransform, &ChildOf)>,
    flying: Query<(), With<Flying>>,
    mut smashes: MessageWriter<Smash>,
) {
    let cars = rolling(cars.iter());
    let mut room = MOST_BITS.saturating_sub(flying.iter().len());
    for (entity, patch, place, at, tile) in &patches {
        for (car, velocity, half) in &cars {
            if at.translation().distance_squared(car.translation) > (half.y + 6.7).powi(2) {
                continue;
            }
            let seen = GlobalTransform::from(at.affine().inverse() * car.compute_affine());
            let under = squares_under(&seen, *half);
            let known = smashed.pressed.get(&patch.place).copied().unwrap_or(0);
            let new = under & !known;
            if new == 0 {
                continue;
            }
            smashed.pressed.insert(patch.place, known | under);
            let paint = MeshMaterial3d(paint.plain.clone());
            smashed.dress(&mut commands, &paint, entity, patch.place, patch.field);
            smashes.write(Smash {
                at: at.translation(),
                hard: 0.12,
            });
            for n in (0..16).filter(|n| new & (1 << n) != 0) {
                for i in 0..room.min(3) {
                    let r = |salt| random(n as i32 * 5 + i as i32, patch.place.1 as i32, salt);
                    let out = Vec3::new(r(1) - 0.5, r(2), r(3) - 0.5);
                    commands.spawn((
                        Mesh3d(smashed.straw[patch.field].clone()),
                        paint.clone(),
                        NotShadowCaster,
                        Transform::from_translation(*place * square_at(n) + out + Vec3::Y),
                        Flying {
                            velocity: *velocity * (0.3 + 0.5 * r(4)) + out * 5.0,
                            spin: out * 20.0,
                            ground: place.translation.y,
                            left: 0.7 + 0.5 * r(5),
                            size: 1.0,
                        },
                        ChildOf(tile.parent()),
                    ));
                    room -= 1;
                }
            }
        }
    }
}

fn fly(
    mut commands: Commands,
    time: Res<Time>,
    mut things: Query<(Entity, &mut Flying, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (entity, mut thing, mut at) in &mut things {
        thing.left -= dt;
        if thing.left <= 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        thing.velocity.y -= GRAVITY * dt;
        at.translation += thing.velocity * dt;
        if at.translation.y < thing.ground && thing.velocity.y < 0.0 {
            // Bounces, rolls on, and comes to rest.
            at.translation.y = thing.ground;
            thing.velocity *= Vec3::new(0.7, -0.35, 0.7);
            thing.spin *= 0.6;
        }
        let spin = thing.spin * dt;
        at.rotation = (Quat::from_scaled_axis(spin) * at.rotation).normalize();
        at.scale = Vec3::splat(thing.size * (thing.left / 0.4).min(1.0));
    }
}

/// Wood flies when somebody drives through a fence or the boards at a base.
fn splinter(
    mut commands: Commands,
    smashed: Res<Smashed>,
    paint: Res<Paint>,
    bases: Query<(&Base, &Site), Changed<Base>>,
    cars: Query<(&Car, &Wheels, &Transform)>,
    mut known: Local<HashMap<i32, u64>>,
    mut smashes: MessageWriter<Smash>,
) {
    for (base, site) in &bases {
        // Whatever was broken before we came is old.
        let before = known.insert(base.section, base.smashed);
        let new = base.smashed & !before.unwrap_or(base.smashed);
        let wooden = |kind| matches!(kind, Kind::FieldGate(_) | Kind::Rail(_) | Kind::Boards(_));
        for solid in site.plan().solids.iter().filter(|s| wooden(s.kind)) {
            let Some(i) = solid.kind.gate().filter(|i| new & (1 << i) != 0) else {
                continue;
            };
            let middle = site.transform() * solid.at;
            let near = rolling(cars.iter()).into_iter().min_by(|a, b| {
                let far = |c: &Transform| c.translation.distance(middle);
                far(&a.0).total_cmp(&far(&b.0))
            });
            let Some((car, push, _)) = near else { continue };
            // Where it went through, and not all along the fence.
            let half = solid.size / 2.0;
            let local = site.transform().compute_affine().inverse();
            let there = local.transform_point3(car.translation);
            let there = there.clamp(solid.at - half, solid.at + half);
            let at = site.transform() * there;
            let speed = push.length();
            smashes.write(Smash {
                at,
                hard: (speed / 20.0).clamp(0.5, 1.0),
            });
            for n in 0..22 {
                let r = |salt: i32| random(i32::from(i) * 50 + n, salt, 93);
                let out = Vec3::new(r(1) - 0.5, r(2) * 0.8, r(3) - 0.5);
                let plank = n < 7;
                let size = if plank { 1.0 } else { 0.7 + 0.8 * r(6) };
                let mesh = if plank {
                    smashed.planks[n as usize % 2].clone()
                } else {
                    smashed.bits[LooseKind::Rail as usize][n as usize % 2].clone()
                };
                commands.spawn((
                    Mesh3d(mesh),
                    MeshMaterial3d(paint.plain.clone()),
                    NotShadowCaster,
                    Transform::from_translation(at + out * Vec3::new(2.4, 1.0, 2.4)),
                    Flying {
                        velocity: push * (0.4 + 0.7 * r(4)) + out * (4.0 + speed * 0.35),
                        spin: out * 18.0,
                        ground: site.y + 0.04,
                        left: 1.4 + r(5),
                        size,
                    },
                ));
            }
        }
    }
}

/// What lies far behind is whole again, like everything there.
fn forget_far(mut smashed: ResMut<Smashed>, mine: Res<MyView>, origin: Res<Origin>) {
    if smashed.gone.is_empty() && smashed.pressed.is_empty() {
        return;
    }
    let here = tsb_sim::land::tile_at(origin.along(mine.0.position.x), 0.0).x;
    let near = |place: &Place| (place.0.x - here).abs() < FORGET;
    smashed.gone.retain(near);
    smashed.pressed.retain(|place, _| near(place));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_car_presses_the_squares_it_stands_on() {
        let on = |x, z| {
            let at = Transform::from_xyz(x, RIDE_HEIGHT, z);
            squares_under(&GlobalTransform::from(at), Vec2::new(0.9, 2.25))
        };
        // In the middle: the four squares there, and those before and behind.
        assert_eq!(on(0.0, 0.0), 0b0110_0110_0110_0110 & 0b0000_1111_1111_0000);
        assert_eq!(on(20.0, 0.0), 0);
        // Half of it is on the next patch.
        assert_eq!(on(PATCH / 2.0, 0.0) & 0b0001_0001_0001_0001, 0);
        assert_ne!(on(PATCH / 2.0, 0.0), 0);
    }
}
