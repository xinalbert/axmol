struct Camera {
    view_projection: mat4x4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: Camera;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) center: vec3<f32>,
    @location(2) radius: f32,
    @location(3) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    let world_position = input.center + input.position * input.radius;
    return VertexOutput(
        camera.view_projection * vec4<f32>(world_position, 1.0),
        input.position,
        input.color,
    );
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let normal = normalize(input.normal);
    let light_direction = normalize(vec3<f32>(-0.45, 0.75, 0.55));
    let diffuse = max(dot(normal, light_direction), 0.0);
    let intensity = 0.24 + diffuse * 0.76;
    return vec4<f32>(input.color.rgb * intensity, input.color.a);
}
