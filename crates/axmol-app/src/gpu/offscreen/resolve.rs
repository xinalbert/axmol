use super::{PngQuality, Targets, View, extent};
use wgpu::util::DeviceExt;

pub(super) const AO_RADIUS: u32 = 8;
pub(super) const SHADOW_RADIUS: u32 = 16;

pub(super) fn halo(quality: PngQuality) -> u32 {
    if quality.shadows {
        SHADOW_RADIUS
    } else if quality.ao {
        AO_RADIUS
    } else {
        1
    }
}

pub struct Preview {
    filter: Resolve,
    pub color: wgpu::TextureView,
}

impl Preview {
    pub fn new(device: &wgpu::Device, targets: &Targets) -> Self {
        let filter = Resolve::allocate(device, targets, targets.size, [0; 8]);
        let color = filter
            .output
            .create_view(&wgpu::TextureViewDescriptor::default());
        Self { filter, color }
    }

    pub fn encode(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        camera: &crate::scene::Camera,
        lights: crate::scene::LightRig,
        [aa, ao, shadows]: [bool; 3],
    ) {
        #[allow(clippy::cast_precision_loss)]
        let focal = camera.projection_scale(self.filter.output.height() as f32);
        let far = if camera.projection.is_perspective() {
            0.0
        } else {
            camera.far_clip()
        };
        let params = [
            1u32,
            if ao { AO_RADIUS } else { 0 },
            focal.to_bits(),
            far.to_bits(),
            u32::from(aa),
            if shadows && lights.key > 0.0 {
                SHADOW_RADIUS
            } else {
                0
            },
            lights.x.to_bits(),
            lights.y.to_bits(),
        ];
        queue.write_buffer(&self.filter.uniform, 0, bytemuck::bytes_of(&params));
        self.filter.encode(encoder);
    }
}

pub(super) struct Resolve {
    uniform: wgpu::Buffer,
    pipeline: wgpu::ComputePipeline,
    bindings: wgpu::BindGroup,
    output: wgpu::Texture,
}

impl Resolve {
    pub(super) fn new(
        device: &wgpu::Device,
        targets: &Targets,
        size: [u32; 2],
        quality: PngQuality,
        view: &View,
    ) -> Self {
        Self::allocate(
            device,
            targets,
            size,
            [
                quality.scale(),
                if quality.ao { AO_RADIUS } else { 0 },
                view.viewport[2].to_bits(),
                view.viewport[3].to_bits(),
                0,
                if quality.shadows && view.key[3] > 0.0 {
                    SHADOW_RADIUS
                } else {
                    0
                },
                view.key[0].to_bits(),
                view.key[1].to_bits(),
            ],
        )
    }

    fn allocate(
        device: &wgpu::Device,
        targets: &Targets,
        size: [u32; 2],
        params: [u32; 8],
    ) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("resolve.wgsl"));
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("AXMol PNG resolve"),
            layout: None,
            module: &shader,
            entry_point: None,
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let output = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("AXMol filtered PNG tile"),
            size: extent(size),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("PNG sampling parameters"),
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("PNG resolve"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&targets.color_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&targets.depth_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(
                        &output.create_view(&wgpu::TextureViewDescriptor::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
        Self {
            uniform,
            pipeline,
            bindings,
            output,
        }
    }

    pub(super) fn encode(&self, encoder: &mut wgpu::CommandEncoder) -> &wgpu::Texture {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings, &[]);
        pass.dispatch_workgroups(
            self.output.width().div_ceil(8),
            self.output.height().div_ceil(8),
            1,
        );
        &self.output
    }
}
