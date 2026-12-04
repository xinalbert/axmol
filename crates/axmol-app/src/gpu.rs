//! Instanced molecular primitives on the desktop's shared wgpu device.

use bytemuck::{Pod, Zeroable};
use eframe::wgpu::{self, util::DeviceExt as _};

use crate::{
    raster,
    render_data::{Primitive, Sweep},
    scene::{Camera, Style},
};

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const ID: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    start: [f32; 4],
    end: [f32; 4],
    color_a: [f32; 4],
    color_b: [f32; 4],
    ids: [u32; 4],
}

impl Instance {
    const ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
        0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Uint32x4
    ];

    fn new(primitive: Primitive) -> Result<Self, String> {
        let id = |slot| {
            u32::try_from(slot)
                .ok()
                .and_then(|slot| slot.checked_add(1))
                .ok_or_else(|| "atom slot exceeds the GPU pick ID range".to_owned())
        };
        let mut instance = Self::zeroed();
        match primitive {
            Primitive::Sphere {
                center,
                radius,
                material,
            } => {
                instance.start = vec4(center, radius);
                instance.color_a = vec4(material.color, 0.0);
                instance.ids = [0, id(material.slot)?, 0, 0];
            }
            Primitive::Cylinder {
                ends,
                radius,
                materials,
            } => {
                instance.start = vec4(ends[0], radius);
                instance.end = vec4(ends[1], 0.0);
                instance.color_a = vec4(materials[0].color, 0.0);
                instance.color_b = vec4(materials[1].color, 0.0);
                instance.ids = [1, id(materials[0].slot)?, id(materials[1].slot)?, 0];
            }
            Primitive::Line { ends, width, color } => {
                instance.start = vec4(ends[0], width);
                instance.end = vec4(ends[1], 0.0);
                instance.color_a = vec4(color, 0.0);
                instance.ids[0] = 2;
            }
        }
        if [
            instance.start,
            instance.end,
            instance.color_a,
            instance.color_b,
        ]
        .into_iter()
        .flatten()
        .all(f32::is_finite)
        {
            Ok(instance)
        } else {
            Err("non-finite molecular drawing data".into())
        }
    }
}

fn vec4([x, y, z]: [f32; 3], w: f32) -> [f32; 4] {
    [x, y, z, w]
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct View {
    eye: [f32; 4],
    basis: [[f32; 4]; 3],
    viewport: [f32; 4],
    projection: [f32; 4],
    lighting: [f32; 4],
}

impl View {
    #[expect(
        clippy::cast_precision_loss,
        reason = "wgpu texture extents fit in f32"
    )]
    fn new(camera: &Camera, center: [f32; 3], style: &Style, [w, h]: [u32; 2]) -> Self {
        let [w, h] = [w as f32, h as f32];
        let transform = camera.view_transform(center);
        Self {
            eye: vec4(transform.eye, 0.0),
            basis: transform.basis.map(|axis| vec4(axis, 0.0)),
            viewport: [w, h, camera.focal_px(h), 0.0],
            projection: [
                w * 0.5 + camera.pan[0],
                h * 0.5 + camera.pan[1],
                style.ambient,
                style.direct,
            ],
            lighting: [style.specular, style.reflect, style.shininess, 0.0],
        }
    }
}

fn extent([width, height]: [u32; 2]) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}

pub struct Targets {
    pub size: [u32; 2],
    #[cfg(test)]
    color: wgpu::Texture,
    pub color_view: wgpu::TextureView,
    id: wgpu::Texture,
    id_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
}

impl Targets {
    pub fn new(device: &wgpu::Device, size: [u32; 2]) -> Result<Self, String> {
        if size
            .into_iter()
            .any(|dim| dim == 0 || dim > device.limits().max_texture_dimension_2d)
        {
            return Err(format!(
                "unsupported GPU viewport size {} × {}",
                size[0], size[1]
            ));
        }
        let attachment = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let texture = |label, format, extra_usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: extent(size),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: attachment | extra_usage,
                view_formats: &[],
            })
        };
        let color = texture(
            "AXMol viewport color",
            COLOR,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
        );
        let id = texture("AXMol viewport IDs", ID, wgpu::TextureUsages::COPY_SRC);
        let depth = texture("AXMol viewport depth", DEPTH, wgpu::TextureUsages::empty());
        Ok(Self {
            size,
            color_view: color.create_view(&wgpu::TextureViewDescriptor::default()),
            id_view: id.create_view(&wgpu::TextureViewDescriptor::default()),
            depth_view: depth.create_view(&wgpu::TextureViewDescriptor::default()),
            #[cfg(test)]
            color,
            id,
        })
    }

    #[cfg(test)]
    fn color(&self) -> &wgpu::Texture {
        &self.color
    }

    pub fn request_pick(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pixel: [u32; 2],
    ) -> PickReadback {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("AXMol pick readback"),
            size: 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        // With one row, WebGPU allows bytes_per_row and rows_per_image to be omitted.
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.id,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: pixel[0],
                    y: pixel[1],
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout::default(),
            },
            extent([1, 1]),
        );
        let (sender, ready) = std::sync::mpsc::channel();
        encoder.map_buffer_on_submit(&buffer, wgpu::MapMode::Read, .., move |result| {
            let _ = sender.send(result);
        });
        queue.submit([encoder.finish()]);
        PickReadback { buffer, ready }
    }
}

pub struct PickReadback {
    buffer: wgpu::Buffer,
    ready: std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
}

impl PickReadback {
    pub fn try_get(&self) -> Option<Result<Option<usize>, String>> {
        use std::sync::mpsc::TryRecvError;
        match self.ready.try_recv() {
            Ok(Ok(())) => {
                let result = self.buffer.get_mapped_range(..).map(|bytes| {
                    let id = u32::from_le_bytes(bytes[..4].try_into().expect("one R32Uint pixel"));
                    id.checked_sub(1).map(|slot| slot as usize)
                });
                self.buffer.unmap();
                Some(result.map_err(|error| error.to_string()))
            }
            Ok(Err(error)) => Some(Err(error.to_string())),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("GPU pick readback disconnected".into())),
        }
    }
}

pub struct Renderer {
    pipeline: wgpu::RenderPipeline,
    triangles: wgpu::RenderPipeline,
    sweeps: Option<wgpu::Buffer>,
    sweep_count: u32,
    uniforms: wgpu::Buffer,
    view_group: wgpu::BindGroup,
    scene: Option<wgpu::Buffer>,
    instance_count: u32,
    overlay: wgpu::Buffer,
    overlay_visible: bool,
}

impl Renderer {
    pub fn new(adapter: &wgpu::Adapter, device: &wgpu::Device) -> Result<Self, String> {
        let id_usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        if !adapter
            .get_texture_format_features(ID)
            .allowed_usages
            .contains(id_usage)
        {
            return Err("adapter cannot render and copy R32Uint pick IDs".into());
        }
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader = device.create_shader_module(wgpu::include_wgsl!("gpu/viewport.wgsl"));
        let view_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("AXMol view layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(size_of::<View>() as u64),
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("AXMol molecular viewport layout"),
            bind_group_layouts: &[Some(&view_layout)],
            immediate_size: 0,
        });
        let pipeline = molecular_pipeline(
            device,
            &layout,
            &shader,
            ["vs_main", "fs_main"],
            wgpu::PrimitiveTopology::TriangleStrip,
            wgpu::VertexBufferLayout {
                array_stride: size_of::<Instance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &Instance::ATTRIBUTES,
            },
        );
        let triangles = molecular_pipeline(
            device,
            &layout,
            &shader,
            ["vs_sweep", "fs_triangles"],
            wgpu::PrimitiveTopology::TriangleList,
            wgpu::VertexBufferLayout {
                array_stride: size_of::<SweepInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &SweepInstance::ATTRIBUTES,
            },
        );
        if let Some(error) = pollster::block_on(scope.pop()) {
            return Err(error.to_string());
        }
        let uniforms = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("AXMol viewport uniforms"),
            contents: bytemuck::bytes_of(&View::zeroed()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let view_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("AXMol viewport uniforms"),
            layout: &view_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        let overlay = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("AXMol measurement line"),
            size: size_of::<Instance>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Ok(Self {
            pipeline,
            triangles,
            sweeps: None,
            sweep_count: 0,
            uniforms,
            view_group,
            scene: None,
            instance_count: 0,
            overlay,
            overlay_visible: false,
        })
    }

    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        primitives: &[Primitive],
    ) -> Result<(), String> {
        let count = u32::try_from(primitives.len()).map_err(|error| error.to_string())?;
        let bytes = u64::from(count) * size_of::<Instance>() as u64;
        let limit = device.limits().max_buffer_size;
        if bytes > limit {
            return Err(format!(
                "molecular instances need {bytes} bytes, GPU buffer limit is {limit}"
            ));
        }
        if count == 0 {
            self.scene = None;
        } else {
            let instances = primitives
                .iter()
                .copied()
                .map(Instance::new)
                .collect::<Result<Vec<_>, _>>()?;
            let buffer = self
                .scene
                .get_or_insert_with(|| instance_buffer(device, bytes));
            if buffer.size() < bytes {
                *buffer = instance_buffer(device, bytes);
            }
            queue.write_buffer(buffer, 0, bytemuck::cast_slice(&instances));
        }
        self.instance_count = count;
        Ok(())
    }

    pub fn upload_sweeps(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sweeps: &[Sweep],
    ) -> Result<(), String> {
        let count = u32::try_from(sweeps.len()).map_err(|error| error.to_string())?;
        let bytes = u64::from(count) * size_of::<SweepInstance>() as u64;
        let limit = device.limits().max_buffer_size;
        if bytes > limit {
            return Err(format!(
                "backbone controls need {bytes} bytes, GPU buffer limit is {limit}"
            ));
        }
        if count == 0 {
            self.sweeps = None;
        } else {
            let instances: Vec<_> = sweeps.iter().map(SweepInstance::new).collect();
            let buffer = self
                .sweeps
                .get_or_insert_with(|| instance_buffer(device, bytes));
            if buffer.size() < bytes {
                *buffer = instance_buffer(device, bytes);
            }
            queue.write_buffer(buffer, 0, bytemuck::cast_slice(&instances));
        }
        self.sweep_count = count;
        Ok(())
    }

    pub fn clear_scene(&mut self) {
        self.scene = None;
        self.sweeps = None;
        self.instance_count = 0;
        self.sweep_count = 0;
        self.overlay_visible = false;
    }

    pub fn prepare_frame(
        &mut self,
        queue: &wgpu::Queue,
        targets: &Targets,
        camera: &Camera,
        center: [f32; 3],
        style: &Style,
        overlay: Option<Primitive>,
    ) -> Result<(), String> {
        queue.write_buffer(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&View::new(camera, center, style, targets.size)),
        );
        if let Some(overlay) = overlay {
            queue.write_buffer(
                &self.overlay,
                0,
                bytemuck::bytes_of(&Instance::new(overlay)?),
            );
        }
        self.overlay_visible = overlay.is_some();
        Ok(())
    }

    pub fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        targets: &Targets,
        style: &Style,
        timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        let [r, g, b] = raster::to_u8(style.background).map(|value| f64::from(value) / 255.0);
        let color = wgpu::Color { r, g, b, a: 1.0 };
        let attachments = [
            (&targets.color_view, color),
            (&targets.id_view, wgpu::Color::TRANSPARENT),
        ]
        .map(|(view, clear)| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear),
                    store: wgpu::StoreOp::Store,
                },
            })
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("AXMol molecular color, IDs and depth"),
            color_attachments: &attachments,
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &targets.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: timestamps,
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.view_group, &[]);
        if let Some(instances) = &self.scene {
            pass.set_vertex_buffer(0, instances.slice(..));
            pass.draw(0..4, 0..self.instance_count);
        }
        if let Some(sweeps) = &self.sweeps {
            pass.set_pipeline(&self.triangles);
            pass.set_vertex_buffer(0, sweeps.slice(..));
            pass.draw(0..SweepInstance::VERTICES, 0..self.sweep_count);
        }
        if self.overlay_visible {
            pass.set_pipeline(&self.pipeline);
            pass.set_vertex_buffer(0, self.overlay.slice(..));
            pass.draw(0..4, 0..1);
        }
    }
}

fn molecular_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    [vertex, fragment]: [&str; 2],
    topology: wgpu::PrimitiveTopology,
    input: wgpu::VertexBufferLayout<'_>,
) -> wgpu::RenderPipeline {
    let targets = [COLOR, ID].map(|format| {
        Some(wgpu::ColorTargetState {
            format,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(vertex),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(vertex),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(input)],
        },
        primitive: wgpu::PrimitiveState {
            topology,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Greater),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fragment),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SweepInstance {
    a: [[f32; 4]; 3],
    b: [[f32; 4]; 3],
    color: [f32; 4],
    ids: [u32; 4],
}

impl SweepInstance {
    const ATTRIBUTES: [wgpu::VertexAttribute; 8] = wgpu::vertex_attr_array![
        0 => Float32x4, 1 => Float32x4, 2 => Float32x4,
        3 => Float32x4, 4 => Float32x4, 5 => Float32x4,
        6 => Float32x4, 7 => Uint32x4
    ];

    // Eight quads and two optional eight-triangle caps.
    const VERTICES: u32 = 8 * (6 + 3 + 3);

    fn new(sweep: &Sweep) -> Self {
        let [a, b] = sweep.rings.map(|ring| {
            [
                vec4(ring.center, ring.radii[0]),
                vec4(ring.right, ring.radii[1]),
                vec4(ring.up, 0.0),
            ]
        });
        Self {
            a,
            b,
            color: vec4(sweep.color, 0.0),
            ids: [sweep.id, sweep.caps, 0, 0],
        }
    }
}

fn instance_buffer(device: &wgpu::Device, bytes: u64) -> wgpu::Buffer {
    let size = bytes
        .next_power_of_two()
        .min(device.limits().max_buffer_size);
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("AXMol molecular instances"),
        size,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

#[cfg(test)]
pub(crate) mod tests;
