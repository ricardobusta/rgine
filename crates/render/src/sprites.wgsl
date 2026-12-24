@group(0) @binding(0) var atlas: texture_2d<f32>;
@group(0) @binding(1) var sampling: sampler;
struct Sprite {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) clip_xy: vec2<f32>,
    @location(2) color: vec4<f32>,
};
@vertex fn vertex(@location(0) xyuv: vec4<f32>, @location(1) color: vec4<f32>) -> Sprite {
    return Sprite(vec4<f32>(xyuv.xy,0.,1.), xyuv.zw, xyuv.xy, color);
}
@fragment fn fragment(input: Sprite) -> @location(0) vec4<f32> {
    return textureSample(atlas,sampling,input.uv) * input.color;
}
@fragment fn encode_srgb(input: Sprite) -> @location(0) vec4<f32> {
    return display_color(textureSample(atlas,sampling,input.uv) * input.color);
}

fn display_color(c: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(select(12.92*c.rgb,1.055*pow(c.rgb,vec3<f32>(1./2.4))-0.055,c.rgb>vec3<f32>(.0031308)),c.a);
}

struct Light {
    position_radius: vec4<f32>,
    color: vec4<f32>,
};
struct Lighting {
    viewport_count: vec4<f32>,
    ambient: vec4<f32>,
    lights: array<Light, 8>,
};
@group(1) @binding(0) var<uniform> lighting: Lighting;

fn lit_color(input: Sprite) -> vec4<f32> {
    let pixel = (input.clip_xy * vec2<f32>(0.5, -0.5) + 0.5) * lighting.viewport_count.xy;
    let texel = textureSample(atlas, sampling, input.uv) * input.color;
    var irradiance = lighting.ambient.rgb;
    for (var i = 0u; i < u32(lighting.viewport_count.z); i += 1u) {
        let light = lighting.lights[i];
        let delta = (pixel - light.position_radius.xy) * light.position_radius.z;
        let amount = max(0., 1. - dot(delta, delta));
        irradiance += amount * amount * light.color.rgb;
    }
    return vec4<f32>(min(texel.rgb * irradiance, vec3<f32>(1.)), texel.a);
}

@fragment fn lit_fragment(input: Sprite) -> @location(0) vec4<f32> {
    return lit_color(input);
}

@fragment fn lit_encode_srgb(input: Sprite) -> @location(0) vec4<f32> {
    return display_color(lit_color(input));
}
