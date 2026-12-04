//! PNG export from the frame eframe presented, including egui overlays.

use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use egui::{ColorImage, Context, Rect, UserData, ViewportCommand};

const TIMEOUT: Duration = Duration::from_secs(10);

pub(super) fn observe_occlusion(options: &mut eframe::WgpuConfiguration) -> Arc<AtomicUsize> {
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

pub(super) struct Deadline {
    expires: Instant,
    occluded_frames: usize,
}

impl Deadline {
    pub(super) fn new(occluded_frames: usize) -> Self {
        Self {
            expires: Instant::now() + TIMEOUT,
            occluded_frames,
        }
    }

    pub(super) fn expired(&self) -> bool {
        Instant::now() >= self.expires
    }

    pub(super) fn error(&self, occluded_frames: usize, capture_requested: bool) -> &'static str {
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
    pub viewport_paths: Vec<PathBuf>,
    pub window_path: Option<PathBuf>,
    bounds: Rect,
    tag: UserData,
    last_request: Instant,
}

impl Capture {
    pub fn request(
        ctx: &Context,
        bounds: Rect,
        viewport_paths: Vec<PathBuf>,
        window_path: Option<PathBuf>,
    ) -> Self {
        let tag = UserData::new(());
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(tag.clone()));
        Self {
            viewport_paths,
            window_path,
            bounds,
            tag,
            last_request: Instant::now(),
        }
    }

    pub fn update(&mut self, ctx: &Context, bounds: Rect) {
        if self.bounds != bounds {
            // A readback for the old layout must never be cropped with new bounds.
            self.bounds = bounds;
            self.tag = UserData::new(());
        } else if self.last_request.elapsed() < Duration::from_millis(500) {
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
        if !self.viewport_paths.is_empty() {
            let image = viewport_image(frame, self.bounds)?;
            for path in &self.viewport_paths {
                write_png(&image, path)?;
            }
        }
        if let Some(path) = &self.window_path {
            write_png(frame, path)?;
        }
        Ok(())
    }
}

pub(super) fn viewport_image(frame: &ColorImage, bounds: Rect) -> io::Result<ColorImage> {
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

fn write_png(image: &ColorImage, path: &Path) -> io::Result<()> {
    let encode = || -> io::Result<Vec<u8>> {
        let [w, h] = image.size.map(u32::try_from);
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(
            &mut bytes,
            w.map_err(io::Error::other)?,
            h.map_err(io::Error::other)?,
        );
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        let rgba: Vec<_> = image
            .pixels
            .iter()
            .flat_map(egui::Color32::to_srgba_unmultiplied)
            .collect();
        writer.write_image_data(&rgba)?;
        writer.finish()?;
        Ok(bytes)
    };
    let bytes =
        encode().map_err(|e| io::Error::other(format!("encoding {}: {e}", path.display())))?;
    std::fs::write(path, bytes)
        .map_err(|e| io::Error::new(e.kind(), format!("writing {}: {e}", path.display())))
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
