struct Transform {
    red: vec4<f32>,
    green: vec4<f32>,
    blue: vec4<f32>,
    offset: vec4<f32>,
    scale: vec4<f32>,
}
@group(1) @binding(0) var luma: texture_2d<f32>;
@group(1) @binding(1) var cb: texture_2d<f32>;
@group(1) @binding(2) var cr: texture_2d<f32>;
@group(1) @binding(3) var linear_sampler: sampler;
@group(1) @binding(4) var<uniform> transform: Transform;

struct Background {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
}

@vertex
fn vertex_main(@location(0) pos: vec3<f32>, @location(1) color: vec4<f32>,
               @location(2) uv: vec2<f32>) -> Background {
    return Background(vec4<f32>(pos, 1.), color, uv);
}

@fragment
fn fragment_main(input: Background) -> @location(0) vec4<f32> {
    var uv = input.uv;
    switch i32(transform.green.w) {
        case 1: { uv = vec2<f32>(uv.y, 1. - uv.x); }
        case 2: { uv = 1. - uv; }
        case 3: { uv = vec2<f32>(1. - uv.y, uv.x); }
        default: {}
    }
    let chroma = uv * transform.scale.xy + transform.offset.xy;
    let yuv = vec3<f32>(
        textureSampleLevel(luma, linear_sampler, uv, 0.).r - transform.red.w,
        textureSampleLevel(cb, linear_sampler, chroma, 0.).r - 128. / 255.,
        textureSampleLevel(cr, linear_sampler, chroma, 0.).r - 128. / 255.);
    let rgb = vec3<f32>(dot(yuv, transform.red.xyz), dot(yuv, transform.green.xyz),
                        dot(yuv, transform.blue.xyz));
    if input.color.a < 0.004 { discard; }
    return vec4<f32>(saturate(rgb), 1.) * input.color;
}
