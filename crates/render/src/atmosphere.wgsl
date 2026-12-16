// Smooth value noise in the plane of the cloud layer.
fn cloud_hash(p: vec2<f32>) -> f32 {
    let q = fract(p.xyx * vec3<f32>(.1031, .1030, .0973));
    let h = q + dot(q, q.yzx + 33.33);
    return fract((h.x + h.y) * h.z);
}

fn cloud_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3. - 2. * f);
    return mix(mix(cloud_hash(i), cloud_hash(i + vec2<f32>(1.,0.)), u.x),
               mix(cloud_hash(i + vec2<f32>(0.,1.)), cloud_hash(i + 1.), u.x), u.y);
}

fn cloud_density(p: vec2<f32>) -> f32 {
    var uv = p;
    var density = 0.;
    var weight = .52;
    for (var i = 0; i < 5; i++) {
        density += weight * cloud_noise(uv);
        uv = vec2<f32>(1.62*uv.x - 1.26*uv.y, 1.26*uv.x + 1.62*uv.y) + 7.11;
        weight *= .5;
    }
    return density;
}

// Alpha lanes carry scattering strength and cloud coverage respectively.
fn sky_radiance(ray: vec3<f32>, top: vec4<f32>, horizon: vec4<f32>,
                sun: vec3<f32>, direction: vec3<f32>, seconds: f32) -> vec3<f32> {
    let height = clamp(ray.y, 0., 1.);
    let mu = clamp(dot(ray, direction), -1., 1.);
    let facing = max(0., mu);
    let fade = 1. - exp(-3.6 * height);
    var sky_color = mix(horizon.rgb, top.rgb, fade);
    if top.a > 0. {
        // Approximate single scattering in a plane-parallel atmosphere.
        let air_mass = 1. / (height + .06);
        let transmission = exp(-air_mass * vec3<f32>(.065, .14, .31));
        let rayleigh = .75 * (1. + mu * mu);
        let g = .76;
        let mie = (1. - g*g) / pow(1. + g*g - 2.*g*mu, 1.5);
        let daylight = sun * (.55 * rayleigh * (1. - transmission) + .018 * mie);
        let scattered = top.rgb * transmission + daylight;
        sky_color = mix(sky_color, scattered, top.a * smoothstep(0., .26, height));
    }
    sky_color += sun * (.28 * pow(facing, 24.) + .86 * smoothstep(.99978, .9999, facing));
    if horizon.a > 0. && height > .05 {
        let uv = ray.xz * (1.85 / height) + vec2<f32>(seconds * .019, 5.3);
        let density = cloud_density(uv);
        let edge = .79 - .55 * horizon.a;
        let coverage = smoothstep(edge - .055, edge + .12, density) * smoothstep(.05,.28,height);
        let light = clamp(.64 + 2.2 * (density - cloud_noise(uv + .16 * direction.xz)), .12, 1.);
        let clouds = mix(horizon.rgb * .61 + top.rgb * .25, vec3<f32>(.64) + .46*sun, light);
        sky_color = mix(sky_color, clouds, coverage * .91);
    }
    return sky_color;
}
