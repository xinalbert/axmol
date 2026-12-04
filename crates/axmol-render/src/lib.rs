#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]

//! Small, document-independent wgpu renderer primitives for the M0 prototype.

use std::{borrow::Cow, f32::consts::PI, mem::size_of};

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Projection mode used by [`OrbitCamera`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Projection {
    /// Perspective projection with a vertical field of view in radians.
    Perspective { vertical_fov_radians: f32 },
    /// Orthographic projection with a vertical world-space span.
    Orthographic { vertical_span: f32 },
}

/// Minimal orbit camera with explicit logical-to-physical viewport sizing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitCamera {
    target: [f32; 3],
    yaw_radians: f32,
    pitch_radians: f32,
    distance: f32,
    aspect_ratio: f32,
    near_plane: f32,
    far_plane: f32,
    projection: Projection,
}

impl OrbitCamera {
    /// Creates a perspective camera looking at the origin.
    #[must_use]
    pub fn new(aspect_ratio: f32) -> Self {
        Self {
            target: [0.0, 0.0, 0.0],
            yaw_radians: 0.45,
            pitch_radians: 0.25,
            distance: 5.0,
            aspect_ratio: aspect_ratio.max(0.001),
            near_plane: 0.1,
            far_plane: 100.0,
            projection: Projection::Perspective {
                vertical_fov_radians: 45.0_f32.to_radians(),
            },
        }
    }

    /// Returns the current projection mode.
    #[must_use]
    pub const fn projection(&self) -> Projection {
        self.projection
    }

    /// Sets the projection mode.
    pub fn set_projection(&mut self, projection: Projection) {
        self.projection = projection;
    }

    /// Updates the aspect ratio from physical viewport dimensions.
    #[allow(clippy::cast_precision_loss)]
    pub fn resize(&mut self, width: u32, height: u32) {
        if width != 0 && height != 0 {
            self.aspect_ratio = width as f32 / height as f32;
        }
    }

    /// Orbits around the target. Angles are in radians.
    pub fn orbit(&mut self, yaw_delta: f32, pitch_delta: f32) {
        self.yaw_radians += yaw_delta;
        self.pitch_radians = (self.pitch_radians + pitch_delta).clamp(-1.45, 1.45);
    }

    /// Moves the camera closer to or farther from the target.
    pub fn zoom(&mut self, wheel_delta: f32) {
        self.distance = (self.distance * (-wheel_delta * 0.12).exp()).clamp(0.25, 100.0);
    }

    /// Returns the camera matrix in the column-major layout expected by WGSL.
    #[must_use]
    pub fn view_projection(&self) -> [[f32; 4]; 4] {
        let eye = [
            self.target[0] + self.distance * self.pitch_radians.cos() * self.yaw_radians.cos(),
            self.target[1] + self.distance * self.pitch_radians.sin(),
            self.target[2] + self.distance * self.pitch_radians.cos() * self.yaw_radians.sin(),
        ];
        let view = look_at(eye, self.target, [0.0, 1.0, 0.0]);
        let projection = match self.projection {
            Projection::Perspective {
                vertical_fov_radians,
            } => perspective(
                vertical_fov_radians,
                self.aspect_ratio,
                self.near_plane,
                self.far_plane,
            ),
            Projection::Orthographic { vertical_span } => orthographic(
                vertical_span,
                self.aspect_ratio,
                self.near_plane,
                self.far_plane,
            ),
        };
        multiply(projection, view)
    }
}

/// One instanced sphere for the M0 renderer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SphereInstance {
    /// World-space center in angstrom-like prototype units.
    pub center: [f32; 3],
    /// Sphere radius.
    pub radius: f32,
    /// Linear RGBA color.
    pub color: [f32; 4],
}

/// CPU render input for the prototype.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderScene {
    /// Spheres drawn with depth testing and instancing.
    pub spheres: Vec<SphereInstance>,
}

impl RenderScene {
    /// Returns two overlapping spheres for depth and occlusion validation.
    #[must_use]
    pub fn demo() -> Self {
        Self {
            spheres: vec![
                SphereInstance {
                    center: [-0.65, 0.0, 0.0],
                    radius: 1.0,
                    color: [0.18, 0.55, 0.95, 1.0],
                },
                SphereInstance {
                    center: [0.65, 0.0, -0.55],
                    radius: 1.0,
                    color: [0.95, 0.36, 0.18, 1.0],
                },
            ],
        }
    }
}

/// Physical-pixel dimensions for an offscreen viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewportSize {
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
}

impl ViewportSize {
    /// Returns true when the viewport can own GPU attachments.
    #[must_use]
    pub const fn is_renderable(self) -> bool {
        self.width > 0 && self.height > 0
    }
}

/// Color/depth attachments for an independent molecule pass.
#[derive(Debug)]
pub struct OffscreenTarget {
    _color: wgpu::Texture,
    color_view: wgpu::TextureView,
    _depth: wgpu::Texture,
    depth_view: wgpu::TextureView,
    size: ViewportSize,
}

impl OffscreenTarget {
    /// Creates independent color and depth attachments.
    #[must_use]
    pub fn new(device: &wgpu::Device, size: ViewportSize) -> Option<Self> {
        if !size.is_renderable() {
            return None;
        }
        let extent = wgpu::Extent3d {
            width: size.width,
            height: size.height,
            depth_or_array_layers: 1,
        };
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("axmol_offscreen_color"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: COLOR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let color_view = color.create_view(&wgpu::TextureViewDescriptor::default());
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("axmol_offscreen_depth"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
        Some(Self {
            _color: color,
            color_view,
            _depth: depth,
            depth_view,
            size,
        })
    }

    /// Returns the current physical dimensions.
    #[must_use]
    pub const fn size(&self) -> ViewportSize {
        self.size
    }

    /// Returns the color view used by the egui image bridge.
    #[must_use]
    pub fn color_view(&self) -> &wgpu::TextureView {
        &self.color_view
    }
}

/// GPU resources for the instanced sphere pass.
#[derive(Debug)]
pub struct Renderer {
    pipeline: wgpu::RenderPipeline,
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
    instances: Vec<SphereGpuInstance>,
    instance_buffer: wgpu::Buffer,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct CameraUniform {
    view_projection: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct SphereGpuInstance {
    center: [f32; 3],
    radius: f32,
    color: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct SphereVertex {
    position: [f32; 3],
}

impl Renderer {
    /// Creates the sphere pipeline for the internal `RGBA8Unorm` target format.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    ///
    /// # Panics
    ///
    /// Panics only if the fixed procedural sphere mesh has more than `u32::MAX`
    /// indices, which cannot occur with the built-in segment and ring counts.
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("axmol_sphere_shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("shaders/sphere.wgsl"))),
        });
        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("axmol_camera_uniform"),
            size: size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("axmol_camera_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(size_of::<CameraUniform>() as u64),
                },
                count: None,
            }],
        });
        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("axmol_camera_bind_group"),
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("axmol_sphere_pipeline_layout"),
            bind_group_layouts: &[Some(&camera_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("axmol_sphere_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<SphereVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3],
                    }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<SphereGpuInstance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![
                            1 => Float32x3,
                            2 => Float32,
                            3 => Float32x4,
                        ],
                    }),
                ],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let (vertices, indices) = sphere_mesh(24, 12);
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("axmol_sphere_vertices"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("axmol_sphere_indices"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let instances = Vec::new();
        let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("axmol_sphere_instances"),
            size: size_of::<SphereGpuInstance>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            camera_buffer,
            camera_bind_group,
            vertex_buffer,
            index_buffer,
            index_count: u32::try_from(indices.len())
                .expect("generated sphere index count fits in u32"),
            instances,
            instance_buffer,
        }
    }

    /// Renders a scene into an independent color/depth target.
    ///
    /// # Panics
    ///
    /// Panics if the scene contains more than `u32::MAX` sphere instances,
    /// which is outside the supported GPU draw-count range.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &OffscreenTarget,
        camera: &OrbitCamera,
        scene: &RenderScene,
    ) {
        let camera_uniform = CameraUniform {
            view_projection: camera.view_projection(),
        };
        queue.write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&camera_uniform));
        self.instances.clear();
        self.instances
            .extend(scene.spheres.iter().map(|sphere| SphereGpuInstance {
                center: sphere.center,
                radius: sphere.radius,
                color: sphere.color,
            }));
        let instance_bytes = bytemuck::cast_slice(&self.instances);
        if instance_bytes.len() as u64 > self.instance_buffer.size() {
            self.instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("axmol_sphere_instances"),
                size: instance_bytes.len().max(size_of::<SphereGpuInstance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !instance_bytes.is_empty() {
            queue.write_buffer(&self.instance_buffer, 0, instance_bytes);
        }
        let color_attachment = wgpu::RenderPassColorAttachment {
            view: target.color_view(),
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: 0.025,
                    g: 0.035,
                    b: 0.055,
                    a: 1.0,
                }),
                store: wgpu::StoreOp::Store,
            },
        };
        let depth_attachment = wgpu::RenderPassDepthStencilAttachment {
            view: &target.depth_view,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(1.0),
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("axmol_sphere_pass"),
            color_attachments: &[Some(color_attachment)],
            depth_stencil_attachment: Some(depth_attachment),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.camera_bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.set_vertex_buffer(1, self.instance_buffer.slice(..));
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        let instance_count =
            u32::try_from(self.instances.len()).expect("sphere instance count fits in u32");
        pass.draw_indexed(0..self.index_count, 0, 0..instance_count);
    }
}

#[allow(clippy::cast_precision_loss)]
fn sphere_mesh(segments: u32, rings: u32) -> (Vec<SphereVertex>, Vec<u32>) {
    let mut vertices = Vec::with_capacity(((segments + 1) * (rings + 1)) as usize);
    for ring in 0..=rings {
        let v = ring as f32 / rings as f32;
        let phi = v * PI;
        for segment in 0..=segments {
            let u = segment as f32 / segments as f32;
            let theta = u * PI * 2.0;
            vertices.push(SphereVertex {
                position: [phi.sin() * theta.cos(), phi.cos(), phi.sin() * theta.sin()],
            });
        }
    }
    let mut indices = Vec::with_capacity((segments * rings * 6) as usize);
    for ring in 0..rings {
        for segment in 0..segments {
            let row = segments + 1;
            let first = ring * row + segment;
            let second = first + row;
            indices.extend_from_slice(&[first, second, first + 1, second, second + 1, first + 1]);
        }
    }
    (vertices, indices)
}

fn perspective(fov: f32, aspect: f32, near: f32, far: f32) -> [[f32; 4]; 4] {
    let focal = 1.0 / (fov * 0.5).tan();
    [
        [focal / aspect, 0.0, 0.0, 0.0],
        [0.0, focal, 0.0, 0.0],
        [0.0, 0.0, far / (near - far), -1.0],
        [0.0, 0.0, near * far / (near - far), 0.0],
    ]
}

fn orthographic(span: f32, aspect: f32, near: f32, far: f32) -> [[f32; 4]; 4] {
    let half_height = span.max(0.001) * 0.5;
    let half_width = half_height * aspect.max(0.001);
    [
        [1.0 / half_width, 0.0, 0.0, 0.0],
        [0.0, 1.0 / half_height, 0.0, 0.0],
        [0.0, 0.0, 1.0 / (near - far), 0.0],
        [0.0, 0.0, near / (near - far), 1.0],
    ]
}

fn look_at(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> [[f32; 4]; 4] {
    let forward = normalize(sub(target, eye));
    let side = normalize(cross(forward, up));
    let up = cross(side, forward);
    [
        [side[0], up[0], -forward[0], 0.0],
        [side[1], up[1], -forward[1], 0.0],
        [side[2], up[2], -forward[2], 0.0],
        [-dot(side, eye), -dot(up, eye), dot(forward, eye), 1.0],
    ]
}

fn multiply(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut result = [[0.0; 4]; 4];
    for column in 0..4 {
        for row in 0..4 {
            result[column][row] = (0..4).map(|index| a[index][row] * b[column][index]).sum();
        }
    }
    result
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalize(value: [f32; 3]) -> [f32; 3] {
    let length = dot(value, value).sqrt().max(0.000_001);
    [value[0] / length, value[1] / length, value[2] / length]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_viewport_is_not_renderable() {
        assert!(
            !ViewportSize {
                width: 0,
                height: 10
            }
            .is_renderable()
        );
        assert!(
            !ViewportSize {
                width: 10,
                height: 0
            }
            .is_renderable()
        );
    }

    #[test]
    fn camera_projection_changes_with_resize_and_zoom() {
        let mut camera = OrbitCamera::new(1.0);
        let first = camera.view_projection();
        camera.resize(1600, 800);
        camera.zoom(1.0);
        assert_ne!(first, camera.view_projection());
    }

    #[test]
    fn demo_scene_contains_two_overlapping_spheres() {
        let scene = RenderScene::demo();
        assert_eq!(scene.spheres.len(), 2);
        assert!(scene.spheres[0].radius > 0.0);
        assert!(scene.spheres[1].center[2] < scene.spheres[0].center[2]);
    }
}
