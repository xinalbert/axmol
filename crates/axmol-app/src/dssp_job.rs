//! Desktop lifecycle for secondary structure derived from a reference frame.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

use axmol_app::ObjectKey;
use axmol_core::CoordinateFrame;
use axmol_io::ImportResult;

use crate::{
    AxmolApp, LoadedFile,
    representation::dssp::{self, Assignment},
    selection::is_protein_residue,
};

#[derive(Clone, Copy)]
pub(super) enum Action {
    Set(Mode),
    List,
}

impl Action {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Set(Mode::Auto) => "auto",
            Self::Set(Mode::File) => "file",
            Self::Set(Mode::Calculate) => "on",
            Self::List => "list",
        }
    }

    pub(super) fn parse(text: &str) -> Result<Self, String> {
        match text {
            "auto" => Ok(Self::Set(Mode::Auto)),
            "" | "on" => Ok(Self::Set(Mode::Calculate)),
            "file" | "off" => Ok(Self::Set(Mode::File)),
            "list" => Ok(Self::List),
            _ => Err("usage: dssp auto|on|file|list".into()),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Auto,
    File,
    Calculate,
}

impl Mode {
    const ALL: [Self; 3] = [Self::Auto, Self::File, Self::Calculate];

    const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::File => "File annotations",
            Self::Calculate => "Calculate DSSP",
        }
    }
}

pub(super) struct State {
    mode: Mode,
    records: Vec<Record>,
}

struct Record {
    auto: bool,
    trajectory: bool,
    generation: Arc<()>,
    cached: Option<Completed>,
}

impl Record {
    fn invalidate(&mut self) {
        self.generation = Arc::new(());
        self.cached = None;
    }
}

impl State {
    pub(super) fn new(result: &ImportResult) -> Self {
        Self {
            mode: Mode::Auto,
            records: result
                .structures()
                .iter()
                .map(|structure| Record {
                    auto: structure.secondary_structure().is_empty()
                        && structure
                            .topology()
                            .residues()
                            .iter()
                            .any(|residue| is_protein_residue(residue.name())),
                    trajectory: structure.frame_count() > 1,
                    generation: Arc::new(()),
                    cached: None,
                })
                .collect(),
        }
    }

    pub(super) fn refresh(&mut self, result: &ImportResult) {
        let mode = self.mode;
        *self = Self::new(result);
        self.mode = mode;
    }

    pub(super) fn for_result(&self, result: &ImportResult) -> Self {
        let mut next = Self::new(result);
        next.mode = self.mode;
        next
    }

    fn enabled(&self, record: usize) -> bool {
        match self.mode {
            Mode::Auto => self.records[record].auto,
            Mode::File => false,
            Mode::Calculate => true,
        }
    }

    pub(super) fn invalidate_record(&mut self, record: usize, frame_count: usize) {
        self.records[record].invalidate();
        self.records[record].trajectory = frame_count > 1;
    }

    pub(super) fn assignment(
        &self,
        record: usize,
        object: ObjectKey,
        frame: &CoordinateFrame,
    ) -> Option<&Assignment> {
        self.enabled(record)
            .then(|| self.current(record, object, frame)?.result.as_ref().ok())
            .flatten()
    }

    fn current(
        &self,
        index: usize,
        object: ObjectKey,
        frame: &CoordinateFrame,
    ) -> Option<&Completed> {
        let record = &self.records[index];
        record.cached.as_ref().filter(|cached| {
            cached.target.object == object
                && (record.trajectory || std::ptr::eq(frame, cached.target.frame.as_ref()))
        })
    }
}

#[derive(Clone)]
struct Target {
    object: ObjectKey,
    frame: Arc<CoordinateFrame>,
    index: usize,
    generation: Arc<()>,
}

impl Target {
    fn file<'a>(&self, app: &'a AxmolApp) -> Option<&'a LoadedFile> {
        app.displayed_objects().map(|(file, _)| file).find(|file| {
            file.identity()
                .is_some_and(|(object, _)| object == self.object)
        })
    }

    fn is_current(&self, app: &AxmolApp) -> bool {
        let Some(file) = self.file(app) else {
            return false;
        };
        let Some((record, _)) = file.active else {
            return false;
        };
        let record = &file.dssp.records[record];
        Arc::ptr_eq(&record.generation, &self.generation)
            && (record.trajectory
                || app
                    .document
                    .object(self.object)
                    .is_ok_and(|object| std::ptr::eq(object.frame(), self.frame.as_ref())))
    }

    fn is_needed(&self, app: &AxmolApp) -> bool {
        self.is_current(app)
            && self.file(app).is_some_and(|file| {
                app.needs_dssp(file)
                    && file
                        .active
                        .is_some_and(|(record, _)| file.dssp.enabled(record))
            })
    }
}

struct Completed {
    target: Target,
    result: Result<Assignment, String>,
}

pub(super) struct Job {
    target: Target,
    cancel: Arc<AtomicBool>,
    result: mpsc::Receiver<Result<Assignment, String>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl AxmolApp {
    fn dssp_state(&self) -> Option<&State> {
        self.loaded.as_ref().map(|file| &file.dssp)
    }

    fn dssp_enabled(&self) -> bool {
        self.loaded.as_ref().is_some_and(|file| {
            file.active
                .is_some_and(|(record, _)| file.dssp.enabled(record))
        })
    }

    pub(super) fn dssp_pending(&self) -> bool {
        self.pending_dssp_file().is_some()
    }

    // The active source also needs an answer for `dssp list` when hidden.
    // Other hidden sources are deferred until they become visible or active.
    fn needs_dssp(&self, file: &LoadedFile) -> bool {
        self.loaded
            .as_ref()
            .is_some_and(|active| active.node == file.node)
            || self.object_tree.visible(file.node)
    }

    fn pending_dssp_file(&self) -> Option<&LoadedFile> {
        self.displayed_objects().map(|(file, _)| file).find(|file| {
            let (Some((record, _)), Some((object, _))) = (file.active, file.identity()) else {
                return false;
            };
            self.needs_dssp(file)
                && file.dssp.enabled(record)
                && self.document.object(object).is_ok_and(|object| {
                    file.dssp
                        .current(record, object.key(), object.frame())
                        .is_none()
                })
        })
    }

    fn dssp_current(&self) -> Option<&Completed> {
        let file = self.loaded.as_ref()?;
        file.dssp
            .current(file.active?.0, file.identity()?.0, self.active_frame()?)
    }

    pub(super) fn dssp_assignment(&self) -> Option<&Assignment> {
        let file = self.loaded.as_ref()?;
        file.dssp
            .assignment(file.active?.0, file.identity()?.0, self.active_frame()?)
    }

    pub(super) fn set_dssp(&mut self, action: Action) -> Result<(), String> {
        let Action::Set(mode) = action else {
            return self.list_dssp();
        };
        let file = self.loaded.as_mut().ok_or("load a molecule first")?;
        file.dssp.mode = mode;
        if let Some((index, _)) = file.active
            && file.dssp.enabled(index)
        {
            let record = &mut file.dssp.records[index];
            if mode == Mode::Calculate
                || record
                    .cached
                    .as_ref()
                    .is_some_and(|cached| cached.result.is_err())
            {
                record.invalidate();
            }
        }
        self.backbone = None;
        self.invalidate_geometry();
        if !self.dssp_enabled() {
            self.say("secondary structure: file annotations");
        } else if self.dssp_current().is_none() {
            self.say("secondary structure: calculating DSSP for the active frame");
        }
        Ok(())
    }

    pub(super) fn dssp_controls(&mut self, ui: &mut egui::Ui) {
        let Some(state) = self.dssp_state() else {
            return;
        };
        let current = state.mode;
        let mut mode = current;
        egui::ComboBox::from_label("Secondary structure")
            .selected_text(current.label())
            .show_ui(ui, |ui| {
                for option in Mode::ALL {
                    ui.selectable_value(&mut mode, option, option.label());
                }
            })
            .response
            .on_hover_text("Auto uses file annotations or calculates DSSP once per trajectory. Choose Calculate DSSP to use the displayed frame as the new reference.");
        if mode != current {
            self.submit(crate::Command::Dssp(Action::Set(mode)));
            ui.ctx().request_repaint();
        }
    }

    fn list_dssp(&mut self) -> Result<(), String> {
        let answer = self
            .dssp_current()
            .filter(|_| self.dssp_enabled())
            .ok_or("no DSSP assignment for the active record")?;
        let assignment = answer.result.as_ref().map_err(String::as_str)?;
        let reference_frame = answer.target.index + 1;
        let topology = self
            .active_structure()
            .ok_or("load a molecule first")?
            .topology();
        let lines: Vec<_> = topology
            .residues()
            .iter()
            .filter_map(|residue| {
                let code = assignment.describe(residue.key())?;
                let chain = topology.chain(residue.chain())?;
                let chain = chain
                    .auth_asym_id()
                    .or_else(|| chain.label_asym_id())
                    .unwrap_or("-");
                let number = residue
                    .auth_sequence()
                    .or_else(|| residue.label_sequence())
                    .map_or_else(
                        || residue.key().get().to_string(),
                        |number| number.raw().to_owned(),
                    );
                let insertion = residue.insertion_code().unwrap_or("");
                Some(format!(
                    "DSSP {chain} {number}{insertion} {} {code}",
                    residue.name()
                ))
            })
            .collect();
        self.say(format!("DSSP reference frame {reference_frame}"));
        for line in lines {
            self.say(line);
        }
        Ok(())
    }

    pub(super) fn update_dssp(&mut self) {
        if let Some(job) = &self.dssp_job {
            let accept = job.target.is_needed(self) && !job.cancel.load(Ordering::Relaxed);
            if !accept {
                job.cancel.store(true, Ordering::Relaxed);
            }
            let result = match job.result.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err("DSSP worker ended unexpectedly".into())
                }
            };
            if let Some(job) = self.dssp_job.take()
                && accept
            {
                self.store_dssp(Completed {
                    target: job.target.clone(),
                    result,
                });
            }
        }
        if let Some(file) = self.pending_dssp_file()
            && let (Some((object, _)), Some((record, index))) = (file.identity(), file.active)
            && let Ok(document_object) = self.document.object(object)
        {
            let target = Target {
                object,
                frame: document_object.shared_frame(),
                index,
                generation: Arc::clone(&file.dssp.records[record].generation),
            };
            let topology = document_object.shared_topology();
            let frame = Arc::clone(&target.frame);
            let terminated = file.result.structures()[record]
                .chain_terminations(index)
                .to_vec();
            let cancel = Arc::new(AtomicBool::new(false));
            let worker_cancel = Arc::clone(&cancel);
            let (sender, result) = mpsc::channel();
            let spawned = thread::Builder::new()
                .name("axmol-dssp".into())
                .spawn(move || {
                    let _ = sender.send(dssp::calculate(
                        &topology,
                        &frame,
                        &terminated,
                        &worker_cancel,
                    ));
                });
            match spawned {
                Ok(_) => {
                    self.dssp_job = Some(Job {
                        target,
                        cancel,
                        result,
                    });
                }
                Err(error) => self.store_dssp(Completed {
                    target,
                    result: Err(error.to_string()),
                }),
            }
        }
    }

    fn store_dssp(&mut self, answer: Completed) {
        if !answer.target.is_current(self) {
            return;
        }
        let object = answer.target.object;
        let (file, backbone) = if let Some(file) = self
            .loaded
            .as_mut()
            .filter(|file| file.identity().is_some_and(|(key, _)| key == object))
        {
            (file, &mut self.backbone)
        } else if let Some(entry) = self
            .other_objects
            .iter_mut()
            .find(|entry| entry.file.identity().is_some_and(|(key, _)| key == object))
        {
            (&mut entry.file, &mut entry.backbone)
        } else {
            return;
        };
        let Some((record, _)) = file.active else {
            return;
        };
        let frame = answer.target.index;
        let message = match &answer.result {
            Ok(assignment) => format!(
                "DSSP {}: record {}, frame {}, {} assigned residues (object {}, {:?})",
                assignment.version,
                record + 1,
                frame + 1,
                assignment.assigned_count(),
                object.get(),
                file.name
            ),
            Err(error) => format!(
                "DSSP failed for record {}, frame {} (object {}, {:?}): {error}; showing file annotations",
                record + 1,
                frame + 1,
                object.get(),
                file.name
            ),
        };
        file.dssp.records[record].cached = Some(answer);
        *backbone = None;
        self.invalidate_geometry();
        self.say(message);
    }
}

#[cfg(test)]
mod tests;
