@group(0) @binding(0) var<uniform> scene: array<vec4<f32>, 12>;
@group(1) @binding(0) var panorama: texture_2d<f32>;
@group(1) @binding(1) var panorama_sampler: sampler;

struct SkyPoint {
    @builtin(position) position: vec4<f32>,
    @location(0) ray: vec3<f32>,
};

@vertex fn vertex(@builtin(vertex_index) i: u32) -> SkyPoint {
    var points = array<vec2<f32>,3>(vec2<f32>(-1.,-1.),vec2<f32>(3.,-1.),vec2<f32>(-1.,3.));
    let p = points[i];
    let right = vec3<f32>(scene[0].x, scene[1].x, scene[2].x);
    let up = vec3<f32>(scene[0].y, scene[1].y, scene[2].y);
    let forward = vec3<f32>(scene[0].w, scene[1].w, scene[2].w);
    let ray = forward + right * p.x / dot(right,right) + up * p.y / dot(up,up);
    return SkyPoint(vec4<f32>(p, .999, 1.), ray);
}

// The centre column faces -z and columns to its right turn towards +x.
@fragment fn fragment(input: SkyPoint) -> @location(0) vec4<f32> {
    let ray = normalize(input.ray);
    let turn = atan2(ray.x, -ray.z) * 0.15915494;
    let uv = vec2<f32>(fract(0.5 + turn), acos(clamp(ray.y, -1., 1.)) * 0.31830989);
    // One level avoids a seam where the angle wraps.
    return vec4<f32>(textureSampleLevel(panorama, panorama_sampler, uv, 0.).rgb, 1.);
}
