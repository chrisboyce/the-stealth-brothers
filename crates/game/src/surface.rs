//! The one material that everything built from [`Part`](crate::part::Part)s
//! has: Bevy's standard one, with wear and grain from `surface.wesl`.

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::{MeshVertexAttribute, MeshVertexBufferLayoutRef, VertexFormat};
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;

pub type Surface = ExtendedMaterial<StandardMaterial, Wear>;

/// The one material that takes its colours from the models, and the same for
/// what comes or goes ([`crate::fade`]). That one costs more to draw.
#[derive(Resource, Clone)]
pub struct Paint {
    pub plain: Handle<Surface>,
    pub fading: Handle<Surface>,
}

/// Where a corner is on its own solid, from its middle, and how high above the
/// model's foot.
pub const PLACE: MeshVertexAttribute =
    MeshVertexAttribute::new("TsbPlace", 772_310_481, VertexFormat::Float32x4);
/// Half the solid's size, and its shape.
pub const SIZE: MeshVertexAttribute =
    MeshVertexAttribute::new("TsbSize", 772_310_482, VertexFormat::Float32x4);
/// The solid's own normal, and what it is made of.
pub const FACING: MeshVertexAttribute =
    MeshVertexAttribute::new("TsbFacing", 772_310_483, VertexFormat::Snorm8x4);

pub fn plugin(app: &mut App) {
    embedded_asset!(app, "surface.wesl");
    app.add_plugins(MaterialPlugin::<Surface>::default())
        .add_systems(PreStartup, make_paint);
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
#[bind_group_data(Fades)]
pub struct Wear {
    #[texture(100)]
    #[sampler(101)]
    noise: Handle<Image>,
    fades: bool,
}

/// Whether the pixels to draw depend on the mesh's tag.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fades(bool);

impl From<&Wear> for Fades {
    fn from(wear: &Wear) -> Self {
        Self(wear.fades)
    }
}

impl MaterialExtension for Wear {
    fn vertex_shader() -> ShaderRef {
        "embedded://tsb/surface.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://tsb/surface.wesl".into()
    }

    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if key.bind_group_data.0
            && let Some(fragment) = &mut descriptor.fragment
        {
            fragment.shader_defs.push("FADES".into());
        }
        // Shadows are drawn by Bevy's own shader.
        let defs = &descriptor.vertex.shader_defs;
        if !defs.contains(&"PREPASS_PIPELINE".into()) {
            descriptor.vertex.buffers = vec![layout.0.get_layout(&[
                Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
                Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
                Mesh::ATTRIBUTE_COLOR.at_shader_location(5),
                PLACE.at_shader_location(8),
                SIZE.at_shader_location(9),
                FACING.at_shader_location(10),
            ])?];
        }
        Ok(())
    }
}

fn make_paint(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<Surface>>,
) {
    let noise = images.add(noise_picture());
    let [plain, fading] = [false, true].map(|fades| {
        materials.add(Surface {
            base: StandardMaterial::default(),
            extension: Wear {
                noise: noise.clone(),
                fades,
            },
        })
    });
    commands.insert_resource(Paint { plain, fading });
}

/// Pixels across the noise picture.
const SIDE: usize = 512;

fn hash(x: i32, y: i32, salt: i32) -> f32 {
    let n = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263))
        .wrapping_add(salt.wrapping_mul(1_274_126_177));
    let n = (n ^ ((n as u32) >> 13) as i32).wrapping_mul(1_274_126_177) as u32;
    (n ^ (n >> 16)) as f32 / 4_294_967_296.0
}

/// Smooth noise with this many lumps across and down. Its edges fit together.
fn lumps(x: f32, y: f32, across: i32, down: i32, salt: i32) -> f32 {
    let (x, y) = (x * across as f32, y * down as f32);
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (a, b) = (ease(x.fract()), ease(y.fract()));
    let (i1, j1) = ((i + 1) % across, (j + 1) % down);
    let top = hash(i, j, salt).lerp(hash(i1, j, salt), a);
    let low = hash(i, j1, salt).lerp(hash(i1, j1, salt), a);
    top.lerp(low, b)
}

/// Lumps with smaller ones on them.
fn rough(x: f32, y: f32, mut count: i32, layers: i32, salt: i32) -> f32 {
    let (mut sum, mut share, mut total) = (0.0, 0.5, 0.0);
    for k in 0..layers {
        sum += share * lumps(x, y, count, count, salt + k);
        total += share;
        share *= 0.56;
        count *= 2;
    }
    sum / total
}

/// See `tri` in the shader for what is in it.
fn noise_picture() -> Image {
    const POINTS: i32 = 26;
    let strong = |v: f32, by: f32| (((v - 0.5) * by + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
    let mut pixels: Vec<[u8; 4]> = Vec::with_capacity(SIDE * SIDE);
    for j in 0..SIDE {
        for i in 0..SIDE {
            let (x, y) = (i as f32 / SIDE as f32, j as f32 / SIDE as f32);
            let at = Vec2::new(x, y) * POINTS as f32;
            let cell = at.floor().as_ivec2();
            let mut closest = f32::MAX;
            for (a, b) in (-1..2).flat_map(|a| (-1..2).map(move |b| (a, b))) {
                let near = cell + IVec2::new(a, b);
                let w = near.rem_euclid(IVec2::splat(POINTS));
                let point = near.as_vec2() + Vec2::new(hash(w.x, w.y, 5), hash(w.x, w.y, 6));
                closest = closest.min(point.distance(at));
            }
            let fibres = lumps(x, y, 128, 4, 20) * 0.45
                + lumps(x, y, 64, 3, 21) * 0.3
                + lumps(x, y, 200, 8, 22) * 0.25;
            pixels.push([
                strong(rough(x, y, 8, 5, 1), 2.1),
                (closest * 255.0).min(255.0) as u8,
                strong(fibres, 1.7),
                strong(rough(x, y, 4, 4, 40), 2.3),
            ]);
        }
    }
    let mut data: Vec<u8> = pixels.as_flattened().to_vec();
    // Smaller copies, for looking from further away.
    let (mut side, mut copies) = (SIDE, 1);
    while side > 1 {
        let half = side / 2;
        let of = |i: usize, j: usize| pixels[j * side + i];
        pixels = (0..half * half)
            .map(|n| {
                let (i, j) = (n % half * 2, n / half * 2);
                let four = [of(i, j), of(i + 1, j), of(i, j + 1), of(i + 1, j + 1)];
                std::array::from_fn(|c| {
                    (four.iter().map(|p| u32::from(p[c])).sum::<u32>() / 4) as u8
                })
            })
            .collect();
        data.extend(pixels.as_flattened());
        side = half;
        copies += 1;
    }
    let size = Extent3d {
        width: SIDE as u32,
        height: SIDE as u32,
        depth_or_array_layers: 1,
    };
    let mut image = Image::new_fill(
        size,
        TextureDimension::D2,
        &[0; 4],
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = copies;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 4,
        ..default()
    });
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_noise_picture_has_all_its_smaller_copies() {
        let image = noise_picture();
        let pixels: usize = (0..10).map(|k| (SIDE >> k).pow(2)).sum();
        assert_eq!(image.texture_descriptor.mip_level_count, 10);
        assert_eq!(image.data.unwrap().len(), pixels * 4);
    }

    #[test]
    fn the_noise_fits_together_at_its_edges() {
        for y in [0.1, 0.45, 0.9] {
            let step = (lumps(0.0, y, 8, 8, 1) - lumps(0.9999, y, 8, 8, 1)).abs();
            assert!(step < 0.01, "a seam of {step}");
        }
    }

    /// The pattern on the ground must not jump where a tile ends, or when the
    /// world's zero moves.
    #[test]
    fn the_ground_repeats_with_the_tiles_and_the_world() {
        let shader = include_str!("surface.wesl");
        assert!(shader.contains("const REPEAT: f32 = 128.0;"));
        assert_eq!(tsb_sim::land::TILE % 128.0, 0.0);
        for scale in [1.3515625f32, 0.3125, 2.8984375, 0.0703125] {
            assert!(shader.contains(&scale.to_string()), "{scale}");
            assert_eq!((scale * 128.0).fract(), 0.0, "{scale}");
        }
    }
}
