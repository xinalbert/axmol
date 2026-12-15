//! GPU field sampling and bounded tetrahedral isosurface extraction.

use std::{mem::size_of, sync::mpsc};

use axmol_io::DxGrid;
use bytemuck::{Pod, Zeroable};
use wgpu::{self, util::DeviceExt as _};

use crate::surface::{
    BIN_CELLS, PreparedSurface, PreparedSurfaceDots, SurfaceChanges, SurfaceError, SurfaceGrid,
};

const WORKGROUP_SIZE: u32 = 64;
const GROUPS_PER_BIN: u32 = BIN_CELLS.pow(3) / WORKGROUP_SIZE;
const MESH_BRICK_CELLS: u32 = 8;
const BRICK_DISPATCH_ARGS: [u32; 3] = [0, MESH_BRICK_CELLS, 1];
const MAX_GPU_BYTES: u64 = 128 * 1024 * 1024;
const INITIAL_OUTPUT_VERTICES: u64 = 1_000_000;
const STATUS_BYTES: u64 = 8;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct SurfaceVertex {
    position: [f32; 3],
    normal: [i16; 4],
    owner: u32,
    color_owner: u32,
    color_neighbor: u32,
    cell: u32,
}

impl SurfaceVertex {
    pub const ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm16x4, 2 => Uint32, 3 => Uint32, 4 => Uint32];
}

// Keep the vertex count allowed by the surface memory budget.
const _: () = assert!(size_of::<SurfaceVertex>() == 36);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct SurfaceDotVertex {
    center: [f32; 4],
    owner: u32,
    padding: [u32; 3],
}

impl SurfaceDotVertex {
    pub const ATTRIBUTES: [wgpu::VertexAttribute; 2] =
        wgpu::vertex_attr_array![0 => Float32x4, 1 => Uint32];
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GpuParams {
    origin_spacing: [f32; 4],
    cells: [u32; 4],
    bins: [u32; 4],
    ses: [f32; 4],
    gaussian: [f32; 4],
    volume_spacing: [f32; 4],
    incremental: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GpuAtom {
    center_radius: [f32; 4],
    owner_and_padding: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MeshControlInit {
    words: [u32; 8],
}

impl MeshControlInit {
    const EMPTY: Self = Self {
        words: [0, 1, 0, 0, 0, 0, 0, 0],
    };
}

struct MeshInputs {
    params: wgpu::Buffer,
    atoms: wgpu::Buffer,
    bin_offsets: wgpu::Buffer,
    bin_atoms: wgpu::Buffer,
}

struct GpuSurface {
    inputs: MeshInputs,
    field: wgpu::Buffer,
    vertices: wgpu::Buffer,
    control: wgpu::Buffer,
    status_readback: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    ses_group: Option<wgpu::BindGroup>,
    max_vertices: u32,
    mesh_workgroups: u32,
    pending_compute: bool,
    field_prepared: bool,
    volume: bool,
    spacing: f32,
    allocation_bytes: u64,
    previous_field: Option<wgpu::Buffer>,
    field_workgroups: u32,
    vertex_count: u32,
    previous_mesh: Option<PreviousMesh>,
    mesh_bricks: Option<MeshBricks>,
}

#[derive(Clone)]
struct MeshBrickPipelines {
    classify: wgpu::ComputePipeline,
    extract: wgpu::ComputePipeline,
}

struct MeshBricks {
    dispatch: wgpu::Buffer,
    classify: wgpu::BindGroup,
    extract: wgpu::BindGroup,
    count: u32,
}

impl MeshBricks {
    fn bytes(count: u32) -> u64 {
        u64::from(count) * size_of::<u32>() as u64 + size_of_val(&BRICK_DISPATCH_ARGS) as u64
    }

    fn new(device: &wgpu::Device, pipelines: &MeshBrickPipelines, count: u32) -> Self {
        let active = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("AXMol active SES mesh bricks"),
            size: u64::from(count) * size_of::<u32>() as u64,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let dispatch = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("AXMol SES mesh dispatch arguments"),
            contents: bytemuck::bytes_of(&BRICK_DISPATCH_ARGS),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::INDIRECT,
        });
        let classify = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("AXMol SES mesh brick classification"),
            layout: &pipelines.classify.get_bind_group_layout(1),
            entries: &[buffer_entry(0, &active), buffer_entry(1, &dispatch)],
        });
        let extract = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("AXMol SES mesh brick extraction"),
            layout: &pipelines.extract.get_bind_group_layout(1),
            entries: &[buffer_entry(0, &active)],
        });
        Self {
            dispatch,
            classify,
            extract,
            count,
        }
    }
}

struct PreviousMesh {
    vertices: wgpu::Buffer,
    copies: u32,
    bindings: wgpu::BindGroup,
}

#[derive(Debug)]
pub enum SurfaceProgress {
    Ready(f32),
    Resized,
}

pub struct SurfaceRenderer {
    field_pipeline: wgpu::ComputePipeline,
    surface_pipeline: wgpu::ComputePipeline,
    reuse_pipeline: wgpu::ComputePipeline,
    finalize_pipeline: wgpu::ComputePipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    ses_pipeline: wgpu::ComputePipeline,
    mesh_brick_pipelines: Option<MeshBrickPipelines>,
    surface: Option<GpuSurface>,
    dots: Option<wgpu::Buffer>,
    dot_count: u32,
    pending_status: Option<mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>>,
}

impl SurfaceRenderer {
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("surface_compute.wgsl"));
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("AXMol surface compute inputs"),
            entries: &[
                uniform_entry(0),
                storage_entry(1, true),
                storage_entry(2, true),
                storage_entry(3, true),
                storage_entry(4, false),
                storage_entry(5, false),
                storage_entry(6, false),
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("AXMol surface compute layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let pipeline = |entry_point| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry_point),
                layout: Some(&layout),
                module: &shader,
                entry_point: Some(entry_point),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            })
        };
        let field_pipeline = pipeline("main_field");
        let surface_pipeline = pipeline("main_surface");
        let finalize_pipeline = pipeline("main_finalize");
        let reuse_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("AXMol reuse unchanged surface triangles"),
            layout: None,
            module: &shader,
            entry_point: Some("main_reuse"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let ses_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("AXMol SES distance field"),
            layout: None,
            module: &shader,
            entry_point: Some("main_ses"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        // The common layout has six storage bindings. Classification adds two.
        let mesh_brick_pipelines = (device.limits().max_storage_buffers_per_shader_stage >= 8)
            .then(|| {
                let create = |entry_point, entries: &[wgpu::BindGroupLayoutEntry]| {
                    let bricks =
                        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                            label: Some(entry_point),
                            entries,
                        });
                    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some(entry_point),
                        bind_group_layouts: &[Some(&bind_group_layout), Some(&bricks)],
                        immediate_size: 0,
                    });
                    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                        label: Some(entry_point),
                        layout: Some(&layout),
                        module: &shader,
                        entry_point: Some(entry_point),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        cache: None,
                    })
                };
                MeshBrickPipelines {
                    classify: create(
                        "classify_bricks",
                        &[storage_entry(0, false), storage_entry(1, false)],
                    ),
                    extract: create("surface_bricks", &[storage_entry(0, false)]),
                }
            });
        Self {
            field_pipeline,
            surface_pipeline,
            reuse_pipeline,
            finalize_pipeline,
            bind_group_layout,
            ses_pipeline,
            mesh_brick_pipelines,
            surface: None,
            dots: None,
            dot_count: 0,
            pending_status: None,
        }
    }

    #[must_use]
    pub fn fresh(&self) -> Self {
        Self {
            field_pipeline: self.field_pipeline.clone(),
            surface_pipeline: self.surface_pipeline.clone(),
            reuse_pipeline: self.reuse_pipeline.clone(),
            finalize_pipeline: self.finalize_pipeline.clone(),
            bind_group_layout: self.bind_group_layout.clone(),
            ses_pipeline: self.ses_pipeline.clone(),
            mesh_brick_pipelines: self.mesh_brick_pipelines.clone(),
            surface: None,
            dots: None,
            dot_count: 0,
            pending_status: None,
        }
    }

    pub fn upload_dots(
        &mut self,
        device: &wgpu::Device,
        prepared: Option<&PreparedSurfaceDots>,
    ) -> Result<(), String> {
        let Some(prepared) = prepared else {
            self.clear_dots();
            return Ok(());
        };
        if prepared.dots.is_empty() {
            self.clear_dots();
            return Ok(());
        }
        let vertices: Vec<_> = prepared
            .dots
            .iter()
            .map(|dot| SurfaceDotVertex {
                center: [dot.center[0], dot.center[1], dot.center[2], 1.0],
                owner: dot.atom_slot,
                padding: [0; 3],
            })
            .collect();
        let bytes = bytemuck::cast_slice(&vertices);
        let size = u64::try_from(bytes.len()).map_err(|error| error.to_string())?;
        let current_dot_bytes = self.dots.as_ref().map_or(0, wgpu::Buffer::size);
        let allocated_bytes = self
            .surface
            .as_ref()
            .map_or(0, |surface| surface.allocation_bytes);
        let non_dot_surface_bytes = allocated_bytes
            .checked_sub(current_dot_bytes)
            .ok_or_else(|| "surface dot allocation accounting underflow".to_owned())?;
        let Some(total_bytes) = non_dot_surface_bytes.checked_add(size) else {
            return Err(format!(
                "surface dot buffer needs {size} bytes in addition to {non_dot_surface_bytes} surface bytes; the GPU surface budget is {MAX_GPU_BYTES} bytes"
            ));
        };
        if total_bytes > MAX_GPU_BYTES || size > device.limits().max_buffer_size {
            return Err(format!(
                "surface dot buffer needs {size} bytes in addition to {non_dot_surface_bytes} surface bytes; the GPU surface budget is {MAX_GPU_BYTES} bytes"
            ));
        }
        let count = u32::try_from(vertices.len()).map_err(|error| error.to_string())?;
        self.dots = Some(
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("AXMol visible surface sample points"),
                contents: bytes,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::STORAGE,
            }),
        );
        self.dot_count = count;
        if let Some(surface) = self.surface.as_mut() {
            surface.allocation_bytes = total_bytes;
        }
        Ok(())
    }

    fn clear_dots(&mut self) {
        if let Some(buffer) = self.dots.take()
            && let Some(surface) = self.surface.as_mut()
        {
            surface.allocation_bytes = surface.allocation_bytes.saturating_sub(buffer.size());
        }
        self.dot_count = 0;
    }

    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        prepared: &PreparedSurface,
    ) -> Result<(), SurfaceError> {
        self.prepare_grid(device, FieldInput::Atoms(prepared), None)
    }

    #[cfg(feature = "desktop")]
    pub fn prepare_update(
        &mut self,
        device: &wgpu::Device,
        prepared: &PreparedSurface,
        previous: Option<(&Self, &PreparedSurface)>,
    ) -> Result<(), SurfaceError> {
        let reuse = previous.and_then(|(renderer, old)| {
            let surface = renderer.surface.as_ref()?;
            let changes = prepared.changes(old)?;
            let groups = u64::try_from(changes.field_bins.len()).ok()? * u64::from(GROUPS_PER_BIN);
            let full_groups = u64::try_from(prepared.point_count())
                .ok()?
                .div_ceil(u64::from(WORKGROUP_SIZE));
            (groups < full_groups
                && groups <= u64::from(device.limits().max_compute_workgroups_per_dimension))
            .then_some((surface, changes))
        });
        if let Some(reuse) = reuse {
            let result = self.prepare_grid(device, FieldInput::Atoms(prepared), Some(reuse));
            if !matches!(result, Err(SurfaceError::Budget(_))) {
                return result;
            }
        }
        self.prepare(device, prepared)
    }

    pub fn prepare_volume(
        &mut self,
        device: &wgpu::Device,
        grid: &DxGrid,
        level: f32,
    ) -> Result<(), String> {
        self.prepare_grid(device, FieldInput::Volume(grid, level), None)
            .map_err(|error| error.to_string())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "validate the complete grid and adapter budget before allocating or replacing surface buffers"
    )]
    fn prepare_grid(
        &mut self,
        device: &wgpu::Device,
        input: FieldInput<'_>,
        reuse: Option<(&GpuSurface, SurfaceChanges)>,
    ) -> Result<(), SurfaceError> {
        let grid = input.grid();
        let (point_count, cell_count) = match input {
            FieldInput::Atoms(input) => (input.point_count(), input.cell_count()),
            FieldInput::Volume(input, _) => (
                input.values().len(),
                grid.cells.into_iter().map(|cells| cells as usize).product(),
            ),
        };
        let point_count = u64::try_from(point_count).map_err(|error| error.to_string())?;
        let cell_count = u64::try_from(cell_count).map_err(|error| error.to_string())?;
        let prepared = match input {
            FieldInput::Atoms(atoms) => Some(atoms),
            FieldInput::Volume(..) => None,
        };
        let atoms = prepared.map_or(&[][..], |input| input.atoms.as_slice());
        let offsets = prepared.map_or(&[][..], |input| input.bin_offsets.as_slice());
        let dirty_count = reuse
            .as_ref()
            .map_or(0, |(_, changes)| changes.field_bins.len());
        let mesh_mask = reuse
            .as_ref()
            .and_then(|(_, changes)| changes.mesh_mask.as_deref());
        let mesh_bins: Vec<u32> = mesh_mask
            .into_iter()
            .flatten()
            .enumerate()
            .filter(|&(_, &dirty)| dirty != 0)
            .map(|(index, _)| u32::try_from(index).expect("bounded surface bin index"))
            .collect();
        let dispatch_limit = u64::from(device.limits().max_compute_workgroups_per_dimension);
        let sparse_mesh_groups = u64::try_from(mesh_bins.len())
            .map_err(|error| error.to_string())?
            * u64::from(GROUPS_PER_BIN);
        let full_mesh_groups = cell_count.div_ceil(u64::from(WORKGROUP_SIZE));
        let mesh_mask = mesh_mask.filter(|_| {
            sparse_mesh_groups < full_mesh_groups && sparse_mesh_groups <= dispatch_limit
        });
        let mesh_source = reuse
            .as_ref()
            .and_then(|(surface, _)| mesh_mask.map(|_| *surface));
        let sparse_offsets = reuse.as_ref().map(|(_, changes)| {
            [
                offsets,
                &changes.field_bins,
                mesh_mask.unwrap_or_default(),
                mesh_mask.map_or(&[][..], |_| mesh_bins.as_slice()),
            ]
            .concat()
        });
        let offsets = sparse_offsets.as_deref().unwrap_or(offsets);
        let candidates = prepared.map_or(&[][..], |input| input.bin_atom_indices.as_slice());
        let ses = prepared.and_then(|input| input.ses.as_ref());
        let atom_bytes = u64::try_from(atoms.len().max(1))
            .map_err(|error| error.to_string())?
            .checked_mul(size_of::<GpuAtom>() as u64)
            .ok_or_else(|| "surface atom buffer size overflow".to_owned())?;
        let field_bytes = point_count
            .checked_mul(8)
            .ok_or_else(|| "surface field buffer size overflow".to_owned())?;
        let offset_bytes = u64::try_from(offsets.len().max(1))
            .map_err(|error| error.to_string())?
            .checked_mul(size_of::<u32>() as u64)
            .ok_or_else(|| "surface bin buffer size overflow".to_owned())?;
        let candidate_bytes = u64::try_from(candidates.len().max(1))
            .map_err(|error| error.to_string())?
            .checked_mul(size_of::<u32>() as u64)
            .ok_or_else(|| "surface candidate buffer size overflow".to_owned())?;
        let dot_bytes = self.dots.as_ref().map_or(0, wgpu::Buffer::size);
        let (ses_grid_bytes, ses_seed_bytes) = ses.map_or((0, 0), |ses| {
            (
                size_of_val(ses.grid.as_slice()) as u64,
                size_of_val(ses.positions.as_slice()) as u64,
            )
        });
        let input_bytes = atom_bytes
            .checked_add(field_bytes)
            .and_then(|size| size.checked_add(offset_bytes))
            .and_then(|size| size.checked_add(candidate_bytes))
            .and_then(|size| size.checked_add(dot_bytes))
            .and_then(|size| size.checked_add(ses_grid_bytes))
            .and_then(|size| size.checked_add(ses_seed_bytes))
            .and_then(|size| size.checked_add(size_of::<GpuParams>() as u64))
            .and_then(|size| size.checked_add(size_of::<MeshControlInit>() as u64))
            .and_then(|size| size.checked_add(STATUS_BYTES))
            .ok_or_else(|| "surface GPU memory estimate overflow".to_owned())?;
        if input_bytes >= MAX_GPU_BYTES {
            return Err(SurfaceError::Budget(format!(
                "surface inputs require {input_bytes} GPU bytes; the surface budget is {MAX_GPU_BYTES} bytes"
            )));
        }

        let limits = device.limits();
        let storage_limit = limits
            .max_storage_buffer_binding_size
            .min(limits.max_buffer_size);
        for (name, bytes) in [
            ("atom", atom_bytes),
            ("field", field_bytes),
            ("bin offset", offset_bytes),
            ("bin candidate", candidate_bytes),
            ("SES grid", ses_grid_bytes),
            ("SES boundary seeds", ses_seed_bytes),
        ] {
            if bytes > storage_limit {
                return Err(SurfaceError::Budget(format!(
                    "surface {name} buffer needs {bytes} bytes; adapter limit is {storage_limit}"
                )));
            }
        }

        let mesh_workgroups = mesh_mask.map_or(full_mesh_groups, |_| sparse_mesh_groups);
        let field_workgroups = if reuse.is_some() {
            u64::try_from(dirty_count).map_err(|error| error.to_string())?
                * u64::from(GROUPS_PER_BIN)
        } else {
            point_count.div_ceil(u64::from(WORKGROUP_SIZE))
        };
        if mesh_workgroups > dispatch_limit
            || (prepared.is_some() && field_workgroups > dispatch_limit)
        {
            return Err(SurfaceError::Budget(format!(
                "surface grid exceeds the device's {dispatch_limit}-workgroup dispatch limit"
            )));
        }

        let output_bytes = storage_limit.min(MAX_GPU_BYTES - input_bytes);
        // Each cell has at most six tetrahedra with two triangles each.
        let max_vertices = (output_bytes / size_of::<SurfaceVertex>() as u64).min(cell_count * 36);
        let initial_vertices = max_vertices.min(INITIAL_OUTPUT_VERTICES);
        if initial_vertices < 3 {
            return Err(SurfaceError::Budget(
                "device memory limits leave no capacity for a surface triangle".into(),
            ));
        }
        let capacity_vertices =
            u32::try_from(initial_vertices / 3 * 3).map_err(|error| error.to_string())?;
        // Incremental builds already have their own mesh work list. Leave
        // enough room for the same initial vertex capacity as a dense build.
        let mesh_bricks = if ses.is_some() && reuse.is_none() {
            let count = grid
                .cells
                .map(|cells| cells.div_ceil(MESH_BRICK_CELLS))
                .into_iter()
                .product::<u32>();
            self.mesh_brick_pipelines
                .as_ref()
                .filter(|_| {
                    let brick_bytes = MeshBricks::bytes(count);
                    (1..=dispatch_limit).contains(&u64::from(count))
                        && brick_bytes <= storage_limit
                        && input_bytes
                            + u64::from(capacity_vertices) * size_of::<SurfaceVertex>() as u64
                            + brick_bytes
                            <= MAX_GPU_BYTES
                })
                .map(|pipelines| MeshBricks::new(device, pipelines, count))
        } else {
            None
        };
        let max_vertices = if prepared.is_some() {
            max_vertices
        } else {
            initial_vertices
        };
        let max_vertices =
            u32::try_from(max_vertices / 3 * 3).map_err(|error| error.to_string())?;

        let gpu_atoms: Vec<_> = atoms
            .iter()
            .map(|atom| GpuAtom {
                center_radius: [atom.center[0], atom.center[1], atom.center[2], atom.radius],
                owner_and_padding: [atom.atom_slot, 0, 0, 0],
            })
            .collect();
        let bins = grid.bins;
        let params = GpuParams {
            origin_spacing: [grid.origin[0], grid.origin[1], grid.origin[2], grid.spacing],
            cells: [
                grid.cells[0],
                grid.cells[1],
                grid.cells[2],
                u32::from(atoms.len() <= 65_536),
            ],
            bins: [bins[0], bins[1], bins[2], BIN_CELLS],
            ses: [ses.map_or(0.0, |ses| ses.probe), 0.0, 0.0, 0.0],
            gaussian: prepared
                .and_then(|input| input.gaussian)
                .map_or([0.0; 4], |field| {
                    [field.radius_scale, field.isovalue, 0.0, 0.0]
                }),
            volume_spacing: match input {
                FieldInput::Atoms(_) => [0.0; 4],
                FieldInput::Volume(grid, _) => {
                    let [x, y, z] = grid.spacing();
                    [x, y, z, 1.0]
                }
            },
            incremental: [
                u32::from(reuse.is_some()),
                u32::try_from(dirty_count).map_err(|error| error.to_string())?,
                u32::from(mesh_source.is_some()),
                mesh_source.map_or(0, |source| source.vertex_count / 3),
            ],
        };
        let params = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("AXMol surface grid parameters"),
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let empty_atoms = [GpuAtom::zeroed()];
        let atoms = storage_buffer(
            device,
            "AXMol surface atoms",
            bytemuck::cast_slice(if gpu_atoms.is_empty() {
                &empty_atoms
            } else {
                &gpu_atoms
            }),
        );
        let bin_offsets = storage_buffer(
            device,
            "AXMol surface spatial-bin offsets",
            bytemuck::cast_slice(if offsets.is_empty() { &[0] } else { offsets }),
        );
        let bin_atoms = storage_buffer(
            device,
            "AXMol surface spatial-bin candidates",
            bytemuck::cast_slice(if candidates.is_empty() {
                &[0]
            } else {
                candidates
            }),
        );
        let field = if let FieldInput::Volume(grid, level) = input {
            volume_field_buffer(device, grid, level)
        } else {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("AXMol surface signed-distance field"),
                size: field_bytes,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let vertices = mesh_vertex_buffer(device, capacity_vertices);
        let control = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("AXMol surface indirect draw and status"),
            contents: bytemuck::bytes_of(&MeshControlInit::EMPTY),
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::INDIRECT
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
        });
        let status_readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("AXMol surface status readback"),
            size: STATUS_BYTES,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let ses_group = ses.map(|ses| {
            let grid = storage_buffer(
                device,
                "AXMol SES exterior and seed bins",
                bytemuck::cast_slice(&ses.grid),
            );
            let seeds = storage_buffer(
                device,
                "AXMol SES boundary samples",
                bytemuck::cast_slice(&ses.positions),
            );
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("AXMol SES field inputs"),
                layout: &self.ses_pipeline.get_bind_group_layout(0),
                entries: &[
                    buffer_entry(0, &params),
                    buffer_entry(1, &atoms),
                    buffer_entry(2, &bin_offsets),
                    buffer_entry(3, &bin_atoms),
                    buffer_entry(4, &field),
                    buffer_entry(7, &grid),
                    buffer_entry(8, &seeds),
                ],
            })
        });
        let inputs = MeshInputs {
            params,
            atoms,
            bin_offsets,
            bin_atoms,
        };
        let bind_group =
            inputs.mesh_bind_group(device, &self.bind_group_layout, &field, &control, &vertices);
        let previous_mesh = mesh_source
            .filter(|source| source.vertex_count > 0)
            .map(|source| {
                let layout = self.reuse_pipeline.get_bind_group_layout(0);
                PreviousMesh {
                    vertices: source.vertices.clone(),
                    copies: (source.vertex_count / 3).div_ceil(WORKGROUP_SIZE),
                    bindings: inputs.reuse_bind_group(
                        device,
                        &layout,
                        &control,
                        &vertices,
                        &source.vertices,
                    ),
                }
            });
        let allocation_bytes = input_bytes
            + vertices.size()
            + mesh_bricks
                .as_ref()
                .map_or(0, |bricks| MeshBricks::bytes(bricks.count));
        self.surface = Some(GpuSurface {
            inputs,
            field,
            vertices,
            control,
            status_readback,
            bind_group,
            ses_group,
            max_vertices,
            mesh_workgroups: u32::try_from(mesh_workgroups).map_err(|error| error.to_string())?,
            pending_compute: true,
            field_prepared: prepared.is_none(),
            volume: prepared.is_none(),
            spacing: grid.spacing,
            allocation_bytes,
            previous_field: reuse.map(|(source, _)| source.field.clone()),
            field_workgroups: u32::try_from(field_workgroups).map_err(|error| error.to_string())?,
            vertex_count: 0,
            previous_mesh,
            mesh_bricks,
        });
        self.pending_status = None;
        Ok(())
    }

    pub fn dot_buffer(&self) -> Option<(&wgpu::Buffer, u32)> {
        self.dots.as_ref().map(|buffer| (buffer, self.dot_count))
    }

    #[cfg(feature = "desktop")]
    pub fn has_dots(&self) -> bool {
        self.dots.is_some()
    }

    pub fn status_pending(&self) -> bool {
        self.pending_status.is_some()
            || self
                .surface
                .as_ref()
                .is_some_and(|surface| surface.pending_compute)
    }

    pub fn encode_compute(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let Some(surface) = self.surface.as_mut() else {
            return;
        };
        if !surface.pending_compute {
            return;
        }

        if let Some(previous) = surface.previous_field.take() {
            encoder.copy_buffer_to_buffer(&previous, 0, &surface.field, 0, surface.field.size());
        }
        if !surface.field_prepared && surface.field_workgroups > 0 {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("AXMol surface field sampling"),
                timestamp_writes: None,
            });
            if let Some(group) = &surface.ses_group {
                pass.set_pipeline(&self.ses_pipeline);
                pass.set_bind_group(0, group, &[]);
            } else {
                pass.set_pipeline(&self.field_pipeline);
                pass.set_bind_group(0, &surface.bind_group, &[]);
            }
            pass.dispatch_workgroups(surface.field_workgroups, 1, 1);
        }
        if let Some(previous) = &surface.previous_mesh {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("AXMol copy unchanged surface triangles"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.reuse_pipeline);
            pass.set_bind_group(0, &previous.bindings, &[]);
            pass.dispatch_workgroups(previous.copies, 1, 1);
        }
        if let Some((bricks, pipelines)) = surface
            .mesh_bricks
            .as_ref()
            .zip(self.mesh_brick_pipelines.as_ref())
        {
            // A vertex buffer retry reuses both the field and its classified bricks.
            if !surface.field_prepared {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("AXMol SES mesh brick classification"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&pipelines.classify);
                pass.set_bind_group(0, &surface.bind_group, &[]);
                pass.set_bind_group(1, &bricks.classify, &[]);
                pass.dispatch_workgroups(bricks.count, 1, 1);
            }
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("AXMol SES mesh brick extraction"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipelines.extract);
            pass.set_bind_group(0, &surface.bind_group, &[]);
            pass.set_bind_group(1, &bricks.extract, &[]);
            pass.dispatch_workgroups_indirect(&bricks.dispatch, 0);
        } else if surface.mesh_workgroups > 0 {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("AXMol tetrahedral isosurface extraction"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.surface_pipeline);
            pass.set_bind_group(0, &surface.bind_group, &[]);
            pass.dispatch_workgroups(surface.mesh_workgroups, 1, 1);
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("AXMol surface mesh finalization"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.finalize_pipeline);
            pass.set_bind_group(0, &surface.bind_group, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        encoder.copy_buffer_to_buffer(
            &surface.control,
            16,
            &surface.status_readback,
            0,
            STATUS_BYTES,
        );
        let (sender, ready) = mpsc::channel();
        encoder.map_buffer_on_submit(
            &surface.status_readback,
            wgpu::MapMode::Read,
            ..,
            move |result| {
                let _ = sender.send(result);
            },
        );
        self.pending_status = Some(ready);
        surface.field_prepared = true;
        surface.pending_compute = false;
    }

    pub fn draw_buffers(&self) -> Option<(&wgpu::Buffer, &wgpu::Buffer)> {
        let surface = self.surface.as_ref()?;
        Some((&surface.vertices, &surface.control))
    }

    pub fn spacing(&self) -> Option<f32> {
        self.surface.as_ref().map(|surface| surface.spacing)
    }

    pub fn poll_status(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Option<Result<SurfaceProgress, SurfaceError>> {
        let pending = self.pending_status.as_ref()?;
        if let Err(error) = device.poll(wgpu::PollType::Poll) {
            self.pending_status = None;
            return Some(Err(format!("surface status polling failed: {error}").into()));
        }
        let status = pending.try_recv();
        if matches!(status, Err(mpsc::TryRecvError::Empty)) {
            return None;
        }
        self.pending_status = None;
        match status {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                return Some(Err(
                    format!("surface status readback failed: {error}").into()
                ));
            }
            Err(error) => {
                return Some(Err(
                    format!("surface status readback failed: {error}").into()
                ));
            }
        }

        let surface = self.surface.as_mut()?;
        let counts = surface
            .status_readback
            .get_mapped_range(..)
            .map(|bytes| bytemuck::pod_read_unaligned::<[u32; 2]>(&bytes));
        surface.status_readback.unmap();
        let [vertex_count, overflow] = match counts {
            Ok(counts) => counts,
            Err(error) => {
                return Some(Err(format!("surface status mapping failed: {error}").into()));
            }
        };
        let vertex_bytes = u64::from(vertex_count) * size_of::<SurfaceVertex>() as u64;
        if overflow == 0 && vertex_bytes <= surface.vertices.size() {
            surface.vertex_count = vertex_count;
            surface.previous_mesh = None;
            surface.release_mesh_bricks();
            return Some(Ok(SurfaceProgress::Ready(surface.spacing)));
        }

        let max_vertices = surface.max_vertices;
        let mut grown_bytes = surface.allocation_bytes - surface.vertices.size() + vertex_bytes;
        if grown_bytes > MAX_GPU_BYTES
            && vertex_count <= max_vertices
            && surface.mesh_bricks.is_some()
        {
            // The mesh fits the original budget once the temporary list is released.
            surface.release_mesh_bricks();
            grown_bytes = surface.allocation_bytes - surface.vertices.size() + vertex_bytes;
        }
        if vertex_bytes > surface.vertices.size()
            && vertex_count <= max_vertices
            && grown_bytes <= MAX_GPU_BYTES
        {
            let vertices = mesh_vertex_buffer(device, vertex_count);
            surface.bind_group = surface.inputs.mesh_bind_group(
                device,
                &self.bind_group_layout,
                &surface.field,
                &surface.control,
                &vertices,
            );
            if let Some(previous) = &mut surface.previous_mesh {
                previous.bindings = surface.inputs.reuse_bind_group(
                    device,
                    &self.reuse_pipeline.get_bind_group_layout(0),
                    &surface.control,
                    &vertices,
                    &previous.vertices,
                );
            }
            surface.vertices = vertices;
            surface.allocation_bytes = grown_bytes;
            queue.write_buffer(
                &surface.control,
                0,
                bytemuck::bytes_of(&MeshControlInit::EMPTY),
            );
            surface.pending_compute = true;
            return Some(Ok(SurfaceProgress::Resized));
        }
        let spacing = surface.spacing;
        let message = if surface.volume {
            format!("volume isosurface exceeds its {max_vertices}-vertex budget")
        } else {
            format!(
                "surface requires {vertex_count} vertices at {spacing:.3} Å spacing; GPU budget allows {max_vertices}"
            )
        };
        Some(Err(SurfaceError::Budget(message)))
    }
}

impl GpuSurface {
    fn release_mesh_bricks(&mut self) {
        if let Some(bricks) = self.mesh_bricks.take() {
            self.allocation_bytes -= MeshBricks::bytes(bricks.count);
        }
    }
}

impl MeshInputs {
    fn reuse_bind_group(
        &self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        control: &wgpu::Buffer,
        vertices: &wgpu::Buffer,
        previous: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("AXMol surface triangle reuse"),
            layout,
            entries: &[
                buffer_entry(0, &self.params),
                buffer_entry(2, &self.bin_offsets),
                buffer_entry(5, control),
                buffer_entry(6, vertices),
                buffer_entry(9, previous),
            ],
        })
    }
    fn mesh_bind_group(
        &self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        field: &wgpu::Buffer,
        control: &wgpu::Buffer,
        vertices: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("AXMol surface compute resources"),
            layout,
            entries: &[
                buffer_entry(0, &self.params),
                buffer_entry(1, &self.atoms),
                buffer_entry(2, &self.bin_offsets),
                buffer_entry(3, &self.bin_atoms),
                buffer_entry(4, field),
                buffer_entry(5, control),
                buffer_entry(6, vertices),
            ],
        })
    }
}

fn mesh_vertex_buffer(device: &wgpu::Device, capacity: u32) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("AXMol surface mesh vertices"),
        size: u64::from(capacity) * size_of::<SurfaceVertex>() as u64,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::VERTEX
            | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}

#[derive(Clone, Copy)]
enum FieldInput<'a> {
    Atoms(&'a PreparedSurface),
    Volume(&'a DxGrid, f32),
}

impl FieldInput<'_> {
    fn grid(self) -> SurfaceGrid {
        match self {
            Self::Atoms(input) => input.grid,
            Self::Volume(grid, _) => SurfaceGrid {
                origin: grid.origin(),
                spacing: grid.spacing()[0],
                cells: grid.counts().map(|count| count - 1),
                bins: [1; 3],
            },
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the normalized field is bounded by one"
)]
fn volume_field_buffer(device: &wgpu::Device, grid: &DxGrid, level: f32) -> wgpu::Buffer {
    let [nx, ny, nz] = grid.counts().map(|count| count as usize);
    let [min, max] = grid.range().map(f64::from);
    let level = f64::from(level);
    let scale = (min - level)
        .abs()
        .max((max - level).abs())
        .max(f64::MIN_POSITIVE);
    let samples = grid.values();
    let mut field = Vec::with_capacity(samples.len());
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                let distance = ((level - f64::from(samples[(x * ny + y) * nz + z])) / scale) as f32;
                // Equal samples are outside. A tiny positive value avoids degenerate edges
                // at grid vertices and keeps constant fields empty at their own level.
                field.push([
                    if distance == 0.0 {
                        f32::MIN_POSITIVE
                    } else {
                        distance
                    },
                    0.0,
                ]);
            }
        }
    }
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("AXMol volume samples relative to the isovalue"),
        contents: bytemuck::cast_slice(&field),
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    })
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn storage_entry(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn buffer_entry(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

fn storage_buffer(device: &wgpu::Device, label: &str, contents: &[u8]) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents,
        usage: wgpu::BufferUsages::STORAGE,
    })
}

#[cfg(test)]
mod tests {
    use std::{mem::size_of, time::Duration};

    use crate::{
        gpu::{Renderer, SurfacePrimitive, Targets},
        render_data::Primitive,
        scene::{Camera, Molecule, ProjectionMode, Style},
        surface::{PreparedSurface, PreparedSurfaceDots, SurfaceDrawMode, SurfaceKind},
    };
    use axmol_io::{ImportFormat, import_text};

    use super::SurfaceRenderer;

    const CRAMBIN: &str = include_str!("../../../axmol-io/tests/fixtures/rcsb/1crn.pdb");
    const VERTEX_STRIDE: usize = size_of::<super::SurfaceVertex>();

    fn one_atom_molecule() -> Molecule {
        let imported = import_text(ImportFormat::Pdb, CRAMBIN).unwrap();
        let mut molecule = Molecule::from_structure(&imported.structures()[0], 0, "one atom");
        molecule.visible.fill(false);
        molecule.visible[0] = true;
        molecule
    }

    fn wait(device: &wgpu::Device) {
        device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
    }

    fn read_buffer(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        source: &wgpu::Buffer,
        size: u64,
    ) -> Vec<u8> {
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("AXMol surface test readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_buffer_to_buffer(source, 0, &staging, 0, size);
        queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        staging.map_async(wgpu::MapMode::Read, .., move |result| {
            let _ = sender.send(result);
        });
        wait(device);
        receiver.recv().unwrap().unwrap();
        let bytes = staging.get_mapped_range(..).unwrap().to_vec();
        staging.unmap();
        bytes
    }

    fn read_ids(device: &wgpu::Device, queue: &wgpu::Queue, targets: &Targets) -> Vec<u32> {
        crate::gpu::tests::pixels(device, queue, &targets.id, targets.size)
            .chunks_exact(size_of::<u32>())
            .map(|pixel| u32::from_le_bytes(pixel.try_into().unwrap()))
            .collect()
    }

    fn read_color_pixel(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        targets: &Targets,
        pixel: [u32; 2],
    ) -> [u8; 4] {
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("AXMol surface color pixel readback"),
            size: 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: targets.color(),
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: pixel[0],
                    y: pixel[1],
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout::default(),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        staging.map_async(wgpu::MapMode::Read, .., move |result| {
            let _ = sender.send(result);
        });
        wait(device);
        receiver.recv().unwrap().unwrap();
        let bytes = staging.get_mapped_range(..).unwrap().to_vec();
        staging.unmap();
        bytes.try_into().unwrap()
    }

    fn mesh_metrics(vertices: &[u8], center: [f32; 3]) -> (f64, f64) {
        let mut area = 0.0_f64;
        let mut signed_volume = 0.0_f64;
        for triangle in vertices.chunks_exact(VERTEX_STRIDE * 3) {
            let positions: [[f64; 3]; 3] = std::array::from_fn(|vertex| {
                let start = vertex * VERTEX_STRIDE;
                std::array::from_fn(|axis| {
                    let offset = start + axis * size_of::<f32>();
                    let value = f32::from_le_bytes(
                        triangle[offset..offset + size_of::<f32>()]
                            .try_into()
                            .unwrap(),
                    );
                    f64::from(value - center[axis])
                })
            });
            let edge_a = subtract(positions[1], positions[0]);
            let edge_b = subtract(positions[2], positions[0]);
            let face = cross(edge_a, edge_b);
            area += dot(face, face).sqrt() * 0.5;
            signed_volume += dot(positions[0], cross(positions[1], positions[2])) / 6.0;
        }
        (area, signed_volume.abs())
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "the test quantizes finite surface vertices to a fixed integer grid"
    )]
    fn quantized_vertex(bytes: &[u8], center: [f32; 3]) -> [i64; 3] {
        std::array::from_fn(|axis| {
            let value = f32::from_le_bytes(
                bytes[axis * size_of::<f32>()..(axis + 1) * size_of::<f32>()]
                    .try_into()
                    .unwrap(),
            );
            (f64::from(value - center[axis]) * 100_000.0).round() as i64
        })
    }

    fn assert_closed_mesh(vertices: &[u8], center: [f32; 3]) {
        let mut edge_counts = std::collections::HashMap::<([i64; 3], [i64; 3]), u32>::new();
        for triangle in vertices.chunks_exact(VERTEX_STRIDE * 3) {
            let points: [[i64; 3]; 3] = std::array::from_fn(|vertex| {
                quantized_vertex(
                    &triangle[vertex * VERTEX_STRIDE..vertex * VERTEX_STRIDE + 12],
                    center,
                )
            });
            for (first, second) in [(0, 1), (1, 2), (2, 0)] {
                if points[first] == points[second] {
                    continue;
                }
                let edge = if points[first] < points[second] {
                    (points[first], points[second])
                } else {
                    (points[second], points[first])
                };
                *edge_counts.entry(edge).or_default() += 1;
            }
        }
        assert!(!edge_counts.is_empty());
        let boundary_edges = edge_counts.values().filter(|&&uses| uses == 1).count();
        let multiply_used_edges = edge_counts.values().filter(|&&uses| uses > 2).count();
        let maximum_uses = edge_counts.values().copied().max().unwrap_or_default();
        let first_boundary_edges: Vec<_> = edge_counts
            .iter()
            .filter_map(|(edge, &uses)| (uses == 1).then_some(*edge))
            .take(8)
            .collect();
        assert_eq!(
            (boundary_edges, multiply_used_edges),
            (0, 0),
            "surface edge use counts were not manifold (max {maximum_uses}, sample {first_boundary_edges:?})"
        );
    }

    fn subtract(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }

    fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }

    fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    fn surface_options(style: &Style) -> crate::gpu::SurfaceDrawOptions {
        crate::gpu::SurfaceDrawOptions {
            mode: style.surface_draw_mode,
            opacity: style.surface_opacity,
            pick_base: 0,
        }
    }

    fn render_surface(
        renderer: &mut SurfaceRenderer,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        prepared: &PreparedSurface,
    ) -> Vec<u8> {
        renderer.prepare(device, prepared).unwrap();
        read_extracted_vertices(renderer, device, queue)
    }

    fn read_extracted_vertices(
        renderer: &mut SurfaceRenderer,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Vec<u8> {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode_compute(&mut encoder);
        queue.submit([encoder.finish()]);
        wait(device);
        assert!(matches!(
            renderer.poll_status(device, queue),
            Some(Ok(super::SurfaceProgress::Ready(_)))
        ));
        let (vertices, control) = renderer.draw_buffers().unwrap();
        let state = read_buffer(device, queue, control, 24);
        let vertex_count = u32::from_le_bytes(state[16..20].try_into().unwrap());
        let overflow = u32::from_le_bytes(state[20..24].try_into().unwrap());
        assert_eq!(overflow, 0);
        assert!(vertex_count > 0);
        read_buffer(
            device,
            queue,
            vertices,
            u64::from(vertex_count) * VERTEX_STRIDE as u64,
        )
    }

    #[cfg(feature = "desktop")]
    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn local_surface_update_matches_full_field_and_triangles() {
        use crate::{jobs::Cancellation, surface::SurfaceGeometry};

        let (_, device, queue) = crate::gpu::tests::device();
        let imported = axmol_io::import_text(
            axmol_io::ImportFormat::Xyz,
            "4\nanchors and nearby atoms\nC -16 -16 -16\nC 16 16 16\nC -1.95 0 0\nC 1.95 0 0\n",
        )
        .unwrap();
        let molecule = Molecule::from_structure(&imported.structures()[0], 0, "surface");
        let mut moved = molecule.clone();
        moved.atoms[3].pos = [2.15, 0.15, -0.1];
        let triangles = |vertices: Vec<u8>| {
            let mut triangles = vertices.as_chunks::<{ VERTEX_STRIDE * 3 }>().0.to_vec();
            triangles.sort_unstable();
            triangles
        };
        for kind in [
            crate::surface::SurfaceKind::Ses,
            crate::surface::SurfaceKind::Sas,
            crate::surface::SurfaceKind::Vdw,
            crate::surface::SurfaceKind::Gaussian,
        ] {
            let style = Style {
                surface: true,
                surface_kind: kind,
                ..Style::default()
            };
            let base = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
            let full = PreparedSurface::build(&moved, &style).unwrap().unwrap();
            let SurfaceGeometry::Mesh(Some(update)) = SurfaceGeometry::prepare_update(
                &moved,
                style,
                Some(&base),
                &Cancellation::default(),
            )
            .unwrap() else {
                panic!("expected a molecular mesh");
            };
            assert_eq!(update.grid, full.grid);
            let changes = update.changes(&base).expect("local update");
            assert!(!changes.field_bins.is_empty());
            assert!(changes.mesh_mask.is_some(), "{kind:?}");
            let mut previous = SurfaceRenderer::new(&device);
            previous.prepare(&device, &base).unwrap();
            read_extracted_vertices(&mut previous, &device, &queue);
            let mut partial = previous.fresh();
            partial
                .prepare_update(&device, &update, Some((&previous, &base)))
                .unwrap();
            assert!(partial.surface.as_ref().unwrap().previous_mesh.is_some());
            let local_mesh = read_extracted_vertices(&mut partial, &device, &queue);
            let mut rebuilt = previous.fresh();
            rebuilt.prepare(&device, &full).unwrap();
            let full_mesh = read_extracted_vertices(&mut rebuilt, &device, &queue);
            let field = |renderer: &SurfaceRenderer| {
                let buffer = &renderer.surface.as_ref().unwrap().field;
                read_buffer(&device, &queue, buffer, buffer.size())
            };
            assert!(field(&partial) == field(&rebuilt), "{kind:?} field differs");
            assert!(
                triangles(local_mesh) == triangles(full_mesh),
                "{kind:?} triangles differ"
            );
        }
    }

    #[cfg(feature = "desktop")]
    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn local_ses_update_tracks_a_cavity_opening() {
        use crate::{jobs::Cancellation, surface::SurfaceGeometry};

        let (_, device, queue) = crate::gpu::tests::device();
        let imported = axmol_io::import_text(
            axmol_io::ImportFormat::Xyz,
            concat!(
                "8\nCavity with a movable gate\nC -16 -16 -16\nC 16 16 16\n",
                "C -3.65 0 0\nC 0 -3.65 0\nC 0 3.65 0\nC 0 0 -3.65\nC 0 0 3.65\nC 3.65 0 0\n",
            ),
        )
        .unwrap();
        let mut molecule = Molecule::from_structure(&imported.structures()[0], 0, "gate");
        let style = Style {
            surface: true,
            surface_kind: crate::surface::SurfaceKind::Ses,
            ..Style::default()
        };
        let closed = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
        molecule.atoms[7].pos[0] = 7.0;
        let open = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
        let SurfaceGeometry::Mesh(Some(update)) = SurfaceGeometry::prepare_update(
            &molecule,
            style,
            Some(&closed),
            &Cancellation::default(),
        )
        .unwrap() else {
            panic!("expected a molecular mesh");
        };
        let dims = closed.grid.cells.map(|cells| cells as usize + 1);
        let center = (dims[2] / 2 * dims[1] + dims[1] / 2) * dims[0] + dims[0] / 2;
        let exterior = |surface: &PreparedSurface| {
            surface.ses.as_ref().unwrap().grid[center / 32] & (1 << (center % 32)) != 0
        };
        assert!(!exterior(&closed));
        assert!(exterior(&update));
        assert_eq!(
            update.ses.as_ref().unwrap().grid,
            open.ses.as_ref().unwrap().grid
        );
        let mut previous = SurfaceRenderer::new(&device);
        previous.prepare(&device, &closed).unwrap();
        read_extracted_vertices(&mut previous, &device, &queue);
        let mut partial = previous.fresh();
        partial
            .prepare_update(&device, &update, Some((&previous, &closed)))
            .unwrap();
        assert!(partial.surface.as_ref().unwrap().previous_mesh.is_some());
        let mesh = read_extracted_vertices(&mut partial, &device, &queue);
        assert_closed_mesh(&mesh, [0.0; 3]);
        let mut full = previous.fresh();
        full.prepare(&device, &open).unwrap();
        let full_mesh = read_extracted_vertices(&mut full, &device, &queue);
        let triangle_keys = |bytes: &[u8]| {
            let mut triangles = bytes.as_chunks::<{ VERTEX_STRIDE * 3 }>().0.to_vec();
            triangles.sort_unstable();
            triangles
        };
        assert_eq!(triangle_keys(&mesh), triangle_keys(&full_mesh));
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn large_surface_grows_at_the_same_spacing_and_reuses_the_field() {
        let (_, device, queue) = crate::gpu::tests::device();
        let imported =
            import_text(ImportFormat::Pdb, include_str!("../../assets/1tii.pdb")).unwrap();
        let molecule = Molecule::from_structure(&imported.structures()[0], 0, "1tii.pdb");
        let style = Style {
            surface: true,
            surface_kind: SurfaceKind::Vdw,
            surface_spacing: 0.78125,
            ..Style::default()
        };
        let prepared = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
        let mut renderer = SurfaceRenderer::new(&device);
        renderer.prepare(&device, &prepared).unwrap();
        let old_capacity = renderer.draw_buffers().unwrap().0.size();
        let field = renderer.surface.as_ref().unwrap().field.clone();
        let submit = |renderer: &mut SurfaceRenderer| {
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            renderer.encode_compute(&mut encoder);
            queue.submit([encoder.finish()]);
            wait(&device);
        };

        submit(&mut renderer);
        let (_, control) = renderer.draw_buffers().unwrap();
        let counts = read_buffer(&device, &queue, control, 24);
        let draw_count = u32::from_le_bytes(counts[..4].try_into().unwrap());
        let required = u32::from_le_bytes(counts[16..20].try_into().unwrap());
        let required_bytes = u64::from(required) * VERTEX_STRIDE as u64;
        assert_eq!(draw_count, 0, "an incomplete mesh must not be drawn");
        assert!(required_bytes > old_capacity);
        assert!(matches!(
            renderer.poll_status(&device, &queue),
            Some(Ok(super::SurfaceProgress::Resized))
        ));
        assert!(renderer.status_pending());
        assert_eq!(renderer.surface.as_ref().unwrap().field, field);

        submit(&mut renderer);
        assert!(matches!(
            renderer.poll_status(&device, &queue),
            Some(Ok(super::SurfaceProgress::Ready(spacing)))
                if spacing.to_bits() == style.surface_spacing.to_bits()
        ));
        assert!(!renderer.status_pending());
        let (vertices, control) = renderer.draw_buffers().unwrap();
        assert_eq!(vertices.size(), required_bytes);
        let draw_count = read_buffer(&device, &queue, control, 4);
        assert_eq!(u32::from_le_bytes(draw_count.try_into().unwrap()), required);
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn ses_mesh_bricks_survive_resize_and_match_dense_extraction() {
        let (_, device, queue) = crate::gpu::tests::device();
        let imported =
            import_text(ImportFormat::Pdb, include_str!("../../assets/1tii.pdb")).unwrap();
        let molecule = Molecule::from_structure(&imported.structures()[0], 0, "1tii.pdb");
        let style = Style {
            surface: true,
            surface_kind: SurfaceKind::Ses,
            surface_spacing: 0.75,
            ..Style::default()
        };
        let prepared = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
        assert!(
            prepared
                .grid
                .cells
                .iter()
                .any(|axis| axis % super::MESH_BRICK_CELLS != 0),
            "fixture should exercise a partial brick"
        );
        let mut sparse = SurfaceRenderer::new(&device);
        sparse.prepare(&device, &prepared).unwrap();
        let dispatch = sparse
            .surface
            .as_ref()
            .unwrap()
            .mesh_bricks
            .as_ref()
            .unwrap()
            .dispatch
            .clone();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        sparse.encode_compute(&mut encoder);
        queue.submit([encoder.finish()]);
        wait(&device);
        assert!(matches!(
            sparse.poll_status(&device, &queue),
            Some(Ok(super::SurfaceProgress::Resized))
        ));
        assert_eq!(
            sparse
                .surface
                .as_ref()
                .unwrap()
                .mesh_bricks
                .as_ref()
                .unwrap()
                .dispatch,
            dispatch
        );
        let sparse_mesh = read_extracted_vertices(&mut sparse, &device, &queue);
        assert!(sparse.surface.as_ref().unwrap().mesh_bricks.is_none());

        let mut dense = sparse.fresh();
        dense.mesh_brick_pipelines = None;
        dense.prepare(&device, &prepared).unwrap();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        dense.encode_compute(&mut encoder);
        queue.submit([encoder.finish()]);
        wait(&device);
        assert!(matches!(
            dense.poll_status(&device, &queue),
            Some(Ok(super::SurfaceProgress::Resized))
        ));
        let dense_mesh = read_extracted_vertices(&mut dense, &device, &queue);

        let triangles = |bytes: Vec<u8>| {
            let mut triangles = bytes.as_chunks::<{ VERTEX_STRIDE * 3 }>().0.to_vec();
            triangles.sort_unstable();
            triangles
        };
        let sparse_triangles = triangles(sparse_mesh);
        let dense_triangles = triangles(dense_mesh);
        assert_eq!(sparse_triangles.len(), dense_triangles.len());
        let mismatch = sparse_triangles
            .iter()
            .zip(&dense_triangles)
            .position(|(sparse, dense)| sparse != dense);
        assert_eq!(mismatch, None, "first differing sorted triangle");
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn volume_plane_keeps_world_coordinates_normals_and_independent_pick_id() {
        let (adapter, device, queue) = crate::gpu::tests::device();
        let grid =
            axmol_io::import_dx_text(include_str!("../../tests/fixtures/linear.dx")).unwrap();
        let mut renderer = Renderer::new(&adapter, &device).unwrap();
        for level in [5.5, 7.5] {
            renderer
                .upload_volume(&device, Some((&grid, level)))
                .unwrap();
            let bytes = read_extracted_vertices(renderer.volume.as_mut().unwrap(), &device, &queue);
            for vertex in bytes.chunks_exact(VERTEX_STRIDE) {
                let scalar =
                    |offset| f32::from_le_bytes(vertex[offset..offset + 4].try_into().unwrap());
                let [x, y, z] = [scalar(0), scalar(4), scalar(8)];
                assert!(((x - 2.0) + 2.0 * (y + 3.0) + 4.0 * (z + 4.0) - level).abs() < 1e-5);
                let normal = [12, 14, 16].map(|offset| {
                    f32::from(i16::from_le_bytes(
                        vertex[offset..offset + 2].try_into().unwrap(),
                    )) / f32::from(i16::MAX)
                });
                let expected = [-1.0, -2.0, -4.0].map(|n| n / 21.0_f32.sqrt());
                assert!(
                    normal
                        .into_iter()
                        .zip(expected)
                        .all(|(n, e)| (n - e).abs() <= 0.5 / f32::from(i16::MAX))
                );
            }
        }

        let center = [3.0, -2.5, -2.5];
        let mut camera = Camera::default();
        camera.set_angles(0.0, 0.0);
        camera.distance = 9.0;
        let style = Style {
            ambient: 1.0,
            direct: 0.0,
            specular: 0.0,
            ..Style::default()
        };
        let mut targets = Targets::new(&device, [64, 64]).unwrap();
        for (z, expected_id) in [(-3.8, u32::MAX), (-1.5, 1)] {
            renderer
                .upload(
                    &device,
                    &queue,
                    &[Primitive::Sphere {
                        center: [center[0], center[1], z],
                        radius: 0.2,
                        material: crate::render_data::Material {
                            opacity: 1.0,
                            slot: 0,
                            color: [0.0, 1.0, 0.0],
                        },
                    }],
                )
                .unwrap();
            renderer
                .prepare_frame(&queue, &targets, &camera, center, &style, None)
                .unwrap();
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            renderer.encode(&device, &mut encoder, &mut targets, &style, None);
            queue.submit([encoder.finish()]);
            assert_eq!(
                read_ids(&device, &queue, &targets)[32 * 64 + 32],
                expected_id
            );
            let [r, g, b, _] = read_color_pixel(&device, &queue, &targets, [32, 32]);
            if expected_id == u32::MAX {
                assert!(b > g && g > r);
            } else {
                assert_eq!([r, g, b], [0, 255, 0]);
            }
            let pick = targets.request_pick(&device, &queue, [32, 32]);
            wait(&device);
            let expected = if expected_id == u32::MAX {
                crate::gpu::VOLUME_PICK_SLOT
            } else {
                0
            };
            assert_eq!(pick.try_get().unwrap().unwrap(), Some(expected));
        }
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn single_and_overlapping_spheres_match_analytic_surface_metrics() {
        let (adapter, device, queue) = crate::gpu::tests::device();
        eprintln!("{:?}", adapter.get_info());
        let mut renderer = SurfaceRenderer::new(&device);
        let mut molecule = one_atom_molecule();
        let center = molecule.atoms[0].pos;
        let base_radius = molecule.atoms[0].vdw;
        let mut style = Style {
            surface: true,
            surface_spacing: 0.5,
            ..Style::default()
        };

        for (kind, probe) in [
            (SurfaceKind::Vdw, 0.0_f64),
            (SurfaceKind::Sas, 1.4),
            (SurfaceKind::Ses, 0.0),
        ] {
            style.surface_kind = kind;
            let radius = f64::from(base_radius) + probe;
            let expected_area = 4.0 * std::f64::consts::PI * radius * radius;
            let expected_volume = 4.0 * std::f64::consts::PI * radius.powi(3) / 3.0;
            let mut relative_errors = Vec::new();
            for (resolution_index, spacing) in [0.5, 0.25].into_iter().enumerate() {
                style.surface_spacing = spacing;
                let prepared = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
                let vertices = render_surface(&mut renderer, &device, &queue, &prepared);
                let (area, volume) = mesh_metrics(&vertices, center);
                assert_closed_mesh(&vertices, center);
                let area_error = (area / expected_area - 1.0).abs();
                let volume_error = (volume / expected_volume - 1.0).abs();
                eprintln!(
                    "{kind:?}, {spacing} Å: area error {area_error:.5}, volume error {volume_error:.5}"
                );
                relative_errors.push((area_error, volume_error));
                if resolution_index == 1 {
                    assert!(
                        area_error <= 0.02,
                        "{kind:?} area {area}, expected {expected_area}"
                    );
                    assert!(
                        volume_error <= 0.02,
                        "{kind:?} volume {volume}, expected {expected_volume}"
                    );
                }
            }
            assert!(relative_errors[1].0 < relative_errors[0].0);
            assert!(relative_errors[1].1 < relative_errors[0].1);
        }

        molecule.atoms[1].pos = [center[0] + 2.0, center[1], center[2]];
        molecule.atoms[1].vdw = base_radius;
        molecule.visible[1] = true;
        style.surface_kind = SurfaceKind::Vdw;
        let prepared = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
        let vertices = render_surface(&mut renderer, &device, &queue, &prepared);
        let (area, _) = mesh_metrics(&vertices, center);
        assert_closed_mesh(&vertices, center);
        let radius = f64::from(base_radius);
        let distance = 2.0_f64;
        let expected_area = 4.0 * std::f64::consts::PI * radius.powi(2)
            + 2.0 * std::f64::consts::PI * radius * distance;
        assert!(
            (area / expected_area - 1.0).abs() <= 0.03,
            "overlapping-sphere area {area}, expected {expected_area}"
        );
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn overlapping_sphere_normals_blend_across_the_atom_boundary() {
        let (_, device, queue) = crate::gpu::tests::device();
        let mut renderer = SurfaceRenderer::new(&device);
        let mut molecule = one_atom_molecule();
        molecule.atoms[0].pos = [-1.0, 0.0, 0.0];
        molecule.atoms[1].pos = [1.0, 0.0, 0.0];
        molecule.atoms[0].vdw = 1.7;
        molecule.atoms[1].vdw = 1.7;
        molecule.visible[1] = true;

        for kind in [SurfaceKind::Vdw, SurfaceKind::Sas] {
            let style = Style {
                surface: true,
                surface_kind: kind,
                surface_spacing: 0.25,
                ..Style::default()
            };
            let prepared = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
            let vertices = render_surface(&mut renderer, &device, &queue, &prepared);
            let mut boundary_vertices = 0;
            for v in vertices.chunks_exact(VERTEX_STRIDE) {
                let x = f32::from_le_bytes(v[..4].try_into().unwrap());
                if x.abs() <= 0.04 {
                    boundary_vertices += 1;
                    let normal_x = i16::from_le_bytes(v[12..14].try_into().unwrap());
                    // The field is symmetric at x=0. The radial normal from
                    // either atom alone would have a much larger x component.
                    assert!(f32::from(normal_x).abs() / f32::from(i16::MAX) < 0.24);
                }
            }
            assert!(
                boundary_vertices > 0,
                "no {kind:?} vertices near the boundary"
            );
        }
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "the test indexes a small SES grid"
    )]
    fn compare_ses_field(prepared: &PreparedSurface, field: &[u8]) -> f32 {
        let grid = prepared.grid;
        let dims = grid.cells.map(|cells| cells as usize + 1);
        let field_value =
            |index| f32::from_le_bytes(field[index * 8..index * 8 + 4].try_into().unwrap());
        let ses = prepared.ses.as_ref().unwrap();
        let spacing = grid.spacing;
        for index in (0..prepared.point_count()).step_by(29) {
            let point = [
                (index % dims[0]) as f32,
                (index / dims[0] % dims[1]) as f32,
                (index / dims[0] / dims[1]) as f32,
            ];
            let world: [f32; 3] =
                std::array::from_fn(|axis| grid.origin[axis] + point[axis] * spacing);
            let expanded = prepared
                .atoms
                .iter()
                .map(|atom| {
                    let delta = std::array::from_fn(|axis| world[axis] - atom.center[axis]);
                    let delta: [f32; 3] = delta;
                    delta.into_iter().map(|v| v * v).sum::<f32>().sqrt() - atom.radius
                })
                .fold(2.0 * spacing, f32::min);
            let vdw = expanded + ses.probe;
            let exterior = ses.grid[index / 32] & (1 << (index % 32)) != 0;
            let expected = if exterior || vdw < -2.0 * spacing {
                vdw
            } else {
                let closest = ses
                    .positions
                    .iter()
                    .map(|seed| {
                        (0..3)
                            .map(|axis| (point[axis] - seed[axis]).powi(2))
                            .sum::<f32>()
                    })
                    .fold((ses.probe / spacing + 2.0).powi(2), f32::min);
                vdw.min(ses.probe - closest.sqrt() * spacing)
            };
            // The atom bins preserve the near field. Far positive values can
            // be clipped differently without changing the surface or normals.
            let relevance_limit = ses.probe + spacing;
            let actual = field_value(index);
            if expected < relevance_limit || actual < relevance_limit {
                assert!(
                    (actual - expected).abs() < 2e-4,
                    "{point:?}: {actual} != {expected}"
                );
            }
        }

        let origin_index = |axis: usize| {
            (0..dims[axis])
                .find(|&i| (grid.origin[axis] + i as f32 * spacing).abs() < 1e-5)
                .unwrap()
        };
        let xy = origin_index(0) + dims[0] * origin_index(1);
        let plane_stride = dims[0] * dims[1];
        for z in origin_index(2)..dims[2] - 1 {
            let lower = field_value(xy + plane_stride * z);
            let upper = field_value(xy + plane_stride * (z + 1));
            if lower < 0.0 && upper >= 0.0 {
                return grid.origin[2] + (z as f32 + lower / (lower - upper)) * spacing;
            }
        }
        panic!("SES has no reentrant crossing along the symmetry axis");
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn gaussian_mesh_matches_analytic_sphere_and_sums_overlapping_atoms() {
        let (_, device, queue) = crate::gpu::tests::device();
        let mut renderer = SurfaceRenderer::new(&device);
        let mut molecule = one_atom_molecule();
        molecule.atoms[0].pos = [0.0; 3];
        molecule.atoms[0].vdw = 1.7;
        let mut style = Style {
            surface: true,
            surface_kind: SurfaceKind::Gaussian,
            surface_spacing: 0.25,
            ..Style::default()
        };
        let cutoff = (-8.0_f64).exp();
        for isovalue in [0.20, 0.45] {
            style.gaussian_isovalue = isovalue;
            let prepared = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
            let vertices = render_surface(&mut renderer, &device, &queue, &prepared);
            assert_closed_mesh(&vertices, [0.0; 3]);
            let sigma = f64::from(molecule.atoms[0].vdw) * f64::from(style.gaussian_radius_scale);
            let radius =
                sigma * (-2.0 * (cutoff + f64::from(isovalue) * (1.0 - cutoff)).ln()).sqrt();
            let (area, volume) = mesh_metrics(&vertices, [0.0; 3]);
            let area_error = (area / (4.0 * std::f64::consts::PI * radius.powi(2)) - 1.0).abs();
            let volume_error =
                (volume / (4.0 * std::f64::consts::PI * radius.powi(3) / 3.0) - 1.0).abs();
            eprintln!(
                "Gaussian iso {isovalue}: radius {radius:.5} Å, area error {area_error:.5}, volume error {volume_error:.5}"
            );
            assert!(area_error < 0.02 && volume_error < 0.03);
        }

        molecule.atoms[1].pos = [2.0, 0.0, 0.0];
        molecule.atoms[1].vdw = 1.5;
        molecule.visible[1] = true;
        let prepared = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
        let vertices = render_surface(&mut renderer, &device, &queue, &prepared);
        assert_closed_mesh(&vertices, [0.0; 3]);
        let field = &renderer.surface.as_ref().unwrap().field;
        let bytes = read_buffer(&device, &queue, field, field.size());
        compare_gaussian_field(&prepared, &bytes);
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "this fixture uses a small Gaussian grid"
    )]
    fn compare_gaussian_field(prepared: &PreparedSurface, field: &[u8]) {
        let gaussian = prepared.gaussian.unwrap();
        let grid = prepared.grid;
        let [width, height, _] = grid.cells.map(|cells| cells as usize + 1);
        let cutoff = (-8.0_f32).exp();
        for (index, sample) in field.as_chunks::<8>().0.iter().enumerate().step_by(11) {
            let coordinate = [
                index % width,
                index / width % height,
                index / width / height,
            ];
            let contributions: Vec<_> = prepared
                .atoms
                .iter()
                .map(|atom| {
                    let distance_squared: f32 = (0..3)
                        .map(|axis| {
                            (grid.origin[axis] + coordinate[axis] as f32 * grid.spacing
                                - atom.center[axis])
                                .powi(2)
                        })
                        .sum();
                    let sigma = gaussian.radius_scale * atom.radius;
                    ((-0.5 * distance_squared / sigma.powi(2)).exp() - cutoff).max(0.0)
                        / (1.0 - cutoff)
                })
                .collect();
            let value = f32::from_le_bytes(sample[..4].try_into().unwrap());
            let expected = gaussian.isovalue - contributions.iter().sum::<f32>();
            assert!(
                (value - expected).abs() < 2e-5,
                "{coordinate:?}: {value} != {expected}"
            );
            if (contributions[0] - contributions[1]).abs() > 1e-5 {
                let owner = u32::from_le_bytes(sample[4..].try_into().unwrap()) & 0xffff;
                assert_eq!(owner, u32::from(contributions[1] > contributions[0]));
            }
        }
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn ses_reentrant_mesh_matches_cpu_distance_and_continuous_reference() {
        let (_, device, queue) = crate::gpu::tests::device();
        let mut renderer = SurfaceRenderer::new(&device);
        let mut molecule = one_atom_molecule();
        let mut style = Style {
            surface: true,
            surface_kind: SurfaceKind::Ses,
            ..Style::default()
        };
        let radius = 1.7_f32;
        let probe = 1.4_f32;
        let half = 2.0_f32;
        let triangle_radius = 2.0 * half / 3.0_f32.sqrt();
        let pair = [[-half, 0.0, 0.0], [half, 0.0, 0.0]];
        let triangle = [
            [-half, -triangle_radius / 2.0, 0.0],
            [half, -triangle_radius / 2.0, 0.0],
            [0.0, triangle_radius, 0.0],
        ];
        for (positions, offset) in [
            (pair.as_slice(), half),
            (triangle.as_slice(), triangle_radius),
        ] {
            for (atom_index, &position) in positions.iter().enumerate() {
                molecule.visible[atom_index] = true;
                molecule.atoms[atom_index].pos = position;
                molecule.atoms[atom_index].vdw = radius;
            }
            let expected = ((radius + probe).powi(2) - offset.powi(2)).sqrt() - probe;
            for (spacing, tolerance) in [(0.5, 0.16), (0.25, 0.08)] {
                style.surface_spacing = spacing;
                let prepared = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
                let vertices = render_surface(&mut renderer, &device, &queue, &prepared);
                assert_closed_mesh(&vertices, [0.0; 3]);
                let field = &renderer.surface.as_ref().unwrap().field;
                let bytes = read_buffer(&device, &queue, field, field.size());
                let actual = compare_ses_field(&prepared, &bytes);
                let error = (actual - expected).abs();
                eprintln!(
                    "{} atoms, {spacing} Å: reentrant depth {actual:.5} Å, error {error:.5} Å",
                    positions.len()
                );
                assert!(error < tolerance);
            }
        }
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn rendered_surface_reports_the_hit_triangle_and_world_position() {
        let (adapter, device, queue) = crate::gpu::tests::device();
        let mut renderer = Renderer::new(&adapter, &device).unwrap();
        let mut molecule = one_atom_molecule();
        let center = molecule.atoms[0].pos;
        molecule.center = center;
        let mut style = Style {
            sticks: false,
            spheres: false,
            lines: false,
            surface: true,
            ambient: 1.0,
            direct: 0.0,
            specular: 0.0,
            ..Style::default()
        };
        style.surface_spacing = 0.5;
        let prepared = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
        renderer.upload(&device, &queue, &[]).unwrap();
        renderer.upload_surface(&device, 1, &prepared).unwrap();
        let materials: Vec<_> = molecule
            .color
            .iter()
            .map(|color| [color[0], color[1], color[2], 1.0])
            .collect();
        renderer
            .upload_surface_materials(&device, &queue, 1, surface_options(&style), &materials)
            .unwrap();
        let mut camera = Camera {
            distance: 8.0,
            ..Camera::default()
        };
        camera.set_angles(0.0, 0.0);
        let mut targets = Targets::new(&device, [64, 64]).unwrap();
        for projection in [ProjectionMode::Perspective, ProjectionMode::Orthographic] {
            camera.projection = projection;
            renderer
                .prepare_frame(&queue, &targets, &camera, center, &style, None)
                .unwrap();
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            renderer.encode(&device, &mut encoder, &mut targets, &style, None);
            queue.submit([encoder.finish()]);
            let pick = targets.request_pick(&device, &queue, [33, 31]);
            wait(&device);
            let hit = pick.try_get_hit().unwrap().unwrap().unwrap();
            assert_eq!(hit.slot, 0);
            let surface = hit.surface.unwrap();
            let SurfacePrimitive::Triangle(index) = surface.primitive else {
                panic!("expected a triangle")
            };
            let world = camera.unproject([33.0, 31.0], surface.view_depth, center, [64.0; 2]);
            let (vertices, control) = renderer.surfaces[&1].geometry.draw_buffers().unwrap();
            let state = read_buffer(&device, &queue, control, 24);
            let count = u32::from_le_bytes(state[16..20].try_into().unwrap());
            assert!(index * 3 + 2 < count);
            let end = (index as usize + 1) * 3 * VERTEX_STRIDE;
            let bytes = read_buffer(&device, &queue, vertices, end as u64);
            let expected = &bytes[end - 3 * VERTEX_STRIDE..];
            assert_world_on_triangle(world, expected);
        }
    }

    fn assert_world_on_triangle(world: [f32; 3], bytes: &[u8]) {
        use crate::scene::{cross, dot};

        let [a, b, c] = std::array::from_fn(|index| {
            let offset = index * VERTEX_STRIDE;
            std::array::from_fn(|axis| {
                let start = offset + axis * 4;
                f32::from_le_bytes(bytes[start..start + 4].try_into().unwrap())
            })
        });
        let sub =
            |left: [f32; 3], right: [f32; 3]| std::array::from_fn(|axis| left[axis] - right[axis]);
        let normal = cross(sub(b, a), sub(c, a));
        let tolerance = 0.000_1 * dot(normal, normal).sqrt();
        assert!(
            dot(normal, sub(world, a)).abs() < tolerance,
            "point {world:?} is outside the triangle plane"
        );
        for (start, end) in [(a, b), (b, c), (c, a)] {
            assert!(
                dot(normal, cross(sub(end, start), sub(world, start))) >= -tolerance,
                "point {world:?} is outside the triangle edges"
            );
        }
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn surface_blends_neighboring_atom_colors_and_writes_atom_ids() {
        let (adapter, device, queue) = crate::gpu::tests::device();
        let mut renderer = Renderer::new(&adapter, &device).unwrap();
        let mut molecule = one_atom_molecule();
        molecule.visible[1] = true;
        molecule.atoms[0].pos = [-1.0, 0.0, 0.0];
        molecule.atoms[1].pos = [1.0, 0.0, 0.0];
        molecule.color[0] = [1.0, 0.0, 0.0];
        molecule.color[1] = [0.0, 1.0, 0.0];
        molecule.explicit_color[..2].fill(true);
        let style = Style {
            surface: true,
            ambient: 1.0,
            direct: 0.0,
            specular: 0.0,
            ..Style::default()
        };
        let prepared = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
        renderer.upload_surface(&device, 1, &prepared).unwrap();
        renderer
            .upload_surface_materials(
                &device,
                &queue,
                1,
                surface_options(&style),
                &crate::render_data::surface_materials(&molecule),
            )
            .unwrap();
        let mut camera = Camera {
            distance: 8.0,
            ..Camera::default()
        };
        camera.set_angles(0.0, 0.0);
        let mut targets = Targets::new(&device, [128, 128]).unwrap();
        renderer
            .prepare_frame(&queue, &targets, &camera, [0.0; 3], &style, None)
            .unwrap();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode(&device, &mut encoder, &mut targets, &style, None);
        queue.submit([encoder.finish()]);

        let colors = crate::gpu::tests::pixels(&device, &queue, targets.color(), targets.size);
        let ids = read_ids(&device, &queue, &targets);
        assert!(ids.contains(&1) && ids.contains(&2));
        let mixed_pixels = colors
            .chunks_exact(4)
            .zip(ids)
            .filter(|(rgba, id)| matches!(id, 1 | 2) && rgba[0] > 32 && rgba[1] > 32)
            .count();
        assert!(
            mixed_pixels > 8,
            "found {mixed_pixels} blended surface pixels"
        );
        let (vertices, control) = renderer.surfaces[&1].geometry.draw_buffers().unwrap();
        let count =
            u32::from_le_bytes(read_buffer(&device, &queue, control, 4).try_into().unwrap());
        let bytes = read_buffer(
            &device,
            &queue,
            vertices,
            u64::from(count) * VERTEX_STRIDE as u64,
        );
        let weights = bytes
            .chunks_exact(VERTEX_STRIDE)
            .map(bytemuck::pod_read_unaligned::<super::SurfaceVertex>)
            .filter(|vertex| vertex.color_owner != vertex.color_neighbor)
            .map(|vertex| vertex.normal[3])
            .collect::<Vec<_>>();
        assert!(weights.iter().any(|&weight| weight > 12_000));
        assert!(weights.iter().any(|&weight| (500..4000).contains(&weight)));
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn surface_scalars_preserve_contributions_across_batches() {
        use crate::{gpu::SurfaceParameters, surface::SurfaceDot};

        let (adapter, device, queue) = crate::gpu::tests::device();
        let mut renderer = Renderer::new(&adapter, &device).unwrap();
        let dots = PreparedSurfaceDots {
            dots: vec![SurfaceDot {
                center: [0.0; 3],
                atom_slot: 0,
            }],
        };
        renderer.upload_surface_dots(&device, 1, &dots).unwrap();
        let mut targets = Targets::new(&device, [64, 64]).unwrap();
        let style = Style::default();
        renderer
            .prepare_frame(&queue, &targets, &Camera::default(), [0.0; 3], &style, None)
            .unwrap();
        // Each case has 8193 contributors, with distinct totals in the three batches.
        let charges = std::iter::repeat_n([16.0, 0.0, 0.0, 1.0], 4096)
            .chain(std::iter::repeat_n([16.0, 0.0, 0.0, -0.5], 4096))
            .chain([[4.0, 0.0, 0.0, 8.0]]);
        let areas = std::iter::repeat_n([1.0, 0.0, 0.0, 0.0], 4096)
            .chain(std::iter::repeat_n([1.0, 0.0, 0.0, 10.0], 4096))
            .chain([[1.0, 0.0, 0.0, 30.0]]);
        for (kind, contributors, expected) in [
            (1, charges.collect::<Vec<_>>(), 8.5 * (331.62 / 4.0)),
            (
                5,
                areas.collect::<Vec<_>>(),
                (4096.0 * 10.0 + 30.0) / 8193.0,
            ),
        ] {
            let params = SurfaceParameters {
                opacity: 1.0,
                field_kind: kind,
                field_count: u32::try_from(contributors.len()).unwrap(),
                material_count: 1,
                geometry_stride: 8,
                geometry_dots: 1,
                field_range_offset: [0.0, 500.0, 1000.0, 0.0],
                field_colors: [[1.0; 4]; 3],
                ..bytemuck::Zeroable::zeroed()
            };
            let materials: Vec<_> = std::iter::once([1.0; 4]).chain(contributors).collect();
            renderer
                .write_surface_materials(
                    &device,
                    &queue,
                    1,
                    SurfaceDrawMode::Dots,
                    params,
                    &materials,
                )
                .unwrap();
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            renderer.encode(&device, &mut encoder, &mut targets, &style, None);
            queue.submit([encoder.finish()]);
            let scalars = renderer.surfaces[&1]
                .field
                .as_ref()
                .unwrap()
                .samples
                .as_ref()
                .unwrap();
            let actual =
                f32::from_le_bytes(read_buffer(&device, &queue, scalars, 4).try_into().unwrap());
            assert!(
                (actual - expected).abs() < 1e-4,
                "{kind}: {actual} vs {expected}"
            );
        }
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn layered_surface_fields_render_each_patch_with_its_own_ramp() {
        use crate::representation::surface_fields::SurfaceFieldSource;
        use crate::scene::SurfaceField;
        use crate::surface::SurfaceDot;

        let (adapter, device, queue) = crate::gpu::tests::device();
        let mut renderer = Renderer::new(&adapter, &device).unwrap();
        let mut molecule = one_atom_molecule();
        molecule.atoms[0].pos = [-1.5, 0.0, 0.0];
        molecule.atoms[1].pos = [1.5, 0.0, 0.0];
        molecule.surface_fields = [0, 1]
            .map(|slot| {
                let mut mask = vec![false; molecule.atoms.len()];
                mask[slot] = true;
                let (source, color) = if slot == 0 {
                    (SurfaceFieldSource::Mlp(vec![(1, 8.0)]), [1.0, 0.0, 0.0])
                } else {
                    (
                        SurfaceFieldSource::IonizableSurface(vec![(1, 1.0)]),
                        [0.0, 1.0, 0.0],
                    )
                };
                SurfaceField {
                    source,
                    mask,
                    values: [-1.0, 0.0, 1.0],
                    colors: [color; 3],
                }
            })
            .into();
        let mut targets = Targets::new(&device, [96, 64]).unwrap();
        let style = Style {
            surface: true,
            surface_draw_mode: SurfaceDrawMode::Dots,
            surface_kind: SurfaceKind::Vdw,
            ambient: 1.0,
            direct: 0.0,
            ..Style::default()
        };
        let dots = PreparedSurfaceDots {
            dots: (0..2)
                .map(|slot| SurfaceDot {
                    center: molecule.atoms[slot].pos,
                    atom_slot: u32::try_from(slot).unwrap(),
                })
                .collect(),
        };
        renderer.upload_surface_dots(&device, 1, &dots).unwrap();
        renderer
            .upload_object_surface_materials(&device, &queue, 1, 0, &molecule, &style)
            .unwrap();
        let mut camera = Camera {
            distance: 8.0,
            ..Camera::default()
        };
        camera.set_angles(0.0, 0.0);
        renderer
            .prepare_frame(&queue, &targets, &camera, [0.0; 3], &style, None)
            .unwrap();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode(&device, &mut encoder, &mut targets, &style, None);
        queue.submit([encoder.finish()]);
        let rgba = crate::gpu::tests::pixels(&device, &queue, &targets.color, targets.size);
        let ids = read_ids(&device, &queue, &targets);
        for (id, channel) in [(1, 0), (2, 1)] {
            assert!(rgba.chunks_exact(4).zip(&ids).any(|(pixel, &actual)| {
                actual == id && pixel[channel] > 200 && pixel[1 - channel] < 10
            }));
        }
        let cache = renderer.surfaces[&1].field.as_ref().unwrap();
        let samples = read_buffer(&device, &queue, cache.samples.as_ref().unwrap(), 8);
        let first = f32::from_le_bytes(samples[..4].try_into().unwrap());
        let second = f32::from_le_bytes(samples[4..].try_into().unwrap());
        assert!((first - 8.0 * (-3.0_f32).exp()).abs() < 1e-6);
        assert!((second - 1.0).abs() < 1e-6);
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    #[expect(
        clippy::too_many_lines,
        reason = "compare every field on the same GPU and mesh"
    )]
    fn neighborhood_and_shared_samples_match_direct_surface_scalars() {
        use crate::gpu::SurfaceParameters;
        use wgpu::util::DeviceExt as _;

        let (adapter, device, queue) = crate::gpu::tests::device();
        let mut renderer = Renderer::new(&adapter, &device).unwrap();
        let molecule = one_atom_molecule();
        let center = molecule.atoms[0].pos;
        let style = Style {
            surface: true,
            surface_kind: SurfaceKind::Ses,
            ..Style::default()
        };
        let prepared = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
        renderer.upload_surface(&device, 1, &prepared).unwrap();
        let mut targets = Targets::new(&device, [64, 64]).unwrap();
        renderer
            .prepare_frame(&queue, &targets, &Camera::default(), center, &style, None)
            .unwrap();
        let mut draw = |renderer: &mut Renderer| {
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            renderer.encode(&device, &mut encoder, &mut targets, &style, None);
            queue.submit([encoder.finish()]);
            wait(&device);
        };
        let contributors: Vec<_> = (0..128_u16)
            .map(|i| {
                let x = (f32::from(i % 16) - 8.0) * 1.8;
                let y = (f32::from(i / 16) - 4.0) * 2.1;
                [
                    center[0] + x,
                    center[1] + y,
                    center[2] + 0.3,
                    f32::from(i % 7) - 3.0,
                ]
            })
            .collect();
        for kind in 1..=5 {
            let mut materials = vec![[1.0; 4]; molecule.atoms.len()];
            for &row in &contributors {
                materials.push(row);
                if kind == 3 {
                    materials.push([0.0, 0.0, 1.0, 0.0]);
                }
            }
            let params = SurfaceParameters {
                opacity: 1.0,
                field_kind: kind,
                field_count: u32::try_from(contributors.len()).unwrap(),
                material_count: u32::try_from(molecule.atoms.len()).unwrap(),
                geometry_stride: u32::try_from(VERTEX_STRIDE / 4).unwrap(),
                field_range_offset: [-20.0, 0.0, 20.0, if kind == 1 { 1.4 } else { 0.0 }],
                field_colors: [[1.0; 4]; 3],
                ..bytemuck::Zeroable::zeroed()
            };
            renderer
                .write_surface_materials(
                    &device,
                    &queue,
                    1,
                    SurfaceDrawMode::Solid,
                    params,
                    &materials,
                )
                .unwrap();
            draw(&mut renderer);
            let entry = &mut renderer.surfaces.get_mut(&1).unwrap();
            let (vertices, control) = entry.geometry.draw_buffers().unwrap();
            let count =
                u32::from_le_bytes(read_buffer(&device, &queue, control, 4).try_into().unwrap());
            assert!(count > 32);
            let capacity = u32::try_from(vertices.size() / VERTEX_STRIDE as u64).unwrap();
            let field = entry.field.as_mut().unwrap();
            let bytes = u64::from(count) * 4;
            let optimized = read_buffer(&device, &queue, field.samples.as_ref().unwrap(), bytes);
            let indices = read_buffer(
                &device,
                &queue,
                field.sample_indices.as_ref().unwrap(),
                bytes,
            );
            let unique_count = indices
                .chunks_exact(4)
                .enumerate()
                .filter(|(index, word)| {
                    u32::from_le_bytes((*word).try_into().unwrap()) as usize == *index
                })
                .count();
            assert!(
                unique_count < count as usize / 2,
                "{unique_count} of {count}"
            );
            if kind != 1 {
                assert!(field.jobs[0].1.is_some());
            }
            field.jobs[0].1 = None;
            let identity: Vec<_> = (0..capacity).collect();
            field.sample_indices = Some(device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("direct scalar reference"),
                    contents: bytemuck::cast_slice(&identity),
                    usage: wgpu::BufferUsages::STORAGE,
                },
            ));
            field.dirty = true;
            draw(&mut renderer);
            let field = renderer
                .surfaces
                .get_mut(&1)
                .unwrap()
                .field
                .as_mut()
                .unwrap();
            let direct = read_buffer(&device, &queue, field.samples.as_ref().unwrap(), bytes);
            for (a, b) in optimized.chunks_exact(4).zip(direct.chunks_exact(4)) {
                let a = f32::from_le_bytes(a.try_into().unwrap());
                let b = f32::from_le_bytes(b.try_into().unwrap());
                assert!(
                    (a - b).abs() <= 1e-5 * b.abs().max(1.0),
                    "field {kind}: {a} vs {b}"
                );
            }
            field.sample_indices = None;
        }
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn scalar_recolor_updates_surface_pixels_without_replacing_geometry_or_ids() {
        let (adapter, device, queue) = crate::gpu::tests::device();
        let mut renderer = Renderer::new(&adapter, &device).unwrap();
        let imported = import_text(ImportFormat::Pdb, CRAMBIN).unwrap();
        let structure = &imported.structures()[0];
        let mut molecule = Molecule::from_structure(structure, 0, "crambin");
        molecule.visible.fill(false);
        molecule.visible[0] = true;
        let center = molecule.atoms[0].pos;
        let style = Style {
            surface: true,
            surface_kind: SurfaceKind::Gaussian,
            ambient: 1.0,
            direct: 0.0,
            specular: 0.0,
            ..Style::default()
        };
        let key = PreparedSurface::cache_key(&molecule, &style);
        let prepared = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
        renderer.upload_surface(&device, 1, &prepared).unwrap();
        let camera = Camera {
            distance: 8.0,
            ..Camera::default()
        };
        let mut targets = Targets::new(&device, [64, 64]).unwrap();
        let mut draw = |molecule: &Molecule, builds_mesh: bool| {
            let materials = crate::render_data::surface_materials(molecule);
            renderer
                .upload_surface_materials(&device, &queue, 1, surface_options(&style), &materials)
                .unwrap();
            renderer
                .prepare_frame(&queue, &targets, &camera, center, &style, None)
                .unwrap();
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            renderer.encode(&device, &mut encoder, &mut targets, &style, None);
            queue.submit([encoder.finish()]);
            let pixel = read_color_pixel(&device, &queue, &targets, [32, 32]);
            let progress = renderer.poll_surface(&device, &queue, 1);
            if builds_mesh {
                assert!(matches!(
                    progress,
                    Some(Ok(super::SurfaceProgress::Ready(_)))
                ));
            } else {
                assert!(progress.is_none());
            }
            (pixel, read_ids(&device, &queue, &targets))
        };
        let (original, original_ids) = draw(&molecule, true);
        crate::scalar_color::ScalarField::BFactor
            .apply(&mut molecule, structure, 0, Some([100.0, 200.0]))
            .unwrap();
        let (colored, colored_ids) = draw(&molecule, false);
        assert_eq!(PreparedSurface::cache_key(&molecule, &style), key);
        assert!(colored[2] > colored[0]);
        assert_ne!(colored, original);
        assert_eq!(colored_ids, original_ids);
        assert_eq!(colored_ids[32 * 64 + 32], 1);
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn surface_solid_wireframe_and_dots_render_pickable_atoms() {
        let (adapter, device, queue) = crate::gpu::tests::device();
        let mut renderer = Renderer::new(&adapter, &device).unwrap();
        let molecule = one_atom_molecule();
        let center = molecule.atoms[0].pos;
        let mut style = Style {
            sticks: false,
            spheres: false,
            lines: false,
            surface: true,
            surface_kind: SurfaceKind::Vdw,
            ambient: 1.0,
            direct: 0.0,
            specular: 0.0,
            ..Style::default()
        };
        let mut targets = Targets::new(&device, [64, 64]).unwrap();
        let camera = Camera {
            distance: 8.0,
            ..Camera::default()
        };
        renderer.upload(&device, &queue, &[]).unwrap();
        let materials: Vec<_> = molecule
            .color
            .iter()
            .map(|color| [color[0], color[1], color[2], 1.0])
            .collect();

        for (mode, opacity) in [
            (SurfaceDrawMode::Solid, 1.0),
            (SurfaceDrawMode::Wireframe, 1.0),
            (SurfaceDrawMode::Wireframe, 0.5),
            (SurfaceDrawMode::Dots, 1.0),
        ] {
            style.surface_draw_mode = mode;
            style.surface_opacity = opacity;
            if mode == SurfaceDrawMode::Dots {
                renderer.clear_surface(1);
                let dots = PreparedSurfaceDots::build(&molecule, &style)
                    .unwrap()
                    .unwrap();
                renderer.upload_surface_dots(&device, 1, &dots).unwrap();
            } else {
                let prepared = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
                renderer.upload_surface(&device, 1, &prepared).unwrap();
            }
            renderer
                .upload_surface_materials(&device, &queue, 1, surface_options(&style), &materials)
                .unwrap();
            renderer
                .prepare_frame(&queue, &targets, &camera, center, &style, None)
                .unwrap();
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            renderer.encode(&device, &mut encoder, &mut targets, &style, None);
            queue.submit([encoder.finish()]);
            wait(&device);
            let progress = renderer.poll_surface(&device, &queue, 1);
            if mode == SurfaceDrawMode::Dots {
                assert!(progress.is_none());
            } else {
                assert!(matches!(
                    progress,
                    Some(Ok(super::SurfaceProgress::Ready(_)))
                ));
            }
            let covered = read_ids(&device, &queue, &targets)
                .into_iter()
                .position(|id| id == 1)
                .unwrap_or_else(|| panic!("{mode:?} did not write a surface atom ID"));
            let index = u32::try_from(covered).unwrap();
            let pick = targets.request_pick(&device, &queue, [index % 64, index / 64]);
            wait(&device);
            let hit = pick
                .try_get_hit()
                .unwrap()
                .unwrap()
                .unwrap()
                .surface
                .unwrap();
            assert_eq!(
                matches!(hit.primitive, SurfacePrimitive::Dot(_)),
                mode == SurfaceDrawMode::Dots
            );
            assert!(hit.view_depth.is_finite() && hit.view_depth > 0.0);
        }
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn crambin_surface_gpu_render_completes_without_overflow() {
        let (adapter, device, queue) = crate::gpu::tests::device();
        let imported = import_text(ImportFormat::Pdb, CRAMBIN).unwrap();
        let molecule = Molecule::from_structure(&imported.structures()[0], 0, "crambin");
        let center = molecule.center;
        let mut style = Style {
            surface: true,
            surface_spacing: 0.5,
            ..Style::default()
        };
        let mut renderer = Renderer::new(&adapter, &device).unwrap();
        renderer.upload(&device, &queue, &[]).unwrap();
        let materials: Vec<_> = molecule
            .color
            .iter()
            .map(|color| [color[0], color[1], color[2], 1.0])
            .collect();
        let camera = Camera {
            distance: molecule.radius * 3.0,
            ..Camera::default()
        };
        let mut targets = Targets::new(&device, [128, 128]).unwrap();
        let samples = [
            (SurfaceKind::Sas, SurfaceDrawMode::Solid, 1.0, 0.20),
            (SurfaceKind::Ses, SurfaceDrawMode::Solid, 1.0, 0.20),
            (SurfaceKind::Ses, SurfaceDrawMode::Wireframe, 0.6, 0.20),
            (SurfaceKind::Gaussian, SurfaceDrawMode::Solid, 1.0, 0.20),
            (SurfaceKind::Gaussian, SurfaceDrawMode::Solid, 1.0, 0.65),
            (SurfaceKind::Gaussian, SurfaceDrawMode::Wireframe, 0.6, 0.20),
        ]
        .map(|(kind, mode, opacity, isovalue)| {
            style.surface_kind = kind;
            style.surface_draw_mode = mode;
            style.surface_opacity = opacity;
            style.gaussian_radius_scale = 0.65;
            style.gaussian_isovalue = isovalue;
            let prepared = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
            renderer
                .upload_surface(&device, 1, &prepared)
                .unwrap();
            renderer
                .upload_surface_materials(&device, &queue, 1, surface_options(&style), &materials)
                .unwrap();
            renderer
                .prepare_frame(&queue, &targets, &camera, center, &style, None)
                .unwrap();
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            renderer.encode(&device, &mut encoder, &mut targets, &style, None);
            queue.submit([encoder.finish()]);
            wait(&device);
            assert!(matches!(
                renderer.poll_surface(&device, &queue, 1),
                Some(Ok(super::SurfaceProgress::Ready(_)))
            ));
            let ids = read_ids(&device, &queue, &targets);
            let count = ids.iter().filter(|&&id| id != 0).count();
            assert!(count > 0);
            assert!(ids.iter().all(|&id| id as usize <= molecule.atoms.len()));
            eprintln!(
                "1CRN {kind:?} {mode:?} (Gaussian isovalue {isovalue}): {} field samples, {count} pixels with atom IDs",
                prepared.point_count()
            );
            (count, read_color_pixel(&device, &queue, &targets, [64, 64]))
        });
        assert!(samples[1].0 < samples[0].0);
        assert_ne!(samples[1].1, samples[2].1);
        assert_ne!(samples[2].1, [0, 0, 0, 255]);
        assert!(samples[4].0 < samples[3].0);
        assert_ne!(samples[5].1, [0, 0, 0, 255]);
    }

    fn assert_opaque_sphere_occludes_transparent_surface(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut Renderer,
        center: [f32; 3],
        style: &Style,
    ) {
        let mut camera = Camera {
            distance: 8.0,
            ..Camera::default()
        };
        camera.set_angles(0.0, 0.0);
        renderer
            .upload(
                device,
                queue,
                &[Primitive::Sphere {
                    center: [center[0], center[1], center[2] + 2.0],
                    radius: 0.5,
                    material: crate::render_data::Material {
                        opacity: 1.0,
                        slot: 1,
                        color: [0.0, 1.0, 0.0],
                    },
                }],
            )
            .unwrap();
        let mut targets = Targets::new(device, [64, 64]).unwrap();
        renderer
            .prepare_frame(queue, &targets, &camera, center, style, None)
            .unwrap();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode(device, &mut encoder, &mut targets, style, None);
        queue.submit([encoder.finish()]);
        wait(device);
        assert_eq!(
            read_color_pixel(device, queue, &targets, [32, 32]),
            [0, 255, 0, 255],
            "the nearer opaque sphere must occlude every transparent surface layer"
        );
        let pick = targets.request_pick(device, queue, [32, 32]);
        wait(device);
        let hit = pick.try_get_hit().unwrap().unwrap().unwrap();
        assert_eq!(hit.slot, 1);
        assert!(hit.surface.is_none());
    }

    #[test]
    #[ignore = "requires a native wgpu adapter with float blending"]
    fn transparent_surface_composites_and_remains_pickable() {
        let (adapter, device, queue) = crate::gpu::tests::device();
        let mut renderer = Renderer::new(&adapter, &device).unwrap();
        assert!(renderer.supports_transparency());
        let molecule = one_atom_molecule();
        let center = molecule.atoms[0].pos;
        let style = Style {
            sticks: false,
            spheres: false,
            lines: false,
            surface: true,
            ambient: 1.0,
            direct: 0.0,
            specular: 0.0,
            ..Style::default()
        };
        let prepared = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
        renderer.upload(&device, &queue, &[]).unwrap();
        renderer.upload_surface(&device, 1, &prepared).unwrap();
        let materials: Vec<_> = molecule
            .color
            .iter()
            .map(|color| [color[0], color[1], color[2], 1.0])
            .collect();
        renderer
            .upload_surface_materials(&device, &queue, 1, surface_options(&style), &materials)
            .unwrap();
        let camera = Camera {
            distance: 8.0,
            ..Camera::default()
        };

        let mut opaque_targets = Targets::new(&device, [64, 64]).unwrap();
        renderer
            .prepare_frame(&queue, &opaque_targets, &camera, center, &style, None)
            .unwrap();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode(&device, &mut encoder, &mut opaque_targets, &style, None);
        queue.submit([encoder.finish()]);
        wait(&device);
        let opaque = read_color_pixel(&device, &queue, &opaque_targets, [32, 32]);

        let mut transparent_style = style.clone();
        transparent_style.surface_opacity = 0.5;
        renderer
            .upload_surface_materials(
                &device,
                &queue,
                1,
                surface_options(&transparent_style),
                &materials,
            )
            .unwrap();
        let mut transparent_targets = Targets::new(&device, [64, 64]).unwrap();
        renderer
            .prepare_frame(
                &queue,
                &transparent_targets,
                &camera,
                center,
                &transparent_style,
                None,
            )
            .unwrap();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode(
            &device,
            &mut encoder,
            &mut transparent_targets,
            &transparent_style,
            None,
        );
        queue.submit([encoder.finish()]);
        wait(&device);
        let transparent = read_color_pixel(&device, &queue, &transparent_targets, [32, 32]);
        assert!(transparent[0..3].iter().any(|&value| value > 0));
        assert!(
            transparent[0..3]
                .iter()
                .zip(opaque[0..3].iter())
                .any(|(&partial, &full)| partial < full)
        );
        let pick = transparent_targets.request_pick(&device, &queue, [32, 32]);
        wait(&device);
        let hit = pick.try_get_hit().unwrap().unwrap().unwrap();
        assert_eq!(hit.slot, 0);
        assert!(matches!(
            hit.surface.unwrap().primitive,
            SurfacePrimitive::Triangle(_)
        ));

        assert_opaque_sphere_occludes_transparent_surface(
            &device,
            &queue,
            &mut renderer,
            center,
            &transparent_style,
        );
    }
}
