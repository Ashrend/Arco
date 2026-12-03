@group(0) @binding(0)
var mask: texture_2d<f32>;

@vertex
fn vertex_main(@builtin(vertex_index) corner: u32) -> @builtin(position) vec4<f32> {
    let xy = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    return vec4<f32>(xy[corner], 0.0, 1.0);
}

@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(mask));
    let point = vec2<i32>(position.xy);
    let orange = vec3<f32>(1.0, 0.5, 0.0);
    if textureLoad(mask, point, 0).r > 0.1 {
        return vec4<f32>(orange, 64.0 / 255.0);
    }
    let radius = 4.0 * f32(size.x) / 1280.0;
    for (var sample = 0; sample < 16; sample++) {
        let angle = 6.28318530718 * f32(sample) / 16.0;
        let offset = vec2<i32>(round(vec2<f32>(sin(angle), cos(angle)) * radius));
        let neighbor = clamp(point + offset, vec2<i32>(0), size - vec2<i32>(1));
        if textureLoad(mask, neighbor, 0).r > 0.1 {
            return vec4<f32>(orange, 1.0);
        }
    }
    return vec4<f32>(0.0);
}
