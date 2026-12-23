struct ImageVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) opacity: f32,
    @location(2) linear: f32,
};

@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var image_sampler: sampler;

@vertex fn vertex(
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) opacity: f32,
    @location(3) linear: f32,
) -> ImageVertex {
    return ImageVertex(vec4<f32>(position, 0., 1.), uv, opacity, linear);
}

@fragment fn fragment(input: ImageVertex) -> @location(0) vec4<f32> {
    let texel = textureSample(image, image_sampler, input.uv);
    let alpha = texel.a * input.opacity;
    // Browsers blend display colours. An sRGB target blends linear ones, which
    // weakens dark translucent images, so raise the alpha of dark texels.
    let dark = 1. - max(texel.r, max(texel.g, texel.b));
    let raised = 1. - pow(1. - min(alpha, 1.), 2.2);
    return vec4<f32>(texel.rgb, mix(alpha, raised, dark * input.linear));
}
