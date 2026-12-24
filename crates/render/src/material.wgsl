// Games may sample inside a branch. The mip level may be wrong at its edge.
diagnostic(off, derivative_uniformity);

struct RgScene {
    camera: mat4x4<f32>, eye: vec4<f32>, ambient: vec4<f32>, sunlight: vec4<f32>,
    direction: vec4<f32>, sky_top: vec4<f32>, sky_horizon: vec4<f32>, fog: vec4<f32>,
    surface: vec4<f32>,
};
@group(0) @binding(0) var<uniform> rg_scene: RgScene;
@group(0) @binding(1) var<uniform> rg_params: array<vec4<f32>, 16>;
@group(0) @binding(2) var rg_atlas: texture_2d<f32>;
@group(0) @binding(3) var rg_atlas_sampler: sampler;
@group(1) @binding(0) var rg_behind: texture_2d<f32>;

struct Surface {
    position: vec3<f32>, normal: vec3<f32>, color: vec3<f32>, uv: vec2<f32>, pixel: vec2<f32>,
};
struct Frame {
    time: f32, height: f32, camera: vec3<f32>, ambient: vec3<f32>, sunlight: vec3<f32>,
    sun_direction: vec3<f32>, sky_top: vec3<f32>, sky_horizon: vec3<f32>,
};
var<private> frame: Frame;

fn atlas_color(uv: vec2<f32>) -> vec4<f32> {
    return textureSample(rg_atlas, rg_atlas_sampler, uv);
}

fn with_fog(color: vec3<f32>, position: vec3<f32>) -> vec3<f32> {
    let amount = smoothstep(rg_scene.fog.x, rg_scene.fog.y, length(rg_scene.eye.xyz - position));
    return mix(color, rg_scene.sky_horizon.rgb, amount);
}

fn scene_color(pixel: vec2<f32>) -> vec3<f32> {
    let last = vec2<i32>(textureDimensions(rg_behind)) - 1;
    let c = textureLoad(rg_behind, clamp(vec2<i32>(floor(pixel)), vec2<i32>(0), last), 0).rgb;
    // The image holds sRGB values where the attachment does not decode them.
    if rg_scene.fog.w < .5 { return c; }
    return select(c / 12.92, pow((c + .055) / 1.055, vec3<f32>(2.4)), c > vec3<f32>(.04045));
}

struct RgOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

@vertex fn rg_vertex(@location(0) p: vec3<f32>, @location(1) color: vec3<f32>,
                     @location(2) uv: vec2<f32>) -> RgOut {
    var o: RgOut;
    o.clip = rg_scene.camera * vec4<f32>(p, 1.);
    o.world = p;
    o.color = color;
    o.uv = uv;
    return o;
}

fn rg_shade(input: RgOut) -> vec4<f32> {
    let flat_normal = cross(dpdx(input.world), dpdy(input.world));
    let size = length(flat_normal);
    let view = rg_scene.eye.xyz - input.world;
    var normal = select(vec3<f32>(0., 1., 0.), flat_normal / max(size, 1e-30), size > 0.);
    if dot(normal, view) < 0. { normal = -normal; }
    frame = Frame(rg_scene.fog.z, rg_scene.surface.w, rg_scene.eye.xyz, rg_scene.ambient.rgb,
                  rg_scene.sunlight.rgb, rg_scene.direction.xyz, rg_scene.sky_top.rgb,
                  rg_scene.sky_horizon.rgb);
    rg_load_params();
    let c = material(Surface(input.world, normal, input.color, input.uv, input.clip.xy));
    // The image stays opaque whatever an opaque material returns.
    return vec4<f32>(max(c.rgb, vec3<f32>(0.)), select(clamp(c.a, 0., 1.), 1., rg_opaque));
}

@fragment fn rg_fragment(input: RgOut) -> @location(0) vec4<f32> {
    return rg_shade(input);
}
@fragment fn rg_encode_srgb(input: RgOut) -> @location(0) vec4<f32> {
    let c = rg_shade(input);
    return vec4<f32>(select(12.92*c.rgb, 1.055*pow(c.rgb,vec3<f32>(1./2.4))-.055,
                            c.rgb>vec3<f32>(.0031308)), c.a);
}
