@group(0) @binding(0) var atlas: texture_2d<f32>;
@group(0) @binding(1) var atlas_sampler: sampler;
@group(0) @binding(2) var backdrop_tex: texture_2d<f32>;
@group(0) @binding(3) var backdrop_sampler: sampler;

struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @interpolate(flat) @location(2) shape: vec4<f32>,
    @interpolate(flat) @location(3) border: vec4<f32>,
    @location(4) screen_uv: vec2<f32>,
}

@vertex
fn vertex_main(
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) shape: vec4<f32>,
    @location(4) border: vec4<f32>,
) -> Vertex {
    return Vertex(vec4<f32>(position, 0.0, 1.0), uv, color, shape, border,
        position * vec2<f32>(0.5, -0.5) + 0.5);
}

@fragment
fn fragment_overlay(v: Vertex) -> @location(0) vec4<f32> {
    return v.color * textureSample(atlas, atlas_sampler, v.uv);
}

@fragment
fn fragment_multiply(v: Vertex) -> @location(0) vec4<f32> {
    let shadow = textureSample(atlas, atlas_sampler, v.uv);
    return vec4<f32>(mix(vec3<f32>(1.0), shadow.rgb * v.color.rgb, shadow.a * v.color.a), 1.0);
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
        var color = vertex.color;
        if vertex.border.x > 0.0 {
            color = vec4<f32>(acrylic(vertex), color.a);
        }
        return shape_color(color, distance, vertex.shape.w);
    }
    if vertex.shape.x > 0.0 {
        let is_surface = vertex.shape.w >= 1000.0;
        let packed_kind = max(0.0, vertex.shape.w - 1000.0);
        let corners = select(vertex.border.x, floor(packed_kind / 16.0), is_surface);
        let distance = rounded_distance(vertex.uv, vertex.shape.xy, vertex.shape.z, corners);
        if vertex.shape.w < 0.0 {
            let blur = -vertex.shape.w;
            let contact_distance = rounded_distance(vertex.uv + vec2<f32>(0.0, blur * 0.17),
                vertex.shape.xy, vertex.shape.z, corners);
            let contact = clamp(1.0 - contact_distance / (blur * 0.38), 0.0, 1.0);
            let ambient = clamp(1.0 - distance / blur, 0.0, 1.0);
            let coverage = 1.0 - (1.0 - 0.52 * contact * contact) * (1.0 - 0.48 * ambient * ambient);
            return vec4<f32>(vertex.color.rgb, vertex.color.a * coverage);
        }
        if is_surface {
            return surface_color(vertex, distance, packed_kind - 16.0 * corners, corners);
        }
        return shape_color(vertex.color, distance, vertex.shape.w);
    }
    let sample_color = textureSampleLevel(atlas, atlas_sampler, vertex.uv, 0.0);
    if vertex.shape.w == 1.0 {
        let cov = sample_color.a;
        let luma = dot(vertex.color.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
        let dark_ink = srgb_encode(cov);
        let light_ink = 1.0 - srgb_encode(1.0 - cov);
        let adjusted = mix(dark_ink, light_ink, smoothstep(0.18, 0.82, luma));
        return vec4<f32>(vertex.color.rgb, vertex.color.a * mix(cov, adjusted, mix(0.64, 0.47, smoothstep(0.18, 0.82, luma))));
    }
    return vertex.color * sample_color;
}

fn rounded_distance(p: vec2<f32>, half_size: vec2<f32>, radius: f32, corners: f32) -> f32 {
    let rounded = corners == 0.0 || (corners == 1.0 && p.x < 0.0)
        || (corners == 2.0 && p.x >= 0.0) || (corners == 3.0 && p.y >= 0.0);
    let r = select(0.0, radius, rounded);
    let q = abs(p) - half_size + r;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn acrylic(v: Vertex) -> vec3<f32> {
    let blurred = textureSampleLevel(backdrop_tex, backdrop_sampler, v.screen_uv, 0.0).rgb;
    let luma = dot(blurred, vec3<f32>(0.2126, 0.7152, 0.0722));
    let dark = dot(v.color.rgb, vec3<f32>(0.2126, 0.7152, 0.0722)) < 0.5;
    let normalized = clamp(blurred + (select(0.79, 0.18, dark) - luma) * 0.48,
        vec3<f32>(0.0), vec3<f32>(1.0));
    return mix(normalized, v.color.rgb, select(0.80, 0.76, dark));
}

fn surface_color(v: Vertex, distance: f32, kind: f32, corners: f32) -> vec4<f32> {
    let coverage = clamp(0.5 - distance, 0.0, 1.0);
    if kind == 4.0 {
        let temperature = (v.screen_uv.x - v.screen_uv.y) * vec3<f32>(0.012, 0.003, -0.011);
        let grain = (fract(dot(floor(v.uv), vec2<f32>(0.75488, 0.56984))) - 0.5) / 255.0;
        return vec4<f32>(v.color.rgb + temperature + grain, v.color.a * coverage);
    }
    if kind == 7.0 { return vec4<f32>(v.color.rgb, v.color.a * coverage); }
    if kind == 5.0 {
        let blur = textureSampleLevel(backdrop_tex, backdrop_sampler, v.screen_uv, 0.0).rgb;
        return vec4<f32>(mix(v.color.rgb, blur, 0.22), v.color.a * coverage);
    }
    var fill = v.color.rgb;
    if kind == 3.0 {
        fill = acrylic(v);
    }
    let y = smoothstep(-1.0, 1.0, v.uv.y / v.shape.y);
    let dark = dot(v.color.rgb, vec3<f32>(0.2126, 0.7152, 0.0722)) < 0.5;
    var edge = select(mix(fill, vec3<f32>(0.0), mix(0.06, 0.15, y)),
        mix(fill, vec3<f32>(1.0), mix(0.10, 0.04, y)), dark);
    edge = mix(edge, v.border.rgb, v.border.a * 0.32);
    if kind == 6.0 {
        edge = mix(mix(fill, vec3<f32>(1.0), 0.18), mix(fill, vec3<f32>(0.0), 0.13), y);
    }
    let docked_edge = (corners == 1.0 && v.uv.x > v.shape.x - 1.5)
        || (corners == 2.0 && v.uv.x < 1.5 - v.shape.x);
    let inner = select(clamp(-distance - 0.5, 0.0, 1.0),
        clamp(v.shape.y - abs(v.uv.y) - 0.5, 0.0, 1.0), docked_edge);
    return vec4<f32>(mix(edge, fill, inner), v.color.a * coverage);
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
