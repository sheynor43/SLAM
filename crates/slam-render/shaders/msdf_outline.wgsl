// Outline of multi-channel signed distance field text (ADR-0114): the vertices,
// bindings and field decoding of `msdf.wgsl`, with a band of coverage centred on the
// glyph's edge instead of its inside. The band is as wide as the field's range allows
// (`DISTANCE_RANGE` atlas pixels of the intro's glyphs, made at `slam_text::EM_PX_HIRES`),
// so it grows with the text. The colour is straight alpha; the band only scales alpha.

struct Globals {
    // Maps positions to clip space (y up, z in [0, 1]).
    projection: mat4x4<f32>,
    // x: the power colours are raised to before blending (1 / gamma, ADR-0246).
    params: vec4<f32>,
}

@group(0) @binding(0) var<uniform> globals: Globals;

// Raises the drawn colour to the frame's power (1 / gamma, ADR-0246) before blending;
// skipped at 1, so the menus' pixels stay as they are.
fn graded(colour: vec4<f32>) -> vec4<f32> {
    let power = globals.params.x;
    if power == 1.0 {
        return colour;
    }
    return vec4<f32>(pow(max(colour.rgb, vec3<f32>(0.0)), vec3<f32>(power)), colour.a);
}
@group(1) @binding(0) var glyph_texture: texture_2d<f32>;
@group(2) @binding(0) var glyph_sampler: sampler;

// Total distance range of the field in atlas pixels; `slam_text::msdf::DISTANCE_RANGE`.
const DISTANCE_RANGE: f32 = 4.0;

struct VertexInput {
    @location(0) position: vec2<f32>,
    @location(1) colour: vec4<f32>,
    @location(2) uv: vec2<f32>,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) colour: vec4<f32>,
    @location(1) uv: vec2<f32>,
}

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.position = globals.projection * vec4<f32>(in.position, 0.0, 1.0);
    out.colour = in.colour;
    out.uv = in.uv;
    return out;
}

fn median(a: f32, b: f32, c: f32) -> f32 {
    return max(min(a, b), min(max(a, b), c));
}

@fragment
fn fs_main(@location(0) colour: vec4<f32>, @location(1) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let field = textureSample(glyph_texture, glyph_sampler, uv).rgb;
    // As in `msdf.wgsl`: the field's range in screen pixels, at least one.
    let unit_range = vec2<f32>(DISTANCE_RANGE) / vec2<f32>(textureDimensions(glyph_texture, 0));
    let footprint = max(fwidth(uv), vec2<f32>(1e-6));
    let screen_range = max(0.5 * dot(unit_range, vec2<f32>(1.0) / footprint), 1.0);
    let distance = screen_range * (median(field.r, field.g, field.b) - 0.5);
    // Half the band in screen pixels: with its antialiasing it ends where the field still
    // holds distances (`screen_range / 2` from the edge); beyond, the field saturates and
    // the band would cover the whole quad.
    let half_band = 0.5 * screen_range - 0.5;
    let coverage = clamp(half_band - abs(distance) + 0.5, 0.0, 1.0);
    return graded(vec4<f32>(colour.rgb, colour.a * coverage));
}
