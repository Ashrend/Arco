struct JudgmentOutput {
    @location(0) @blend_src(0) color: vec4<f32>,
    @location(0) @blend_src(1) factor: vec4<f32>,
}

@fragment
fn fragment_judgment_conflict(input: FragmentInput) -> JudgmentOutput {
    let color = sample_skin(input) * input.color;
    if color.a < 0.004 {
        discard;
    }
    let tap = is_tap_effect(input.tex_info);
    // The playfield clears alpha to one and its blend modes preserve that value.
    // A Conflict particle uses destination alpha, while a popup uses source alpha.
    return JudgmentOutput(
        vec4<f32>(color.rgb * select(1.0, color.a, tap), color.a),
        vec4<f32>(select(color.a, 1.0, tap)),
    );
}
