@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var<uniform> options: vec4<u32>;

@vertex fn vertex_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(uv*2.-1.,0.,1.);
}
fn sample_at(p: vec2<i32>) -> vec3<f32> {
    return textureLoad(scene,clamp(p,vec2<i32>(0),vec2<i32>(textureDimensions(scene))-1),0).rgb;
}
fn luma(c: vec3<f32>) -> f32 {return dot(c,vec3<f32>(0.299,0.587,0.114));}
@fragment fn fragment_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p=vec2<i32>(pos.xy);
    let c=sample_at(p); let dx=vec2<i32>(1,0); let dy=vec2<i32>(0,1);
    let n=sample_at(p-dy); let s=sample_at(p+dy); let e=sample_at(p+dx); let w=sample_at(p-dx);
    var result=c;
    if options.x!=0u {
        let gx=abs(luma(e)-luma(w)); let gy=abs(luma(n)-luma(s));
        // A staircase edge changes on both axes. Preserve axis-aligned UI and lane edges.
        let edge=min(gx,gy); let neighbors=select((n+s)*0.5,(e+w)*0.5,gx<gy);
        result=mix(c,neighbors,0.45*smoothstep(0.035,0.18,edge));
    }
    if options.y!=0u {result+=0.32*(c-(n+s+e+w)*0.25);}
    return vec4<f32>(clamp(result,vec3<f32>(0.),vec3<f32>(1.)),1.);
}
