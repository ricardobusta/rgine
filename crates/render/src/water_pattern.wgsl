struct Scene {
    camera: mat4x4<f32>, eye: vec4<f32>, ambient: vec4<f32>, sunlight: vec4<f32>,
    direction: vec4<f32>, skyTop: vec4<f32>, skyHorizon: vec4<f32>, fog: vec4<f32>,
    surface: vec4<f32>,
};
struct Pattern {
    low_opacity: vec4<f32>,
    middle_cells: vec4<f32>,
    high_contrast: vec4<f32>,
    flow: vec4<f32>,
    steps_pixels: vec4<f32>,
};
@group(0) @binding(0) var<uniform> scene: Scene;
@group(0) @binding(1) var<uniform> patterns: array<Pattern, 8>;

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) tint: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) @interpolate(flat) pattern: u32,
};

@vertex fn vertex(@location(0) p: vec3<f32>, @location(1) tint: vec3<f32>,
                  @location(2) uv: vec2<f32>, @location(3) material: vec4<u32>) -> Out {
    var o: Out;
    o.world = p;
    o.clip = scene.camera * vec4<f32>(p, 1.);
    o.tint = tint;
    o.uv = uv;
    o.pattern = material.x;
    return o;
}

// Integer mixing keeps the cells identical across graphics backends.
fn cell_hash(cell: vec2<f32>) -> vec2<f32> {
    var v = bitcast<vec2<u32>>(vec2<i32>(cell)) * 1664525u + 1013904223u;
    v.x += v.y * 1664525u;
    v.y += v.x * 1664525u;
    v ^= v >> vec2<u32>(16u);
    v.x += v.y * 1664525u;
    v.y += v.x * 1664525u;
    v ^= v >> vec2<u32>(16u);
    return vec2<f32>(v >> vec2<u32>(8u)) / 16777215.;
}

// Distance to the nearest cell point. Each point starts at its own phase and
// orbits at its own speed, so the first frame is irregular too.
fn cells(p: vec2<f32>, t: f32) -> f32 {
    let base = floor(p);
    let local = p - base;
    var nearest = 8.;
    for (var y = -1; y <= 1; y += 1) {
        for (var x = -1; x <= 1; x += 1) {
            let step = vec2<f32>(f32(x), f32(y));
            let h = cell_hash(base + step);
            let turn = h.yx * t + h * 6.2831853;
            let point = step + .5 + .5 * vec2<f32>(sin(turn.x), cos(turn.y));
            nearest = min(nearest, distance(point, local));
        }
    }
    return nearest;
}

// Random values at the corners of each cell, joined by a smooth curve.
fn smooth_values(p: vec2<f32>) -> f32 {
    let base = floor(p);
    let local = p - base;
    let w = local * local * (3. - 2. * local);
    let low = mix(cell_hash(base).x, cell_hash(base + vec2<f32>(1., 0.)).x, w.x);
    let high = mix(cell_hash(base + vec2<f32>(0., 1.)).x, cell_hash(base + 1.).x, w.x);
    return mix(low, high, w.y);
}

fn layer(p: vec2<f32>, t: f32, values: bool) -> f32 {
    if !values { return cells(p, t); }
    return .125 * smooth_values(p) + .25 * smooth_values(p * .5) + .5 * smooth_values(p * .25);
}

fn colour(input: Out) -> vec4<f32> {
    let p = patterns[input.pattern];
    let t = scene.fog.z;
    let pixels = p.steps_pixels.y;
    var uv = input.uv;
    if pixels > 0. { uv = floor(uv * pixels) / pixels; }
    let values = p.steps_pixels.z > .5;
    let first = layer((uv + t * p.flow.xy) * p.middle_cells.w, t, values);
    let second = layer((uv + t * p.flow.zw) * p.middle_cells.w, t, values);
    var band = clamp(pow(max(2. * first - second, 0.), p.high_contrast.w), 0., 1.);
    let steps = p.steps_pixels.x;
    if steps > 0. { band = floor(band * steps) / steps; }
    let ramp = mix(mix(p.low_opacity.rgb, p.middle_cells.rgb, band),
                   mix(p.middle_cells.rgb, p.high_contrast.rgb, band), band);
    let fog = smoothstep(scene.fog.x, scene.fog.y, length(scene.eye.xyz - input.world));
    return vec4<f32>(mix(ramp * input.tint, scene.skyHorizon.rgb, fog), p.low_opacity.w);
}

@fragment fn fragment(input: Out) -> @location(0) vec4<f32> {
    return colour(input);
}
@fragment fn encode_srgb(input: Out) -> @location(0) vec4<f32> {
    let c = colour(input);
    return vec4<f32>(select(12.92*c.rgb, 1.055*pow(c.rgb,vec3<f32>(1./2.4))-.055,
                            c.rgb>vec3<f32>(.0031308)), c.a);
}
