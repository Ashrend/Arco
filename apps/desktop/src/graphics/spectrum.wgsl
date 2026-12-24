struct Camera { transform: mat4x4<f32>, viewport: vec4<f32>, }
struct SpectrumStyle { floor_db: f32, gain_db: f32, opacity: f32, centered: f32, }

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var<uniform> style: SpectrumStyle;
@group(1) @binding(1) var linear_sampler: sampler;
@group(1) @binding(2) var magma: texture_2d<f32>;
@group(2) @binding(0) var spectrogram: texture_2d<f32>;

struct TrackFragment {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vertex_main(@location(0) position: vec3<f32>, @location(1) uv: vec2<f32>) -> TrackFragment {
    return TrackFragment(camera.transform * vec4<f32>(position, 1.), uv);
}

@fragment
fn fragment_main(input: TrackFragment) -> @location(0) vec4<f32> {
    let horizontal = input.uv.x;
    let frequency = mix(horizontal, abs(horizontal * 2. - 1.), style.centered);
    let columns = f32(textureDimensions(spectrogram).x);
    let u = (0.5 + frequency * (columns - 1.)) / columns;
    let raw = textureSample(spectrogram, linear_sampler, vec2<f32>(u, input.uv.y)).r;
    let db = mix(-96., 0., raw) + style.gain_db;
    let norm = clamp((db - style.floor_db) / (-6. - style.floor_db), 0., 1.);
    let color = textureSample(magma, linear_sampler, vec2<f32>((0.5 + 255. * norm) / 256., 0.5)).rgb;
    let feather = smoothstep(0., 0.02, min(horizontal, 1. - horizontal));
    // The zero texel is a silence sentinel, even at maximum gain with a low floor.
    let alpha = select(0., smoothstep(0., 0.22, norm) * style.opacity * feather, raw > 0.);
    return vec4<f32>(color, alpha);
}
