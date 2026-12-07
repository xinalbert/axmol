//! Bounded trajectory prefetch and desktop playback.

use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use axmol_app::ObjectKey;
use axmol_core::{CoordinateFrame, Topology};
use axmol_io::{TrajectoryFormat, TrajectorySource};

use crate::AxmolApp;

const MAX_FPS: u32 = 60;

#[derive(Clone, Copy)]
pub(super) enum PlaybackCommand {
    Play(u32),
    Pause,
}

type FrameResult = Result<Arc<CoordinateFrame>, String>;

struct ReadRequest {
    source: Arc<TrajectorySource>,
    topology: Arc<Topology>,
    frame: usize,
    reply: mpsc::Sender<FrameResult>,
    repaint: egui::Context,
}

impl ReadRequest {
    fn run(self) {
        let result = self
            .source
            .load_indexed_frame(self.frame, &self.topology)
            .ok_or_else(|| "no indexed trajectory attached".to_string())
            .and_then(|frame| frame.map_err(|error| error.to_string()));
        let _ = self.reply.send(result);
        self.repaint.request_repaint();
    }
}

struct PendingRead {
    reply: mpsc::Receiver<FrameResult>,
    obsolete: bool,
}

struct Playing {
    object: ObjectKey,
    record: usize,
    next: usize,
    due: Instant,
    interval: Duration,
    source: Arc<TrajectorySource>,
    topology: Arc<Topology>,
}

struct ReadyFrame {
    record: usize,
    index: usize,
    coordinates: Arc<CoordinateFrame>,
}

pub(super) struct Playback {
    fps: u32,
    playing: Option<Playing>,
    worker: Option<mpsc::SyncSender<ReadRequest>>,
    pending: Option<PendingRead>,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            fps: 10,
            playing: None,
            worker: None,
            pending: None,
        }
    }
}

impl Playback {
    pub(super) fn is_playing(&self) -> bool {
        self.playing.is_some()
    }

    pub(super) fn pause(&mut self) -> Option<TrajectoryFormat> {
        if let Some(pending) = &mut self.pending {
            pending.obsolete = true;
        }
        self.playing.take().map(|playing| playing.source.format())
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
        let request = ReadRequest {
            source: Arc::clone(&playing.source),
            topology: Arc::clone(&playing.topology),
            frame: playing.next,
            reply,
            repaint: ctx.clone(),
        };
        self.worker()?
            .try_send(request)
            .map_err(|_| "trajectory reader unavailable")?;
        self.pending = Some(PendingRead {
            reply: receiver,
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
        {
            ctx.request_repaint_after(delay);
            if self
                .pending
                .as_ref()
                .is_some_and(|pending| !pending.obsolete)
            {
                return Ok(None);
            }
        }
        let mut ready = None;
        if let Some(pending) = &self.pending {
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
                // Reset after a full missed interval without skipping a frame.
                playing.due += playing.interval;
                if playing.due <= now {
                    playing.due = now + playing.interval;
                }
                if playing.next == playing.source.frame_count() {
                    self.playing = None;
                }
            }
        }
        self.prefetch(ctx)?;
        if let Some(playing) = &self.playing {
            ctx.request_repaint_after(playing.due.saturating_duration_since(now));
        }
        Ok(ready)
    }
}

impl AxmolApp {
    pub(super) fn playback_command(&mut self, command: PlaybackCommand) -> Result<(), String> {
        let fps = match command {
            PlaybackCommand::Play(fps) => fps,
            PlaybackCommand::Pause => {
                if let Some(format) = self.playback.pause() {
                    self.say(format!("{format} playback paused"));
                }
                return Ok(());
            }
        };
        if !(1..=MAX_FPS).contains(&fps) {
            return Err(format!("playback rate must be 1–{MAX_FPS} FPS"));
        }
        let file = self.loaded.as_ref().ok_or("attach a trajectory first")?;
        let (record, frame) = file.active.ok_or("attach a trajectory first")?;
        let (object, _) = file.identity().ok_or("no active topology")?;
        let source = file.result.structures()[record]
            .trajectory_source()
            .filter(|source| source.is_indexed() && source.frame_count() > 1)
            .ok_or("playback requires an attached trajectory with at least two frames")?;
        let topology = self
            .document
            .object(object)
            .map_err(|error| error.to_string())?;
        let format = source.format();
        let next = (frame + 1) % source.frame_count();
        let interval = Duration::from_secs_f64(1.0 / f64::from(fps));
        self.playback.pause();
        self.playback.fps = fps;
        self.playback.playing = Some(Playing {
            object,
            record,
            next,
            due: Instant::now() + interval,
            interval,
            source: Arc::new(source.clone()),
            topology: topology.shared_topology(),
        });
        self.say(format!("{format} playback at {fps} FPS"));
        Ok(())
    }

    pub(super) fn playback_console(&mut self, play: bool, args: &[&str]) -> Result<(), String> {
        let command = match (play, args) {
            (true, ["fps", value]) => {
                self.playback.fps = value
                    .parse()
                    .ok()
                    .filter(|value| (1..=MAX_FPS).contains(value))
                    .ok_or_else(|| format!("usage: play fps <1–{MAX_FPS}>"))?;
                return Ok(());
            }
            (true, []) => PlaybackCommand::Play(self.playback.fps),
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

    pub(super) fn tick_playback(&mut self, ctx: &egui::Context) {
        let format = self
            .playback
            .playing
            .as_ref()
            .map(|playing| playing.source.format());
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
                if let Some(format) = format.filter(|_| !self.playback.is_playing()) {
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
            let label = format.map_or_else(|| "trajectory".into(), |format| format.to_string());
            self.say(format!("{label} playback stopped: {error}"));
        }
    }

    pub(super) fn playback_controls(&mut self, ui: &mut egui::Ui) {
        if !self
            .active_structure()
            .and_then(axmol_io::ImportedStructure::trajectory_source)
            .is_some_and(|source| source.is_indexed() && source.frame_count() > 1)
        {
            return;
        }
        let Some((_, frame)) = self.loaded.as_ref().and_then(|file| file.active) else {
            return;
        };
        let playing = self.playback.is_playing();
        ui.horizontal(|ui| {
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
                    self.run_command(&format!("play {}", self.playback.fps));
                }
                ui.ctx().request_repaint();
            }
            let response = ui.add_enabled(
                !playing,
                egui::DragValue::new(&mut self.playback.fps)
                    .range(1..=MAX_FPS)
                    .update_while_editing(false)
                    .suffix(" FPS"),
            );
            if response.changed() {
                self.log_control(&response, format!("play fps {}", self.playback.fps));
            }
        });
    }
}

#[cfg(test)]
mod tests;
