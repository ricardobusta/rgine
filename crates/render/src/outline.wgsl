struct Settings {
    line: vec4<f32>,
    fill: vec4<f32>,
    // Line width in pixels, search radius, sRGB encoding, whole pixels only.
    shape: vec4<f32>,
};
// The first pass reads the mask. The second reads the distances it wrote.
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<uniform> settings: Settings;

@vertex fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(index % 2u) * 4. - 1., f32(index / 2u) * 4. - 1., 0., 1.);
}

fn load(at: vec2<i32>) -> f32 {
    return textureLoad(source, clamp(at, vec2<i32>(0), vec2<i32>(textureDimensions(source)) - 1), 0).r;
}

// Pixels to the nearest masked pixel in this row, in steps of 1/255.
// One means that none is in reach.
@fragment fn spread(@builtin(position) position: vec4<f32>) -> @location(0) f32 {
    let at = vec2<i32>(position.xy);
    let radius = i32(settings.shape.y);
    for (var i = 0; i <= radius; i += 1) {
        if max(load(at - vec2<i32>(i, 0)), load(at + vec2<i32>(i, 0))) > .5 {
            return f32(i) / 255.;
        }
    }
    return 1.;
}

// Rows and columns together give the exact distance to the mask.
@fragment fn compose(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let at = vec2<i32>(position.xy);
    let radius = i32(settings.shape.y);
    var nearest = 1.e6;
    for (var i = -radius; i <= radius; i += 1) {
        let across = round(load(at + vec2<i32>(0, i)) * 255.);
        if across < 255. { nearest = min(nearest, across * across + f32(i * i)); }
    }
    let distance = sqrt(nearest);
    var c = settings.line;
    if distance < .5 {
        c = settings.fill;
    } else if settings.shape.w > .5 {
        c.a = select(0., 1., distance < settings.shape.x + .01);
    } else {
        c.a = clamp(settings.shape.x + 1. - distance, 0., 1.);
    }
    if settings.shape.z < .5 { return c; }
    return vec4<f32>(select(12.92*c.rgb, 1.055*pow(c.rgb,vec3<f32>(1./2.4))-.055,
                            c.rgb>vec3<f32>(.0031308)), c.a);
}
