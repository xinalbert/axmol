//! Composites the selected silhouette from the resolved, visible pick IDs.

use wgpu::{self, util::DeviceExt as _};

use super::{COLOR, Targets, target, vec4};

pub(super) struct Outline {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    color: wgpu::Buffer,
    slots: Option<wgpu::Buffer>,
}

impl Outline {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let buffer = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("AXMol selection outline inputs"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                buffer(1, wgpu::BufferBindingType::Storage { read_only: true }),
                buffer(2, wgpu::BufferBindingType::Uniform),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("AXMol selection outline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::include_wgsl!("outline.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("AXMol selection outline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_outline"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_outline"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(target(COLOR))],
            }),
            multiview_mask: None,
            cache: None,
        });
        let color = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("AXMol selection outline color"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            layout,
            pipeline,
            color,
            slots: None,
        }
    }

    pub(super) fn upload(&mut self, device: &wgpu::Device, slots: &[u32]) -> Result<(), String> {
        self.clear();
        if !slots.contains(&1) {
            return Ok(());
        }
        let bytes = bytemuck::cast_slice(slots);
        let size = u64::try_from(bytes.len()).map_err(|err| err.to_string())?;
        let limits = device.limits();
        if size > limits.max_storage_buffer_binding_size || size > limits.max_buffer_size {
            return Err(format!("selection outline needs {size} GPU bytes"));
        }
        self.slots = Some(
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("AXMol selected pick slots"),
                contents: bytes,
                usage: wgpu::BufferUsages::STORAGE,
            }),
        );
        Ok(())
    }

    pub(super) fn clear(&mut self) {
        self.slots = None;
    }

    pub(super) fn prepare(&self, queue: &wgpu::Queue, color: [f32; 3], scale: f32) {
        if self.slots.is_some() {
            queue.write_buffer(&self.color, 0, bytemuck::bytes_of(&vec4(color, scale)));
        }
    }

    pub(super) fn encode(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        targets: &Targets,
    ) {
        let Some(slots) = &self.slots else {
            return;
        };
        let inputs = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("AXMol selection outline inputs"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&targets.id_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: slots.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.color.as_entire_binding(),
                },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("AXMol selection outline"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &targets.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &inputs, &[]);
        pass.draw(0..3, 0..1);
    }
}
