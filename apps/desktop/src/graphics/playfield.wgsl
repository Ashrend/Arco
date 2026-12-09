struct Camera { transform: mat4x4<f32>, viewport: vec4<f32>, }
@group(0) @binding(0) var<uniform> camera: Camera;

@group(1) @binding(0)
var skin_textures: binding_array<texture_2d<f32>, 45>;
@group(1) @binding(1)
var skin_sampler_clamp: sampler;
@group(1) @binding(2)
var skin_sampler_repeat: sampler;

struct FragmentInput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @interpolate(flat) @location(2) tex_info: u32,
}

@vertex
fn vertex_main(
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    // kind, signed distance from the guide centre, smallest half-width in physical pixels.
    @location(3) guide: vec3<f32>,
    @location(4) tex_info: u32,
) -> FragmentInput {
    let point = vec4<f32>(position, 1.0);
    var clip = select(camera.transform * point, point, guide.x == 1.);
    if guide.x >= 2. && clip.w > 0.0001 {
        // 2: across X along Z, 3: across Z along X, 4: across X along Y, 5: across Y along X.
        var across = camera.transform[0];
        var along = camera.transform[2];
        if guide.x == 3. {
            across = camera.transform[2];
            along = camera.transform[0];
        }
        if guide.x == 4. {
            along = camera.transform[1];
        }
        if guide.x == 5. {
            across = camera.transform[1];
            along = camera.transform[0];
        }
        if guide.x >= 6. {
            // Each slanted boundary runs 4.25 world units across and 4.5 up.
            let slope = select(-4.25, 4.25, guide.x == 6.) / 4.5;
            along = camera.transform[1] + across * slope;
        }
        let center = clip - across * guide.y;
        let half_view = 0.5 * camera.viewport.xy;
        // Project the strip tangent and measure width perpendicular to it in physical pixels.
        let tangent = (along.xy * center.w - center.xy * along.w) * half_view;
        if center.w > 0.0001 && dot(tangent,tangent) > 0.000001 {
            let normal = normalize(vec2<f32>(-tangent.y, tangent.x));
            let offset = dot(normal, (across.xy*center.w-center.xy*across.w)*half_view) * guide.y / (clip.w*center.w);
            let extra = max(0., guide.z - abs(offset)) * sign(offset);
            clip = vec4<f32>(clip.xy + normal * extra * clip.w / half_view, clip.zw);
        }
    }
    return FragmentInput(clip, color, uv, tex_info);
}

@vertex
fn vertex_arc_tap(
    @location(0) offset: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) textures: vec2<u32>,
    @location(3) center: vec3<f32>,
    @location(4) half_width: f32,
    @location(5) color: vec4<f32>,
    @location(6) conflict: u32,
) -> FragmentInput {
    // X scales by +/-1 for a box. SFX offsets already include the OBJ scale.
    let point = center + vec3<f32>(offset.x * half_width, offset.yz);
    return FragmentInput(camera.transform * vec4<f32>(point, 1.0), color, uv, textures[conflict]);
}

@vertex
fn vertex_note_quad(
    @builtin(vertex_index) vertex: u32,
    @location(0) a: vec3<f32>,
    @location(1) b: vec3<f32>,
    @location(2) c: vec3<f32>,
    @location(3) d: vec3<f32>,
    @location(4) color: vec4<f32>,
    @location(5) texture: u32,
) -> FragmentInput {
    let corner = array(0u, 1u, 2u, 0u, 2u, 3u)[vertex];
    let position = array(a, b, c, d)[corner];
    let uv = array(vec2<f32>(0.0, 1.0), vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0))[corner];
    return FragmentInput(camera.transform * vec4<f32>(position, 1.0), color, uv, texture);
}

fn sample_skin(input: FragmentInput) -> vec4<f32> {
    let slot = input.tex_info & 0xffffu;
    // Slot zero is the immutable white texel for shadows, connections and solid geometry.
    if slot == 0u { return vec4<f32>(1.0); }
    // Skin textures use one mip level and identical min/mag filters.
    if (input.tex_info & 0x10000u) != 0u {
        return textureSampleLevel(skin_textures[slot], skin_sampler_repeat, input.uv, 0.0);
    }
    return textureSampleLevel(skin_textures[slot], skin_sampler_clamp, input.uv, 0.0);
}

@fragment
fn fragment_main(input: FragmentInput) -> @location(0) vec4<f32> {
    let color = sample_skin(input) * input.color;
    if color.a < 0.004 {
        discard;
    }
    return color;
}

@fragment
fn fragment_tap_effect(input: FragmentInput) -> @location(0) vec4<f32> {
    let color = sample_skin(input) * input.color;
    if color.a < 0.004 {
        discard;
    }
    return vec4<f32>(color.rgb * color.a, color.a);
}

fn is_tap_effect(texture: u32) -> bool {
    let slot = texture & 0xffffu;
    return slot == 15u || slot == 16u;
}

@fragment
fn fragment_judgment_light(input: FragmentInput) -> @location(0) vec4<f32> {
    let color = sample_skin(input) * input.color;
    if color.a < 0.004 {
        discard;
    }
    return vec4<f32>(color.rgb * select(1.0, color.a, is_tap_effect(input.tex_info)), color.a);
}

@fragment
fn fragment_long_effect(input: FragmentInput) -> @location(0) vec4<f32> {
    let color = sample_skin(input) * input.color;
    return vec4<f32>(color.rgb * color.a, color.a);
}

@fragment
fn fragment_mask(input: FragmentInput) -> @location(0) f32 {
    if sample_skin(input).a * input.color.a <= 0.1 {
        discard;
    }
    return 1.0;
}
