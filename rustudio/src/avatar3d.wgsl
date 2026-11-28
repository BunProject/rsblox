struct Camera { view_projection: mat4x4<f32> }
struct Material { color: vec4<f32> }
@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var diffuse: texture_2d<f32>;
@group(1) @binding(1) var diffuse_sampler: sampler;
@group(1) @binding(2) var<uniform> material: Material;

struct Input {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
}
struct Output {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) uv: vec2<f32>,
}
@vertex fn vertex(input: Input) -> Output {
    var output: Output;
    output.position = camera.view_projection * vec4(input.position, 1.0);
    output.normal = input.normal;
    output.uv = input.uv;
    return output;
}
@fragment fn fragment(input: Output, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let texel = textureSample(diffuse, diffuse_sampler, input.uv);
    let alpha = texel.a * material.color.a;
    if alpha < 0.05 { discard; }
    let normal = normalize(select(-input.normal, input.normal, front));
    let key = max(dot(normal, normalize(vec3(-0.5, 0.8, -0.7))), 0.0);
    let fill = max(dot(normal, normalize(vec3(0.8, 0.3, 0.5))), 0.0);
    let lighting = 0.42 + key * 0.5 + fill * 0.18;
    let linear = texel.rgb * material.color.rgb * lighting;
    return vec4(pow(clamp(linear, vec3(0.0), vec3(1.0)), vec3(1.0 / 2.2)), alpha);
}
