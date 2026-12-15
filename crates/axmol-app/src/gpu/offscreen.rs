//! Windowless rendering into the shared molecular color attachment.

use std::{
    fmt,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

use crate::{
    commands::PngQuality,
    render_data::{Geometry, RenderObject, SurfaceLayer, SurfaceView},
    scene::{Camera, Style},
    surface::{SurfaceError, SurfaceGeometry, SurfaceInput, coarser_surface_spacing},
};

use super::{Renderer, SurfaceProgress, Targets, View, extent};
pub mod figure;
mod resolve;
pub use resolve::Preview;

// The CPU still holds one complete RGBA frame (up to 1 GiB).
const MAX_PIXELS: u64 = 16_384 * 16_384;
pub const MAX_EDGE: u32 = 65_536;
const TILE_EDGE: u32 = 2048;
const TIMEOUT: Duration = Duration::from_secs(30);

/// Device and pipelines are retained per rendering session.
pub struct Offscreen {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    targets: Option<Targets>,
    backend: wgpu::Backend,
}

impl fmt::Debug for Offscreen {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Offscreen")
            .field("backend", &self.backend)
            .finish_non_exhaustive()
    }
}

pub struct Image<'a, I> {
    pub geometry: Geometry<I>,
    pub surface_layers: &'a [SurfaceLayer],
    pub camera: &'a Camera,
    pub style: &'a Style,
    pub size: [u32; 2],
    pub center: [f32; 3],
    pub volume: Option<(&'a axmol_io::DxGrid, f32)>,
}

impl Offscreen {
    pub fn write_figure<'a>(
        &mut self,
        path: &Path,
        options: crate::commands::Figure,
        overlays: &[figure::Mark],
        image: Image<'_, impl Iterator<Item = RenderObject<'a>> + Clone>,
    ) -> Result<&'static str, String> {
        if options.size != image.size {
            return Err("image and target dimensions differ".into());
        }
        let pixels = self.render_quality(image, options.sampling)?;
        figure::write(path, options, Some(pixels), overlays)?;
        Ok(self.backend.to_str())
    }
    pub fn new() -> Result<Self, String> {
        let (adapter, device, queue) = request_device(wgpu::Features::empty())?;
        let backend = adapter.get_info().backend;
        let renderer = checked_gpu(&device, || Renderer::new(&adapter, &device))?;
        Ok(Self {
            device,
            queue,
            renderer,
            targets: None,
            backend,
        })
    }

    pub fn write_png<'a>(
        &mut self,
        path: &Path,
        image: Image<'_, impl Iterator<Item = RenderObject<'a>> + Clone>,
    ) -> Result<&'static str, String> {
        self.write_png_with_quality(path, PngQuality::default(), image)
    }

    pub fn write_png_with_quality<'a>(
        &mut self,
        path: &Path,
        quality: PngQuality,
        image: Image<'_, impl Iterator<Item = RenderObject<'a>> + Clone>,
    ) -> Result<&'static str, String> {
        let size = image.size;
        let mut pixels = self.render_quality(image, quality)?;
        straight_alpha(&mut pixels);
        write_rgba_png(path, size, &pixels).map_err(|error| error.to_string())?;
        Ok(self.backend.to_str())
    }

    /// Returns tightly packed, premultiplied RGBA from the molecular color target.
    pub fn render_rgba<'a>(
        &mut self,
        image: Image<'_, impl Iterator<Item = RenderObject<'a>> + Clone>,
    ) -> Result<Vec<u8>, String> {
        self.render_quality(image, PngQuality::default())
    }

    fn render_quality<'a>(
        &mut self,
        image: Image<'_, impl Iterator<Item = RenderObject<'a>> + Clone>,
        quality: PngQuality,
    ) -> Result<Vec<u8>, String> {
        validate_size(image.size)?;
        let device = self.device.clone();
        checked_gpu(&device, || {
            self.render(
                image,
                TILE_EDGE.min(device.limits().max_texture_dimension_2d),
                quality,
            )
        })
    }

    fn render<'a>(
        &mut self,
        image: Image<'_, impl Iterator<Item = RenderObject<'a>> + Clone>,
        edge: u32,
        quality: PngQuality,
    ) -> Result<Vec<u8>, String> {
        let scale = quality.scale();
        let edge = edge / scale;
        let halo = resolve::halo(quality);
        if edge <= 2 * halo {
            return Err("GPU target too small for PNG sampling".into());
        }
        let step = image.size.map(|n| {
            if n <= edge {
                n
            } else {
                n.div_ceil(n.div_ceil(edge - 2 * halo))
            }
        });
        let tile = std::array::from_fn(|i| image.size[i].min(step[i] + 2 * halo));
        let samples = tile.map(|n| n * scale);
        let resolve = quality != PngQuality::default();
        let device = &self.device;
        let queue = &self.queue;
        let geometry = image.geometry;
        // Reset all per-image uploads on both success and failure. The device
        // and immutable pipelines are retained.
        self.renderer.clear_scene();
        let result = (|| {
            let (primitives, sweeps) = geometry.geometry()?;
            let surface_views = || {
                geometry
                    .surfaces(image.surface_layers)
                    .filter(|view| view.input.is_enabled())
            };
            if primitives.is_empty()
                && sweeps.is_empty()
                && image.volume.is_none()
                && surface_views().next().is_none()
            {
                return Err("scene has no visible molecular geometry to export".into());
            }
            if self
                .targets
                .as_ref()
                .is_none_or(|target| target.size != samples || target.sample_depth != resolve)
            {
                self.targets = Some(Targets::with_depth(device, samples, resolve)?);
            }
            let targets = self.targets.as_mut().ok_or("missing offscreen target")?;
            self.renderer.upload(device, queue, &primitives)?;
            self.renderer.upload_sweeps(device, queue, &sweeps)?;
            self.renderer
                .upload_selection(device, &geometry.selection_slots())?;
            self.renderer
                .upload_lighting(device, geometry.lighting(image.style))?;
            self.renderer.upload_volume(device, image.volume)?;

            let mut surfaces = Vec::new();
            for view in surface_views() {
                if prepare_surface(&mut self.renderer, device, queue, view)? {
                    surfaces.push(view);
                }
            }
            let view = View::new(image.camera, image.center, image.style, image.size);
            let filter =
                resolve.then(|| resolve::Resolve::new(device, targets, tile, quality, &view));
            let factor = f32::from(u8::try_from(scale).map_err(|_| "invalid PNG sampling scale")?);
            stitch(image.size, step, tile, halo, |origin| {
                let mut local = view;
                local.eye[3] = factor;
                local.viewport[2] *= factor;
                // Preserve full-frame focal length and pan for both projections.
                #[expect(clippy::cast_precision_loss, reason = "bounded by MAX_EDGE")]
                for i in 0..2 {
                    local.viewport[i] = samples[i] as f32;
                    local.projection[i] =
                        (view.projection[i] - origin[i] as f32) * factor + (factor - 1.0) * 0.5;
                }
                self.renderer
                    .prepare_view(queue, local, image.style, None)?;
                if origin == [0, 0] {
                    Self::finish_surfaces(
                        &mut self.renderer,
                        device,
                        queue,
                        targets,
                        std::mem::take(&mut surfaces),
                    )?;
                }
                let mut encoder =
                    device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                self.renderer
                    .encode_transparent(device, &mut encoder, targets);
                let color = match &filter {
                    Some(filter) => filter.encode(&mut encoder),
                    None => targets.color(),
                };
                let pixels = read_pixels(device, queue, encoder, color)?;
                if let Some(issue) = self.renderer.take_render_issue(device, queue) {
                    return Err(issue);
                }
                Ok(pixels)
            })
        })();
        self.renderer.clear_scene();
        result
    }

    fn finish_surfaces(
        renderer: &mut Renderer,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        targets: &mut Targets,
        mut surfaces: Vec<SurfaceView<'_>>,
    ) -> Result<(), String> {
        // Generated surfaces may resize their output buffer. Finish the
        // extraction before copying the final image.
        let started = Instant::now();
        while !surfaces.is_empty() || renderer.volume_status_pending() {
            if started.elapsed() >= TIMEOUT {
                return Err("GPU surface extraction timed out".into());
            }
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            renderer.encode_transparent(device, &mut encoder, targets);
            wait(device, Some(queue.submit([encoder.finish()])))?;
            if let Some(issue) = renderer.take_render_issue(device, queue) {
                return Err(issue);
            }
            let mut pending = Vec::new();
            for view in surfaces {
                match renderer.poll_surface(device, queue, view.id) {
                    Some(Ok(SurfaceProgress::Ready(_))) => {}
                    Some(Err(SurfaceError::Budget(error))) => {
                        let spacing = renderer
                            .surface_spacing(view.id)
                            .and_then(coarser_surface_spacing)
                            .ok_or(error)?;
                        let style = Style {
                            surface_spacing: spacing,
                            ..view.input.style.clone()
                        };
                        let retry = SurfaceView {
                            input: SurfaceInput {
                                style: &style,
                                ..view.input
                            },
                            ..view
                        };
                        renderer.clear_surface(view.id);
                        if prepare_surface(renderer, device, queue, retry)? {
                            pending.push(view);
                        }
                    }
                    Some(Err(error)) => return Err(error.to_string()),
                    Some(Ok(SurfaceProgress::Resized)) | None => {
                        pending.push(view);
                    }
                }
            }
            surfaces = pending;
        }
        Ok(())
    }
}

fn stitch(
    size: [u32; 2],
    step: [u32; 2],
    tile: [u32; 2],
    halo: u32,
    mut draw: impl FnMut([u32; 2]) -> Result<Vec<u8>, String>,
) -> Result<Vec<u8>, String> {
    if size == tile {
        return draw([0, 0]);
    }
    let [width, height] = size;
    let len = width as usize * height as usize * 4;
    let mut frame = Vec::new();
    frame
        .try_reserve_exact(len)
        .map_err(|e| format!("cannot allocate {len} RGBA bytes: {e}"))?;
    frame.resize(len, 0);
    for y in (0..height).step_by(step[1] as usize) {
        for x in (0..width).step_by(step[0] as usize) {
            // Shift the last tile inward to reuse the same targets without sampling outside the image.
            let left = x.saturating_sub(halo).min(width - tile[0]);
            let top = y.saturating_sub(halo).min(height - tile[1]);
            let pixels = draw([left, top])?;
            let bytes = (width - x).min(step[0]) as usize * 4;
            for row in y..height.min(y + step[1]) {
                let src = ((row - top) * tile[0] + x - left) as usize * 4;
                let dst = (row * width + x) as usize * 4;
                frame[dst..dst + bytes].copy_from_slice(&pixels[src..src + bytes]);
            }
        }
    }
    Ok(frame)
}

pub fn validate_size([width, height]: [u32; 2]) -> Result<(), String> {
    if width == 0
        || height == 0
        || width.max(height) > MAX_EDGE
        || u64::from(width) * u64::from(height) > MAX_PIXELS
    {
        return Err(format!(
            "invalid PNG dimensions {width} × {height}, expected dimensions in 1..={MAX_EDGE} with at most {MAX_PIXELS} total pixels"
        ));
    }
    Ok(())
}

pub fn request_device(
    optional_features: wgpu::Features,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), String> {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle().with_env());
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .map_err(|error| format!("no windowless wgpu adapter: {error}"))?;
    let limits = wgpu::Limits {
        max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d,
        ..Default::default()
    };
    let descriptor = wgpu::DeviceDescriptor {
        label: Some("AXMol offscreen renderer"),
        required_features: adapter.features() & optional_features,
        required_limits: limits,
        ..Default::default()
    };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&descriptor)).map_err(|error| {
            format!(
                "cannot open {} device: {error}",
                adapter.get_info().backend.to_str()
            )
        })?;
    Ok((adapter, device, queue))
}

pub fn wait(
    device: &wgpu::Device,
    submission_index: Option<wgpu::SubmissionIndex>,
) -> Result<(), String> {
    device
        .poll(wgpu::PollType::Wait {
            submission_index,
            timeout: Some(TIMEOUT),
        })
        .map_err(|error| format!("GPU did not finish the render: {error}"))?;
    Ok(())
}

fn checked_gpu<T>(
    device: &wgpu::Device,
    operation: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let filters = [
        wgpu::ErrorFilter::OutOfMemory,
        wgpu::ErrorFilter::Internal,
        wgpu::ErrorFilter::Validation,
    ];
    let scopes = filters.map(|filter| device.push_error_scope(filter));
    let result = operation();
    let mut gpu_error = None;
    for scope in scopes.into_iter().rev() {
        if let Some(error) = pollster::block_on(scope.pop()) {
            gpu_error = Some(format!("wgpu PNG rendering failed: {error}"));
        }
    }
    gpu_error.map_or(result, Err)
}

fn prepare_surface(
    renderer: &mut Renderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    view: SurfaceView<'_>,
) -> Result<bool, String> {
    let cancel = crate::jobs::Cancellation::default();
    let mut style = view.input.style.clone();
    let pending = loop {
        let input = SurfaceInput {
            style: &style,
            ..view.input
        };
        match SurfaceGeometry::prepare_scoped(input, None, &cancel)
            .map_err(|error| error.to_string())?
        {
            SurfaceGeometry::Mesh(Some(mesh)) => {
                match renderer.upload_surface(device, view.id, &mesh) {
                    Ok(()) => break true,
                    Err(SurfaceError::Budget(error)) => {
                        style.surface_spacing =
                            coarser_surface_spacing(mesh.grid.spacing).ok_or(error)?;
                    }
                    Err(error) => return Err(error.to_string()),
                }
            }
            SurfaceGeometry::Dots(Some(dots)) => {
                renderer.upload_surface_dots(device, view.id, &dots)?;
                break false;
            }
            _ => return Ok(false),
        }
    };
    renderer.upload_object_surface_materials(
        device,
        queue,
        view.id,
        u32::try_from(view.pick_base).map_err(|_| "scene exceeds GPU pick capacity")?,
        view.input.molecule,
        view.input.style,
    )?;
    Ok(pending)
}

/// Reads an 8-bit color target in RGBA order, preserving its alpha.
pub fn read_pixels(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    mut encoder: wgpu::CommandEncoder,
    texture: &wgpu::Texture,
) -> Result<Vec<u8>, String> {
    let bgra = match texture.format() {
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => false,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => true,
        format => return Err(format!("cannot read PNG pixels from {format:?}")),
    };
    let size = [texture.width(), texture.height()];
    let row = size[0] * 4;
    let stride = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer_size = u64::from(stride) * u64::from(size[1]);
    if buffer_size > device.limits().max_buffer_size {
        return Err("PNG readback exceeds the GPU buffer limit".into());
    }
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("AXMol PNG readback"),
        size: buffer_size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: None,
            },
        },
        extent(size),
    );
    let submission = queue.submit([encoder.finish()]);
    let (sender, receiver) = mpsc::channel();
    buffer.map_async(wgpu::MapMode::Read, .., move |result| {
        let _ = sender.send(result);
    });
    wait(device, Some(submission))?;
    receiver
        .recv_timeout(TIMEOUT)
        .map_err(|error| format!("GPU readback did not complete: {error}"))?
        .map_err(|error| format!("cannot map GPU readback: {error}"))?;
    let mapped = buffer
        .get_mapped_range(..)
        .map_err(|error| error.to_string())?;
    let mut pixels = Vec::with_capacity(row as usize * size[1] as usize);
    for padded_row in mapped.chunks_exact(stride as usize) {
        pixels.extend_from_slice(&padded_row[..row as usize]);
    }
    drop(mapped);
    buffer.unmap();
    if bgra {
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
    }
    Ok(pixels)
}

pub fn straight_alpha(rgba: &mut [u8]) {
    for [red, green, blue, alpha] in rgba.as_chunks_mut::<4>().0 {
        let alpha = u16::from(*alpha);
        if alpha == 0 {
            [*red, *green, *blue] = [0; 3];
        } else if alpha < 255 {
            for channel in [red, green, blue] {
                let value = (u16::from(*channel) * 255 + alpha / 2) / alpha;
                *channel = u8::try_from(value).unwrap_or(255);
            }
        }
    }
}

pub fn write_rgba_png(path: &Path, [width, height]: [u32; 2], rgba: &[u8]) -> std::io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    encode_png(file.as_file_mut(), [width, height], rgba, None)?;
    file.persist(path)?;
    Ok(())
}

fn encode_png(
    out: impl std::io::Write,
    [width, height]: [u32; 2],
    rgba: &[u8],
    dpi: Option<u16>,
) -> std::io::Result<()> {
    let mut encoder = png::Encoder::new(out, width, height);
    if let Some(dpi) = dpi {
        let ppm = (u32::from(dpi) * 10000 + 127) / 254;
        encoder.set_pixel_dims(Some(png::PixelDimensions {
            xppu: ppm,
            yppu: ppm,
            unit: png::Unit::Meter,
        }));
    }
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    // The shared Rgba8Unorm color attachment stores display-encoded RGB.
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    writer.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Molecule, ProjectionMode};

    #[test]
    fn tiled_frame_limits() {
        assert!(validate_size([16384, 16384]).is_ok());
        for size in [[16385, 16384], [0, 1], [MAX_EDGE + 1, 1], [u32::MAX; 2]] {
            assert!(validate_size(size).is_err());
        }
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn png_sampling_and_occlusion() {
        let data = axmol_io::import_text(axmol_io::ImportFormat::Pdb,
            "ATOM      1  CA  ALA A   1      -1.150   0.000   0.000  1.00 10.00           C  \nATOM      2  CA  ALA A   2       1.150   0.000   0.000  1.00 10.00           C  \nEND\n").unwrap();
        let molecule = Molecule::from_structure(&data.structures()[0], 0, "pair");
        let style = Style {
            spheres: true,
            sphere_scale: 1.0,
            sticks: false,
            ambient: 0.55,
            ..Style::default()
        };
        let mut gpu = Offscreen::new().unwrap();
        for projection in [ProjectionMode::Perspective, ProjectionMode::Orthographic] {
            let mut camera = Camera {
                projection,
                distance: 14.0,
                ..Camera::default()
            };
            camera.set_angles(0.0, 0.0);
            let image = || Image {
                geometry: Geometry(std::iter::once(RenderObject {
                    node: 1,
                    molecule: &molecule,
                    style: &style,
                    backbone: None,
                })),
                surface_layers: &[],
                camera: &camera,
                style: &style,
                size: [159, 127],
                center: [0.0; 3],
                volume: None,
            };
            for aa in [1, 4, 16] {
                let plain = gpu
                    .render_quality(image(), PngQuality::new(aa, false).unwrap())
                    .unwrap();
                let quality = PngQuality::new(aa, true).unwrap();
                let shaded = gpu.render_quality(image(), quality).unwrap();
                let mut contacts = quality;
                contacts.shadows = true;
                let combined = gpu.render_quality(image(), contacts).unwrap();
                let split = gpu
                    .render(image(), 256.min(96 * quality.scale()), contacts)
                    .unwrap();
                assert_eq!(
                    combined.iter().zip(&split).filter(|(a, b)| a != b).count(),
                    0
                );
                let pixels = combined
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(shaded.as_chunks::<4>().0);
                assert!(pixels.clone().all(|(a, b)| a[3] == b[3]));
                assert!(pixels.clone().all(|(a, b)| a[0] <= b[0]));
                assert!(pixels.clone().any(|(a, b)| a[0].saturating_add(2) < b[0]));
                let tiled = gpu
                    .render(image(), 256.min(96 * quality.scale()), quality)
                    .unwrap();
                assert_eq!(tiled.iter().zip(&shaded).filter(|(a, b)| a != b).count(), 0);
                let pairs = plain
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(shaded.as_chunks::<4>().0);
                assert!(pairs.clone().all(|(a, b)| a[3] == b[3]));
                assert!(pairs.clone().any(|(a, b)| a[0] > b[0].saturating_add(2)));
                assert_eq!(pairs.clone().any(|(a, _)| (1..255).contains(&a[3])), aa > 1);
            }
        }
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn tiled_projection_and_png() {
        let data = axmol_io::import_text(axmol_io::ImportFormat::Pdb,
            "ATOM      1  CA  ALA A   1       0.000   0.000   0.000  1.00 10.00           C  \nEND\n").unwrap();
        let mut molecule = Molecule::from_structure(&data.structures()[0], 0, "tile");
        molecule.selected.fill(true);
        let mut style = Style {
            spheres: true,
            sticks: false,
            ..Style::default()
        };
        style.representation_styles.sphere_material.transparency = 0.5;
        let mut gpu = Offscreen::new().unwrap();
        eprintln!("backend {:?}", gpu.backend);
        for projection in [ProjectionMode::Perspective, ProjectionMode::Orthographic] {
            let camera = Camera {
                projection,
                distance: 10.0,
                pan: [4.25, -3.5],
                ..Camera::default()
            };
            let image = |size| Image {
                geometry: Geometry(std::iter::once(RenderObject {
                    node: 1,
                    molecule: &molecule,
                    style: &style,
                    backbone: None,
                })),
                surface_layers: &[],
                camera: &camera,
                style: &style,
                size,
                center: [0.0; 3],
                volume: None,
            };
            for size in [[251, 197], [251, 91], [91, 197]] {
                let full = gpu.render_rgba(image(size)).unwrap();
                let tiled = gpu.render(image(size), 96, PngQuality::default()).unwrap();
                let pixels = full.as_chunks::<4>().0;
                assert!(pixels.iter().any(|p| (120..=135).contains(&p[3])));
                assert_eq!(full.len(), tiled.len());
                assert_eq!(
                    full.iter().zip(&tiled).filter(|(a, b)| a != b).count(),
                    0,
                    "{projection:?} {size:?}"
                );
            }
            if projection.is_perspective() {
                let dir = tempfile::tempdir().unwrap();
                let path = dir.path().join("8k.png");
                gpu.write_png(&path, image([7680, 4320])).unwrap();
                let mut decoder =
                    png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
                decoder.set_limits(png::Limits { bytes: 256 << 20 });
                let mut reader = decoder.read_info().unwrap();
                assert_eq!(reader.info().size(), (7680, 4320));
                let mut rows = 0;
                while let Some(row) = reader.next_row().unwrap() {
                    if rows == 2160 {
                        assert!((120..=135).contains(&row.data()[3840 * 4 + 3]));
                    }
                    rows += 1;
                }
                assert_eq!(rows, 4320);
            }
        }
    }
}
