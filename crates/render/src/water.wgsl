struct Scene {
    camera: mat4x4<f32>, eye: vec4<f32>, ambient: vec4<f32>, sunlight: vec4<f32>,
    direction: vec4<f32>, skyTop: vec4<f32>, skyHorizon: vec4<f32>, fog: vec4<f32>,
    surface: vec4<f32>,
};
@group(0) @binding(0) var<uniform> scene: Scene;
@group(0) @binding(1) var reflected_scene: texture_2d<f32>;
@group(0) @binding(2) var mirror_sampler: sampler;

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) tint: vec3<f32>,
};

fn waves(p: vec2<f32>, t: f32) -> vec3<f32> {
    let phase = vec3<f32>(p.x * 2.1 + p.y * 1.4 + t * 1.3,
                          p.x * 3.3 - p.y * 4.1 + t * 1.65,
                          p.x * 5.2 + p.y * 7.8 - t * 2.3);
    let size = vec3<f32>(.013, .006, .002);
    let slope = cos(phase) * size;
    return vec3<f32>(dot(sin(phase), size), dot(slope, vec3<f32>(2.1, 3.3, 5.2)),
                     dot(slope, vec3<f32>(1.4, -4.1, 7.8)));
}

@vertex fn vertex(@location(0) p: vec3<f32>, @location(1) color: vec3<f32>) -> Out {
    var o: Out;
    o.world = p + vec3<f32>(0., waves(p.xz, scene.fog.z).x, 0.);
    o.clip = scene.camera * vec4<f32>(o.world, 1.);
    o.tint = color;
    return o;
}

fn colour(input: Out) -> vec3<f32> {
    let p = input.world.xz;
    let t = scene.fog.z;
    let v = normalize(scene.eye.xyz - input.world);
    let l = scene.direction.xyz;
    let dist = length(scene.eye.xyz - input.world);
    let flow = p + .11 * sin(p.yx * 3.4 + t * .64) + .047 * sin(p * 6.2 - t * .79);
    let ripples = vec2<f32>(sin(flow.x * 17.2 + flow.y * 21.3 + t * 3.7),
                            sin(flow.y * 28. + flow.x * 9.7 - t * 4.4));
    let slope = waves(p, t).yz + .028 * ripples * (1. - smoothstep(5., 22., dist));
    let n = normalize(vec3<f32>(-slope.x, 1., -slope.y));
    let fresnel = .055 + .87 * pow(1. - clamp(dot(n,v), 0., 1.), 5.);
    var sky = scene.skyHorizon.rgb;
    if scene.direction.w > 0. {
        sky = sky_radiance(reflect(-v,n), scene.skyTop, scene.skyHorizon, scene.sunlight.rgb, l, t);
    }
    let plane = scene.camera * vec4<f32>(p.x, scene.surface.y, p.y, 1.);
    let uv = plane.xy / max(.001, plane.w) * vec2<f32>(.5, -.5) + .5;
    let offset = slope * vec2<f32>(.12, .28) * min(1., 8. / max(dist, .01));
    let mirror = textureSample(reflected_scene, mirror_sampler, uv + offset);
    var reflected = mirror.rgb;
    if scene.fog.w > .5 {
        reflected = select(reflected / 12.92, pow((reflected + .055) / 1.055, vec3<f32>(2.4)),
                           reflected > vec3<f32>(.04045));
    }
    let coverage = select(0., mirror.a, scene.surface.z > 0.);
    let environment = mix(sky, reflected, coverage);
    let glint = pow(max(0., dot(reflect(-l,n),v)), 180.);
    let lace = 1. - smoothstep(.025, .16, abs(ripples.x + ripples.y * .72));
    let caustic = lace * (1. - smoothstep(2., 12., dist));
    let visibility = sunlight_at(input.world);
    let pool = input.tint * mix(.52, 1., visibility) * (.83 + .17 * n.y + caustic * .48);
    let surface = mix(pool, environment, fresnel) + scene.sunlight.rgb * visibility * (glint * 1.8 + caustic * .024);
    return mix(surface, scene.skyHorizon.rgb, smoothstep(scene.fog.x, scene.fog.y, dist));
}

@fragment fn fragment(input: Out) -> @location(0) vec4<f32> {
    return vec4<f32>(colour(input), 1.);
}
@fragment fn encode_srgb(input: Out) -> @location(0) vec4<f32> {
    let c = colour(input);
    return vec4<f32>(select(12.92*c, 1.055*pow(c,vec3<f32>(1./2.4))-.055, c>vec3<f32>(.0031308)), 1.);
}
