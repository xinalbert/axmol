//! Instanced molecular primitives on the desktop's shared wgpu device.

use std::collections::BTreeMap;
use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt as _;

use crate::{
    raster,
    render_data::{DrawLighting, Primitive, Sweep},
    representation::surface_fields::{SurfaceFieldSource, ring_plane},
    scene::{Camera, Style},
    surface::{PreparedSurface, PreparedSurfaceDots, SurfaceDrawMode, SurfaceError},
};

pub mod offscreen;
mod outline;
mod surface;
#[cfg(feature = "desktop")]
pub use surface::SurfaceRenderer;
mod surface_color;
pub use surface::SurfaceProgress;

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const ID: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Uint;
const ID_USAGES: wgpu::TextureUsages = wgpu::TextureUsages::RENDER_ATTACHMENT
    .union(wgpu::TextureUsages::COPY_SRC)
    .union(wgpu::TextureUsages::TEXTURE_BINDING);
const PICK_BYTES_PER_PIXEL: u32 = 16;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const OIT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const MAX_OIT_BYTES: u64 = 128 * 1024 * 1024;
const COLOR_BYTES_PER_PIXEL: u64 = 4;
const OIT_BYTES_PER_PIXEL: u64 = 8;
const TRANSPARENCY_BYTES_PER_PIXEL: u64 = COLOR_BYTES_PER_PIXEL + 2 * OIT_BYTES_PER_PIXEL;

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
                instance.color_a = vec4(material.color, material.opacity);
                instance.ids = [0, id(material.slot)?, 0, 0];
            }
            Primitive::Cylinder {
                ends,
                radius,
                materials,
            } => {
                instance.start = vec4(ends[0], radius);
                instance.end = vec4(ends[1], 0.0);
                instance.color_a = vec4(materials[0].color, materials[0].opacity);
                instance.color_b = vec4(materials[1].color, materials[1].opacity);
                instance.ids = [1, id(materials[0].slot)?, id(materials[1].slot)?, 0];
            }
            Primitive::Line(line) => {
                instance.start = vec4(line.ends[0], line.width);
                instance.end = vec4(line.ends[1], line.offset_px);
                [instance.color_a, instance.color_b] = line.colors.map(|color| vec4(color, 1.0));
                instance.ids = [2, line.pick_slot.map(id).transpose()?.unwrap_or(0), 0, 0];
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
    lighting: [f32; 3],
    last_lit_id: u32,
    key: [f32; 4],
    auxiliary: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SurfaceParameters {
    pick_base: u32,
    opacity: f32,
    material_count: u32,
    field_count: u32,
    field_kind: u32,
    geometry_stride: u32,
    ramp_count: u32,
    geometry_dots: u32,
    field_range_offset: [f32; 4],
    field_colors: [[f32; 4]; 3],
}

#[derive(Clone, Copy)]
pub struct SurfaceDrawOptions {
    pub mode: SurfaceDrawMode,
    pub opacity: f32,
    pub pick_base: u32,
}

struct SurfaceDraw {
    geometry: surface::SurfaceRenderer,
    material: Option<(wgpu::Buffer, wgpu::BindGroup)>,
    field: Option<SurfaceScalarCache>,
    mode: SurfaceDrawMode,
    opacity: f32,
}

struct SurfaceScalarCache {
    signature: u64,
    samples: Option<wgpu::Buffer>,
    weights: Option<wgpu::Buffer>,
    jobs: Vec<(SurfaceSampling, Option<wgpu::Buffer>)>,
    multiple_ramps: bool,
    sample_indices: Option<wgpu::Buffer>,
    dirty: bool,
}

#[derive(Clone, Copy, Hash)]
struct SurfaceSampling {
    kind: u32,
    count: u32,
    first_row: u32,
    ramp: u32,
    offset_bits: u32,
}

impl SurfaceSampling {
    fn rows(self) -> std::ops::Range<usize> {
        let start = self.first_row as usize;
        start..start + self.count as usize * if self.kind == 3 { 2 } else { 1 }
    }
}

impl SurfaceDraw {
    fn transparent(&self) -> bool {
        self.opacity > 0.0 && self.opacity < 1.0 && self.material.is_some()
    }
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
            eye: vec4(transform.eye, 1.0),
            basis: transform.basis.map(|axis| vec4(axis, 0.0)),
            viewport: [
                w,
                h,
                camera.projection_scale(h),
                if camera.projection.is_perspective() {
                    0.0
                } else {
                    camera.far_clip()
                },
            ],
            projection: [
                w * 0.5 + camera.pan[0],
                h * 0.5 + camera.pan[1],
                style.ambient,
                style.direct,
            ],
            lighting: [style.specular, style.reflect, style.shininess],
            last_lit_id: 0,
            key: [style.lights.x, style.lights.y, 0.7, style.lights.key],
            auxiliary: [style.lights.fill, style.lights.rim, 0.0, 0.0],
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
    color: wgpu::Texture,
    pub color_view: wgpu::TextureView,
    id: wgpu::Texture,
    id_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    sample_depth: bool,
    transparency: Option<TransparencyTargets>,
}

struct TransparencyTargets {
    opaque: wgpu::Texture,
    opaque_view: wgpu::TextureView,
    _accumulation: wgpu::Texture,
    accumulation_view: wgpu::TextureView,
    _revealage: wgpu::Texture,
    revealage_view: wgpu::TextureView,
}

impl Targets {
    pub fn new(device: &wgpu::Device, size: [u32; 2]) -> Result<Self, String> {
        Self::with_depth(device, size, false)
    }

    pub fn with_depth(
        device: &wgpu::Device,
        size: [u32; 2],
        sample_depth: bool,
    ) -> Result<Self, String> {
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
        let id = texture("AXMol viewport IDs", ID, ID_USAGES);
        let depth = texture(
            "AXMol viewport depth",
            DEPTH,
            if sample_depth {
                wgpu::TextureUsages::TEXTURE_BINDING
            } else {
                wgpu::TextureUsages::empty()
            },
        );
        Ok(Self {
            sample_depth,
            size,
            color_view: color.create_view(&wgpu::TextureViewDescriptor::default()),
            id_view: id.create_view(&wgpu::TextureViewDescriptor::default()),
            depth_view: depth.create_view(&wgpu::TextureViewDescriptor::default()),
            color,
            id,
            transparency: None,
        })
    }

    fn ensure_transparency(&mut self, device: &wgpu::Device) -> Result<(), String> {
        if self.transparency.is_none() {
            let pixel_count = u64::from(self.size[0])
                .checked_mul(u64::from(self.size[1]))
                .ok_or_else(|| "transparency viewport size overflow".to_owned())?;
            let bytes = pixel_count
                .checked_mul(TRANSPARENCY_BYTES_PER_PIXEL)
                .ok_or_else(|| "transparency attachment size overflow".to_owned())?;
            if bytes > MAX_OIT_BYTES {
                return Err(format!(
                    "transparency attachments need {bytes} GPU bytes; the budget is {MAX_OIT_BYTES} bytes"
                ));
            }
            let size = extent(self.size);
            let opaque = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("AXMol opaque color copy for transparency"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: COLOR,
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let accumulation = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("AXMol transparency accumulation"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: OIT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let revealage = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("AXMol transparency revealage"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: OIT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            self.transparency = Some(TransparencyTargets {
                opaque_view: opaque.create_view(&wgpu::TextureViewDescriptor::default()),
                accumulation_view: accumulation
                    .create_view(&wgpu::TextureViewDescriptor::default()),
                revealage_view: revealage.create_view(&wgpu::TextureViewDescriptor::default()),
                opaque,
                _accumulation: accumulation,
                _revealage: revealage,
            });
        }
        Ok(())
    }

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
            size: u64::from(PICK_BYTES_PER_PIXEL),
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

pub use crate::render_data::VOLUME_PICK_SLOT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfacePrimitive {
    Triangle(u32),
    Dot(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct SurfaceHit {
    pub primitive: SurfacePrimitive,
    pub view_depth: f32,
}

pub struct PickHit {
    pub slot: usize,
    pub surface: Option<SurfaceHit>,
}

pub struct PickReadback {
    buffer: wgpu::Buffer,
    ready: std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
}

impl PickReadback {
    #[cfg(test)]
    pub fn try_get(&self) -> Option<Result<Option<usize>, String>> {
        self.try_get_hit()
            .map(|result| result.map(|hit| hit.map(|hit| hit.slot)))
    }

    pub fn try_get_hit(&self) -> Option<Result<Option<PickHit>, String>> {
        use std::sync::mpsc::TryRecvError;
        match self.ready.try_recv() {
            Ok(Ok(())) => {
                let result = self.buffer.get_mapped_range(..).map(|bytes| {
                    let channel = |offset| {
                        u32::from_le_bytes(
                            bytes[offset..offset + 4]
                                .try_into()
                                .expect("one pick channel"),
                        )
                    };
                    let slot = channel(0).checked_sub(1)? as usize;
                    let surface = channel(4).checked_sub(1).map(|index| SurfaceHit {
                        primitive: if channel(12) == 0 {
                            SurfacePrimitive::Triangle(index)
                        } else {
                            SurfacePrimitive::Dot(index)
                        },
                        view_depth: f32::from_bits(channel(8)),
                    });
                    Some(PickHit { slot, surface })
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
    outline: outline::Outline,
    pipeline: wgpu::RenderPipeline,
    triangles: wgpu::RenderPipeline,
    surface_pipeline: wgpu::RenderPipeline,
    surface_wireframe_pipeline: wgpu::RenderPipeline,
    surface_dots_pipeline: wgpu::RenderPipeline,
    surface_pick_pipeline: wgpu::RenderPipeline,
    surface_wireframe_pick_pipeline: wgpu::RenderPipeline,
    surface_dots_pick_pipeline: wgpu::RenderPipeline,
    transparency_pipelines: Option<TransparencyPipelines>,
    transparency_issue: Option<String>,
    surface_material_layout: wgpu::BindGroupLayout,
    surface_scalar_pipeline: wgpu::ComputePipeline,
    surface_index_pipeline: wgpu::ComputePipeline,
    surface_expand_pipeline: wgpu::ComputePipeline,
    empty_surface_scalars: wgpu::Buffer,
    empty_surface_index: wgpu::Buffer,
    surface_template: surface::SurfaceRenderer,
    surfaces: BTreeMap<u64, SurfaceDraw>,
    volume: Option<surface::SurfaceRenderer>,
    volume_material: Option<wgpu::BindGroup>,
    sweeps: Option<wgpu::Buffer>,
    sweep_count: u32,
    sweep_batches: Vec<SweepBatch>,
    opaque_sweep_count: u32,
    uniforms: wgpu::Buffer,
    view_layout: wgpu::BindGroupLayout,
    default_view_group: wgpu::BindGroup,
    view_group: wgpu::BindGroup,
    light_table: Vec<u32>,
    scene: Option<wgpu::Buffer>,
    staging_instances: Vec<Instance>,
    instance_count: u32,
    opaque_instance_count: u32,
    overlay: wgpu::Buffer,
    overlay_visible: bool,
}

fn lighting_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniforms: &wgpu::Buffer,
    words: &[u32],
) -> wgpu::BindGroup {
    let lighting = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("AXMol selection lighting"),
        contents: bytemuck::cast_slice(words),
        usage: wgpu::BufferUsages::STORAGE,
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("AXMol view"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: lighting.as_entire_binding(),
            },
        ],
    })
}

struct TransparencyPipelines {
    solid: wgpu::RenderPipeline,
    wireframe: wgpu::RenderPipeline,
    dots: wgpu::RenderPipeline,
    molecular_oit: [wgpu::RenderPipeline; 2],
    molecular_pick: [wgpu::RenderPipeline; 2],
    composite_layout: wgpu::BindGroupLayout,
    composite: wgpu::RenderPipeline,
}

impl Renderer {
    #[expect(
        clippy::too_many_lines,
        reason = "create the mutually compatible renderer pipelines and shared resources within one validation scope"
    )]
    pub fn new(adapter: &wgpu::Adapter, device: &wgpu::Device) -> Result<Self, String> {
        if !adapter
            .get_texture_format_features(ID)
            .allowed_usages
            .contains(ID_USAGES)
        {
            return Err("adapter cannot render, sample and copy Rgba32Uint pick data".into());
        }
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader = device.create_shader_module(wgpu::include_wgsl!("gpu/viewport.wgsl"));
        let view_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("AXMol view layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(size_of::<View>() as u64),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(4),
                    },
                    count: None,
                },
            ],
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
        let (
            surface_pipeline,
            surface_wireframe_pipeline,
            surface_dots_pipeline,
            surface_pick_pipeline,
            surface_dots_pick_pipeline,
            surface_material_layout,
            surface_wireframe_pick_pipeline,
        ) = create_surface_pipelines(device, &shader, &view_layout);
        let color_pipeline = |entry_point| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry_point),
                layout: None,
                module: &shader,
                entry_point: Some(entry_point),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            })
        };
        let surface_scalar_pipeline = color_pipeline("sample_surface_colors");
        let surface_index_pipeline = color_pipeline("index_surface_samples");
        let surface_expand_pipeline = color_pipeline("expand_surface_samples");
        let transparency_features = adapter.get_texture_format_features(OIT);
        let transparency_supported = transparency_features.allowed_usages.contains(
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        ) && transparency_features
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::BLENDABLE)
            && device.limits().max_color_attachments >= 2
            && device.limits().max_color_attachment_bytes_per_sample >= 16;
        let transparency_pipelines = transparency_supported.then(|| {
            create_transparency_pipelines(
                device,
                &shader,
                &view_layout,
                &surface_material_layout,
                &layout,
            )
        });
        let outline = outline::Outline::new(device);
        if let Some(error) = pollster::block_on(scope.pop()) {
            return Err(error.to_string());
        }
        let uniforms = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("AXMol viewport uniforms"),
            contents: bytemuck::bytes_of(&View::zeroed()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let view_group = lighting_bind_group(device, &view_layout, &uniforms, &[0]);
        let overlay = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("AXMol measurement line"),
            size: size_of::<Instance>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Ok(Self {
            outline,
            pipeline,
            triangles,
            surface_pipeline,
            surface_wireframe_pipeline,
            surface_dots_pipeline,
            surface_pick_pipeline,
            surface_wireframe_pick_pipeline,
            surface_dots_pick_pipeline,
            transparency_pipelines,
            transparency_issue: None,
            surface_material_layout,
            surface_scalar_pipeline,
            surface_index_pipeline,
            surface_expand_pipeline,
            empty_surface_scalars: surface_scalar_buffer(device, 4),
            empty_surface_index: surface_scalar_buffer(device, 4),
            surface_template: surface::SurfaceRenderer::new(device),
            surfaces: BTreeMap::new(),
            volume: None,
            volume_material: None,
            sweeps: None,
            sweep_count: 0,
            sweep_batches: Vec::new(),
            opaque_sweep_count: 0,
            uniforms,
            view_layout,
            default_view_group: view_group.clone(),
            view_group,
            light_table: vec![0],
            scene: None,
            staging_instances: Vec::new(),
            instance_count: 0,
            opaque_instance_count: 0,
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
        self.staging_instances.clear();
        let mut opaque = 0;
        if count == 0 {
            self.scene = None;
        } else {
            self.staging_instances.reserve(primitives.len());
            for &primitive in primitives {
                if !primitive.is_transparent() {
                    self.staging_instances.push(Instance::new(primitive)?);
                    opaque += 1;
                }
            }
            if opaque < count {
                for &primitive in primitives
                    .iter()
                    .filter(|primitive| primitive.is_transparent())
                {
                    self.staging_instances.push(Instance::new(primitive)?);
                }
            }
            let buffer = self
                .scene
                .get_or_insert_with(|| instance_buffer(device, bytes));
            if buffer.size() < bytes {
                *buffer = instance_buffer(device, bytes);
            }
            queue.write_buffer(buffer, 0, bytemuck::cast_slice(&self.staging_instances));
        }
        self.instance_count = count;
        self.opaque_instance_count = opaque;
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
        let mut opaque = 0;
        self.sweep_batches.clear();
        if count == 0 {
            self.sweeps = None;
        } else {
            // Preserve draw order for equal-depth picking while allowing coarse
            // and fine objects to use different vertex counts.
            let custom_template = sweeps
                .iter()
                .any(|sweep| sweep.rings.iter().any(|ring| ring.helix_profile != 0.0));
            let ordered = sweeps
                .iter()
                .filter(|sweep| sweep.opacity >= 1.0)
                .chain(sweeps.iter().filter(|sweep| sweep.opacity < 1.0));
            let mut instances = Vec::with_capacity(sweeps.len());
            for sweep in ordered {
                let vertices = SweepInstance::vertices(
                    sweep.hollow,
                    sweep.fine_profile || (custom_template && !sweep.hollow),
                );
                let index = u32::try_from(instances.len()).map_err(|error| error.to_string())?;
                if let Some(last) = self
                    .sweep_batches
                    .last_mut()
                    .filter(|last| last.vertices == vertices)
                {
                    last.instances.end = index + 1;
                } else {
                    self.sweep_batches.push(SweepBatch {
                        instances: index..index + 1,
                        vertices,
                    });
                }
                instances.push(SweepInstance::new(sweep));
                opaque += u32::from(sweep.opacity >= 1.0);
            }
            let buffer = self
                .sweeps
                .get_or_insert_with(|| instance_buffer(device, bytes));
            if buffer.size() < bytes {
                *buffer = instance_buffer(device, bytes);
            }
            queue.write_buffer(buffer, 0, bytemuck::cast_slice(&instances));
        }
        self.sweep_count = count;
        self.opaque_sweep_count = opaque;
        Ok(())
    }

    fn surface(&mut self, id: u64) -> &mut SurfaceDraw {
        self.surfaces.entry(id).or_insert_with(|| SurfaceDraw {
            geometry: self.surface_template.fresh(),
            material: None,
            field: None,
            mode: SurfaceDrawMode::Solid,
            opacity: 1.0,
        })
    }

    #[cfg(feature = "desktop")]
    pub fn surface_geometry(&self, id: u64) -> Option<&SurfaceRenderer> {
        self.surfaces.get(&id).map(|draw| &draw.geometry)
    }

    #[cfg(feature = "desktop")]
    pub fn new_surface_geometry(&self) -> SurfaceRenderer {
        self.surface_template.fresh()
    }

    #[cfg(feature = "desktop")]
    pub fn replace_surface_geometry(&mut self, id: u64, geometry: SurfaceRenderer) {
        let draw = self.surface(id);
        draw.geometry = geometry;
        if let Some(field) = &mut draw.field {
            field.dirty = true;
            field.sample_indices = None;
        }
    }

    pub fn upload_surface(
        &mut self,
        device: &wgpu::Device,
        id: u64,
        prepared: &PreparedSurface,
    ) -> Result<(), SurfaceError> {
        let draw = self.surface(id);
        draw.geometry.prepare(device, prepared)?;
        if let Some(field) = &mut draw.field {
            field.dirty = true;
            field.sample_indices = None;
        }
        Ok(())
    }

    pub fn clear_surface(&mut self, id: u64) {
        self.surfaces.remove(&id);
    }

    pub fn retain_surfaces(&mut self, retain: impl Fn(u64) -> bool) {
        self.surfaces.retain(|&id, _| retain(id));
    }

    pub fn surface_spacing(&self, id: u64) -> Option<f32> {
        self.surfaces.get(&id)?.geometry.spacing()
    }

    pub fn upload_surface_dots(
        &mut self,
        device: &wgpu::Device,
        id: u64,
        prepared: &PreparedSurfaceDots,
    ) -> Result<(), String> {
        let draw = self.surface(id);
        draw.geometry.upload_dots(device, Some(prepared))?;
        if let Some(field) = &mut draw.field {
            field.dirty = true;
            field.sample_indices = None;
        }
        Ok(())
    }

    pub fn upload_volume(
        &mut self,
        device: &wgpu::Device,
        volume: Option<(&axmol_io::DxGrid, f32)>,
    ) -> Result<(), String> {
        if let Some((grid, level)) = volume {
            self.volume
                .get_or_insert_with(|| self.surface_template.fresh())
                .prepare_volume(device, grid, level)?;
            self.volume_material.get_or_insert_with(|| {
                let (buffer, group) = surface_material_binding(
                    device,
                    &self.surface_material_layout,
                    SURFACE_MIN_MATERIAL_BYTES,
                    &self.empty_surface_scalars,
                );
                drop(buffer);
                group
            });
        } else {
            self.volume = None;
            self.volume_material = None;
        }
        Ok(())
    }

    pub fn supports_transparency(&self) -> bool {
        self.transparency_pipelines.is_some()
    }

    pub fn supports_surface_transparency(&self) -> bool {
        self.supports_transparency()
    }

    pub fn upload_surface_materials(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        id: u64,
        options: SurfaceDrawOptions,
        colors: &[[f32; 4]],
    ) -> Result<(), String> {
        let params = SurfaceParameters {
            pick_base: options.pick_base,
            opacity: options.opacity,
            ..SurfaceParameters::zeroed()
        };
        self.write_surface_materials(device, queue, id, options.mode, params, colors)
    }

    #[expect(
        clippy::too_many_lines,
        clippy::cast_precision_loss,
        reason = "surface field packing uses exact small ramp IDs"
    )]
    pub fn upload_object_surface_materials(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        id: u64,
        pick_base: u32,
        molecule: &crate::scene::Molecule,
        style: &crate::scene::Style,
    ) -> Result<(), String> {
        let mut materials = crate::render_data::object_surface_materials(molecule, style);
        let mut params = SurfaceParameters {
            pick_base,
            opacity: style.surface_opacity,
            ..SurfaceParameters::zeroed()
        };

        let atom_count = materials.len();
        params.material_count = u32::try_from(atom_count).map_err(|e| e.to_string())?;
        params.geometry_dots = u32::from(style.surface_draw_mode == SurfaceDrawMode::Dots);
        params.geometry_stride = if params.geometry_dots != 0 {
            u32::try_from(size_of::<surface::SurfaceDotVertex>() / 4).unwrap()
        } else {
            u32::try_from(size_of::<surface::SurfaceVertex>() / 4).unwrap()
        };
        if !molecule.surface_fields.is_empty() {
            for material in &mut materials {
                material[3] = 0.0;
            }
        }
        let multiple = molecule.surface_fields.len() > 1;
        if multiple {
            params.ramp_count =
                u32::try_from(molecule.surface_fields.len()).map_err(|e| e.to_string())?;
            for field in &molecule.surface_fields {
                materials.push(vec4(field.values, 0.0));
                materials.extend(field.colors.map(|color| vec4(color, 1.0)));
            }
        }
        let mut jobs = Vec::new();
        for (index, field) in molecule.surface_fields.iter().enumerate() {
            let first_row = u32::try_from(materials.len()).map_err(|e| e.to_string())?;
            let mut job = SurfaceSampling {
                kind: 0,
                count: 0,
                first_row,
                ramp: 0,
                offset_bits: 0,
            };
            let count = match &field.source {
                SurfaceFieldSource::Coulombic(charges) => {
                    job.kind = 1;
                    if style.surface_kind == crate::surface::SurfaceKind::Ses {
                        job.offset_bits = style.surface_kind.probe_radius().to_bits();
                    }
                    materials.extend(
                        molecule
                            .atoms
                            .iter()
                            .zip(charges)
                            .filter(|(atom, _)| atom.present)
                            .map(|(atom, &value)| vec4(atom.pos, value)),
                    );
                    materials.len() - first_row as usize
                }
                SurfaceFieldSource::Mlp(atoms)
                | SurfaceFieldSource::IonizableSurface(atoms)
                | SurfaceFieldSource::SurfaceSasa(atoms) => {
                    job.kind = match field.source {
                        SurfaceFieldSource::Mlp(_) => 2,
                        SurfaceFieldSource::IonizableSurface(_) => 4,
                        _ => 5,
                    };
                    materials.extend(atoms.iter().filter_map(|&(slot, coefficient)| {
                        let atom = &molecule.atoms[slot];
                        atom.present.then(|| vec4(atom.pos, coefficient))
                    }));
                    materials.len() - first_row as usize
                }
                SurfaceFieldSource::AromaticFaceEdge(rings) => {
                    job.kind = 3;
                    for ring in rings {
                        if let Some((center, normal)) = ring_plane(ring, &molecule.atoms) {
                            materials.extend([vec4(center, 0.0), vec4(normal, 0.0)]);
                        }
                    }
                    (materials.len() - first_row as usize) / 2
                }
            };
            if count == 0 {
                continue;
            }
            job.count = u32::try_from(count).map_err(|e| e.to_string())?;
            let ramp = u32::try_from(index + 1).map_err(|e| e.to_string())?;
            if multiple {
                job.ramp = ramp;
            } else {
                params.field_count = job.count;
                params.field_kind = job.kind;
                params.field_range_offset = vec4(field.values, f32::from_bits(job.offset_bits));
                params.field_colors = field.colors.map(|color| vec4(color, 1.0));
            }
            for (material, &selected) in materials[..atom_count].iter_mut().zip(&field.mask) {
                if selected {
                    material[3] = ramp as f32;
                }
            }
            jobs.push(job);
        }
        self.write_surface_sampling(
            device,
            queue,
            id,
            style.surface_draw_mode,
            params,
            &materials,
            &jobs,
        )
    }

    fn write_surface_materials(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        id: u64,
        mode: SurfaceDrawMode,
        params: SurfaceParameters,
        colors: &[[f32; 4]],
    ) -> Result<(), String> {
        let job = SurfaceSampling {
            kind: params.field_kind,
            count: params.field_count,
            first_row: params.material_count,
            ramp: 0,
            offset_bits: params.field_range_offset[3].to_bits(),
        };
        let jobs = if job.count == 0 {
            &[][..]
        } else {
            std::slice::from_ref(&job)
        };
        self.write_surface_sampling(device, queue, id, mode, params, colors, jobs)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "renderer inputs mirror the shader material buffers"
    )]
    fn write_surface_sampling(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        id: u64,
        mode: SurfaceDrawMode,
        params: SurfaceParameters,
        colors: &[[f32; 4]],
        jobs: &[SurfaceSampling],
    ) -> Result<(), String> {
        let Some(draw) = self.surfaces.get_mut(&id) else {
            return Ok(());
        };
        let bytes = bytemuck::cast_slice(colors);
        let header_size = size_of::<SurfaceParameters>() as u64;
        let size = (header_size + bytes.len() as u64).max(SURFACE_MIN_MATERIAL_BYTES);
        if size > device.limits().max_storage_buffer_binding_size
            || size > device.limits().max_buffer_size
        {
            return Err(format!("surface materials need {size} GPU bytes"));
        }
        let reset_binding = if jobs.is_empty() {
            draw.field.take().is_some()
        } else {
            let signature = surface_field_signature(params, colors, jobs);
            let new_jobs = || {
                jobs.iter()
                    .copied()
                    .map(|job| {
                        let index = surface_neighborhood(device, job, colors);
                        (job, index)
                    })
                    .collect()
            };
            let field = draw.field.get_or_insert_with(|| SurfaceScalarCache {
                signature,
                samples: None,
                weights: None,
                jobs: new_jobs(),
                multiple_ramps: params.ramp_count != 0,
                sample_indices: None,
                dirty: true,
            });
            if field.signature != signature {
                field.signature = signature;
                field.jobs = new_jobs();
                field.multiple_ramps = params.ramp_count != 0;
                field.dirty = true;
            }
            false
        };
        let scalars = draw
            .field
            .as_ref()
            .and_then(|field| field.samples.as_ref())
            .unwrap_or(&self.empty_surface_scalars);
        if draw
            .material
            .as_ref()
            .is_none_or(|(buffer, _)| buffer.size() < size)
        {
            draw.material = Some(surface_material_binding(
                device,
                &self.surface_material_layout,
                size,
                scalars,
            ));
        } else if reset_binding && let Some((buffer, group)) = draw.material.as_mut() {
            *group = surface_material_group(device, &self.surface_material_layout, buffer, scalars);
        }
        let (buffer, _) = draw.material.as_ref().expect("surface materials allocated");
        queue.write_buffer(buffer, 0, bytemuck::bytes_of(&params));
        queue.write_buffer(buffer, header_size, bytes);
        draw.mode = mode;
        draw.opacity = params.opacity;
        Ok(())
    }

    pub fn update_surface_opacity(&mut self, queue: &wgpu::Queue, id: u64, opacity: f32) {
        if let Some(draw) = self.surfaces.get_mut(&id)
            && let Some((buffer, _)) = draw.material.as_ref()
            && draw.opacity.to_bits() != opacity.to_bits()
        {
            queue.write_buffer(
                buffer,
                std::mem::offset_of!(SurfaceParameters, opacity) as u64,
                bytemuck::bytes_of(&opacity),
            );
            draw.opacity = opacity;
        }
    }

    pub fn poll_surface(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        id: u64,
    ) -> Option<Result<SurfaceProgress, SurfaceError>> {
        let draw = self.surfaces.get_mut(&id)?;
        let status = draw.geometry.poll_status(device, queue);
        if matches!(status, Some(Ok(SurfaceProgress::Resized)))
            && let Some(field) = &mut draw.field
        {
            field.dirty = true;
            field.sample_indices = None;
        }
        status
    }

    pub fn take_render_issue(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Option<String> {
        self.transparency_issue.take().or_else(|| {
            self.volume
                .as_mut()?
                .poll_status(device, queue)?
                .err()
                .map(|error| error.to_string())
        })
    }

    pub fn surface_exists(&self, id: u64) -> bool {
        self.surfaces.contains_key(&id)
    }

    pub fn surface_pending(&self, id: u64) -> bool {
        self.surfaces
            .get(&id)
            .is_some_and(|draw| draw.geometry.status_pending())
    }

    pub fn volume_status_pending(&self) -> bool {
        self.volume
            .as_ref()
            .is_some_and(surface::SurfaceRenderer::status_pending)
    }

    pub fn upload_selection(&mut self, device: &wgpu::Device, slots: &[u32]) -> Result<(), String> {
        self.outline.upload(device, slots)
    }

    pub fn upload_lighting(
        &mut self,
        device: &wgpu::Device,
        lighting: DrawLighting,
    ) -> Result<(), String> {
        // A pick ID indexes a row offset. Zero inherits the viewport uniforms.
        let Some((&last_slot, _)) = lighting.overrides.last_key_value() else {
            if self.light_table.len() != 1 {
                self.clear_lighting();
            }
            return Ok(());
        };
        let last_id = last_slot + 1;
        let limits = device.limits();
        let max_words = limits
            .max_buffer_size
            .min(limits.max_storage_buffer_binding_size)
            / 4;
        let max_words = usize::try_from(max_words).unwrap_or(usize::MAX);
        if last_id + 1 > max_words {
            return Err("selection lighting exceeds the GPU buffer limit".into());
        }
        let mut words = vec![0; last_id + 1];
        words[0] = u32::try_from(last_id)
            .map_err(|_| "selection lighting exceeds the GPU pick capacity")?;
        let mut rows = std::collections::HashMap::new();
        for (slot, values) in lighting.overrides {
            let bits = values.map(f32::to_bits);
            let row = rows.entry(bits).or_insert_with(|| {
                let start = words.len();
                words.extend(bits);
                start
            });
            if words.len() > max_words {
                return Err("selection lighting exceeds the GPU buffer limit".into());
            }
            words[slot + 1] = u32::try_from(*row)
                .map_err(|_| "selection lighting exceeds the GPU buffer limit")?;
        }
        if self.light_table != words {
            self.view_group =
                lighting_bind_group(device, &self.view_layout, &self.uniforms, &words);
            self.light_table = words;
        }
        Ok(())
    }

    pub fn clear_scene(&mut self) {
        self.clear_lighting();
        self.outline.clear();
        self.scene = None;
        self.staging_instances = Vec::new();
        self.sweeps = None;
        self.instance_count = 0;
        self.sweep_count = 0;
        self.sweep_batches.clear();
        self.opaque_sweep_count = 0;
        self.opaque_instance_count = 0;
        self.overlay_visible = false;
        self.surfaces.clear();
        self.volume = None;
        self.volume_material = None;
    }

    fn clear_lighting(&mut self) {
        self.light_table.clear();
        self.light_table.push(0);
        self.view_group = self.default_view_group.clone();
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
        self.prepare_view(
            queue,
            View::new(camera, center, style, targets.size),
            style,
            overlay,
        )
    }

    fn prepare_view(
        &mut self,
        queue: &wgpu::Queue,
        mut view: View,
        style: &Style,
        overlay: Option<Primitive>,
    ) -> Result<(), String> {
        view.last_lit_id = self.light_table[0];
        queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&view));
        if let Some(overlay) = overlay {
            queue.write_buffer(
                &self.overlay,
                0,
                bytemuck::bytes_of(&Instance::new(overlay)?),
            );
        }
        self.outline
            .prepare(queue, style.selection_color, view.eye[3]);
        self.overlay_visible = overlay.is_some();
        Ok(())
    }

    pub fn encode(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        targets: &mut Targets,
        style: &Style,
        timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        let [r, g, b] = raster::to_u8(style.background).map(|value| f64::from(value) / 255.0);
        self.encode_with_clear(
            device,
            encoder,
            targets,
            wgpu::Color { r, g, b, a: 1.0 },
            timestamps,
        );
    }

    pub fn encode_transparent(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        targets: &mut Targets,
    ) {
        self.encode_with_clear(device, encoder, targets, wgpu::Color::TRANSPARENT, None);
    }

    fn encode_with_clear(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        targets: &mut Targets,
        clear: wgpu::Color,
        timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        for draw in self.surfaces.values_mut() {
            draw.geometry.encode_compute(encoder);
            encode_surface_scalars(
                device,
                encoder,
                [
                    &self.surface_scalar_pipeline,
                    &self.surface_index_pipeline,
                    &self.surface_expand_pipeline,
                ],
                &self.surface_material_layout,
                &self.empty_surface_scalars,
                &self.empty_surface_index,
                draw,
            );
        }
        if let Some(volume) = &mut self.volume {
            volume.encode_compute(encoder);
        }
        let use_transparency = self.prepare_transparency(device, targets);
        self.encode_opaque(encoder, targets, clear, timestamps, use_transparency);
        if use_transparency {
            self.encode_weighted_transparency(device, encoder, targets);
        }
        self.outline.encode(device, encoder, targets);
    }

    fn prepare_transparency(&mut self, device: &wgpu::Device, targets: &mut Targets) -> bool {
        if self.instance_count == self.opaque_instance_count
            && self.sweep_count == self.opaque_sweep_count
            && !self.surfaces.values().any(SurfaceDraw::transparent)
        {
            self.transparency_issue = None;
            return false;
        }
        if self.transparency_pipelines.is_none() {
            self.transparency_issue.get_or_insert_with(|| {
                "representation transparency requires blendable floating-point attachments; drawing opaque".into()
            });
            return false;
        }
        match targets.ensure_transparency(device) {
            Ok(()) => {
                self.transparency_issue = None;
                true
            }
            Err(error) => {
                self.transparency_issue = Some(error);
                false
            }
        }
    }

    fn encode_opaque(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        targets: &Targets,
        clear: wgpu::Color,
        timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
        use_transparency: bool,
    ) {
        let attachments = [
            (&targets.color_view, clear),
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
                    store: if use_transparency || targets.sample_depth {
                        wgpu::StoreOp::Store
                    } else {
                        wgpu::StoreOp::Discard
                    },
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
            let count = if use_transparency {
                self.opaque_instance_count
            } else {
                self.instance_count
            };
            pass.draw(0..4, 0..count);
        }
        if let Some(sweeps) = &self.sweeps {
            pass.set_pipeline(&self.triangles);
            pass.set_vertex_buffer(0, sweeps.slice(..));
            let count = if use_transparency {
                self.opaque_sweep_count
            } else {
                self.sweep_count
            };
            self.draw_sweep_batches(&mut pass, 0..count);
        }
        if let Some(materials) = self.volume_material.as_ref()
            && let Some((vertices, control)) = self
                .volume
                .as_ref()
                .and_then(surface::SurfaceRenderer::draw_buffers)
        {
            pass.set_pipeline(&self.surface_pipeline);
            pass.set_bind_group(1, materials, &[]);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.draw_indirect(control, 0);
        }
        for draw in self.surfaces.values() {
            if !use_transparency || !draw.transparent() {
                encode_surface(
                    &mut pass,
                    draw,
                    [
                        &self.surface_pipeline,
                        &self.surface_wireframe_pipeline,
                        &self.surface_dots_pipeline,
                    ],
                );
            }
        }
        if self.overlay_visible {
            pass.set_pipeline(&self.pipeline);
            pass.set_vertex_buffer(0, self.overlay.slice(..));
            pass.draw(0..4, 0..1);
        }
    }

    fn encode_weighted_transparency(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        targets: &Targets,
    ) {
        let transparency = targets
            .transparency
            .as_ref()
            .expect("transparency targets allocated");
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &targets.color,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &transparency.opaque,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            extent(targets.size),
        );
        self.encode_transparency_accumulation(encoder, targets);
        self.encode_transparency_composite(device, encoder, targets);
        self.encode_transparency_picking(encoder, targets);
    }

    fn encode_transparency_accumulation(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        targets: &Targets,
    ) {
        let pipelines = self
            .transparency_pipelines
            .as_ref()
            .expect("WBOIT pipelines available when transparency is active");
        let transparency = targets
            .transparency
            .as_ref()
            .expect("transparency targets allocated");
        let oit_attachments = [
            Some(wgpu::RenderPassColorAttachment {
                view: &transparency.accumulation_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            }),
            Some(wgpu::RenderPassColorAttachment {
                view: &transparency.revealage_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                    store: wgpu::StoreOp::Store,
                },
            }),
        ];
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("AXMol weighted blended transparency"),
                color_attachments: &oit_attachments,
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                ..Default::default()
            });
            pass.set_bind_group(0, &self.view_group, &[]);
            self.draw_transparent_geometry(&mut pass, &pipelines.molecular_oit);
            for draw in self.surfaces.values().filter(|draw| draw.transparent()) {
                encode_surface(
                    &mut pass,
                    draw,
                    [&pipelines.solid, &pipelines.wireframe, &pipelines.dots],
                );
            }
        }
    }

    fn encode_transparency_composite(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        targets: &Targets,
    ) {
        let pipelines = self
            .transparency_pipelines
            .as_ref()
            .expect("WBOIT pipelines available when transparency is active");
        let transparency = targets
            .transparency
            .as_ref()
            .expect("transparency targets allocated");
        let composite_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("AXMol WBOIT composite inputs"),
            layout: &pipelines.composite_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&transparency.opaque_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&transparency.accumulation_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&transparency.revealage_view),
                },
            ],
        });
        {
            let attachment = [Some(wgpu::RenderPassColorAttachment {
                view: &targets.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })];
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("AXMol WBOIT surface composite"),
                color_attachments: &attachment,
                depth_stencil_attachment: None,
                timestamp_writes: None,
                ..Default::default()
            });
            pass.set_pipeline(&pipelines.composite);
            pass.set_bind_group(0, &composite_group, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    fn encode_transparency_picking(&self, encoder: &mut wgpu::CommandEncoder, targets: &Targets) {
        let id_attachment = [Some(wgpu::RenderPassColorAttachment {
            view: &targets.id_view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("AXMol transparent representation picking"),
            color_attachments: &id_attachment,
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &targets.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            ..Default::default()
        });
        pass.set_bind_group(0, &self.view_group, &[]);
        let pipelines = self
            .transparency_pipelines
            .as_ref()
            .expect("transparency pipelines are available during picking");
        self.draw_transparent_geometry(&mut pass, &pipelines.molecular_pick);
        for draw in self.surfaces.values().filter(|draw| draw.transparent()) {
            encode_surface(
                &mut pass,
                draw,
                [
                    &self.surface_pick_pipeline,
                    &self.surface_wireframe_pick_pipeline,
                    &self.surface_dots_pick_pipeline,
                ],
            );
        }
    }
    fn draw_transparent_geometry(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        pipelines: &[wgpu::RenderPipeline; 2],
    ) {
        if let Some(buffer) = &self.scene
            && self.opaque_instance_count < self.instance_count
        {
            pass.set_pipeline(&pipelines[0]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..4, self.opaque_instance_count..self.instance_count);
        }
        if let Some(buffer) = &self.sweeps
            && self.opaque_sweep_count < self.sweep_count
        {
            pass.set_pipeline(&pipelines[1]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            self.draw_sweep_batches(pass, self.opaque_sweep_count..self.sweep_count);
        }
    }

    fn draw_sweep_batches(&self, pass: &mut wgpu::RenderPass<'_>, requested: Range<u32>) {
        for batch in &self.sweep_batches {
            let first = batch.instances.start.max(requested.start);
            let end = batch.instances.end.min(requested.end);
            if first < end {
                pass.draw(batch.vertices.clone(), first..end);
            }
        }
    }
}

struct SweepBatch {
    instances: Range<u32>,
    vertices: Range<u32>,
}

const SURFACE_MIN_MATERIAL_BYTES: u64 =
    (size_of::<SurfaceParameters>() + size_of::<[f32; 4]>()) as u64;

fn surface_material_binding(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    size: u64,
    scalars: &wgpu::Buffer,
) -> (wgpu::Buffer, wgpu::BindGroup) {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("AXMol surface atom materials"),
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let group = surface_material_group(device, layout, &buffer, scalars);
    (buffer, group)
}

fn surface_material_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    materials: &wgpu::Buffer,
    scalars: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("AXMol surface atom materials"),
        layout,
        entries: &[
            surface_buffer_entry(0, materials),
            surface_buffer_entry(1, scalars),
        ],
    })
}

fn surface_buffer_entry(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

fn surface_scalar_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    let mut usage = wgpu::BufferUsages::STORAGE;
    if cfg!(test) {
        usage |= wgpu::BufferUsages::COPY_SRC;
    }
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("AXMol cached surface scalars"),
        size,
        usage,
        mapped_at_creation: false,
    })
}

fn surface_neighborhood(
    device: &wgpu::Device,
    job: SurfaceSampling,
    colors: &[[f32; 4]],
) -> Option<wgpu::Buffer> {
    let words = surface_color::local_index(job.kind, &colors[job.rows()])?;
    let bytes = bytemuck::cast_slice(&words);
    let size = bytes.len() as u64;
    if size > device.limits().max_storage_buffer_binding_size
        || size > device.limits().max_buffer_size
    {
        return None;
    }
    Some(
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("AXMol surface field neighborhood"),
            contents: bytes,
            usage: wgpu::BufferUsages::STORAGE,
        }),
    )
}

fn surface_field_signature(
    params: SurfaceParameters,
    colors: &[[f32; 4]],
    jobs: &[SurfaceSampling],
) -> u64 {
    use std::hash::{Hash, Hasher};

    let mut hash = std::collections::hash_map::DefaultHasher::new();
    params.geometry_stride.hash(&mut hash);
    params.geometry_dots.hash(&mut hash);
    params.ramp_count.hash(&mut hash);
    if params.ramp_count != 0 {
        for color in &colors[..params.material_count as usize] {
            color[3].to_bits().hash(&mut hash);
        }
    }
    for job in jobs {
        job.hash(&mut hash);
        bytemuck::cast_slice::<_, u8>(&colors[job.rows()]).hash(&mut hash);
    }
    hash.finish()
}

fn index_surface_samples(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::ComputePipeline,
    geometry: &wgpu::Buffer,
    control: &wgpu::Buffer,
    capacity: u64,
    groups: u32,
) -> wgpu::Buffer {
    // Limited probing falls back to evaluating an individual vertex if the
    // table is congested, so indexing never changes the rendered values.
    let table_bytes = capacity.next_power_of_two() * size_of::<u32>() as u64;
    let indices = surface_scalar_buffer(device, capacity * size_of::<u32>() as u64);
    let table = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("AXMol surface sample hash table"),
        size: table_bytes,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("AXMol surface sample indexing"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            surface_buffer_entry(1, geometry),
            surface_buffer_entry(2, control),
            surface_buffer_entry(7, &indices),
            surface_buffer_entry(8, &table),
        ],
    });
    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
        label: Some("AXMol index shared surface samples"),
        timestamp_writes: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &bindings, &[]);
    pass.dispatch_workgroups(groups, 1, 1);
    indices
}

fn expand_surface_samples(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::ComputePipeline,
    control: &wgpu::Buffer,
    scalars: &wgpu::Buffer,
    indices: &wgpu::Buffer,
    groups: u32,
) {
    let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("AXMol expand shared surface samples"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            surface_buffer_entry(2, control),
            surface_buffer_entry(3, scalars),
            surface_buffer_entry(7, indices),
        ],
    });
    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
        label: Some("AXMol expand surface scalars"),
        timestamp_writes: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &bindings, &[]);
    pass.dispatch_workgroups(groups, 1, 1);
}

#[expect(
    clippy::too_many_lines,
    reason = "keep the cached buffers and ordered compute passes together"
)]
fn encode_surface_scalars(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    [pipeline, index_pipeline, expand_pipeline]: [&wgpu::ComputePipeline; 3],
    material_layout: &wgpu::BindGroupLayout,
    empty_weights: &wgpu::Buffer,
    empty_index: &wgpu::Buffer,
    draw: &mut SurfaceDraw,
) {
    const WORKGROUP_SIZE: u64 = 128;
    let Some(cache) = draw.field.as_mut().filter(|cache| cache.dirty) else {
        return;
    };
    let Some((materials, group)) = &mut draw.material else {
        return;
    };
    let geometry = if draw.mode == SurfaceDrawMode::Dots {
        draw.geometry
            .dot_buffer()
            .map(|(buffer, count)| (buffer, buffer, u64::from(count)))
    } else {
        draw.geometry.draw_buffers().map(|(vertices, control)| {
            (
                vertices,
                control,
                vertices.size() / size_of::<surface::SurfaceVertex>() as u64,
            )
        })
    };
    let Some((geometry, control, capacity)) = geometry else {
        return;
    };
    let groups = u32::try_from(capacity.div_ceil(WORKGROUP_SIZE)).unwrap();
    let mesh_samples = draw.mode != SurfaceDrawMode::Dots;
    let samples_per_vertex = if mesh_samples && cache.multiple_ramps {
        2
    } else {
        1
    };
    let bytes = capacity * size_of::<f32>() as u64 * samples_per_vertex;
    if mesh_samples && cache.sample_indices.is_none() {
        cache.sample_indices = Some(index_surface_samples(
            device,
            encoder,
            index_pipeline,
            geometry,
            control,
            capacity,
            groups,
        ));
    }
    if cache
        .samples
        .as_ref()
        .is_none_or(|buffer| buffer.size() != bytes)
    {
        let scalars = surface_scalar_buffer(device, bytes);
        *group = surface_material_group(device, material_layout, materials, &scalars);
        cache.samples = Some(scalars);
    }
    let scalars = cache
        .samples
        .as_ref()
        .expect("surface scalar buffer allocated");
    let needs_weights = cache
        .jobs
        .iter()
        .any(|(job, _)| job.kind == 5 && job.count > 4096);
    if needs_weights {
        if cache
            .weights
            .as_ref()
            .is_none_or(|buffer| buffer.size() < bytes)
        {
            cache.weights = Some(surface_scalar_buffer(device, bytes));
        }
    } else {
        cache.weights = None;
    }
    let weights = cache.weights.as_ref().unwrap_or(empty_weights);
    let indices = cache
        .sample_indices
        .as_ref()
        .filter(|_| mesh_samples)
        .unwrap_or(empty_weights);
    let inputs = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("AXMol surface color contributors"),
        layout: &pipeline.get_bind_group_layout(1),
        entries: &[surface_buffer_entry(0, materials)],
    });
    let layout = pipeline.get_bind_group_layout(0);
    for (job, local_index) in &cache.jobs {
        let local_index = local_index.as_ref().unwrap_or(empty_index);
        let batch_size = if matches!(job.kind, 1 | 5) {
            4096
        } else {
            job.count
        };
        for first in (0..job.count).step_by(batch_size as usize) {
            let end = first.saturating_add(batch_size).min(job.count);
            let batch = [
                [first, end, u32::from(end == job.count), job.ramp],
                [job.kind, job.count, job.first_row, job.offset_bits],
            ];
            let range = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("AXMol surface contributor range"),
                contents: bytemuck::bytes_of(&batch),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("AXMol surface color samples"),
                layout: &layout,
                entries: &[
                    surface_buffer_entry(1, geometry),
                    surface_buffer_entry(2, control),
                    surface_buffer_entry(3, scalars),
                    surface_buffer_entry(5, &range),
                    surface_buffer_entry(6, weights),
                    surface_buffer_entry(7, indices),
                    surface_buffer_entry(9, local_index),
                ],
            });
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("AXMol sample surface colors"),
                timestamp_writes: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.set_bind_group(1, &inputs, &[]);
            pass.dispatch_workgroups(groups, 1, 1);
        }
    }
    if mesh_samples {
        expand_surface_samples(
            device,
            encoder,
            expand_pipeline,
            control,
            scalars,
            indices,
            groups,
        );
    }
    cache.dirty = false;
}

fn encode_surface(
    pass: &mut wgpu::RenderPass<'_>,
    draw: &SurfaceDraw,
    [solid, wireframe, dots]: [&wgpu::RenderPipeline; 3],
) {
    if draw.opacity <= 0.0 {
        return;
    }
    let Some((_, material)) = &draw.material else {
        return;
    };
    pass.set_bind_group(1, material, &[]);
    match draw.mode {
        SurfaceDrawMode::Solid | SurfaceDrawMode::Wireframe => {
            if let Some((vertices, control)) = draw.geometry.draw_buffers() {
                pass.set_pipeline(if draw.mode == SurfaceDrawMode::Solid {
                    solid
                } else {
                    wireframe
                });
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.draw_indirect(control, 0);
            }
        }
        SurfaceDrawMode::Dots => {
            if let Some((vertices, count)) = draw.geometry.dot_buffer() {
                pass.set_pipeline(dots);
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.draw(0..6, 0..count);
            }
        }
    }
}

fn surface_material_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("AXMol surface material layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(SURFACE_MIN_MATERIAL_BYTES),
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(size_of::<f32>() as u64),
                },
                count: None,
            },
        ],
    })
}

fn create_surface_pipelines(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    view_layout: &wgpu::BindGroupLayout,
) -> (
    wgpu::RenderPipeline,
    wgpu::RenderPipeline,
    wgpu::RenderPipeline,
    wgpu::RenderPipeline,
    wgpu::RenderPipeline,
    wgpu::BindGroupLayout,
    wgpu::RenderPipeline,
) {
    let material_layout = surface_material_layout(device);
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("AXMol molecular surface layout"),
        bind_group_layouts: &[Some(view_layout), Some(&material_layout)],
        immediate_size: 0,
    });
    let surface_input = wgpu::VertexBufferLayout {
        array_stride: size_of::<surface::SurfaceVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &surface::SurfaceVertex::ATTRIBUTES,
    };
    let pipeline = molecular_pipeline(
        device,
        &layout,
        shader,
        ["vs_surface", "fs_surface"],
        wgpu::PrimitiveTopology::TriangleList,
        surface_input.clone(),
    );
    let wireframe_pipeline = molecular_pipeline(
        device,
        &layout,
        shader,
        ["vs_surface", "fs_surface_wireframe"],
        wgpu::PrimitiveTopology::TriangleList,
        surface_input,
    );
    let dots_pipeline = molecular_pipeline(
        device,
        &layout,
        shader,
        ["vs_surface_dot", "fs_surface_dot"],
        wgpu::PrimitiveTopology::TriangleList,
        wgpu::VertexBufferLayout {
            array_stride: size_of::<surface::SurfaceDotVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &surface::SurfaceDotVertex::ATTRIBUTES,
        },
    );
    let create_pick_pipeline = |fragment| {
        molecular_pipeline_with_targets(
            device,
            &layout,
            shader,
            ["vs_surface", fragment],
            wgpu::PrimitiveTopology::TriangleList,
            wgpu::VertexBufferLayout {
                array_stride: size_of::<surface::SurfaceVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &surface::SurfaceVertex::ATTRIBUTES,
            },
            &PipelineTargets {
                colors: &[Some(target(ID))],
                write_depth: true,
            },
        )
    };
    let pick_pipeline = create_pick_pipeline("fs_surface_pick");
    let wireframe_pick_pipeline = create_pick_pipeline("fs_surface_wireframe_pick");
    let dots_pick_pipeline = molecular_pipeline_with_targets(
        device,
        &layout,
        shader,
        ["vs_surface_dot", "fs_surface_dot_pick"],
        wgpu::PrimitiveTopology::TriangleList,
        wgpu::VertexBufferLayout {
            array_stride: size_of::<surface::SurfaceDotVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &surface::SurfaceDotVertex::ATTRIBUTES,
        },
        &PipelineTargets {
            colors: &[Some(target(ID))],
            write_depth: true,
        },
    );
    (
        pipeline,
        wireframe_pipeline,
        dots_pipeline,
        pick_pipeline,
        dots_pick_pipeline,
        material_layout,
        wireframe_pick_pipeline,
    )
}

fn target(format: wgpu::TextureFormat) -> wgpu::ColorTargetState {
    wgpu::ColorTargetState {
        format,
        blend: None,
        write_mask: wgpu::ColorWrites::ALL,
    }
}

struct PipelineTargets<'a> {
    colors: &'a [Option<wgpu::ColorTargetState>],
    write_depth: bool,
}

fn create_transparency_pipelines(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    view_layout: &wgpu::BindGroupLayout,
    material_layout: &wgpu::BindGroupLayout,
    molecular_layout: &wgpu::PipelineLayout,
) -> TransparencyPipelines {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("AXMol surface transparency layout"),
        bind_group_layouts: &[Some(view_layout), Some(material_layout)],
        immediate_size: 0,
    });
    let (solid, wireframe, dots) = create_surface_oit_draw_pipelines(device, shader, &layout);
    let (composite_layout, composite) = create_surface_oit_composite_pipeline(device, shader);
    let molecular_oit =
        create_molecular_transparency_pipelines(device, shader, molecular_layout, false);
    let molecular_pick =
        create_molecular_transparency_pipelines(device, shader, molecular_layout, true);
    TransparencyPipelines {
        solid,
        wireframe,
        dots,
        molecular_oit,
        molecular_pick,
        composite_layout,
        composite,
    }
}

fn create_molecular_transparency_pipelines(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    picking: bool,
) -> [wgpu::RenderPipeline; 2] {
    let pick_targets = [Some(target(ID))];
    let oit_targets = oit_color_targets();
    let targets = PipelineTargets {
        colors: if picking { &pick_targets } else { &oit_targets },
        write_depth: picking,
    };
    let make = |vertex, fragment, topology, array_stride, attributes| {
        molecular_pipeline_with_targets(
            device,
            layout,
            shader,
            [vertex, fragment],
            topology,
            wgpu::VertexBufferLayout {
                array_stride,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes,
            },
            &targets,
        )
    };
    [
        make(
            "vs_main",
            if picking {
                "fs_primitive_pick"
            } else {
                "fs_primitive_oit"
            },
            wgpu::PrimitiveTopology::TriangleStrip,
            size_of::<Instance>() as u64,
            &Instance::ATTRIBUTES,
        ),
        make(
            "vs_sweep",
            if picking {
                "fs_sweep_pick"
            } else {
                "fs_sweep_oit"
            },
            wgpu::PrimitiveTopology::TriangleList,
            size_of::<SweepInstance>() as u64,
            &SweepInstance::ATTRIBUTES,
        ),
    ]
}

fn oit_color_targets() -> [Option<wgpu::ColorTargetState>; 2] {
    let additive = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    };
    let reveal_color = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::OneMinusSrc,
        operation: wgpu::BlendOperation::Add,
    };
    let reveal_alpha = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    };
    [
        Some(wgpu::ColorTargetState {
            format: OIT,
            blend: Some(wgpu::BlendState {
                color: additive,
                alpha: additive,
            }),
            write_mask: wgpu::ColorWrites::ALL,
        }),
        Some(wgpu::ColorTargetState {
            format: OIT,
            blend: Some(wgpu::BlendState {
                color: reveal_color,
                alpha: reveal_alpha,
            }),
            write_mask: wgpu::ColorWrites::ALL,
        }),
    ]
}

fn create_surface_oit_draw_pipelines(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
) -> (
    wgpu::RenderPipeline,
    wgpu::RenderPipeline,
    wgpu::RenderPipeline,
) {
    let targets = oit_color_targets();
    let mesh_input = wgpu::VertexBufferLayout {
        array_stride: size_of::<surface::SurfaceVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &surface::SurfaceVertex::ATTRIBUTES,
    };
    let solid = molecular_pipeline_with_targets(
        device,
        layout,
        shader,
        ["vs_surface", "fs_surface_oit"],
        wgpu::PrimitiveTopology::TriangleList,
        mesh_input.clone(),
        &PipelineTargets {
            colors: &targets,
            write_depth: false,
        },
    );
    let wireframe = molecular_pipeline_with_targets(
        device,
        layout,
        shader,
        ["vs_surface", "fs_surface_wireframe_oit"],
        wgpu::PrimitiveTopology::TriangleList,
        mesh_input,
        &PipelineTargets {
            colors: &targets,
            write_depth: false,
        },
    );
    let dots = molecular_pipeline_with_targets(
        device,
        layout,
        shader,
        ["vs_surface_dot", "fs_surface_dot_oit"],
        wgpu::PrimitiveTopology::TriangleList,
        wgpu::VertexBufferLayout {
            array_stride: size_of::<surface::SurfaceDotVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &surface::SurfaceDotVertex::ATTRIBUTES,
        },
        &PipelineTargets {
            colors: &targets,
            write_depth: false,
        },
    );
    (solid, wireframe, dots)
}

fn create_surface_oit_composite_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
) -> (wgpu::BindGroupLayout, wgpu::RenderPipeline) {
    let composite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("AXMol WBOIT composite textures"),
        entries: &[1, 2, 3].map(|binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }),
    });
    let composite_pipeline_layout =
        device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("AXMol WBOIT composite layout"),
            bind_group_layouts: &[Some(&composite_layout)],
            immediate_size: 0,
        });
    let composite = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("AXMol WBOIT composite"),
        layout: Some(&composite_pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_composite"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_composite"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(target(COLOR))],
        }),
        multiview_mask: None,
        cache: None,
    });
    (composite_layout, composite)
}

fn molecular_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    [vertex, fragment]: [&str; 2],
    topology: wgpu::PrimitiveTopology,
    input: wgpu::VertexBufferLayout<'_>,
) -> wgpu::RenderPipeline {
    let targets = [Some(target(COLOR)), Some(target(ID))];
    molecular_pipeline_with_targets(
        device,
        layout,
        shader,
        [vertex, fragment],
        topology,
        input,
        &PipelineTargets {
            colors: &targets,
            write_depth: true,
        },
    )
}

fn molecular_pipeline_with_targets(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    [vertex, fragment]: [&str; 2],
    topology: wgpu::PrimitiveTopology,
    input: wgpu::VertexBufferLayout<'_>,
    targets: &PipelineTargets<'_>,
) -> wgpu::RenderPipeline {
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
            depth_write_enabled: Some(targets.write_depth),
            depth_compare: Some(wgpu::CompareFunction::Greater),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fragment),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: targets.colors,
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
    colors: [[f32; 4]; 2],
    ids: [u32; 4],
}

impl SweepInstance {
    const ATTRIBUTES: [wgpu::VertexAttribute; 9] = wgpu::vertex_attr_array![
        0 => Float32x4, 1 => Float32x4, 2 => Float32x4,
        3 => Float32x4, 4 => Float32x4, 5 => Float32x4,
        6 => Float32x4, 7 => Float32x4, 8 => Uint32x4
    ];

    fn vertices(hollow: bool, detailed: bool) -> Range<u32> {
        // Hollow sections have two side walls and two optional cap fans.
        // Keep the starts in sync with vs_sweep and hollow_sweep in viewport.wgsl.
        match (hollow, detailed) {
            (false, false) => 0..96,
            (false, true) => 96..288,
            (true, false) => 288..432,
            (true, true) => 432..720,
        }
    }

    fn new(sweep: &Sweep) -> Self {
        let [a, b] = sweep.rings.map(|ring| {
            [
                vec4(ring.center, ring.radii[0]),
                vec4(ring.right, ring.radii[1]),
                vec4(ring.up, ring.rectangularity),
            ]
        });
        Self {
            a,
            b,
            colors: sweep.colors.map(|color| vec4(color, sweep.opacity)),
            ids: [
                sweep.id,
                sweep.caps | (u32::from(sweep.fine_profile) << 2),
                sweep.rings[0].helix_profile.to_bits(),
                sweep.rings[1].helix_profile.to_bits(),
            ],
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
