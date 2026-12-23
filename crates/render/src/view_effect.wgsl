struct Settings {
    tint_hue: vec4<f32>,
    blur: vec4<f32>,
    view: vec4<f32>,
};
@group(0) @binding(0) var world: texture_2d<f32>;
@group(0) @binding(1) var depth: texture_2d<f32>;
@group(0) @binding(2) var<uniform> settings: Settings;

@group(0) @binding(3) var exact: sampler;

@vertex fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(index % 2u) * 4. - 1., f32(index / 2u) * 4. - 1., 0., 1.);
}

fn linear_colour(at: vec2<i32>) -> vec3<f32> {
    let c = textureLoad(world, at, 0).rgb;
    if settings.view.z < .5 { return c; }
    return select(c / 12.92, pow((c + .055) / 1.055, vec3<f32>(2.4)), c > vec3<f32>(.04045));
}

// How far into the blur range a pixel lies, from 0 to 1.
fn softness(at: vec2<i32>) -> f32 {
    let near = settings.view.x;
    let far = settings.view.y;
    let uv = (vec2<f32>(at) + .5) / vec2<f32>(textureDimensions(depth));
    let stored = textureSampleLevel(depth, exact, uv, 0.).r;
    let distance = near * far / (far - stored * (far - near));
    return clamp((distance - settings.blur.x) / (settings.blur.y - settings.blur.x), 0., 1.);
}

fn blurred(at: vec2<i32>) -> vec3<f32> {
    let center = linear_colour(at);
    let radius = settings.blur.z * softness(at);
    if radius < .5 { return center; }
    let last = vec2<i32>(textureDimensions(world)) - 1;
    var sum = center;
    var weight = 1.;
    for (var i = 1; i <= 32; i += 1) {
        // A golden-angle spiral covers the disc evenly.
        let ring = sqrt(f32(i) / 32.);
        let angle = f32(i) * 2.3999632;
        let offset = ring * radius * vec2<f32>(cos(angle), sin(angle));
        let tap = clamp(at + vec2<i32>(round(offset)), vec2<i32>(0), last);
        // Sharp foreground pixels must not bleed into the soft background.
        let w = exp(-2. * ring * ring) * softness(tap);
        sum += w * linear_colour(tap);
        weight += w;
    }
    return sum / weight;
}

fn turn_hue(c: vec3<f32>, turns: f32) -> vec3<f32> {
    let high = max(c.r, max(c.g, c.b));
    let range = high - min(c.r, min(c.g, c.b));
    if range <= 0. || turns == 0. { return c; }
    var hue = (c.r - c.g) / range + 4.;
    if high == c.r { hue = (c.g - c.b) / range; }
    else if high == c.g { hue = (c.b - c.r) / range + 2.; }
    let ramp = abs(fract(hue / 6. + turns + vec3<f32>(1., 2. / 3., 1. / 3.)) * 6. - 3.);
    return high - range + range * clamp(ramp - 1., vec3<f32>(0.), vec3<f32>(1.));
}

@fragment fn fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let c = turn_hue(blurred(vec2<i32>(position.xy)) * settings.tint_hue.rgb, settings.tint_hue.w);
    if settings.view.z < .5 { return vec4<f32>(c, 1.); }
    return vec4<f32>(select(12.92*c, 1.055*pow(c,vec3<f32>(1./2.4))-.055, c>vec3<f32>(.0031308)), 1.);
}
