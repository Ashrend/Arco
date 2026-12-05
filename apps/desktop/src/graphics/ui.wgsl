@group(0) @binding(0) var atlas: texture_2d<f32>;
@group(0) @binding(1) var atlas_sampler: sampler;

struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @interpolate(flat) @location(2) shape: vec4<f32>,
}

@vertex
fn vertex_main(
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) shape: vec4<f32>,
) -> Vertex {
    return Vertex(vec4<f32>(position, 0.0, 1.0), uv, color, shape);
}

@fragment
fn fragment_main(vertex: Vertex) -> @location(0) vec4<f32> {
    if vertex.shape.x < 0.0 {
        let radius = length(vertex.uv);
        let inner = vertex.shape.y;
        var distance = radius + vertex.shape.x;
        if inner > 0.0 {
            distance = max(distance, inner - radius);
        }
        let cosine = vertex.shape.z;
        if cosine > -0.9999 {
            let sine = sqrt(max(0.0, 1.0 - cosine * cosine));
            distance = max(distance, abs(vertex.uv.y) * cosine - vertex.uv.x * sine);
        }
        return shape_color(vertex.color, distance, vertex.shape.w);
    }
    if vertex.shape.x > 0.0 {
        let radius = vertex.shape.z;
        let q = abs(vertex.uv) - vertex.shape.xy + radius;
        let distance = length(max(q, vec2<f32>(0.0))) + min(max(q.x,q.y),0.0) - radius;
        return shape_color(vertex.color, distance, vertex.shape.w);
    }
    return vertex.color * textureSampleLevel(atlas, atlas_sampler, vertex.uv, 0.0);
}

fn shape_color(color: vec4<f32>, distance: f32, thickness: f32) -> vec4<f32> {
    if thickness < 0.0 {
        // Soft shadow: fade out quadratically over the blur distance outside the edge.
        let falloff = clamp(1.0 + distance / thickness, 0.0, 1.0);
        return vec4<f32>(color.rgb, color.a * falloff * falloff);
    }
    let coverage = clamp(0.5 - distance, 0.0, 1.0);
    if thickness > 0.0 {
        let inner = clamp(0.5 + distance + thickness, 0.0, 1.0);
        return vec4<f32>(color.rgb, color.a * coverage * inner);
    }
    return vec4<f32>(color.rgb, color.a * coverage);
}
