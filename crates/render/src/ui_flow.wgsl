struct Screen {
    size: vec2<f32>,
    // 1 when the target converts linear colours to sRGB.
    linear: f32,
    unused: f32,
}

@group(0) @binding(0) var<uniform> screen: Screen;
@group(0) @binding(1) var glyphs: texture_2d<f32>;
// Each row has the colours of a gradient, premultiplied, and their positions.
@group(0) @binding(2) var stops: texture_2d<f32>;
@group(0) @binding(3) var smooth_sampler: sampler;
@group(1) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(1) var image_sampler: sampler;

const SOLID: u32 = 0u;
const LINEAR: u32 = 1u;
const RADIAL: u32 = 2u;
const IMAGE: u32 = 3u;
const SHADOW: u32 = 4u;
const GLYPH: u32 = 5u;

struct Shape {
    @location(0) matrix: vec4<f32>,
    // Translation, opacity and kind.
    @location(1) place: vec4<f32>,
    // The area to draw, as position and size.
    @location(2) area: vec4<f32>,
    // The box, or the texture area of a glyph.
    @location(3) rect: vec4<f32>,
    // Top, right, bottom, left.
    @location(4) border: vec4<f32>,
    @location(5) color: vec4<f32>,
    @location(6) border_color: vec4<f32>,
    // Start and direction, or centre and radii.
    @location(7) gradient: vec4<f32>,
    // Corner radius, blur, gradient row and count of stops.
    @location(8) detail: vec4<f32>,
}

struct Fragment {
    @builtin(position) position: vec4<f32>,
    // Where the pixel is in the HUD, or in the glyph texture.
    @location(0) point: vec2<f32>,
    // Opacity and kind.
    @location(1) @interpolate(flat) look: vec2<f32>,
    @location(2) @interpolate(flat) rect: vec4<f32>,
    @location(3) @interpolate(flat) border: vec4<f32>,
    @location(4) @interpolate(flat) color: vec4<f32>,
    @location(5) @interpolate(flat) border_color: vec4<f32>,
    @location(6) @interpolate(flat) gradient: vec4<f32>,
    @location(7) @interpolate(flat) detail: vec4<f32>,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32, shape: Shape) -> Fragment {
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    let point = shape.area.xy + corner * shape.area.zw;
    let pixel = vec2<f32>(
        shape.matrix.x * point.x + shape.matrix.z * point.y,
        shape.matrix.y * point.x + shape.matrix.w * point.y,
    ) + shape.place.xy;
    var output: Fragment;
    output.position = vec4<f32>(pixel / screen.size * vec2<f32>(2., -2.) + vec2<f32>(-1., 1.), 0., 1.);
    output.point = select(point, shape.rect.xy + corner * shape.rect.zw, u32(shape.place.w + 0.5) == GLYPH);
    output.look = shape.place.zw;
    output.rect = shape.rect;
    output.border = shape.border;
    output.color = shape.color;
    output.border_color = shape.border_color;
    output.gradient = shape.gradient;
    output.detail = shape.detail;
    return output;
}

// Distance to a rectangle whose corners are ellipses with these radii.
fn distance_to(point: vec2<f32>, center: vec2<f32>, half: vec2<f32>, radii: vec2<f32>) -> f32 {
    let q = abs(point - center) - half + radii;
    if radii.x <= 0. || radii.y <= 0. || q.x <= 0. || q.y <= 0. {
        let edge = abs(point - center) - half;
        return max(edge.x, edge.y);
    }
    // Exact for circles, and close to the edge of ellipses.
    let scaled = q / radii;
    let slope = q / (radii * radii);
    let size = length(scaled);
    return size * (size - 1.) / max(length(slope), 1e-6);
}

fn premultiplied(color: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(color.rgb * color.a, color.a);
}

fn gradient_color(row: i32, count: i32, at: f32) -> vec4<f32> {
    var color = textureLoad(stops, vec2<i32>(0, row), 0);
    var from_position = textureLoad(stops, vec2<i32>(1, row), 0).x;
    for (var index = 1; index < count; index++) {
        let next = textureLoad(stops, vec2<i32>(index * 2, row), 0);
        let position = textureLoad(stops, vec2<i32>(index * 2 + 1, row), 0).x;
        if at < position {
            let part = (at - from_position) / max(position - from_position, 1e-6);
            return mix(color, next, clamp(part, 0., 1.));
        }
        color = next;
        from_position = position;
    }
    return color;
}

fn erf(x: f32) -> f32 {
    let a = abs(x);
    let r = 1. + (0.278393 + (0.230389 + 0.078108 * a * a) * a) * a;
    let s = r * r;
    return sign(x) * (1. - 1. / (s * s));
}

// A blurred box: exact across, and a sum of samples down.
fn shadow(point: vec2<f32>, half: vec2<f32>, corner: f32, sigma: f32) -> f32 {
    let low = max(point.y - half.y, -3. * sigma);
    let high = min(point.y + half.y, 3. * sigma);
    if high <= low {
        return 0.;
    }
    let step = (high - low) / 12.;
    var total = 0.;
    for (var index = 0; index < 12; index++) {
        let y = low + (f32(index) + 0.5) * step;
        let inside = max(corner - half.y + abs(point.y - y), 0.);
        let width = half.x - corner + sqrt(max(corner * corner - inside * inside, 0.));
        let scale = 0.70710678 / sigma;
        let across = 0.5 * (erf((point.x + width) * scale) - erf((point.x - width) * scale));
        total += across * exp(-0.5 * y * y / (sigma * sigma)) * step;
    }
    return clamp(total * 0.39894228 / sigma, 0., 1.);
}

fn target_color(color: vec4<f32>) -> vec4<f32> {
    if screen.linear == 0. || color.a <= 0. {
        return color;
    }
    let srgb = color.rgb / color.a;
    let linear = select(
        pow((srgb + 0.055) / 1.055, vec3<f32>(2.4)),
        srgb / 12.92,
        srgb <= vec3<f32>(0.04045),
    );
    return vec4<f32>(linear * color.a, color.a);
}

@fragment
fn fragment(input: Fragment) -> @location(0) vec4<f32> {
    let kind = u32(input.look.y + 0.5);
    let opacity = input.look.x;
    let pixel = max(length(vec2<f32>(dpdx(input.point.x), dpdy(input.point.x))), 1e-4);
    let half = input.rect.zw * 0.5;
    let center = input.rect.xy + half;
    let radius = input.detail.x;
    let inside_low = input.rect.xy + input.border.wx;
    let inside_size = max(input.rect.zw - input.border.wx - input.border.yz, vec2<f32>(1e-4));
    if kind == GLYPH {
        let size = vec2<f32>(textureDimensions(glyphs));
        let coverage = textureSampleLevel(glyphs, smooth_sampler, input.point / size, 0.).r;
        return target_color(premultiplied(input.color) * coverage * opacity);
    }
    if kind == SHADOW {
        // `rect` is the shadow. `gradient` is the box, which hides it.
        let box_half = input.gradient.zw * 0.5;
        let box_edge = distance_to(input.point, input.gradient.xy + box_half, box_half, vec2<f32>(input.border.x));
        let visible = clamp(0.5 + box_edge / pixel, 0., 1.);
        var coverage = 0.;
        if input.detail.y > 0.05 {
            coverage = shadow(input.point - center, half, radius, input.detail.y);
        } else {
            let edge = distance_to(input.point, center, half, vec2<f32>(radius));
            coverage = clamp(0.5 - edge / pixel, 0., 1.);
        }
        return target_color(premultiplied(input.color) * coverage * visible * opacity);
    }
    var fill = premultiplied(input.color);
    if kind == LINEAR {
        let at = dot(input.point - input.gradient.xy, input.gradient.zw);
        fill = gradient_color(i32(input.detail.z), i32(input.detail.w), at);
    } else if kind == RADIAL {
        let at = length((input.point - input.gradient.xy) / input.gradient.zw);
        fill = gradient_color(i32(input.detail.z), i32(input.detail.w), at);
    } else if kind == IMAGE {
        fill = premultiplied(textureSampleLevel(image, image_sampler, (input.point - inside_low) / inside_size, 0.));
    }
    let edge = distance_to(input.point, center, half, vec2<f32>(radius));
    let outer = clamp(0.5 - edge / pixel, 0., 1.);
    if any(input.border > vec4<f32>(0.)) {
        let widths = select(
            input.border.wx,
            input.border.yz,
            input.point > center,
        );
        let inside_center = inside_low + inside_size * 0.5;
        let radii = max(vec2<f32>(radius) - widths, vec2<f32>(0.));
        let inner_edge = distance_to(input.point, inside_center, inside_size * 0.5, radii);
        let inner = clamp(0.5 - inner_edge / pixel, 0., 1.);
        let border = premultiplied(input.border_color) * (1. - inner);
        fill = border + fill * (1. - border.a);
    }
    return target_color(fill * outer * opacity);
}
