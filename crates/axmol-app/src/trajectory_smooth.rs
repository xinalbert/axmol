//! Undoable desktop coordinate smoothing. No playback-only state or UI toggle.

use std::{collections::HashSet, mem, sync::Arc};

use crate::jobs::Job;
use axmol_app::{
    DistanceMode, ObjectKey,
    commands::SelectionQuery,
    smooth::{self, SmoothOptions},
};
use axmol_io::ImportedStructure;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::{AxmolApp, Molecule, object_panel::ScenePatch, object_tree::NodeId};

pub(super) const USAGE: &str = "smooth [selection [, passes [, window [, first [, last [, ends]]]]]] [, quiet=1, cutoff=-1, pbc=1]";

#[derive(Clone, Copy)]
pub(super) struct SmoothCommand<'a> {
    selection: &'a str,
    options: SmoothOptions,
    quiet: bool,
}

impl<'a> SmoothCommand<'a> {
    pub(super) fn parse(arguments: &'a str) -> Result<Self, String> {
        let mut command = Self {
            selection: "all",
            options: SmoothOptions::default(),
            quiet: true,
        };
        let parameters = [
            "selection",
            "passes",
            "window",
            "first",
            "last",
            "ends",
            "quiet",
            "cutoff",
            "pbc",
        ];
        let mut seen = HashSet::new();
        let mut named = false;
        for (position, value) in arguments.split(',').enumerate() {
            let value = value.trim();
            let (name, value) = if let Some((name, value)) = value.split_once('=') {
                named = true;
                (name.trim(), value.trim())
            } else {
                if named {
                    return Err("smooth positional arguments must precede named arguments".into());
                }
                (*parameters.get(position).ok_or(USAGE)?, value)
            };
            if !parameters.contains(&name) {
                return Err(format!("unknown smooth parameter {name:?}; {USAGE}"));
            }
            if !seen.insert(name) {
                return Err(format!("duplicate smooth parameter {name}"));
            }
            if value.is_empty() {
                continue;
            }
            let integer = || {
                value
                    .parse::<usize>()
                    .map_err(|_| format!("smooth {name} requires a nonnegative integer"))
            };
            let boolean = || match value {
                "0" => Ok(false),
                "1" => Ok(true),
                _ => Err(format!("smooth {name} must be 0 or 1")),
            };
            match name {
                "selection" => {
                    command.selection = value
                        .strip_prefix('"')
                        .and_then(|s| s.strip_suffix('"'))
                        .unwrap_or(value);
                }
                "passes" => command.options.passes = integer()?,
                "window" => command.options.window = integer()?,
                "first" => command.options.first = integer()?,
                "last" => command.options.last = integer()?,
                "ends" => {
                    command.options.ends =
                        u8::try_from(integer()?).map_err(|_| "smooth ends must be 0–3")?;
                }
                "quiet" => command.quiet = boolean()?,
                "cutoff" => {
                    command.options.cutoff = value
                        .parse()
                        .map_err(|_| "smooth cutoff requires a number in Å")?;
                }
                "pbc" => command.options.pbc = boolean()?,
                _ => return Err(USAGE.into()),
            }
        }
        // Validate scalars independently of the loaded trajectory.
        let mut validation = command.options;
        validation.passes = 0;
        validation.first = 1;
        validation.last = 0;
        validation.frame_range(1, 0)?;
        Ok(command)
    }

    pub(super) fn console_text(self) -> String {
        let o = self.options;
        format!(
            "smooth {}, {}, {}, {}, {}, {}, quiet={}, cutoff={}, pbc={}",
            self.selection,
            o.passes,
            o.window,
            o.first,
            o.last,
            o.ends,
            u8::from(self.quiet),
            o.cutoff,
            u8::from(o.pbc)
        )
    }
}

pub(super) struct SmoothPatch {
    node: NodeId,
    record: usize,
    object: ObjectKey,
    previous: ImportedStructure,
    bytes: usize,
}

impl SmoothPatch {
    pub(super) fn bytes(&self) -> usize {
        self.bytes
    }
}

struct Prepared {
    molecule: Molecule,
}

pub(super) struct SmoothJob {
    job: Job<Result<Vec<SmoothPatch>, String>>,
    expected: Vec<(NodeId, usize, ImportedStructure)>,
    progress: Arc<AtomicUsize>,
    total: usize,
    quiet: bool,
}

struct Target {
    node: NodeId,
    record: usize,
    object: ObjectKey,
    structure: ImportedStructure,
    atoms: Vec<axmol_core::AtomIndex>,
    bytes: usize,
}

impl AxmolApp {
    pub(super) fn smooth_coordinates(&mut self, command: SmoothCommand<'_>) -> Result<(), String> {
        if self.smooth_job.is_some() {
            return Err("smooth is already running; use jobs cancel first".into());
        }
        let mut targets = Vec::new();
        let mut matched = false;
        let mut streaming = false;
        for (file, view) in self.displayed_objects() {
            let (record, _) = file.active.ok_or("object has no active frame")?;
            let (object, instance) = file.identity().ok_or("object has no coordinate identity")?;
            let document = self.edit_selection_document(file, instance, view.molecule)?;
            let selection = SelectionQuery(command.selection)
                .evaluate(&document, DistanceMode::Cartesian)
                .map_err(|e| e.to_string())?;
            let structure = &file.result.structures()[record];
            let topology = structure.topology();
            let mut atoms = selection
                .atom_refs(&document)
                .map_err(|e| e.to_string())?
                .into_iter()
                .filter(|atom| atom.object() == object)
                .filter_map(|atom| topology.atom_index(atom.atom()))
                .collect::<Vec<_>>();
            atoms.sort_unstable_by_key(|atom| atom.get());
            atoms.dedup();
            if atoms.is_empty() {
                continue;
            }
            matched = true;
            let range = command
                .options
                .frame_range(structure.frame_count(), atoms.len())?;
            if command.options.passes == 0 || range.len() < command.options.window {
                continue;
            }
            if structure.provenance().format() == axmol_io::ImportFormat::Pdbqt {
                return Err("coordinate smoothing is unavailable for PDBQT torsion trees".into());
            }
            streaming |= smooth::coordinate_bytes(structure).is_err()
                || structure.coordinate_store().is_some();
            // Indexed and disk-edited records retain shared disk handles, not all frames.
            let bytes = topology
                .atom_count()
                .saturating_mul(48)
                .saturating_mul(structure.frames().len())
                .saturating_add(1024);
            targets.push(Target {
                node: file.node,
                record,
                object,
                structure: structure.clone(),
                atoms,
                bytes,
            });
        }
        if !matched {
            return Err("smooth selection contains no atoms in displayed records".into());
        }
        if targets.is_empty() {
            self.say(
                "smooth: no coordinates changed (zero passes or window larger than frame range)",
            );
            return Ok(());
        }
        if targets.iter().map(|t| t.bytes).sum::<usize>() > smooth::MAX_COORDINATE_BYTES {
            return Err("smooth inline undo data exceeds 32 MiB; attach an indexed trajectory for disk-backed smoothing".into());
        }
        if streaming {
            return self.start_smoothing(targets, command.options, command.quiet);
        }
        let mut patches = targets
            .into_iter()
            .map(|target| {
                smooth::smooth_structure(&target.structure, &target.atoms, command.options)?
                    .map(|previous| SmoothPatch {
                        node: target.node,
                        record: target.record,
                        object: target.object,
                        previous,
                        bytes: target.bytes,
                    })
                    .ok_or_else(|| "smooth produced no frames".into())
            })
            .collect::<Result<Vec<_>, String>>()?;
        self.commit_smoothing(&mut patches, command.quiet)
    }

    fn start_smoothing(
        &mut self,
        targets: Vec<Target>,
        options: SmoothOptions,
        quiet: bool,
    ) -> Result<(), String> {
        let expected = targets
            .iter()
            .map(|t| (t.node, t.record, t.structure.clone()))
            .collect();
        let total = targets
            .iter()
            .map(|t| {
                t.structure.frame_count().saturating_mul(
                    options
                        .passes
                        .saturating_add(if options.pbc { 2 } else { 0 }),
                )
            })
            .sum();
        let progress = Arc::new(AtomicUsize::new(0));
        let worker_progress = Arc::clone(&progress);
        let job = Job::spawn("axmol-smooth", move |cancel| {
            let mut completed = 0;
            let mut patches = Vec::new();
            for target in targets {
                cancel.check()?;
                if let Some(previous) = smooth::smooth_structure_streaming(
                    &target.structure,
                    &target.atoms,
                    options,
                    &|| cancel.is_cancelled(),
                    &|done, _| {
                        worker_progress.store(completed + done, Ordering::Relaxed);
                    },
                )? {
                    patches.push(SmoothPatch {
                        node: target.node,
                        record: target.record,
                        object: target.object,
                        previous,
                        bytes: target.bytes,
                    });
                }
                completed += target.structure.frame_count().saturating_mul(
                    options
                        .passes
                        .saturating_add(if options.pbc { 2 } else { 0 }),
                );
            }
            Ok(patches)
        })
        .map_err(|e| e.to_string())?;
        self.playback.pause();
        self.smooth_job = Some(SmoothJob {
            job,
            expected,
            progress,
            total,
            quiet,
        });
        self.say("smooth: processing trajectory in background; jobs shows progress, jobs cancel stops it");
        Ok(())
    }

    fn commit_smoothing(
        &mut self,
        patches: &mut Vec<SmoothPatch>,
        quiet: bool,
    ) -> Result<(), String> {
        self.exchange_smoothing(patches)?;
        let objects = patches.len();
        self.record_scene_patch(ScenePatch::smoothing(mem::take(patches)));
        if !quiet {
            self.say(format!(
                "smooth: updated coordinates in {objects} object(s)"
            ));
        }
        Ok(())
    }

    pub(super) fn smooth_progress(&self) -> Option<(usize, usize)> {
        self.smooth_job
            .as_ref()
            .map(|job| (job.progress.load(Ordering::Relaxed), job.total))
    }

    pub(super) fn cancel_smoothing(&mut self) {
        if let Some(job) = self.smooth_job.take() {
            job.job.cancel();
            self.say("smooth cancelled; original coordinates retained");
        }
    }

    pub(super) fn update_smoothing(&mut self) {
        let Some(job) = &self.smooth_job else {
            return;
        };
        let valid = job.expected.iter().all(|(node, record, expected)| {
            self.displayed_objects().any(|(file, _)| {
                file.node == *node
                    && file.active.is_some_and(|(r, _)| r == *record)
                    && file
                        .result
                        .structures()
                        .get(*record)
                        .is_some_and(|s| s.same_coordinate_revision(expected))
            })
        });
        if !valid {
            self.cancel_smoothing();
            return;
        }
        if !job.job.is_finished() {
            return;
        }
        let Some(job) = self.smooth_job.take() else {
            return;
        };
        if let Some(result) = job.job.finish() {
            match result
                .and_then(|r| r)
                .and_then(|mut patches| self.commit_smoothing(&mut patches, job.quiet))
            {
                Ok(()) => self.say("smooth: trajectory coordinates updated"),
                Err(error) => self.say(format!("smooth failed: {error}")),
            }
        }
    }

    pub(super) fn exchange_smoothing(&mut self, patches: &mut [SmoothPatch]) -> Result<(), String> {
        let mut document = self.document.clone();
        // Prepare every object before touching live state, including on undo/redo.
        let prepared = patches
            .iter()
            .map(|patch| {
                let (file, view) = self
                    .displayed_objects()
                    .find(|(file, _)| file.node == patch.node)
                    .ok_or("a smoothed object has closed")?;
                let (record, frame) = file.active.ok_or("object has no active frame")?;
                if record != patch.record
                    || file.identity().map(|identity| identity.0) != Some(patch.object)
                {
                    return Err("display the smoothed record before undo or redo".to_string());
                }
                let frame = patch
                    .previous
                    .load_frame(frame)
                    .map_err(|error| error.to_string())?;
                if frame.present_positions().any(|(_, position)| {
                    position
                        .iter()
                        .any(|value| value.abs() > f64::from(f32::MAX))
                }) {
                    return Err("smoothed coordinates exceed viewport coordinate range".into());
                }
                let mut molecule = view.molecule.clone();
                molecule.update_frame_positions(&frame);
                if !molecule.radius.is_finite() {
                    return Err("smoothed coordinates exceed viewport bounds".into());
                }
                document
                    .set_object_frame(patch.object, Arc::clone(&frame))
                    .map_err(|error| error.to_string())?;
                Ok(Prepared { molecule })
            })
            .collect::<Result<Vec<_>, String>>()?;
        for (patch, prepared) in patches.iter_mut().zip(prepared) {
            let (file, molecule, backbone) = if self
                .loaded
                .as_ref()
                .is_some_and(|file| file.node == patch.node)
            {
                (
                    self.loaded.as_mut().ok_or("object has closed")?,
                    self.mol.as_mut().ok_or("object has closed")?,
                    &mut self.backbone,
                )
            } else {
                let entry = self
                    .other_objects
                    .iter_mut()
                    .find(|entry| entry.file.node == patch.node)
                    .ok_or("object has closed")?;
                (&mut entry.file, &mut entry.molecule, &mut entry.backbone)
            };
            let previous = file.result.structures()[patch.record].clone();
            file.result
                .replace_record(patch.record, mem::replace(&mut patch.previous, previous))
                .ok_or("record has closed")?;
            file.dssp.refresh(&file.result);
            *molecule = prepared.molecule;
            *backbone = None;
            self.viewport.forget_surface(patch.node);
        }
        self.document = document;
        self.playback.pause();
        self.measure_pick = None;
        self.invalidate_geometry();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
