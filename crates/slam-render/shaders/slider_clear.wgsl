// Slider body clear: zeroes the prepass target (`slider_prepass.wgsl`) over the body's
// rectangle and a margin round it, the pixels the composite (`slider_body.wgsl`) then
// reads, instead of clearing the whole target for every body.

// Mirrors `BodyUniforms` in src/slider.rs; shared with slider_prepass.wgsl and slider_body.wgsl.
struct Body {
    projection: mat4x4<f32>,
    path: vec4<f32>,
    // Rectangle to clear in path coordinates: min x, min y, max x, max y.
    bounds: vec4<f32>,
    tint: vec4<f32>,
    gradient: vec4<f32>,
    texels: array<vec4<u32>, 32>,
}

@group(0) @binding(0) var<uniform> body: Body;

// `corner`: 0 or 1 on each axis, from a shared unit quad: the composite's rectangle, grown
// by a margin so that it covers every pixel the composite reads.
@vertex
fn vs_main(@location(0) corner: vec2<f32>) -> @builtin(position) vec4<f32> {
    // `path.w` past the rectangle on every side: see `clear_margin` in src/slider/render.rs.
    let local = mix(body.bounds.xy - body.path.w, body.bounds.zw + body.path.w, corner);
    return body.projection * vec4<f32>(local, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}
