// The wire pipeline's fragment stage.
//
// A pipeline quad carries one colour for all four corners and one texture coordinate per
// corner, so the wire's per-corner brightness -- the jar's alternating 0.7 shade times its
// lightmap factor (`segment_light` in src/render.rs) -- travels in uv.y. The colour is the wire
// type's own RGB (the festive lights' red/green/blue for the string of lights), and the engine
// hands it over as linear light; multiplying by the interpolated brightness is the same
// per-vertex product the retired mixin's vertex colours carried.
fn pipeline_fragment(input: PipelineInput) -> vec4<f32> {
  return vec4(input.color.rgb * input.uv.y, input.color.a);
}
