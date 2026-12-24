// A steady half-transparent white sheet.
fn material(surface: Surface) -> vec4<f32> {
    return vec4<f32>(surface.color, .5);
}
