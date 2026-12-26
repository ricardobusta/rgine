struct Scene {
    camera: mat4x4<f32>,
    eye: vec4<f32>,
    ambient: vec4<f32>,
    sunlight: vec4<f32>,
    direction: vec4<f32>,
    skyTop: vec4<f32>,
    skyHorizon: vec4<f32>,
    fog: vec4<f32>,
    surface: vec4<f32>,
};
@group(0) @binding(0) var<uniform> scene: Scene;
@group(0) @binding(1) var albedo_texture: texture_2d<f32>;
@group(0) @binding(2) var albedo_sampler: sampler;

struct LocalLight {
    position_range: vec4<f32>,
    radiance: vec4<f32>,
    direction: vec4<f32>,
    cone: vec4<f32>,
};
struct LocalLights {
    count: vec4<f32>,
    lights: array<LocalLight, 8>,
};
@group(2) @binding(0) var<uniform> local: LocalLights;

struct Output {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) world: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) @interpolate(flat) material: vec4<u32>,
    @location(4) normal: vec3<f32>,
    @location(5) tangent: vec4<f32>,
};

fn vertex_core(p: vec3<f32>, color: vec3<f32>, uv: vec2<f32>, material: vec4<u32>,
               offset: vec3<f32>, yaw: vec2<f32>, normal: vec3<f32>, tangent: vec4<f32>) -> Output {
    var output: Output;
    let rotated = vec3<f32>(p.x*yaw.y-p.z*yaw.x, p.y, p.x*yaw.x+p.z*yaw.y);
    output.world = rotated + offset;
    if material.x == 1u && scene.surface.x > 0. {
        let wave = dot(output.world.xz, vec2<f32>(1.31, .83)) - scene.fog.z * 1.87;
        let gust = .68 * sin(wave) + .32 * sin(wave * 2.3 + output.world.y * 3.7);
        output.world += vec3<f32>(.87, 0., .43) * gust * scene.surface.x;
    }
    output.position = scene.camera * vec4<f32>(output.world, 1.);
    output.color = color;
    output.uv = uv;
    output.material = material;
    output.normal = vec3<f32>(normal.x*yaw.y-normal.z*yaw.x, normal.y,
                              normal.x*yaw.x+normal.z*yaw.y);
    output.tangent = vec4<f32>(tangent.x*yaw.y-tangent.z*yaw.x, tangent.y,
                               tangent.x*yaw.x+tangent.z*yaw.y, tangent.w);
    return output;
}

@vertex
fn vertex(@location(0) p: vec3<f32>, @location(1) color: vec3<f32>, @location(4) uv: vec2<f32>,
          @location(5) material: vec4<u32>,
          @location(2) offset: vec3<f32>, @location(3) yaw: vec2<f32>) -> Output {
    return vertex_core(p, color, uv, material, offset, yaw, vec3<f32>(0.), vec4<f32>(0.));
}

@vertex
fn vertex_smooth(@location(0) p: vec3<f32>, @location(1) color: vec3<f32>,
                 @location(4) uv: vec2<f32>, @location(5) material: vec4<u32>,
                 @location(2) offset: vec3<f32>, @location(3) yaw: vec2<f32>,
                 @location(6) normal: vec3<f32>, @location(7) tangent: vec4<f32>) -> Output {
    return vertex_core(p, color, uv, material, offset, yaw, normal, tangent);
}

// The vertex entry is shared so moving actors and wind stay aligned.
@fragment
fn shadow_fragment(input: Output) {
    let alpha = textureSample(albedo_texture, albedo_sampler, input.uv).a;
    if input.material.x == 2u || (input.material.x == 1u && alpha < .42) { discard; }
}

// The outlined parts of the image. Foliage keeps its cutouts.
@fragment
fn mask_fragment(input: Output) -> @location(0) f32 {
    let alpha = textureSample(albedo_texture, albedo_sampler, input.uv).a;
    if input.material.x == 1u && alpha < .42 { discard; }
    return 1.;
}

// GGX distribution, correlated Smith visibility and Schlick Fresnel.
// Sunlight is calibrated to the existing white diffuse response (irradiance / pi).
fn direct_pbr(base: vec3<f32>, n: vec3<f32>, v: vec3<f32>, l: vec3<f32>,
              direct: vec3<f32>, roughness: f32, metal: f32) -> vec3<f32> {
    let h = (l+v) * inverseSqrt(max(dot(l+v, l+v), 1.e-8));
    let nv = clamp(dot(n,v), .001, 1.);
    let nl = clamp(dot(n,l), 0., 1.);
    let nh = clamp(dot(n,h), 0., 1.);
    let vh = clamp(dot(v,h), 0., 1.);
    let alpha = max(.005, roughness * roughness);
    let a2 = alpha * alpha;
    let d = nh*nh*(a2 - 1.) + 1.;
    let distribution = a2 / (d*d);
    let gv = nl * sqrt(nv*nv*(1.-a2)+a2);
    let gl = nv * sqrt(nl*nl*(1.-a2)+a2);
    let visibility = .5 / max(gv+gl, 1.e-6);
    let f0 = mix(vec3<f32>(.04), base, metal);
    let f = f0 + (1.-f0) * pow(1.-vh, 5.);
    let diffuse = (1.-metal)*base;
    let specular = distribution * visibility * f;
    return direct * nl * ((1.-f)*diffuse + specular);
}

fn ambient_pbr(base: vec3<f32>, n: vec3<f32>, v: vec3<f32>, roughness: f32, metal: f32) -> vec3<f32> {
    let f0 = mix(vec3<f32>(.04), base, metal);
    let nv = clamp(dot(n,v), .001, 1.);
    let diffuse = (1.-metal)*base;
    let sky = mix(scene.skyHorizon.rgb, scene.skyTop.rgb, clamp(reflect(-v,n).y, 0., 1.));
    let env_f = f0 + (max(vec3<f32>(1.-roughness),f0)-f0) * pow(1.-nv,5.);
    return scene.ambient.rgb * ((1.-env_f)*diffuse + env_f*sky);
}

fn shade_local(world: vec3<f32>, base: vec3<f32>, normal: vec3<f32>, view: vec3<f32>,
               pbr: bool, roughness: f32, metal: f32) -> vec3<f32> {
    var sum = vec3<f32>(0.);
    for (var i = 0u; i < u32(local.count.x); i += 1u) {
        let light = local.lights[i];
        let to_light = light.position_range.xyz - world;
        let distance = length(to_light);
        let relative = distance * light.position_range.w;
        if relative >= 1. { continue; }
        let l = to_light / max(distance, 1.e-6);
        var strength = (1. - relative * relative);
        strength *= strength;
        if light.cone.z > 0. {
            strength *= smoothstep(light.cone.y, light.cone.x, dot(-l, light.direction.xyz));
        }
        let radiance = strength * light.radiance.rgb;
        if pbr {
            sum += direct_pbr(base, normal, view, l, radiance, roughness, metal);
        } else {
            sum += base * radiance * max(dot(normal, l), 0.);
        }
    }
    return sum;
}

fn shade(input: Output) -> vec3<f32> {
    let direct = scene.sunlight.rgb * sunlight_at(input.world);
    let texel = textureSample(albedo_texture, albedo_sampler, input.uv);
    let kind = input.material.x;
    let albedo = select(texel.rgb, vec3<f32>(1.), kind == 3u);
    let base = input.color * albedo;
    let to_eye = scene.eye.xyz - input.world;
    let distance = length(to_eye);
    let view = to_eye / max(distance, 1.e-6);
    let dx = dpdx(input.world);
    let dy = dpdy(input.world);
    let n = cross(dx, dy);
    let facing = select(-1., 1., dot(n,view) > 0.);
    let face = facing * n * inverseSqrt(max(dot(n,n), 1.e-30));
    let smooth_normal = input.normal * inverseSqrt(max(dot(input.normal, input.normal), 1.e-30));
    let shading_normal = select(face, smooth_normal * select(-1., 1., dot(smooth_normal, view) >= 0.),
                                dot(input.normal, input.normal) > .25);
    let lum = dot(albedo, vec3<f32>(.2126, .7152, .0722));
    let grad = dpdx(lum)*cross(dy,shading_normal) + dpdy(lum)*cross(shading_normal,dx);
    if scene.surface.z < 0. && input.world.y < scene.surface.y { discard; }
    if kind == 1u && texel.a < .42 { discard; }

    let fog = smoothstep(scene.fog.x, scene.fog.y, distance);
    let diffuse = max(0., dot(shading_normal, scene.direction.xyz));
    var color = base * (scene.ambient.rgb + direct * (diffuse + select(0., .22, kind == 1u)));
    if input.material.y > 0u {
        let factors = vec3<f32>(input.material.yzw) / 255.;
        let relief = factors.z * factors.z;
        let normal = normalize(shading_normal - grad * (facing*relief / max(length(n), 1.e-15)));
        let bounded = clamp(base, vec3<f32>(0.), vec3<f32>(1.));
        color = direct_pbr(bounded, normal, view, scene.direction.xyz, direct, factors.x, factors.y)
            + ambient_pbr(bounded, normal, view, factors.x, factors.y)
            + shade_local(input.world, bounded, normal, view, true, factors.x, factors.y);
    } else if kind != 2u {
        color += shade_local(input.world, base, shading_normal, view, false, 0., 0.);
    }
    if kind == 2u {
        // The mesh V coordinate represents travel time along the falling sheet.
        let flow = input.uv.y - scene.fog.z * 1.24;
        let u = input.uv.x;
        let rivulet = sin(u * 82. + sin(flow * 11. + u * 13.) * 1.8);
        let bubbles = sin(flow * 31. + sin(u * 46.) * 3.) * sin(u * 113. - flow * 7.);
        let foam = smoothstep(.76, 1., input.uv.y) + .16 * bubbles + .18 * rivulet;
        color = mix(input.color, vec3<f32>(.96, 1., 1.), clamp(.27 + foam, 0., 1.));
    }
    return mix(color, scene.skyHorizon.rgb, fog);
}

@fragment
fn fragment(input: Output) -> @location(0) vec4<f32> {
    return vec4<f32>(shade(input), 1.);
}

@fragment
fn encode_srgb(input: Output) -> @location(0) vec4<f32> {
    let c = shade(input);
    let display = select(12.92 * c, 1.055 * pow(c, vec3<f32>(1. / 2.4)) - 0.055,
                         c > vec3<f32>(0.0031308));
    return vec4<f32>(display, 1.);
}
