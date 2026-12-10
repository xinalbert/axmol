//! Transparent scene export and full-window screenshots.

use std::{
    io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use eframe::{egui_wgpu, wgpu};
use egui::{ColorImage, Context, Painter, Rect, UserData, ViewportCommand, epaint::ClippedShape};

use crate::gpu::offscreen::{read_pixels, straight_alpha, write_rgba_png};

const TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) fn observe_occlusion(options: &mut eframe::WgpuConfiguration) -> Arc<AtomicUsize> {
    let occluded_frames = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&occluded_frames);
    let handle_status = Arc::clone(&options.on_surface_status);
    options.on_surface_status = Arc::new(move |status| {
        if matches!(status, eframe::wgpu::CurrentSurfaceTexture::Occluded) {
            counter.fetch_add(1, Ordering::Relaxed);
        }
        handle_status(status)
    });
    occluded_frames
}

pub(crate) struct Deadline {
    expires: Instant,
    occluded_frames: usize,
}

impl Deadline {
    pub(crate) fn new(occluded_frames: usize) -> Self {
        Self {
            expires: Instant::now() + TIMEOUT,
            occluded_frames,
        }
    }

    pub(crate) fn expired(&self) -> bool {
        Instant::now() >= self.expires
    }

    pub(crate) fn error(&self, occluded_frames: usize, capture_requested: bool) -> &'static str {
        if occluded_frames != self.occluded_frames {
            "timed out waiting for the desktop frame (wgpu reported window occlusion). Unlock the desktop and make the AXMol window visible"
        } else if capture_requested {
            "timed out waiting for the desktop screenshot event"
        } else {
            "timed out waiting for desktop layout before requesting a screenshot"
        }
    }
}

/// Half-open bounds in physical window pixels. Round both edges independently
/// so a fractional panel origin or display scale does not shift the crop.
pub fn pixel_bounds(rect: Rect, scale: f32) -> Rect {
    Rect::from_min_max((rect.min * scale).round(), (rect.max * scale).round())
}

pub struct Capture {
    pub path: PathBuf,
    tag: UserData,
    last_request: Instant,
}

impl Capture {
    pub fn request(ctx: &Context, path: PathBuf) -> Self {
        let tag = UserData::new(());
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(tag.clone()));
        Self {
            path,
            tag,
            last_request: Instant::now(),
        }
    }

    pub fn update(&mut self, ctx: &Context) {
        if self.last_request.elapsed() < Duration::from_millis(500) {
            return;
        }
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(self.tag.clone()));
        self.last_request = Instant::now();
    }

    pub fn image(&self, ctx: &Context) -> Option<std::sync::Arc<ColorImage>> {
        ctx.input(|input| {
            input.events.iter().find_map(|event| match event {
                egui::Event::Screenshot {
                    user_data, image, ..
                } if *user_data == self.tag => Some(image.clone()),
                _ => None,
            })
        })
    }

    pub fn save(&self, frame: &ColorImage) -> io::Result<()> {
        let [width, height] = frame.size;
        let size = [
            u32::try_from(width).map_err(io::Error::other)?,
            u32::try_from(height).map_err(io::Error::other)?,
        ];
        let rgba: Vec<_> = frame
            .pixels
            .iter()
            .flat_map(egui::Color32::to_srgba_unmultiplied)
            .collect();
        write_rgba_png(&self.path, size, &rgba)
    }
}

pub struct SceneExport {
    pub paths: Vec<PathBuf>,
    shapes: Vec<ClippedShape>,
    bounds: Rect,
    scale: f32,
}

impl SceneExport {
    pub fn first_shape(painter: &Painter) -> usize {
        painter.ctx().graphics(|layers| {
            layers
                .get(painter.layer_id())
                .map_or(0, |list| list.all_entries().len())
        })
    }

    pub fn new(painter: &Painter, first: usize, bounds: Rect, paths: Vec<PathBuf>) -> Self {
        let scale = painter.ctx().pixels_per_point();
        let clip = Rect::from_min_max(bounds.min / scale, bounds.max / scale);
        let offset = -clip.min.to_vec2();
        let shapes = painter.ctx().graphics(|layers| {
            layers
                .get(painter.layer_id())
                .into_iter()
                .flat_map(|list| list.all_entries().skip(first))
                .cloned()
                .map(|mut item| {
                    item.clip_rect = item.clip_rect.intersect(clip).translate(offset);
                    item.shape.translate(offset);
                    item
                })
                .collect()
        });
        Self {
            paths,
            shapes,
            bounds,
            scale,
        }
    }

    pub fn save(&mut self, ctx: &Context, state: &egui_wgpu::RenderState) -> Result<(), String> {
        let device = &state.device;
        let queue = &state.queue;
        let size = crate::viewport::Layout::new(self.bounds, self.scale).size;
        if size.contains(&0)
            || size
                .into_iter()
                .any(|edge| edge > device.limits().max_texture_dimension_2d)
        {
            return Err(format!(
                "invalid PNG size {} × {} for the desktop GPU",
                size[0], size[1]
            ));
        }
        // The previous UI frame has uploaded the scene texture and the font atlas.
        let paint = ctx.tessellate(std::mem::take(&mut self.shapes), self.scale);
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point: self.scale,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("AXMol transparent scene export"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: state.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut renderer = state.renderer.write();
            let callbacks = renderer.update_buffers(device, queue, &mut encoder, &paint, &screen);
            if !callbacks.is_empty() {
                queue.submit(callbacks);
            }
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            renderer.render(&mut pass.forget_lifetime(), &paint, &screen);
        }
        let mut pixels = read_pixels(device, queue, encoder, &texture)?;
        straight_alpha(&mut pixels);
        for path in &self.paths {
            write_rgba_png(path, size, &pixels)
                .map_err(|error| format!("writing {}: {error}", path.display()))?;
        }
        Ok(())
    }
}

pub(crate) fn viewport_image(frame: &ColorImage, bounds: Rect) -> io::Result<ColorImage> {
    #[expect(
        clippy::cast_precision_loss,
        reason = "wgpu window extents fit exactly in f32 pixel coordinates"
    )]
    let window = Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(frame.width() as f32, frame.height() as f32),
    );
    if !bounds.is_positive() || !window.contains_rect(bounds) {
        return Err(io::Error::other("viewport outside captured window"));
    }
    Ok(frame.region(&bounds, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn timeout_diagnostic_uses_occlusion_during_the_current_capture() {
        let deadline = Deadline::new(3);
        assert!(deadline.error(4, true).contains("window occlusion"));
        assert!(deadline.error(3, true).contains("screenshot event"));
        assert!(deadline.error(3, false).contains("desktop layout"));
    }

    #[test]
    fn fractional_scale_rounds_each_edge_before_cropping() {
        let rect = Rect::from_min_max(pos2(1.3, 0.8), pos2(3.6, 2.6));
        let bounds = pixel_bounds(rect, 1.5);
        assert_eq!(bounds, Rect::from_min_max(pos2(2.0, 1.0), pos2(5.0, 4.0)));
        let frame = ColorImage::filled([5, 4], egui::Color32::WHITE);
        assert_eq!(viewport_image(&frame, bounds).unwrap().size, [3, 3]);
    }

    #[test]
    fn empty_or_out_of_window_crops_report_errors() {
        let frame = ColorImage::filled([2, 2], egui::Color32::WHITE);
        for rect in [
            Rect::from_min_max(pos2(1.0, 0.0), pos2(1.0, 2.0)),
            Rect::from_min_max(pos2(0.0, 1.0), pos2(2.0, 3.0)),
            Rect::from_min_max(pos2(-1.0, 0.0), pos2(2.0, 2.0)),
        ] {
            assert!(viewport_image(&frame, rect).is_err());
        }
    }
}
