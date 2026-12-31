// How worn things look up close: chips, rust, grain, weave and dust. One small
// noise picture is laid over every solid from three sides, using the solid's
// own shape, so nothing needs painted textures. `surface.rs` has the rest.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_functions,
    mesh_view_bindings::{globals, view},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{
        apply_pbr_lighting, main_pass_post_lighting_processing,
    },
    view_transformations::position_world_to_clip,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var noise_picture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var noise_sampler: sampler;

/// From clean (0) to dilapidated (1). Chris chose this one.
const WEAR: f32 = 0.5;

// The same numbers as `Stuff` in part.rs.
const PAINT: i32 = 0;
const METAL: i32 = 1;
const WOOD: i32 = 2;
const CONCRETE: i32 = 3;
const CLOTH: i32 = 4;
const SKIN: i32 = 5;
const RUBBER: i32 = 6;
const LAMP: i32 = 8;
const GROUND: i32 = 9;
const CAMO: i32 = 10;
const STONE: i32 = 11;
const ROAD: i32 = 12;
const LEAF: i32 = 13;
const TURF: i32 = 14;
const WATER: i32 = 15;

/// What lies in the land takes its pattern from the place, not the solid. The
/// pattern repeats after this many metres, which must divide both a tile and
/// the steps in which the world's zero moves.
const REPEAT: f32 = 128.0;

struct In {
    @builtin(instance_index) instance: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(5) color: vec4<f32>,
    @location(8) place: vec4<f32>,
    @location(9) size: vec4<f32>,
    @location(10) facing: vec4<f32>,
}

struct Between {
    @builtin(position) position: vec4<f32>,
    @location(0) world: vec4<f32>,
    @location(1) normal: vec3<f32>,
    /// With the solid's own random number.
    @location(2) color: vec4<f32>,
    /// On the solid, from its middle, and the height above its foot.
    @location(3) place: vec4<f32>,
    @location(4) from_eye: vec3<f32>,
    @location(5) facing: vec3<f32>,
    /// Half the solid's size, and its shape: box, round or neither.
    @location(6) @interpolate(flat) size: vec4<f32>,
    @location(7) @interpolate(flat) stuff: i32,
    @location(8) @interpolate(flat) instance: u32,
}

@vertex
fn vertex(in: In) -> Between {
    var out: Between;
    let to_world = mesh_functions::get_world_from_local(in.instance);
    out.world = mesh_functions::mesh_position_local_to_world(to_world, vec4(in.position, 1.0));
    out.normal = mesh_functions::mesh_normal_local_to_world(in.normal, in.instance);
    out.position = position_world_to_clip(out.world.xyz);
    out.color = in.color;
    out.place = in.place;
    out.facing = in.facing.xyz;
    out.size = in.size;
    out.stuff = i32(round(in.facing.w * 127.0));
    out.instance = in.instance;
    out.from_eye = out.world.xyz - view.world_position;
    if is_land(out.stuff) {
        // Near zero, where numbers are precise.
        let zero = round(view.world_position / REPEAT) * REPEAT;
        out.place = vec4(out.world.xyz - zero, in.place.w);
        out.facing = out.normal;
    }
    return out;
}

fn is_land(stuff: i32) -> bool {
    return stuff == GROUND || stuff == STONE || stuff == ROAD || stuff == TURF || stuff == WATER;
}

/// Like smoothstep, but also downwards.
fn ramp(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

/// The place on the solid, how it changes over a pixel, and how much each of
/// the three sides counts.
var<private> P: vec3<f32>;
var<private> PX: vec3<f32>;
var<private> PY: vec3<f32>;
var<private> W: vec3<f32>;
/// Metres to a pixel.
var<private> PIXEL: f32;

/// The noise at this scale. In it: r is lumps, g the distance to the closest
/// of many points, b long fibres, a big blotches.
fn tri(k: vec3<f32>) -> vec4<f32> {
    let p = P * k;
    let x = PX * k;
    let y = PY * k;
    var out = vec4(0.0);
    // Most faces look straight along one axis: one look is enough for them.
    if W.x > 0.0 {
        out += W.x * textureSampleGrad(noise_picture, noise_sampler, p.zy, x.zy, y.zy);
    }
    if W.y > 0.0 {
        out += W.y * textureSampleGrad(noise_picture, noise_sampler, p.xz, x.xz, y.xz);
    }
    if W.z > 0.0 {
        out += W.z * textureSampleGrad(noise_picture, noise_sampler, p.xy, x.xy, y.xy);
    }
    return out;
}

/// Drops detail finer than a pixel.
fn fade(size: f32) -> f32 {
    return 1.0 - smoothstep(0.12, 0.36, PIXEL / size);
}

struct Surface {
    color: vec3<f32>,
    rough: f32,
    metal: f32,
    /// How far it stands out, in metres.
    height: f32,
}

fn worn(stuff: i32, color: vec3<f32>, place: vec4<f32>, size: vec4<f32>, up: f32) -> Surface {
    let g = WEAR;
    var C = color;
    var rough = 0.95;
    var metal = 0.0;
    var height = 0.0;

    // Whole metres in REPEAT: 173 / 128 and so on.
    let n = tri(vec3(1.3515625));
    let c = tri(vec3(0.3125));

    // How close to an edge, from 0 to 1.
    let q = size.xyz - abs(place.xyz);
    var edge = 9.0;
    if size.w < 0.5 {
        edge = max(min(q.x, q.y), min(max(q.x, q.y), q.z));
    } else if size.w < 1.5 {
        edge = max(size.x - length(place.xz), q.y);
    }
    let E = exp(-max(edge, 0.0) / 0.011);

    if stuff == PAINT {
        // Fading, chips with rust around them, worn edges, streaks.
        C *= 0.84 + 0.3 * c.a;
        let w = n.r * 0.62 + c.r * 0.38 + E * 0.34;
        let k = mix(0.98, 0.7, g);
        let chip = ramp(k, k + 0.025, w);
        let halo = ramp(k - 0.13, k + 0.02, w);
        let st = tri(vec3(0.8, 0.44, 0.8));
        let run = ramp(0.62, 0.95, st.b * 0.6 + c.r * 0.5) * g * 0.5;
        let rust = mix(vec3(0.15, 0.052, 0.022), vec3(0.36, 0.135, 0.045), n.b);
        C = mix(C, rust, max(halo * 0.55 * g, run * 0.45));
        let bare = mix(rust, vec3(0.33, 0.33, 0.32), ramp(0.35, 0.7, n.b) * step(0.3, E));
        C = mix(C, bare, chip);
        rough = 0.42 + 0.25 * c.r + 0.35 * halo;
        metal = chip * 0.5 * step(0.3, E);
        height = n.r * 0.0004 - ramp(k - 0.05, k + 0.06, w) * 0.0011;
    } else if stuff == METAL {
        // Scratches and polished edges.
        let kept = array(P, PX, PY, W);
        P = P.yxz;
        PX = PX.yxz;
        PY = PY.yxz;
        let s = tri(vec3(1.9));
        P = kept[0];
        PX = kept[1];
        PY = kept[2];
        let scratch = ramp(0.72, 0.9, s.b) * fade(0.008);
        C *= 0.75 + 0.45 * c.a;
        let polish = clamp(E * (0.2 + n.r) * 1.1 * g + scratch * 0.3 * g, 0.0, 1.0);
        C = mix(C, vec3(0.42, 0.42, 0.4), polish * 0.6);
        let rust = ramp(0.72, 0.86, c.r * 0.6 + n.r * 0.4) * g;
        C = mix(C, vec3(0.2, 0.08, 0.035), rust * 0.8);
        rough = 0.3 + 0.32 * n.r + rust * 0.4;
        metal = 0.85 * (1.0 - rust);
        height = n.r * 0.0003 - scratch * 0.0002;
    } else if stuff == WOOD {
        // Grain along the board, splits, pale worn edges.
        let a = tri(vec3(2.3, 1.15, 2.3));
        let grain = a.b;
        let split = ramp(0.2, 0.1, a.b * 0.7 + c.b * 0.3) * g;
        C *= 0.62 + 0.72 * grain;
        C = mix(C, vec3(dot(C, vec3(0.33))) * vec3(1.12, 1.05, 0.96), 0.38 * c.a * g + 0.1);
        C = mix(C, C * 1.5 + 0.015, E * n.r * g);
        C *= 1.0 - 0.7 * split;
        rough = 0.72 + 0.2 * grain;
        height = (grain * 0.0011 - split * 0.0022) * fade(0.009);
    } else if stuff == CONCRETE || stuff == STONE {
        // Stains, pits, cracks, chipped corners.
        let pit = ramp(0.24, 0.1, n.g) * step(0.45, c.r) * fade(0.012);
        let chip = ramp(0.62, 0.7, E * 0.6 + n.r * 0.45) * g;
        C *= 0.72 + 0.5 * c.a;
        C *= 0.9 + 0.2 * n.r;
        C = mix(C, vec3(0.42, 0.38, 0.31), chip * 0.6);
        C *= 1.0 - pit * 0.45;
        let crack = ramp(0.02, 0.0, abs(c.r - 0.5)) * ramp(0.45, 0.7, c.a);
        C *= 1.0 - crack * 0.5 * g;
        rough = 0.93;
        height = n.r * 0.0022 - pit * 0.003 - chip * 0.005 - crack * 0.002;
    } else if stuff == CLOTH || stuff == CAMO {
        // Weave, creases, sweat and dirt.
        if stuff == CAMO {
            let k = tri(vec3(0.95, 1.425, 0.95));
            C = mix(C, C * vec3(0.42, 0.5, 0.42), ramp(0.52, 0.56, k.a));
            C = mix(C, vec3(0.36, 0.29, 0.17), ramp(0.6, 0.64, k.r) * 0.8);
            C = mix(C, vec3(0.04, 0.042, 0.03), ramp(0.72, 0.75, tri(vec3(1.9)).a) * 0.8);
        }
        let v = sin(P * 2400.0);
        let weave = (W.x * v.y * v.z + W.y * v.x * v.z + W.z * v.x * v.y) * fade(0.005);
        C *= 0.78 + 0.36 * c.a + 0.1 * n.r;
        C *= 1.0 + weave * 0.16;
        C = mix(C, vec3(0.4, 0.33, 0.21), ramp(0.55, 0.9, c.r) * 0.4 * g);
        height = n.r * 0.0028 + c.r * 0.006 + weave * 0.00025;
    } else if stuff == SKIN {
        C *= vec3(0.86 + 0.2 * n.r, 0.8 + 0.26 * n.r, 0.8 + 0.24 * n.r);
        C = mix(C, C * vec3(0.62, 0.6, 0.62), ramp(0.45, 0.8, c.r) * 0.45 * g);
        rough = 0.45 + 0.25 * n.r;
        height = n.r * 0.0006 + n.g * 0.0003 * fade(0.01);
    } else if stuff == RUBBER {
        C *= 0.8 + 0.4 * n.r;
        C = mix(C, vec3(0.3, 0.25, 0.17), (0.2 + 0.5 * c.a) * g * 0.6);
        rough = 0.85;
        height = n.r * 0.0008;
    } else if stuff == LAMP {
        rough = 0.3;
    } else if stuff == GROUND {
        // Ripples, grain and patches of gravel.
        let k = tri(vec3(2.8984375));
        let b = tri(vec3(0.0703125));
        // 90 and 291 ripples in REPEAT.
        let wave = P.x * 4.41786 + P.z * 14.28442 + c.r * 12.1 + b.r * 27.5;
        let ripple = sin(wave) * 0.5 * fade(0.2) + 0.5;
        let patch_ = ramp(0.42, 0.68, b.a + 0.25 * c.r - 0.1);
        let pebble = ramp(0.3, 0.12, n.g) * patch_ * fade(0.03);
        let grit = ramp(0.26, 0.12, k.g) * fade(0.012) * ramp(0.3, 0.6, c.r);
        C *= 0.8 + 0.2 * b.a + 0.2 * c.r;
        C *= 0.91 + 0.15 * n.r + 0.08 * k.r;
        C *= mix(1.0, 0.9 + 0.13 * ripple, (1.0 - patch_) * 0.8);
        let stones = mix(vec3(0.27, 0.22, 0.16), vec3(0.46, 0.4, 0.31), ramp(0.35, 0.65, n.a));
        C = mix(C, stones, clamp(pebble * 0.7 + grit * 0.35, 0.0, 1.0) * g);
        rough = 0.96;
        height = ripple * 0.007 * (1.0 - patch_) + n.r * 0.005 + k.r * 0.0012
            + pebble * 0.006 + grit * 0.0016;
    } else if stuff == ROAD {
        // Small stones, cracks, patches, and sand blown over it.
        let k = tri(vec3(2.8984375));
        let b = tri(vec3(0.0703125));
        let grit = ramp(0.3, 0.1, k.g) * fade(0.012);
        let crack = ramp(0.016, 0.0, abs(c.r - 0.5)) * ramp(0.42, 0.62, b.r) * fade(0.05);
        C *= 0.76 + 0.3 * c.a + 0.16 * b.r;
        C *= 0.92 + 0.16 * k.r;
        C = mix(C, C * 1.5 + 0.02, grit * 0.5);
        C *= 1.0 - crack * 0.6 * g;
        let sand = ramp(0.55, 0.85, b.a * 0.6 + c.r * 0.3 + n.r * 0.25) * g;
        C = mix(C, vec3(0.47, 0.36, 0.215), sand * 0.6);
        rough = 0.9;
        height = k.r * 0.0012 + grit * 0.0012 - crack * 0.003;
    } else if stuff == TURF {
        // Blades, lighter and dry patches, and here and there bare earth.
        let k = tri(vec3(2.8984375));
        let b = tri(vec3(0.0703125));
        C *= 0.74 + 0.32 * b.a + 0.2 * c.r;
        C *= 0.72 + 0.36 * k.r + 0.2 * n.r;
        C = mix(C, C * vec3(1.3, 1.12, 0.7), ramp(0.45, 0.75, c.a) * 0.45);
        let bare = ramp(0.62, 0.8, b.r * 0.6 + c.r * 0.4) * 0.5;
        C = mix(C, vec3(0.3, 0.23, 0.13) * (0.8 + 0.4 * n.r), bare);
        rough = 0.97;
        height = n.r * 0.012 + k.r * 0.005;
    } else if stuff == WATER {
        // Two layers of waves that run across each other, and surf.
        let still = P;
        let t = globals.time;
        P = still + vec3(t * 0.9, 0.0, t * 0.5);
        let a = tri(vec3(0.0703125)).r;
        P = still + vec3(t * -0.5, 0.0, t * 0.7);
        let b = tri(vec3(0.3125)).r;
        P = still;
        let deep = color.r;
        let wave = a + 0.4 * b;
        C = mix(vec3(0.1, 0.33, 0.33), vec3(0.012, 0.09, 0.14), ramp(0.0, 2.6, deep));
        let edge = deep + 0.25 * sin(t * 0.8 + c.a * 9.0) - 0.6 * b;
        let caps = ramp(0.98, 1.2, wave) * 0.3 * ramp(0.5, 2.0, deep) * fade(1.5);
        let foam = max(ramp(0.25, -0.1, edge), caps);
        C = mix(C, vec3(0.8, 0.85, 0.85), foam);
        rough = mix(0.22, 0.9, foam);
        height = (a * 0.5 + b * 0.1) * fade(1.2);
    } else if stuff == LEAF {
        C *= 0.62 + 0.75 * n.r;
        C = mix(C, C * vec3(1.35, 1.2, 0.75), ramp(0.45, 0.8, c.a) * 0.5);
        height = n.r * 0.02;
    }
    if stuff != GROUND && stuff != ROAD && stuff != SKIN && stuff != LAMP && stuff < LEAF {
        // Blown sand settles on top faces and near the ground.
        let top = ramp(0.55, 0.95, up) * ramp(0.3, 0.75, c.r * 0.6 + n.r * 0.5) * 0.6;
        let low = ramp(0.55, 0.0, place.w) * (0.35 + 0.65 * n.r) * 0.75;
        var sand = clamp(max(top, low) * g * 1.25, 0.0, 0.85);
        if stuff == STONE {
            sand *= 0.6;
        }
        C = mix(C, vec3(0.47, 0.36, 0.215), sand);
        rough = mix(rough, 0.95, sand);
        metal *= 1.0 - sand;
    }
    return Surface(C, rough, metal, height);
}

/// Leaves out some of the pixels, in a pattern of four by four. A thing that
/// comes (above 0) and the one that goes (below 0) fill each other's gaps.
/// Bevy has the same for its visibility ranges, but only with those on.
@if(FADES)
fn leave_out(at: vec4<f32>, dither: i32) {
    if dither <= -16 || dither >= 16 {
        discard;
    }
    let p = vec2<u32>(floor(at.xy)) % 4u;
    let rows = vec4<u32>(0x0a020800u, 0x060e040cu, 0x09010b03u, 0x050d070fu);
    let threshold = i32((rows[p.y] >> (p.x * 8u)) & 0xffu);
    if (dither >= 0 && dither + threshold >= 16) || (dither < 0 && 1 + dither + threshold <= 0) {
        discard;
    }
}

@fragment
fn fragment(in: Between, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    // See `fade.rs`.
    @if(FADES) {
        let tag = i32(mesh_functions::get_tag(in.instance));
        if tag != 0 {
            leave_out(in.position, tag - 32);
        }
    }
    var v: VertexOutput;
    v.position = in.position;
    v.world_position = in.world;
    v.world_normal = in.normal;
    v.color = vec4(in.color.rgb, 1.0);
    v.instance_index = in.instance;
    var pbr = pbr_input_from_standard_material(v, is_front);

    PX = dpdx(in.place.xyz);
    PY = dpdy(in.place.xyz);
    PIXEL = length(abs(PX) + abs(PY));
    P = in.place.xyz;
    if !is_land(in.stuff) {
        P += fract(in.color.a * vec3(17.3, 31.7, 53.1)) * 5.0;
    }
    W = pow(abs(in.facing) + 1e-4, vec3(6.0));
    W /= W.x + W.y + W.z;
    W = max(W - 0.03, vec3(0.0));
    W /= W.x + W.y + W.z;

    let s = worn(in.stuff, in.color.rgb, in.place, in.size, pbr.N.y);
    pbr.material.base_color = vec4(s.color, 1.0);
    pbr.material.perceptual_roughness = s.rough;
    // There is no sky for metal to mirror yet, and without one it is black.
    pbr.material.metallic = s.metal * 0.25;
    if in.stuff == LAMP {
        pbr.material.emissive = vec4(s.color * 0.35, 0.0);
    }

    if in.stuff == WATER {
        // It mirrors the sky, most of all far away.
        let flat_ = 1.0 - clamp(dot(pbr.N, pbr.V), 0.0, 1.0);
        let sky = vec3(0.42, 0.56, 0.62) * pow(flat_, 4.0);
        pbr.material.emissive = vec4(sky, 0.0);
    }

    // Light falls on the bumps as if they were there.
    let a = dpdx(in.from_eye);
    let b = dpdy(in.from_eye);
    let N = pbr.N;
    let r = cross(b, N);
    let t = cross(N, a);
    let d = dot(a, r);
    let slope = sign(d) * (dpdx(s.height) * r + dpdy(s.height) * t) * 1.6 / max(abs(d), 1e-9);
    pbr.N = normalize(N - slope / (1.0 + length(slope) * 1.1));

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr);
    out.color = main_pass_post_lighting_processing(pbr, out.color);
    return out;
}
