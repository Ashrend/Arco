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
        let outer = -vertex.shape.x;
        let inner = vertex.shape.y;
        let cosine = vertex.shape.z;
        let p = vec2<f32>(vertex.uv.x, abs(vertex.uv.y));
        let radius = length(p);
        var distance = radius - outer;
        if inner > 0.0 {
            distance = max(distance, inner - radius);
        }
        if cosine > -0.9999 {
            let sine = sqrt(max(0.0, 1.0 - cosine * cosine));
            if inner > 0.0 {
                let band = outer - inner;
                let span_limit = select(inner * 0.45, inner * sine * 0.45, cosine > 0.0);
                let cr = min(min(6.0, band * 0.32), span_limit);
                if cr > 0.25 {
                    let r_out = outer - cr;
                    let r_in = inner + cr;
                    let dir = vec2<f32>(cosine, sine);
                    let n = vec2<f32>(-sine, cosine);
                    let d_side = dot(p, n) + cr;
                    let d_inner_sdf = max(max(radius - r_out, r_in - radius), d_side);
                    if d_inner_sdf <= 0.0 {
                        distance = d_inner_sdf - cr;
                    } else {
                        let t_out = sqrt(max(0.0, r_out * r_out - cr * cr));
                        let t_in = sqrt(max(0.0, r_in * r_in - cr * cr));
                        let c_out = dir * t_out - n * cr;
                        let c_in = dir * t_in - n * cr;
                        let seg = c_out - c_in;
                        let proj = clamp(dot(p - c_in, seg) / max(dot(seg, seg), 1e-6), 0.0, 1.0);
                        var d_ext = length(p - (c_in + seg * proj));
                        if p.x * c_out.y >= p.y * c_out.x {
                            d_ext = min(d_ext, abs(radius - r_out));
                        }
                        if p.x * c_in.y >= p.y * c_in.x {
                            d_ext = min(d_ext, abs(radius - r_in));
                        }
                        distance = d_ext - cr;
                    }
                } else {
                    distance = max(distance, p.y * cosine - p.x * sine);
                }
            } else {
                distance = max(distance, p.y * cosine - p.x * sine);
            }
        }
        return shape_color(vertex.color, distance, vertex.shape.w);
    }
    if vertex.shape.x > 0.0 {
        let radius = vertex.shape.z;
        let q = abs(vertex.uv) - vertex.shape.xy + radius;
        let distance = length(max(q, vec2<f32>(0.0))) + min(max(q.x,q.y),0.0) - radius;
        return shape_color(vertex.color, distance, vertex.shape.w);
    }
    let sample_color = textureSampleLevel(atlas, atlas_sampler, vertex.uv, 0.0);
    if vertex.shape.w == 1.0 {
        let cov = sample_color.a;
        let luma = dot(vertex.color.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
        let dark_ink = srgb_encode(cov);
        let light_ink = 1.0 - srgb_encode(1.0 - cov);
        let adjusted = mix(dark_ink, light_ink, smoothstep(0.18, 0.82, luma));
        return vec4<f32>(vertex.color.rgb, vertex.color.a * mix(cov, adjusted, 0.35));
    }
    return vertex.color * sample_color;
}

fn srgb_encode(linear: f32) -> f32 {
    return select(1.055 * pow(linear, 1.0 / 2.4) - 0.055, 12.92 * linear, linear <= 0.0031308);
}

fn shape_color(color: vec4<f32>, distance: f32, thickness: f32) -> vec4<f32> {
    if thickness < 0.0 {
        // A narrow contact shadow over a broader ambient tail, in the same offset quad.
        let falloff = clamp(1.0 + distance / thickness, 0.0, 1.0);
        return vec4<f32>(color.rgb, color.a * mix(falloff * falloff, falloff * falloff * falloff * falloff, 0.58));
    }
    let coverage = clamp(0.5 - distance, 0.0, 1.0);
    if thickness > 0.0 {
        let inner = clamp(0.5 + distance + thickness, 0.0, 1.0);
        return vec4<f32>(color.rgb, color.a * coverage * inner);
    }
    return vec4<f32>(color.rgb, color.a * coverage);
}
