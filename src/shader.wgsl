struct Uniforms {
    resolution: vec2<f32>,
    img_size: vec2<f32>,
    mouse: vec2<f32>,
    time: f32,
    fire_intensity: f32,
    flags: u32,
    _pad: vec3<u32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var bg_tex: texture_2d<f32>;
@group(0) @binding(2) var bg_samp: sampler;
@group(0) @binding(3) var mask_tex: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    var out: VsOut;
    let x = f32((vid << 1u) & 2u);
    let y = f32(vid & 2u);
    out.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x, y);
    return out;
}

fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn hash22(p: vec2<f32>) -> vec2<f32> {
    var p3 = fract(vec3<f32>(p.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.xx + p3.yz) * p3.zy);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u2 = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u2.x), mix(c, d, u2.x), u2.y);
}

fn fbm(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var v = 0.0;
    var a = 0.5;
    for (var i = 0; i < 4; i = i + 1) {
        v += a * noise(p);
        p = p * 2.03 + vec2<f32>(17.1, 31.7);
        a *= 0.5;
    }
    return v;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let t = u.time;
    let screen_aspect = u.resolution.x / max(u.resolution.y, 1.0);
    let img_aspect = u.img_size.x / max(u.img_size.y, 1.0);

    var scale = vec2<f32>(1.0, 1.0);
    if (screen_aspect > img_aspect) {
        scale.y = img_aspect / screen_aspect;
    } else {
        scale.x = screen_aspect / img_aspect;
    }

    var uv = (in.uv - 0.5) * scale + 0.5;
    if ((u.flags & 4u) != 0u) {
        let parallax = (u.mouse - 0.5) * 0.014;
        uv = (uv - 0.5) * 0.985 + 0.5 + parallax;
    }
    uv = clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999));

    let mask = textureSample(mask_tex, bg_samp, uv).rgb;
    let hair_m = mask.r;
    let banner_m = mask.g;
    let fire_m = mask.b;

    // Wind UV deformation
    let hair_wave_x = sin(t * 1.9 + uv.y * 11.0 + uv.x * 4.0) * 0.65
                    + sin(t * 3.1 + uv.y * 19.0) * 0.35;
    let hair_wave_y = cos(t * 1.5 + uv.x * 9.0 + uv.y * 6.0);
    let hair_off = vec2<f32>(hair_wave_x * 0.0055, hair_wave_y * 0.0030) * hair_m;

    let banner_wave_x = sin(t * 1.15 + uv.y * 7.5 + uv.x * 3.0);
    let banner_wave_y = cos(t * 0.85 + uv.x * 6.0);
    let banner_off = vec2<f32>(banner_wave_x * 0.0045, banner_wave_y * 0.0022) * banner_m;

    let shimmer_nx = fbm(vec2<f32>(uv.x * 16.0, uv.y * 12.0 + t * 2.8)) - 0.5;
    let shimmer_ny = fbm(vec2<f32>(uv.x * 16.0 + 9.2, uv.y * 12.0 + t * 3.2)) - 0.5;
    let fire_delta = vec2<f32>(shimmer_nx * 0.009, shimmer_ny * 0.012 - 0.004) * u.fire_intensity;
    let fire_uv = clamp(uv + fire_delta * fire_m, vec2<f32>(0.001), vec2<f32>(0.999));
    let fire_guard = min(fire_m, textureSample(mask_tex, bg_samp, fire_uv).b);
    let fire_off = fire_delta * fire_guard;

    let warped_uv = clamp(uv + hair_off + banner_off + fire_off, vec2<f32>(0.001), vec2<f32>(0.999));
    var col = textureSample(bg_tex, bg_samp, warped_uv).rgb;

    // Leg-occluded bonfire flames & warm flicker
    if (u.fire_intensity > 0.001) {
        let flicker = 0.86 + 0.14 * sin(t * 7.3) * sin(t * 11.7 + 1.2);
        let flame_noise = fbm(vec2<f32>(uv.x * 15.0, uv.y * 11.0 + t * 2.6));
        let flames = fire_m * flame_noise * flicker * u.fire_intensity;
        let flame_col = mix(vec3<f32>(1.0, 0.28, 0.04), vec3<f32>(1.0, 0.78, 0.25), clamp(flame_noise * 1.4, 0.0, 1.0));
        col += flame_col * flames * 0.55;

        let fire_center = vec2<f32>(0.62, 0.78);
        let glow_dist = length(vec2<f32>((uv.x - fire_center.x) * screen_aspect, uv.y - fire_center.y));
        let glow = exp(-glow_dist * 4.5) * (0.16 + 0.05 * sin(t * 5.1)) * u.fire_intensity * (0.35 + 0.65 * fire_m);
        col += vec3<f32>(1.0, 0.42, 0.10) * glow;
    }

    // Subtle rising embers (~22 sparks)
    if (u.fire_intensity > 0.001) {
        var embers = vec3<f32>(0.0);
        for (var i = 0; i < 22; i = i + 1) {
            let fi = f32(i);
            let seed = hash22(vec2<f32>(fi * 13.7, 7.1));
            let speed = 0.08 + seed.x * 0.11;
            let life = fract(t * speed + seed.y);
            let ex = 0.52 + seed.x * 0.22 + sin(t * (1.7 + seed.y * 1.9) + fi) * 0.022;
            let ey = 0.88 - life * 0.44;
            let d = length(vec2<f32>((uv.x - ex) * screen_aspect, uv.y - ey));
            let fade = sin(life * 3.14159265);
            let spark = smoothstep(0.0038, 0.0004, d) * fade;
            embers += mix(vec3<f32>(1.0, 0.35, 0.05), vec3<f32>(1.0, 0.85, 0.3), seed.y) * spark;
        }
        col += embers * u.fire_intensity * 0.75;
    }

    // Refined twinkling stars (x: 0.44..0.82, y: 0.02..0.30) + moon halo (0.685, 0.095)
    if ((u.flags & 2u) != 0u) {
        let star_mask = smoothstep(0.43, 0.46, uv.x) * (1.0 - smoothstep(0.80, 0.83, uv.x))
                      * smoothstep(0.01, 0.03, uv.y) * (1.0 - smoothstep(0.28, 0.31, uv.y));
        if (star_mask > 0.001) {
            let grid = uv * vec2<f32>(95.0, 55.0);
            let cell = floor(grid);
            let f = fract(grid) - 0.5;
            let rnd = hash22(cell);
            if (rnd.x > 0.80) {
                let offset = (rnd - 0.5) * 0.6;
                let d = length(f - offset);
                let twinkle = 0.45 + 0.55 * sin(t * (1.8 + rnd.y * 4.0) + rnd.x * 40.0);
                let star = smoothstep(0.13, 0.01, d) * twinkle * star_mask;
                col += vec3<f32>(0.85, 0.92, 1.0) * star * 0.75;
            }
        }

        let moon_pos = vec2<f32>(0.685, 0.095);
        let moon_d = length(vec2<f32>((uv.x - moon_pos.x) * screen_aspect, uv.y - moon_pos.y));
        let halo = exp(-moon_d * 9.5) * (0.24 + 0.04 * sin(t * 0.8));
        col += vec3<f32>(0.72, 0.84, 1.0) * halo;
    }

    // Floating crimson/gold Pyro spirit butterflies/fireflies
    if ((u.flags & 1u) != 0u) {
        var spirits = vec3<f32>(0.0);
        for (var i = 0; i < 10; i = i + 1) {
            let fi = f32(i);
            let rnd = hash22(vec2<f32>(fi * 5.3, 19.4));
            let px = fract(rnd.x + t * (0.015 + rnd.y * 0.015) + sin(t * 0.7 + fi) * 0.04);
            let py = 0.25 + rnd.y * 0.55 + cos(t * 0.9 + fi * 1.7) * 0.05;
            let d = length(vec2<f32>((uv.x - px) * screen_aspect, uv.y - py));
            let flap = 0.6 + 0.4 * sin(t * 9.0 + fi * 2.3);
            let core = smoothstep(0.008, 0.001, d) * flap;
            let aura = exp(-d * 48.0) * 0.35 * flap;
            let is_crimson = (i % 2) == 0;
            let s_col = select(vec3<f32>(1.0, 0.78, 0.22), vec3<f32>(1.0, 0.22, 0.16), is_crimson);
            spirits += s_col * (core + aura);
        }
        col += spirits * 0.75;
    }

    return vec4<f32>(col, 1.0);
}
