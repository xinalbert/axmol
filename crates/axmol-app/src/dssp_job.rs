//! Desktop lifecycle for secondary structure derived from the active frame.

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
    AxmolApp,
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
    auto_records: Vec<bool>,
    cached: Option<Completed>,
}

impl State {
    pub(super) fn new(result: &ImportResult) -> Self {
        Self {
            mode: Mode::Auto,
            auto_records: result
                .structures()
                .iter()
                .map(|structure| {
                    structure.secondary_structure().is_empty()
                        && structure
                            .topology()
                            .residues()
                            .iter()
                            .any(|residue| is_protein_residue(residue.name()))
                })
                .collect(),
            cached: None,
        }
    }

    pub(super) fn refresh(&mut self, result: &ImportResult) {
        let mode = self.mode;
        *self = Self::new(result);
        self.mode = mode;
    }

    fn enabled(&self, record: usize) -> bool {
        match self.mode {
            Mode::Auto => self.auto_records[record],
            Mode::File => false,
            Mode::Calculate => true,
        }
    }

    pub(super) fn assignment(
        &self,
        record: usize,
        object: ObjectKey,
        frame: &CoordinateFrame,
    ) -> Option<&Assignment> {
        let cached = self.cached.as_ref()?;
        if self.enabled(record)
            && cached.target.object == object
            && std::ptr::eq(frame, cached.target.frame.as_ref())
        {
            return cached.result.as_ref().ok();
        }
        None
    }
}

struct Target {
    object: ObjectKey,
    frame: Arc<CoordinateFrame>,
}

impl Target {
    fn is_current(&self, app: &AxmolApp) -> bool {
        app.loaded
            .as_ref()
            .and_then(crate::LoadedFile::identity)
            .is_some_and(|(object, _)| object == self.object)
            && app
                .active_frame()
                .is_some_and(|frame| std::ptr::eq(frame, self.frame.as_ref()))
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
        self.dssp_enabled() && self.active_frame().is_some() && self.dssp_current().is_none()
    }

    fn dssp_current(&self) -> Option<&Completed> {
        self.dssp_state()?
            .cached
            .as_ref()
            .filter(|result| result.target.is_current(self))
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
        if file
            .active
            .is_some_and(|(record, _)| file.dssp.enabled(record))
            && file
                .dssp
                .cached
                .as_ref()
                .is_some_and(|cached| cached.result.is_err())
        {
            file.dssp.cached = None;
        }
        self.backbone = None;
        self.invalidate_geometry();
        if !self.dssp_enabled() {
            self.say("secondary structure: file annotations");
        } else if self.dssp_pending() {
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
            .on_hover_text("Auto calculates DSSP for protein records without file annotations.");
        if mode != current {
            self.submit(crate::Command::Dssp(Action::Set(mode)));
            ui.ctx().request_repaint();
        }
    }

    fn list_dssp(&mut self) -> Result<(), String> {
        let assignment = self
            .dssp_assignment()
            .ok_or("no DSSP result for the active frame")?;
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
        for line in lines {
            self.say(line);
        }
        Ok(())
    }

    pub(super) fn update_dssp(&mut self) {
        if let Some(job) = &self.dssp_job {
            let accept = self.dssp_enabled()
                && job.target.is_current(self)
                && !job.cancel.load(Ordering::Relaxed);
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
                let target = Target {
                    object: job.target.object,
                    frame: Arc::clone(&job.target.frame),
                };
                self.store_dssp(Completed { target, result });
            }
        }
        if self.dssp_pending()
            && let (Some(file), Some(structure)) = (self.loaded.as_ref(), self.active_structure())
            && let (Some((object, _)), Some((_, index))) = (file.identity(), file.active)
            && let Ok(document_object) = self.document.object(object)
        {
            let target = Target {
                object,
                frame: document_object.shared_frame(),
            };
            let topology = document_object.shared_topology();
            let frame = Arc::clone(&target.frame);
            let terminated = structure.chain_terminations(index).to_vec();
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
        let Some(file) = &mut self.loaded else { return };
        let Some((record, frame)) = file.active else {
            return;
        };
        let message = match &answer.result {
            Ok(assignment) => format!(
                "DSSP {}: record {}, frame {}, {} assigned residues",
                assignment.version,
                record + 1,
                frame + 1,
                assignment.assigned_count()
            ),
            Err(error) => format!(
                "DSSP failed for record {}, frame {}: {error}; showing file annotations",
                record + 1,
                frame + 1
            ),
        };
        file.dssp.cached = Some(answer);
        self.backbone = None;
        self.invalidate_geometry();
        self.say(message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn auto_uses_file_annotations_and_skips_nonprotein_records() {
        let mut app = AxmolApp::new(None, Vec::new(), None, Arc::new(AtomicUsize::new(0)));
        assert!(
            !app.active_structure()
                .unwrap()
                .secondary_structure()
                .is_empty()
        );
        assert!(!app.dssp_pending());
        app.set_dssp(Action::parse("on").unwrap()).unwrap();
        assert!(app.dssp_pending());
        app.set_dssp(Action::parse("auto").unwrap()).unwrap();
        assert!(!app.dssp_pending());

        app.load_text(
            "HETATM    1  C1  LIG A   1       0.000   0.000   0.000  1.00  0.00           C\nEND\n",
            axmol_io::ImportFormat::Pdb,
            "ligand.pdb",
        );
        assert!(
            app.active_structure()
                .unwrap()
                .secondary_structure()
                .is_empty()
        );
        assert!(!app.dssp_pending());
    }

    #[test]
    fn result_from_previous_frame_cannot_replace_current_result() {
        let mut app = AxmolApp::new(None, Vec::new(), None, Arc::new(AtomicUsize::new(0)));
        app.load_text(
            concat!(
                "MODEL        1\n",
                "ATOM      1  CA  ALA A   1       0.000   0.000   0.000  1.00  0.00           C\n",
                "ENDMDL\nMODEL        2\n",
                "ATOM      1  CA  ALA A   1       0.000   0.000   1.000  1.00  0.00           C\n",
                "ENDMDL\nEND\n",
            ),
            axmol_io::ImportFormat::Pdb,
            "frames.pdb",
        );
        assert!(app.dssp_pending());
        let object = app.loaded.as_ref().unwrap().identity().unwrap().0;
        let frame = app.document.object(object).unwrap().shared_frame();
        let cancel = Arc::new(AtomicBool::new(false));
        let (sender, result) = mpsc::channel();
        app.dssp_job = Some(Job {
            target: Target { object, frame },
            cancel: Arc::clone(&cancel),
            result,
        });

        app.activate_record(0, 1).unwrap();
        app.store_dssp(Completed {
            target: Target {
                object,
                frame: app.document.object(object).unwrap().shared_frame(),
            },
            result: Err("current frame result".into()),
        });
        sender.send(Err("stale frame result".into())).unwrap();
        app.update_dssp();

        assert!(cancel.load(Ordering::Relaxed));
        assert_eq!(
            app.dssp_current().unwrap().result.as_ref().err().unwrap(),
            "current frame result"
        );
    }
}
