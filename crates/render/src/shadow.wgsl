// Common lighting for the main, mirrored and water passes.
struct SunMap {
    projection: mat4x4<f32>,
    // Texel size, shadow strength, receiver bias in normalized depth.
    params: vec4<f32>,
};
@group(1) @binding(0) var<uniform> sun_map: SunMap;
@group(1) @binding(1) var sun_depth: texture_depth_2d;
@group(1) @binding(2) var sun_compare: sampler_comparison;

fn sunlight_at(world: vec3<f32>) -> f32 {
    if sun_map.params.y == 0. { return 1.; }
    let p = (sun_map.projection * vec4<f32>(world, 1.)).xyz;
    let uv = p.xy * vec2<f32>(.5, -.5) + .5;
    let depth = p.z - sun_map.params.z;
    // Four bilinear comparisons cover the centre and its adjacent texels.
    let d = sun_map.params.x * .65;
    let lit = .25 * (
        textureSampleCompare(sun_depth, sun_compare, uv + vec2<f32>(-d, -d), depth) +
        textureSampleCompare(sun_depth, sun_compare, uv + vec2<f32>( d, -d), depth) +
        textureSampleCompare(sun_depth, sun_compare, uv + vec2<f32>(-d,  d), depth) +
        textureSampleCompare(sun_depth, sun_compare, uv + vec2<f32>( d,  d), depth));
    let edge = max(max(abs(p.x), abs(p.y)), abs(2. * p.z - 1.));
    let amount = sun_map.params.y * (1. - smoothstep(.88, 1., edge));
    return mix(1., lit, amount);
}
