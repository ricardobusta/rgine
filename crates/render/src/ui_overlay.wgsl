struct HudVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex fn vertex(@location(0) position: vec2<f32>, @location(1) color: vec4<f32>) -> HudVertex {
    return HudVertex(vec4<f32>(position, 0., 1.), color);
}

@fragment fn fragment(input: HudVertex) -> @location(0) vec4<f32> {
    return input.color;
}
