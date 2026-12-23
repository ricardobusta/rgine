struct TextVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@group(0) @binding(0) var glyph: texture_2d<f32>;
@group(0) @binding(1) var glyph_sampler: sampler;

@vertex fn vertex(
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
) -> TextVertex {
    return TextVertex(vec4<f32>(position, 0., 1.), uv, color);
}

@fragment fn fragment(input: TextVertex) -> @location(0) vec4<f32> {
    let coverage = textureSample(glyph, glyph_sampler, input.uv).r;
    return vec4<f32>(input.color.rgb, input.color.a * coverage);
}
