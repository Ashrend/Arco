@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;

struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vertex_main(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Vertex(vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0), uv);
}

fn sample_at(uv: vec2<f32>, offset: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(source, linear_sampler, uv + offset / vec2<f32>(textureDimensions(source)), 0.0);
}

@fragment
fn downsample(v: Vertex) -> @location(0) vec4<f32> {
    let uv = v.uv;
    return (4.0 * sample_at(uv, vec2<f32>(0.0))
        + sample_at(uv, vec2<f32>(-1.5, -1.5)) + sample_at(uv, vec2<f32>(1.5, -1.5))
        + sample_at(uv, vec2<f32>(-1.5, 1.5)) + sample_at(uv, vec2<f32>(1.5, 1.5))) * 0.125;
}

@fragment
fn upsample(v: Vertex) -> @location(0) vec4<f32> {
    let uv = v.uv;
    return (sample_at(uv, vec2<f32>(-1.5, 0.0)) + sample_at(uv, vec2<f32>(1.5, 0.0))
        + sample_at(uv, vec2<f32>(0.0, -1.5)) + sample_at(uv, vec2<f32>(0.0, 1.5))
        + 2.0 * (sample_at(uv, vec2<f32>(-0.75, -0.75)) + sample_at(uv, vec2<f32>(0.75, -0.75))
        + sample_at(uv, vec2<f32>(-0.75, 0.75)) + sample_at(uv, vec2<f32>(0.75, 0.75)))) / 12.0;
}
