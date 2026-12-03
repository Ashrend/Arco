@group(0) @binding(0)
var<uniform> world_to_clip: mat4x4<f32>;

@group(1) @binding(0)
var skin: texture_2d<f32>;
@group(1) @binding(1)
var skin_sampler: sampler;

struct FragmentInput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
}

@vertex
fn vertex_main(
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) screen_space: f32,
) -> FragmentInput {
    let point = vec4<f32>(position, 1.0);
    let clip = select(world_to_clip * point, point, screen_space > 0.5);
    return FragmentInput(clip, color, uv);
}

@fragment
fn fragment_main(input: FragmentInput) -> @location(0) vec4<f32> {
    let color = textureSample(skin, skin_sampler, input.uv) * input.color;
    if color.a < 0.004 {
        discard;
    }
    return color;
}

@fragment
fn fragment_long_effect(input: FragmentInput) -> @location(0) vec4<f32> {
    let texel = textureSample(skin, skin_sampler, input.uv);
    let color = texel * input.color;
    return vec4<f32>(color.rgb * texel.a, color.a);
}

@fragment
fn fragment_mask(input: FragmentInput) -> @location(0) f32 {
    if textureSample(skin, skin_sampler, input.uv).a * input.color.a <= 0.1 {
        discard;
    }
    return 1.0;
}
