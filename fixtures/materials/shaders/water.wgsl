// Colours what lies behind the surface as the scene's view volume colours the
// whole image from inside it. The box parameters repeat that volume.
fn camera_inside() -> bool {
    let offset = frame.camera - params.center;
    let angle = radians(params.yaw);
    let local = vec3<f32>(offset.x * cos(angle) + offset.z * sin(angle), offset.y,
                          offset.z * cos(angle) - offset.x * sin(angle));
    return all(abs(local) <= params.size * .5);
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

fn material(surface: Surface) -> vec4<f32> {
    let behind = scene_color(surface.pixel);
    if camera_inside() { return vec4<f32>(behind, 1.); }
    return vec4<f32>(turn_hue(behind * params.tint, params.hue_shift / 360.), 1.);
}
