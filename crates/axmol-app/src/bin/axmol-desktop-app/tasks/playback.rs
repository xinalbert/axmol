//! Bounded trajectory prefetch and desktop playback.

use std::thread;
use std::time::{Duration, Instant};
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

use axmol_app::ObjectKey;
use axmol_core::CoordinateFrame;
use axmol_io::ImportedStructure;

use crate::AxmolApp;

const APPLIED_RATE_WINDOW: usize = 16;

#[derive(Clone, Copy)]
pub(crate) enum RateSetting {
    Fps,
    Delay,
}

/// Wall-clock playback targets, independent of simulation timestamps and rendering Hz.
#[derive(Clone, Copy)]
pub(crate) struct PlaybackRate {
    fps: f32,
    delay_ms: f32,
}

impl Default for PlaybackRate {
    fn default() -> Self {
        Self {
            fps: 30.0,
            delay_ms: 30.0,
        }
    }
}

impl PlaybackRate {
    pub(crate) fn value(self, setting: RateSetting) -> f32 {
        match setting {
            RateSetting::Fps => self.fps,
            RateSetting::Delay => self.delay_ms,
        }
    }

    fn with(self, setting: RateSetting, value: f32) -> Result<Self, String> {
        if !value.is_finite() {
            return Err("playback rate and delay must be finite numbers".into());
        }
        let mut rate = self;
        match setting {
            RateSetting::Fps => rate.fps = value,
            RateSetting::Delay => rate.delay_ms = value,
        }
        rate.interval()?;
        Ok(rate)
    }

    fn interval(self) -> Result<Duration, String> {
        // PyMOL: positive movie_fps overrides movie_delay (milliseconds),
        // zero selects the delay, and negative movie_fps means full speed.
        let seconds = if self.fps > 0.0 {
            1.0 / f64::from(self.fps)
        } else if self.fps < 0.0 {
            0.0
        } else {
            (f64::from(self.delay_ms) / 1000.0).max(0.0)
        };
        let interval =
            Duration::try_from_secs_f64(seconds).map_err(|_| "playback interval is too large")?;
        if Instant::now().checked_add(interval).is_none() {
            return Err("playback interval is too large".into());
        }
        Ok(interval)
    }

    fn caption(self) -> String {
        if self.fps > 0.0 {
            format!("target {} FPS", self.fps)
        } else if self.fps < 0.0 || self.delay_ms <= 0.0 {
            "full speed".into()
        } else {
            format!("target {} ms/frame (movie_delay)", self.delay_ms)
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum PlaybackCommand {
    Play(f32),
    Rate(RateSetting, f32),
    Pause,
}

type FrameResult = Result<Arc<CoordinateFrame>, String>;

struct ReadRequest {
    source: Arc<ImportedStructure>,
    frame: usize,
    reply: mpsc::Sender<FrameResult>,
    repaint: egui::Context,
    waiting_or_finished: Arc<AtomicBool>,
}

impl ReadRequest {
    fn run(self) {
        let result = self
            .source
            .load_frame(self.frame)
            .map_err(|error| error.to_string());
        if self.reply.send(result).is_ok() && self.waiting_or_finished.swap(true, Ordering::AcqRel)
        {
            self.repaint.request_repaint();
        }
    }
}

struct PendingRead {
    reply: mpsc::Receiver<FrameResult>,
    waiting_or_finished: Arc<AtomicBool>,
    obsolete: bool,
}

struct Playing {
    object: ObjectKey,
    record: usize,
    next: usize,
    due: Instant,
    interval: Duration,
    label: String,
    source: Arc<ImportedStructure>,
}

struct ReadyFrame {
    record: usize,
    index: usize,
    coordinates: Arc<CoordinateFrame>,
}

pub(crate) struct Playback {
    pub(crate) rate: PlaybackRate,
    applied_frames: VecDeque<Instant>,
    applied_fps: Option<f32>,
    playing: Option<Playing>,
    worker: Option<mpsc::SyncSender<ReadRequest>>,
    pending: Option<PendingRead>,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            rate: PlaybackRate::default(),
            applied_frames: VecDeque::with_capacity(APPLIED_RATE_WINDOW),
            applied_fps: None,
            playing: None,
            worker: None,
            pending: None,
        }
    }
}

impl Playback {
    pub(crate) fn applied_fps(&self) -> Option<f32> {
        self.applied_fps
    }

    fn reset_applied_rate(&mut self) {
        self.applied_frames.clear();
        self.applied_fps = None;
    }

    fn record_applied_frame(&mut self, now: Instant) {
        if let Some(previous) = self.applied_frames.back()
            && now <= *previous
        {
            return;
        }
        self.applied_frames.push_back(now);
        if self.applied_frames.len() > APPLIED_RATE_WINDOW {
            self.applied_frames.pop_front();
        }
        if self.applied_frames.len() > 1
            && let Some(first) = self.applied_frames.front()
        {
            let elapsed = now.duration_since(*first);
            if !elapsed.is_zero()
                && let Ok(interval_count) = u16::try_from(self.applied_frames.len() - 1)
            {
                self.applied_fps = Some(f32::from(interval_count) / elapsed.as_secs_f32());
            }
        }
    }

    pub(crate) fn set_rate(&mut self, setting: RateSetting, value: f32) -> Result<(), String> {
        let rate = self.rate.with(setting, value)?;
        let interval = rate.interval()?;
        let next_due = if self
            .playing
            .as_ref()
            .is_some_and(|playing| playing.interval != interval)
        {
            Some(
                Instant::now()
                    .checked_add(interval)
                    .ok_or("playback interval is too large")?,
            )
        } else {
            None
        };
        self.rate = rate;
        if let (Some(playing), Some(due)) = (&mut self.playing, next_due) {
            // Keep the current frame and outstanding read when changing speed.
            playing.interval = interval;
            playing.due = due;
            self.reset_applied_rate();
        }
        Ok(())
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.playing.is_some()
    }

    pub(crate) fn pause(&mut self) -> Option<String> {
        if let Some(pending) = &mut self.pending {
            pending.obsolete = true;
        }
        self.playing.take().map(|playing| playing.label)
    }

    fn worker(&mut self) -> Result<&mpsc::SyncSender<ReadRequest>, String> {
        if self.worker.is_none() {
            let (sender, receiver) = mpsc::sync_channel::<ReadRequest>(1);
            thread::Builder::new()
                .name("axmol-trajectory".into())
                .spawn(move || {
                    while let Ok(request) = receiver.recv() {
                        request.run();
                    }
                })
                .map_err(|error| format!("could not start trajectory reader: {error}"))?;
            self.worker = Some(sender);
        }
        self.worker
            .as_ref()
            .ok_or_else(|| "trajectory reader unavailable".into())
    }

    fn prefetch(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let Some(playing) = &self.playing else {
            return Ok(());
        };
        let (reply, receiver) = mpsc::channel();
        let waiting_or_finished = Arc::new(AtomicBool::new(false));
        let request = ReadRequest {
            source: Arc::clone(&playing.source),
            frame: playing.next,
            reply,
            repaint: ctx.clone(),
            waiting_or_finished: Arc::clone(&waiting_or_finished),
        };
        self.worker()?
            .try_send(request)
            .map_err(|_| "trajectory reader unavailable")?;
        self.pending = Some(PendingRead {
            reply: receiver,
            waiting_or_finished,
            obsolete: false,
        });
        Ok(())
    }

    fn poll(
        &mut self,
        ctx: &egui::Context,
        now: Instant,
        active: Option<(ObjectKey, usize)>,
    ) -> Result<Option<ReadyFrame>, String> {
        if self
            .playing
            .as_ref()
            .is_some_and(|playing| active != Some((playing.object, playing.record)))
        {
            self.pause();
        }
        if let Some(playing) = &self.playing
            && let Some(delay) = playing.due.checked_duration_since(now)
            && !delay.is_zero()
            && self
                .pending
                .as_ref()
                .is_some_and(|pending| !pending.obsolete)
        {
            repaint_after(ctx, delay);
            return Ok(None);
        }
        let mut ready = None;
        if let Some(pending) = &self.pending {
            // If the read finishes after this poll, its worker must wake the UI.
            // If it already finished, the acquire observes the published result.
            pending.waiting_or_finished.swap(true, Ordering::AcqRel);
            let result = match pending.reply.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return Ok(None),
                Err(mpsc::TryRecvError::Disconnected) => Err("trajectory reader stopped".into()),
            };
            let current = !pending.obsolete;
            self.pending = None;
            if current && let Some(playing) = &mut self.playing {
                ready = Some(ReadyFrame {
                    record: playing.record,
                    index: playing.next,
                    coordinates: result?,
                });
                playing.next += 1;
                // Keep the requested cadence across ordinary event-loop delays.
                // After a slow frame, start a fresh cadence immediately. Adding
                // another full wait here would unnecessarily halve slow playback.
                playing.due = playing
                    .due
                    .checked_add(playing.interval)
                    .ok_or("playback interval is too large")?
                    .max(now);
                if playing.next == playing.source.frame_count() {
                    self.playing = None;
                }
            }
        }
        self.prefetch(ctx)?;
        if let Some(playing) = &self.playing {
            repaint_after(
                ctx,
                playing
                    .due
                    .saturating_duration_since(Instant::now().max(now)),
            );
        }
        Ok(ready)
    }
}

fn repaint_after(ctx: &egui::Context, delay: Duration) {
    if delay.is_zero() {
        ctx.request_repaint();
    } else {
        // egui subtracts a predicted refresh period from delayed repaint requests.
        // Playback polls an absolute deadline, so an early repaint only repeats the old frame.
        let predicted = ctx.input(|input| input.predicted_dt);
        let predicted = Duration::try_from_secs_f32(predicted).unwrap_or_default();
        ctx.request_repaint_after(delay.saturating_add(predicted));
    }
}

impl AxmolApp {
    pub(crate) fn playback_command(&mut self, command: PlaybackCommand) -> Result<(), String> {
        let fps = match command {
            PlaybackCommand::Play(fps) => fps,
            PlaybackCommand::Rate(setting, value) => {
                return self.playback.set_rate(setting, value);
            }
            PlaybackCommand::Pause => {
                if let Some(format) = self.playback.pause() {
                    self.say(format!("{format} playback paused"));
                }
                return Ok(());
            }
        };
        let rate = self.playback.rate.with(RateSetting::Fps, fps)?;
        let interval = rate.interval()?;
        let due = Instant::now()
            .checked_add(interval)
            .ok_or("playback interval is too large")?;
        let file = self.loaded.as_ref().ok_or("attach a trajectory first")?;
        let (record, frame) = file.active.ok_or("attach a trajectory first")?;
        let (object, _) = file.identity().ok_or("no active topology")?;
        let source = &file.result.structures()[record];
        if source.frame_count() < 2 {
            return Err("playback requires at least two coordinate frames".into());
        }
        let format = source.trajectory_source().map_or_else(
            || "coordinate".to_string(),
            |source| source.format().to_string(),
        );
        let next = (frame + 1) % source.frame_count();
        self.playback.pause();
        self.playback.reset_applied_rate();
        self.playback.rate = rate;
        self.playback.playing = Some(Playing {
            object,
            record,
            next,
            due,
            interval,
            label: format.clone(),
            source: Arc::new(source.clone()),
        });
        self.say(format!("{format} playback: {}", rate.caption()));
        Ok(())
    }

    pub(crate) fn playback_console(&mut self, play: bool, args: &[&str]) -> Result<(), String> {
        let command = match (play, args) {
            (true, ["fps", value]) => {
                let fps = value
                    .parse()
                    .map_err(|_| "usage: play fps <number; negative = full speed>")?;
                PlaybackCommand::Rate(RateSetting::Fps, fps)
            }
            (true, []) => PlaybackCommand::Play(self.playback.rate.fps),
            (true, [fps]) => PlaybackCommand::Play(fps.parse().map_err(|_| "usage: play [fps]")?),
            (false, []) => PlaybackCommand::Pause,
            (false, [frame]) => {
                let is_displayed = self
                    .loaded
                    .as_ref()
                    .and_then(|file| file.active)
                    .is_some_and(|(_, index)| frame.parse::<usize>() == Ok(index + 1));
                if !is_displayed {
                    self.handle_record_command("frame", Some(frame))?;
                }
                PlaybackCommand::Pause
            }
            (true, _) => return Err("usage: play [fps]".into()),
            (false, _) => return Err("usage: pause [frame number starting at 1]".into()),
        };
        self.playback_command(command)
    }

    pub(crate) fn tick_playback(&mut self, ctx: &egui::Context) {
        let format = self
            .playback
            .playing
            .as_ref()
            .map(|playing| playing.label.clone());
        let active = self
            .loaded
            .as_ref()
            .and_then(|file| Some((file.identity()?.0, file.active?.0)));
        let result = self
            .playback
            .poll(ctx, Instant::now(), active)
            .and_then(|ready| {
                let Some(ready) = ready else { return Ok(()) };
                self.apply_record_frame(
                    ready.record,
                    ready.index,
                    &ready.coordinates,
                    crate::FrameChange::Silent,
                )?;
                self.playback.record_applied_frame(Instant::now());
                if let Some(format) = format.as_ref().filter(|_| !self.playback.is_playing()) {
                    self.say(format!(
                        "{format} playback finished at frame {}",
                        ready.index + 1
                    ));
                }
                Ok(())
            });
        if let Err(error) = result {
            self.playback.pause();
            ctx.request_repaint();
            let label = format.unwrap_or_else(|| "trajectory".into());
            self.say(format!("{label} playback stopped: {error}"));
        }
    }

    pub(crate) fn playback_controls(&mut self, ui: &mut egui::Ui) {
        if self
            .active_structure()
            .is_none_or(|structure| structure.frame_count() <= 1)
        {
            return;
        }
        let Some((_, frame)) = self.loaded.as_ref().and_then(|file| file.active) else {
            return;
        };
        let playing = self.playback.is_playing();
        ui.horizontal_wrapped(|ui| {
            let (symbol, caption) = if playing {
                ("\u{23f8}", "Pause trajectory")
            } else {
                ("\u{25b6}", "Play trajectory")
            };
            let response = ui
                .add(egui::Button::new(symbol).min_size(egui::vec2(28.0, 20.0)))
                .on_hover_text(caption);
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, caption));
            if response.clicked() {
                if playing {
                    self.run_command(&format!("pause {}", frame + 1));
                } else {
                    self.run_command(&format!("play {}", self.playback.rate.fps));
                }
                ui.ctx().request_repaint();
            }
            let mut fps = self.playback.rate.fps;
            let response = ui.add(
                egui::DragValue::new(&mut fps)
                    .speed(0.5)
                    .max_decimals(3)
                    .update_while_editing(false)
                    .prefix("Target ")
                    .suffix(" FPS"),
            ).on_hover_text("Target coordinate frames per second of playback. Enter 0 to use movie_delay in milliseconds, or a negative number for full speed.");
            if response.changed() {
                match self.playback_command(PlaybackCommand::Rate(RateSetting::Fps, fps)) {
                    Ok(()) => {
                        self.log_control(&response, format!("play fps {fps}"));
                        ui.ctx().request_repaint();
                    }
                    Err(error) => self.say(error),
                }
            }
            let applied = self
                .playback
                .applied_fps()
                .map_or_else(|| "Applied — FPS".to_string(), |fps| format!("Applied {fps:.1} FPS"));
            ui.label(applied).on_hover_text(
                "Recent rate of coordinate updates in the viewer, in frames per second.",
            );
        });
    }
}

#[cfg(test)]
mod tests;
