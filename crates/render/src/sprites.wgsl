@group(0) @binding(0) var atlas: texture_2d<f32>;
@group(0) @binding(1) var nearest: sampler;
struct Sprite {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};
@vertex fn vertex(@location(0) xyuv: vec4<f32>) -> Sprite {
    return Sprite(vec4<f32>(xyuv.xy,0.,1.), xyuv.zw);
}
@fragment fn fragment(input: Sprite) -> @location(0) vec4<f32> {
    return textureSample(atlas,nearest,input.uv);
}
@fragment fn encode_srgb(input: Sprite) -> @location(0) vec4<f32> {
    let c = textureSample(atlas,nearest,input.uv);
    return vec4<f32>(select(12.92*c.rgb,1.055*pow(c.rgb,vec3<f32>(1./2.4))-0.055,c.rgb>vec3<f32>(.0031308)),c.a);
}
