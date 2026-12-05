//! Instanced molecular primitives on the desktop's shared wgpu device.

use bytemuck::{Pod, Zeroable};
use eframe::wgpu::{self, util::DeviceExt as _};

use crate::{
    raster,
    render_data::{Primitive, Sweep},
    scene::{Camera, Style},
    surface::{PreparedSurface, PreparedSurfaceDots, SurfaceDrawMode, SurfaceError},
};

mod outline;
mod surface;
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
            Primitive::Line(line) => {
                instance.start = vec4(line.ends[0], line.width);
                instance.end = vec4(line.ends[1], line.offset_px);
                instance.color_a = vec4(line.color, 0.0);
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
    lighting: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SurfaceMaterial {
    color: [f32; 4],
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
            lighting: [
                style.specular,
                style.reflect,
                style.shininess,
                style.surface_opacity,
            ],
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
        let depth = texture("AXMol viewport depth", DEPTH, wgpu::TextureUsages::empty());
        Ok(Self {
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

pub const VOLUME_PICK_SLOT: usize = u32::MAX as usize - 1;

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
    surface_transparency: Option<SurfaceTransparencyPipelines>,
    transparency_issue: Option<String>,
    surface_material_layout: wgpu::BindGroupLayout,
    surface_material_buffer: Option<wgpu::Buffer>,
    surface_material_group: Option<wgpu::BindGroup>,
    surface: surface::SurfaceRenderer,
    volume: Option<surface::SurfaceRenderer>,
    sweeps: Option<wgpu::Buffer>,
    sweep_count: u32,
    uniforms: wgpu::Buffer,
    view_group: wgpu::BindGroup,
    scene: Option<wgpu::Buffer>,
    instance_count: u32,
    overlay: wgpu::Buffer,
    overlay_visible: bool,
}

struct SurfaceTransparencyPipelines {
    solid: wgpu::RenderPipeline,
    wireframe: wgpu::RenderPipeline,
    dots: wgpu::RenderPipeline,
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
        let (
            surface_pipeline,
            surface_wireframe_pipeline,
            surface_dots_pipeline,
            surface_pick_pipeline,
            surface_dots_pick_pipeline,
            surface_material_layout,
            surface_wireframe_pick_pipeline,
        ) = create_surface_pipelines(device, &shader, &view_layout);
        let transparency_features = adapter.get_texture_format_features(OIT);
        let transparency_supported = transparency_features.allowed_usages.contains(
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        ) && transparency_features
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::BLENDABLE)
            && device.limits().max_color_attachments >= 2
            && device.limits().max_color_attachment_bytes_per_sample >= 16;
        let surface_transparency = transparency_supported.then(|| {
            create_surface_transparency_pipelines(
                device,
                &shader,
                &view_layout,
                &surface_material_layout,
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
            outline,
            pipeline,
            triangles,
            surface_pipeline,
            surface_wireframe_pipeline,
            surface_dots_pipeline,
            surface_pick_pipeline,
            surface_wireframe_pick_pipeline,
            surface_dots_pick_pipeline,
            surface_transparency,
            transparency_issue: None,
            surface_material_layout,
            surface_material_buffer: None,
            surface_material_group: None,
            surface: surface::SurfaceRenderer::new(device),
            volume: None,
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

    pub fn upload_surface(
        &mut self,
        device: &wgpu::Device,
        prepared: &PreparedSurface,
    ) -> Result<(), SurfaceError> {
        self.surface.prepare(device, prepared)
    }

    pub fn clear_surface(&mut self) {
        self.surface.clear();
        self.surface_material_group = None;
        self.surface_material_buffer = None;
    }

    pub fn surface_spacing(&self) -> Option<f32> {
        self.surface.spacing()
    }

    pub fn upload_surface_dots(
        &mut self,
        device: &wgpu::Device,
        prepared: Option<&PreparedSurfaceDots>,
    ) -> Result<(), String> {
        self.surface.upload_dots(device, prepared)
    }

    pub fn upload_volume(
        &mut self,
        device: &wgpu::Device,
        volume: Option<(&axmol_io::DxGrid, f32)>,
    ) -> Result<(), String> {
        if let Some((grid, level)) = volume {
            self.volume
                .get_or_insert_with(|| surface::SurfaceRenderer::new(device))
                .prepare_volume(device, grid, level)?;
        } else {
            self.volume = None;
        }
        Ok(())
    }

    pub fn supports_surface_transparency(&self) -> bool {
        self.surface_transparency.is_some()
    }

    pub fn upload_surface_materials(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        colors: &[[f32; 4]],
    ) -> Result<(), String> {
        if colors.is_empty()
            || (self.surface.draw_buffers().is_none()
                && self.surface.dot_buffer().is_none()
                && self.volume.is_none())
        {
            return Ok(());
        }
        let materials: Vec<_> = colors
            .iter()
            .copied()
            .map(|color| SurfaceMaterial { color })
            .collect();
        let bytes = bytemuck::cast_slice(&materials);
        let size = u64::try_from(bytes.len()).map_err(|error| error.to_string())?;
        if size > device.limits().max_storage_buffer_binding_size
            || size > device.limits().max_buffer_size
        {
            return Err(format!("surface materials need {size} GPU bytes"));
        }
        let replace = self
            .surface_material_buffer
            .as_ref()
            .is_none_or(|buffer| buffer.size() < size);
        if replace {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("AXMol surface atom materials"),
                size: size.max(size_of::<SurfaceMaterial>() as u64),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("AXMol surface atom materials"),
                layout: &self.surface_material_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            });
            self.surface_material_buffer = Some(buffer);
            self.surface_material_group = Some(group);
        }
        queue.write_buffer(
            self.surface_material_buffer
                .as_ref()
                .expect("surface material buffer allocated"),
            0,
            bytes,
        );
        Ok(())
    }

    pub fn poll_surface(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Option<Result<SurfaceProgress, SurfaceError>> {
        self.surface.poll_status(device, queue)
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

    pub fn surface_status_pending(&self) -> bool {
        self.surface.status_pending()
            || self
                .volume
                .as_ref()
                .is_some_and(surface::SurfaceRenderer::status_pending)
    }

    pub fn upload_selection(&mut self, device: &wgpu::Device, slots: &[u32]) -> Result<(), String> {
        self.outline.upload(device, slots)
    }

    pub fn clear_scene(&mut self) {
        self.outline.clear();
        self.scene = None;
        self.sweeps = None;
        self.instance_count = 0;
        self.sweep_count = 0;
        self.overlay_visible = false;
        self.surface.clear();
        self.volume = None;
        self.surface_material_group = None;
        self.surface_material_buffer = None;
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
        self.outline.prepare(queue, style.selection_color);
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
        self.surface.encode_compute(encoder);
        if let Some(volume) = &mut self.volume {
            volume.encode_compute(encoder);
        }
        let use_transparency = self.prepare_surface_transparency(device, targets, style);
        self.encode_opaque(encoder, targets, style, timestamps, !use_transparency);
        if use_transparency {
            self.encode_weighted_transparency(device, encoder, targets, style);
        }
        self.outline.encode(device, encoder, targets);
    }

    fn prepare_surface_transparency(
        &mut self,
        device: &wgpu::Device,
        targets: &mut Targets,
        style: &Style,
    ) -> bool {
        let has_geometry = match style.surface_draw_mode {
            SurfaceDrawMode::Solid | SurfaceDrawMode::Wireframe => {
                self.surface.draw_buffers().is_some()
            }
            SurfaceDrawMode::Dots => self.surface.dot_buffer().is_some(),
        };
        if style.surface_opacity >= 1.0 || !has_geometry || self.surface_material_group.is_none() {
            self.transparency_issue = None;
            return false;
        }
        if self.surface_transparency.is_none() {
            self.transparency_issue.get_or_insert_with(|| {
                "surface transparency requires blendable floating-point attachments; drawing the surface opaque".into()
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
        style: &Style,
        timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
        draw_surface: bool,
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
                    store: if draw_surface {
                        wgpu::StoreOp::Discard
                    } else {
                        wgpu::StoreOp::Store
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
            pass.draw(0..4, 0..self.instance_count);
        }
        if let Some(sweeps) = &self.sweeps {
            pass.set_pipeline(&self.triangles);
            pass.set_vertex_buffer(0, sweeps.slice(..));
            pass.draw(0..SweepInstance::VERTICES, 0..self.sweep_count);
        }
        if let Some(materials) = self.surface_material_group.as_ref()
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
        if let Some(materials) = self.surface_material_group.as_ref()
            && draw_surface
        {
            pass.set_bind_group(1, materials, &[]);
            if let Some((vertices, control)) = self.surface.draw_buffers() {
                let pipeline = match style.surface_draw_mode {
                    SurfaceDrawMode::Solid => Some(&self.surface_pipeline),
                    SurfaceDrawMode::Wireframe => Some(&self.surface_wireframe_pipeline),
                    SurfaceDrawMode::Dots => None,
                };
                if let Some(pipeline) = pipeline {
                    pass.set_pipeline(pipeline);
                    pass.set_vertex_buffer(0, vertices.slice(..));
                    pass.draw_indirect(control, 0);
                }
            }
            if style.surface_draw_mode == SurfaceDrawMode::Dots
                && let Some((dots, count)) = self.surface.dot_buffer()
            {
                pass.set_pipeline(&self.surface_dots_pipeline);
                pass.set_vertex_buffer(0, dots.slice(..));
                pass.draw(0..6, 0..count);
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
        style: &Style,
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
        self.encode_transparency_accumulation(encoder, targets, style);
        self.encode_transparency_composite(device, encoder, targets);
        self.encode_transparency_picking(encoder, targets, style);
    }

    fn encode_transparency_accumulation(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        targets: &Targets,
        style: &Style,
    ) {
        let pipelines = self
            .surface_transparency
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
                label: Some("AXMol weighted blended surface transparency"),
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
            if let Some(materials) = self.surface_material_group.as_ref() {
                pass.set_bind_group(1, materials, &[]);
                match style.surface_draw_mode {
                    SurfaceDrawMode::Solid => {
                        if let Some((vertices, control)) = self.surface.draw_buffers() {
                            pass.set_pipeline(&pipelines.solid);
                            pass.set_vertex_buffer(0, vertices.slice(..));
                            pass.draw_indirect(control, 0);
                        }
                    }
                    SurfaceDrawMode::Wireframe => {
                        if let Some((vertices, control)) = self.surface.draw_buffers() {
                            pass.set_pipeline(&pipelines.wireframe);
                            pass.set_vertex_buffer(0, vertices.slice(..));
                            pass.draw_indirect(control, 0);
                        }
                    }
                    SurfaceDrawMode::Dots => {
                        if let Some((dots, count)) = self.surface.dot_buffer() {
                            pass.set_pipeline(&pipelines.dots);
                            pass.set_vertex_buffer(0, dots.slice(..));
                            pass.draw(0..6, 0..count);
                        }
                    }
                }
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
            .surface_transparency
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

    fn encode_transparency_picking(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        targets: &Targets,
        style: &Style,
    ) {
        if let Some(materials) = self.surface_material_group.as_ref() {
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
                label: Some("AXMol transparent surface picking"),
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
            pass.set_bind_group(1, materials, &[]);
            match style.surface_draw_mode {
                SurfaceDrawMode::Solid | SurfaceDrawMode::Wireframe => {
                    if let Some((vertices, control)) = self.surface.draw_buffers() {
                        let pipeline = if style.surface_draw_mode == SurfaceDrawMode::Wireframe {
                            &self.surface_wireframe_pick_pipeline
                        } else {
                            &self.surface_pick_pipeline
                        };
                        pass.set_pipeline(pipeline);
                        pass.set_vertex_buffer(0, vertices.slice(..));
                        pass.draw_indirect(control, 0);
                    }
                }
                SurfaceDrawMode::Dots => {
                    if let Some((dots, count)) = self.surface.dot_buffer() {
                        pass.set_pipeline(&self.surface_dots_pick_pipeline);
                        pass.set_vertex_buffer(0, dots.slice(..));
                        pass.draw(0..6, 0..count);
                    }
                }
            }
        }
    }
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
    let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("AXMol surface material layout"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: wgpu::BufferSize::new(size_of::<SurfaceMaterial>() as u64),
            },
            count: None,
        }],
    });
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

fn create_surface_transparency_pipelines(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    view_layout: &wgpu::BindGroupLayout,
    material_layout: &wgpu::BindGroupLayout,
) -> SurfaceTransparencyPipelines {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("AXMol surface transparency layout"),
        bind_group_layouts: &[Some(view_layout), Some(material_layout)],
        immediate_size: 0,
    });
    let (solid, wireframe, dots) = create_surface_oit_draw_pipelines(device, shader, &layout);
    let (composite_layout, composite) = create_surface_oit_composite_pipeline(device, shader);
    SurfaceTransparencyPipelines {
        solid,
        wireframe,
        dots,
        composite_layout,
        composite,
    }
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
    let targets = [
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
    ];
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
