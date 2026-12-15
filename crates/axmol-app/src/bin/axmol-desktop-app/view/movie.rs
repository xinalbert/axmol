//! Desktop trajectory video export using an isolated snapshot of the scene.

mod camera;
mod ffmpeg;

use std::{
    io::Write as _,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axmol_io::ImportedStructure;
use tempfile::TempPath;

use crate::{
    AxmolApp, Camera, Molecule, Representation, Style,
    gpu::offscreen::{Image, MAX_EDGE, Offscreen, validate_size},
    jobs::{Cancellation, Job},
    render_data::{Geometry, RenderObject, SurfaceLayer},
    representation::{Backbone, dssp::Assignment},
    session::CameraRow,
    volume::Volume,
};

pub(crate) const HELP: &str = "export_video PATH.mp4 [--first N --last N --stride N] [--hold-start N --hold-end N] [--keyframes on|off] [--fps FPS] [--width W --height H] [--ffmpeg PATH]";

#[derive(Clone, Copy)]
struct FrameRange {
    first: usize,
    last: usize,
    stride: usize,
    hold_start: usize,
    hold_end: usize,
}

impl FrameRange {
    fn source_count(self) -> usize {
        self.first.abs_diff(self.last) / self.stride + 1
    }

    fn count(self) -> Option<usize> {
        self.source_count()
            .checked_add(self.hold_start)?
            .checked_add(self.hold_end)
    }

    fn frame(self, offset: usize) -> usize {
        let step = offset
            .saturating_sub(self.hold_start)
            .min(self.source_count() - 1)
            * self.stride;
        if self.first <= self.last {
            self.first + step
        } else {
            self.first - step
        }
    }
}

struct Options {
    path: PathBuf,
    ffmpeg: PathBuf,
    size: [u32; 2],
    fps: [u32; 2],
    range: FrameRange,
    keyframes: bool,
}

impl Options {
    fn parse(words: &[String], frame_count: usize) -> Result<Self, String> {
        let (path, args) = words.split_first().ok_or(HELP)?;
        let path = PathBuf::from(path);
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"))
        {
            return Err("video output path must end in .mp4".into());
        }
        let mut options = Self {
            path,
            ffmpeg: PathBuf::from("ffmpeg"),
            size: [1920, 1080],
            fps: [30, 1],
            range: FrameRange {
                first: 1,
                last: frame_count,
                stride: 1,
                hold_start: 0,
                hold_end: 0,
            },
            keyframes: false,
        };
        if !args.len().is_multiple_of(2) {
            return Err(HELP.into());
        }
        for [key, value] in args.as_chunks::<2>().0 {
            let positive = || format!("{key} requires a positive integer");
            match key.as_str() {
                "--first" => options.range.first = value.parse().map_err(|_| positive())?,
                "--last" => options.range.last = value.parse().map_err(|_| positive())?,
                "--stride" => options.range.stride = value.parse().map_err(|_| positive())?,
                "--hold-start" | "--hold-end" => {
                    let hold = value
                        .parse()
                        .map_err(|_| format!("{key} requires a nonnegative frame count"))?;
                    if key == "--hold-start" {
                        options.range.hold_start = hold;
                    } else {
                        options.range.hold_end = hold;
                    }
                }
                "--keyframes" => {
                    options.keyframes = match value.as_str() {
                        "on" => true,
                        "off" => false,
                        _ => return Err("--keyframes requires on or off".into()),
                    };
                }
                "--width" => options.size[0] = value.parse().map_err(|_| positive())?,
                "--height" => options.size[1] = value.parse().map_err(|_| positive())?,
                "--fps" => options.fps = parse_fps(value)?,
                "--ffmpeg" if !value.is_empty() => options.ffmpeg = PathBuf::from(value),
                _ => return Err(format!("unknown video option {key}")),
            }
        }
        validate_size(options.size)?;
        if options.size.iter().any(|side| !side.is_multiple_of(2)) {
            return Err("H.264 MP4 requires even width and height".into());
        }
        if options.range.stride == 0 {
            return Err("--stride must be positive".into());
        }
        if ![options.range.first, options.range.last]
            .into_iter()
            .all(|index| (1..=frame_count).contains(&index))
        {
            return Err(format!("source frames must be in 1–{frame_count}"));
        }
        Ok(options)
    }
}

fn parse_fps(text: &str) -> Result<[u32; 2], String> {
    let invalid =
        || "--fps requires a positive frame rate, for example 30, 29.97 or 30000/1001".to_owned();
    let (numerator, denominator) = if let Some((num, den)) = text.split_once('/') {
        (
            num.parse().map_err(|_| invalid())?,
            den.parse().map_err(|_| invalid())?,
        )
    } else if let Some((whole, fraction)) = text.split_once('.') {
        let places = u32::try_from(fraction.len()).map_err(|_| invalid())?;
        let denominator = 10_u32.checked_pow(places).ok_or_else(invalid)?;
        let whole: u32 = whole.parse().map_err(|_| invalid())?;
        let fraction: u32 = fraction.parse().map_err(|_| invalid())?;
        let numerator = whole
            .checked_mul(denominator)
            .and_then(|value| value.checked_add(fraction))
            .ok_or_else(invalid)?;
        (numerator, denominator)
    } else {
        (text.parse().map_err(|_| invalid())?, 1)
    };
    if numerator == 0
        || denominator == 0
        || numerator > i32::MAX as u32
        || denominator > i32::MAX as u32
    {
        return Err(invalid());
    }
    Ok([numerator, denominator])
}

struct Object {
    node: u32,
    molecule: Molecule,
    style: Style,
    backbone: Option<Backbone>,
}

impl Object {
    fn view(&self) -> RenderObject<'_> {
        RenderObject {
            node: self.node,
            molecule: &self.molecule,
            style: &self.style,
            backbone: self.backbone.as_ref(),
        }
    }

    fn prepare_backbone(
        &mut self,
        structure: &ImportedStructure,
        index: usize,
        coordinates: &axmol_core::CoordinateFrame,
        assignment: Option<&Assignment>,
    ) -> Result<(), String> {
        if Representation::ALL
            .into_iter()
            .any(|kind| kind.is_backbone() && self.molecule.has_representation(&self.style, kind))
        {
            self.backbone = Some(Backbone::build_styled_frame(
                structure,
                index,
                coordinates,
                &self.molecule,
                assignment,
                self.style.representation_styles.cartoon,
            )?);
        }
        Ok(())
    }
}

struct Scene {
    camera: Camera,
    camera_track: camera::Track,
    center: [f32; 3],
    style: Style,
    volume: Option<Volume>,
    source: ImportedStructure,
    assignment: Option<Assignment>,
    active: Option<Object>,
    others: Vec<Object>,
    surface_layers: Vec<SurfaceLayer>,
}

impl Scene {
    fn snapshot(app: &AxmolApp, options: &Options) -> Result<Self, String> {
        let source = app
            .active_structure()
            .ok_or("load a structure first")?
            .clone();
        let active_node = app.loaded.as_ref().map(|file| file.node);
        let center = app.mol.as_ref().ok_or("no active molecule")?.center;
        let mut scene = Self {
            camera: app.export_camera(options.size),
            camera_track: if options.keyframes {
                app.video_controls.camera_track.clone()
            } else {
                camera::Track::default()
            },
            center,
            style: app.style.clone(),
            volume: app.volume.clone(),
            source,
            assignment: app.dssp_assignment().cloned(),
            active: None,
            others: Vec::new(),
            surface_layers: app.visible_selection_surfaces(),
        };
        scene.camera.target.get_or_insert(center);
        for (file, view) in app.visible_objects() {
            let mut object = Object {
                node: view.node,
                molecule: view.molecule.clone(),
                style: view.style.clone(),
                backbone: None,
            };
            if Some(file.node) == active_node {
                scene.active = Some(object);
            } else if let (Some((record, frame)), Some((key, _))) = (file.active, file.identity()) {
                let coordinates = app
                    .document
                    .object(key)
                    .map_err(|error| error.to_string())?
                    .frame();
                object.prepare_backbone(
                    &file.result.structures()[record],
                    frame,
                    coordinates,
                    file.dssp.assignment(record, key, coordinates),
                )?;
                scene.others.push(object);
            }
        }
        Ok(scene)
    }

    fn set_frame(&mut self, frame: usize) -> Result<(), String> {
        let index = frame - 1;
        if let Some(active) = &mut self.active {
            let data = self
                .source
                .load_frame(index)
                .map_err(|error| error.to_string())?;
            active.molecule.update_frame_positions(&data);
            if !Molecule::reuses_frame_bonds(&self.source) {
                active.molecule.bonds =
                    Molecule::from_record_frame(&self.source, index, &data, &active.molecule.name)
                        .map_err(|error| error.to_string())?
                        .bonds;
            }
            active.prepare_backbone(&self.source, index, &data, self.assignment.as_ref())?;
        }
        Ok(())
    }

    fn produce(
        mut self,
        options: &Options,
        total: usize,
        cancel: &Cancellation,
        completed: &AtomicUsize,
        mut input: std::process::ChildStdin,
    ) -> Result<(), String> {
        let mut renderer = Offscreen::new()?;
        let background = crate::raster::to_u8(self.style.background);
        let [width, height] = options.size.map(camera::dimension);
        let mut previous_frame = None;
        for index in 0..total {
            cancel.check()?;
            let frame = options.range.frame(index);
            if previous_frame != Some(frame) {
                self.set_frame(frame)
                    .map_err(|error| format!("video source frame {frame}: {error}"))?;
                previous_frame = Some(frame);
            }
            let camera = self
                .camera_track
                .sample(index + 1)
                .map(|pose| camera::for_viewport(pose, width / height, height));
            let mut pixels = renderer
                .render_rgba(Image {
                    geometry: Geometry(self.active.iter().chain(&self.others).map(Object::view)),
                    surface_layers: &self.surface_layers,
                    camera: camera.as_ref().unwrap_or(&self.camera),
                    style: &self.style,
                    size: options.size,
                    center: self.center,
                    volume: self
                        .volume
                        .as_ref()
                        .map(|volume| (&*volume.grid, volume.level)),
                })
                .map_err(|error| format!("video source frame {frame}: {error}"))?;
            for [red, green, blue, alpha] in pixels.as_chunks_mut::<4>().0 {
                let transparent = 255 - u16::from(*alpha);
                for (channel, background) in [red, green, blue].into_iter().zip(background) {
                    let background = (transparent * u16::from(background) + 127) / 255;
                    *channel = channel.saturating_add(u8::try_from(background).unwrap_or(255));
                }
                *alpha = 255;
            }
            input
                .write_all(&pixels)
                .map_err(|error| format!("writing video frame {} to FFmpeg: {error}", index + 1))?;
            completed.store(index + 1, Ordering::Relaxed);
        }
        Ok(())
    }
}

pub(crate) struct Export {
    job: Job<Result<TempPath, String>>,
    destination: PathBuf,
    completed: Arc<AtomicUsize>,
    total: usize,
}

impl Export {
    pub(crate) fn status(&self) -> (usize, usize) {
        (self.completed.load(Ordering::Relaxed), self.total)
    }

    pub(crate) fn cancel(&self) {
        self.job.cancel();
    }

    pub(crate) fn cancel_and_wait(self) {
        self.job.cancel_and_wait();
    }
}

impl AxmolApp {
    pub(crate) fn export_video(&mut self, text: &str) -> Result<(), String> {
        if self.video_export.is_some() {
            return Err("a video export is already running".into());
        }
        if self.dssp_pending() || self.imports_pending() {
            return Err(
                "wait for scene loading and secondary structure to finish before exporting video"
                    .into(),
            );
        }
        if self.graph_view.visible {
            return Err("video export requires the 3D molecular scene".into());
        }
        let words = axmol_app::commands::parse_line(text)?;
        let frame_count = self
            .active_structure()
            .ok_or("load a structure first")?
            .frame_count();
        let options = Options::parse(&words, frame_count)?;
        let total = options.range.count().ok_or("video frame count overflow")?;
        if options.keyframes && self.video_controls.camera_track.frames().next().is_none() {
            return Err("record a camera keyframe before enabling --keyframes".into());
        }
        let scene = Scene::snapshot(self, &options)?;
        let destination = options.path.clone();
        let completed = Arc::new(AtomicUsize::new(0));
        let progress = Arc::clone(&completed);
        let job = Job::spawn("axmol-video", move |cancel| {
            ffmpeg::encode(
                &options.ffmpeg,
                &options.path,
                options.size,
                options.fps,
                cancel,
                |input| scene.produce(&options, total, cancel, &progress, input),
            )
        })
        .map_err(|error| format!("could not start video export: {error}"))?;
        self.say(format!(
            "exporting {total} frames to {}",
            destination.display()
        ));
        self.video_export = Some(Export {
            job,
            destination,
            completed,
            total,
        });
        Ok(())
    }

    pub(crate) fn update_video_export(&mut self, ctx: &egui::Context) {
        let Some(export) = &self.video_export else {
            return;
        };
        if !export.job.is_finished() {
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        if let Some(export) = self.video_export.take() {
            match export.job.finish() {
                None => self.say("video export cancelled"),
                Some(result) => {
                    let result = result.and_then(|result| result).and_then(|output| {
                        output
                            .persist(&export.destination)
                            .map_err(|error| error.to_string())
                    });
                    match result {
                        Ok(()) => self.say(format!(
                            "saved video {} ({} frames)",
                            export.destination.display(),
                            export.total
                        )),
                        Err(error) => self.fail_video_export(ctx, &error),
                    }
                }
            }
        }
    }

    pub(crate) fn fail_video_export(&mut self, ctx: &egui::Context, error: &str) {
        self.say(format!("video export failed: {error}"));
        if let Some(sender) = self.batch_result.take() {
            let _ = sender.send(Err(error.to_owned()));
            self.commands.clear();
            self.shot = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub(crate) fn movie_command(&mut self, text: &str) -> Result<(), String> {
        let (action, argument) = split_word(text);
        if action == "list" && argument.is_empty() {
            let frames: Vec<_> = self.video_controls.camera_track.frames().collect();
            self.say(format!("camera keyframes: {frames:?}"));
            return Ok(());
        }
        let (frame, payload) = split_word(argument);
        let frame: usize = frame.parse().ok().filter(|frame| *frame > 0).ok_or(
            "usage: movie camera N [POSE] | movie remove N | movie preview N [SOURCE_FRAME] | movie list",
        )?;
        let aspect = self.viewport.aspect_ratio().unwrap_or(1.0);
        let height = self.viewport.pixel_height().unwrap_or(1.0);
        match action {
            "camera" => {
                let pose = if payload.is_empty() {
                    let mut camera = self.cam.clone();
                    camera
                        .target
                        .get_or_insert(self.mol.as_ref().ok_or("load a molecule first")?.center);
                    let pose = camera::from_viewport(camera, aspect, height);
                    let payload = serde_json::to_string(&CameraRow::from(&pose))
                        .map_err(|error| error.to_string())?;
                    self.say(format!("> movie camera {frame} {payload}"));
                    pose
                } else {
                    let pose: CameraRow = serde_json::from_str(payload)
                        .map_err(|error| format!("invalid camera keyframe: {error}"))?;
                    pose.validate()?;
                    pose.restore()
                };
                self.video_controls.camera_track.insert(frame, pose);
                self.video_controls.keyframes = true;
                self.say(format!("recorded camera at video frame {frame}"));
            }
            "remove" if payload.is_empty() => {
                if !self.video_controls.camera_track.remove(frame) {
                    return Err(format!("no camera keyframe at video frame {frame}"));
                }
                if self.video_controls.camera_track.frames().next().is_none() {
                    self.video_controls.keyframes = false;
                }
                self.say(format!("removed camera keyframe at video frame {frame}"));
            }
            "preview" => {
                if !payload.is_empty() {
                    self.playback_console(false, &[payload])?;
                }
                if let Some(pose) = self.video_controls.camera_track.sample(frame) {
                    self.cam = camera::for_viewport(pose, aspect, height);
                }
                self.video_controls.video_frame = frame;
            }
            _ => return Err(format!("unknown movie command {action}")),
        }
        Ok(())
    }
}

fn split_word(text: &str) -> (&str, &str) {
    let (word, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    (word, rest.trim_start())
}

pub(crate) struct Controls {
    open: bool,
    path: String,
    ffmpeg: String,
    first: usize,
    last: usize,
    stride: usize,
    fps: String,
    width: u32,
    height: u32,
    hold_start: usize,
    hold_end: usize,
    video_frame: usize,
    keyframes: bool,
    camera_track: camera::Track,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            open: false,
            path: "trajectory.mp4".into(),
            ffmpeg: String::new(),
            first: 1,
            last: 1,
            stride: 1,
            fps: "30".into(),
            width: 1920,
            height: 1080,
            hold_start: 0,
            hold_end: 0,
            video_frame: 1,
            keyframes: false,
            camera_track: camera::Track::default(),
        }
    }
}

impl Controls {
    fn range(&self) -> FrameRange {
        FrameRange {
            first: self.first,
            last: self.last,
            stride: self.stride,
            hold_start: self.hold_start,
            hold_end: self.hold_end,
        }
    }

    fn draw_export_settings(&mut self, ui: &mut egui::Ui, count: usize) {
        ui.horizontal(|ui| {
            ui.label("MP4 path");
            ui.text_edit_singleline(&mut self.path);
        });
        ui.horizontal(|ui| {
            ui.label("FFmpeg");
            ui.add(egui::TextEdit::singleline(&mut self.ffmpeg).hint_text("Executable on PATH"));
        });
        ui.horizontal(|ui| {
            ui.label("First frame");
            ui.add(egui::DragValue::new(&mut self.first).range(1..=count.max(1)));
            ui.label("Last frame");
            ui.add(egui::DragValue::new(&mut self.last).range(1..=count.max(1)));
            ui.label("Stride");
            ui.add(egui::DragValue::new(&mut self.stride).range(1..=count.max(1)));
        });
        ui.horizontal(|ui| {
            ui.label("Width");
            ui.add(
                egui::DragValue::new(&mut self.width)
                    .range(2..=MAX_EDGE)
                    .speed(2),
            );
            ui.label("Height");
            ui.add(
                egui::DragValue::new(&mut self.height)
                    .range(2..=MAX_EDGE)
                    .speed(2),
            );
            ui.label("FPS");
            ui.add(egui::TextEdit::singleline(&mut self.fps).desired_width(75.0));
        });
        ui.horizontal(|ui| {
            ui.label("Hold start");
            ui.add(egui::DragValue::new(&mut self.hold_start).range(0..=1_000_000));
            ui.label("Hold end");
            ui.add(egui::DragValue::new(&mut self.hold_end).range(0..=1_000_000));
        });
    }
}

fn quote_argument(value: &str) -> String {
    let value = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{value}\"")
}

impl AxmolApp {
    pub(crate) fn open_video_controls(&mut self) {
        self.video_controls.last = self
            .active_structure()
            .map_or(1, ImportedStructure::frame_count)
            .max(1);
        self.video_controls.first = self.video_controls.first.clamp(1, self.video_controls.last);
        self.video_controls.open = true;
    }

    pub(crate) fn draw_video_controls(&mut self, ctx: &egui::Context) {
        if !self.video_controls.open {
            return;
        }
        let count = self
            .active_structure()
            .map_or(0, ImportedStructure::frame_count);
        let mut open = true;
        let draft = &mut self.video_controls;
        let mut start = false;
        let mut cancel = false;
        let mut preview = false;
        let mut record = false;
        let mut remove = false;
        egui::Window::new("Export video")
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                draft.draw_export_settings(ui, count);
                ui.separator();
                let video_count = draft.range().count().unwrap_or(1);
                ui.horizontal(|ui| {
                    ui.label("Video frame");
                    ui.add(egui::DragValue::new(&mut draft.video_frame).range(1..=video_count));
                    preview = ui
                        .add_enabled(count > 0, egui::Button::new("Preview"))
                        .clicked();
                    record = ui
                        .add_enabled(count > 0, egui::Button::new("Record camera"))
                        .clicked();
                    remove = ui
                        .add_enabled(
                            draft
                                .camera_track
                                .frames()
                                .any(|frame| frame == draft.video_frame),
                            egui::Button::new("Remove keyframe"),
                        )
                        .clicked();
                });
                let keys = draft
                    .camera_track
                    .frames()
                    .map(|frame| frame.to_string())
                    .collect::<Vec<_>>();
                if !keys.is_empty() {
                    ui.checkbox(
                        &mut draft.keyframes,
                        format!("Include camera keyframes in export ({})", keys.join(", ")),
                    );
                }
                if let Some(export) = &self.video_export {
                    let (done, total) = export.status();
                    ui.label(format!("{done} / {total} frames sent to FFmpeg"));
                    cancel = ui.button("Cancel export").clicked();
                } else {
                    start = ui
                        .add_enabled(
                            count > 0 && !draft.path.trim().is_empty(),
                            egui::Button::new("Export MP4"),
                        )
                        .clicked();
                }
            });
        draft.open = open;
        if cancel {
            self.run_command("export_video cancel");
        } else if preview {
            let frame = draft.range().frame(draft.video_frame - 1);
            let command = format!("movie preview {} {frame}", draft.video_frame);
            self.run_command(&command);
        } else if record {
            let command = format!("movie camera {}", draft.video_frame);
            self.run_command(&command);
        } else if remove {
            let command = format!("movie remove {}", draft.video_frame);
            self.run_command(&command);
        } else if start {
            let path = quote_argument(draft.path.trim());
            let mut command = format!(
                "export_video {path} --first {} --last {} --stride {} --fps {} --width {} --height {} --hold-start {} --hold-end {} --keyframes {}",
                draft.first,
                draft.last,
                draft.stride,
                draft.fps.trim(),
                draft.width,
                draft.height,
                draft.hold_start,
                draft.hold_end,
                if draft.keyframes { "on" } else { "off" },
            );
            let ffmpeg = draft.ffmpeg.trim();
            if !ffmpeg.is_empty() {
                command.push_str(" --ffmpeg ");
                command.push_str(&quote_argument(ffmpeg));
            }
            self.run_command(&command);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_samples_reverse_stride_and_holds_at_the_sampled_endpoints() {
        let args = axmol_app::commands::parse_line(
            "out.mp4 --first 10 --last 3 --stride 3 --hold-start 1 --hold-end 2 --fps 30000/1001",
        )
        .unwrap();
        let options = Options::parse(&args, 12).unwrap();
        let frames: Vec<_> = (0..options.range.count().unwrap())
            .map(|index| options.range.frame(index))
            .collect();
        assert_eq!(frames, [10, 10, 7, 4, 4, 4]);
        assert_eq!(options.fps, [30000, 1001]);
        assert_eq!(parse_fps("29.97").unwrap(), [2997, 100]);
    }
}
