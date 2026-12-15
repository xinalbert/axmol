use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
};

use axmol_io::{
    FastaRecord, GraphFormat, ImportFormat, ImportResult, MdcrdBox, MolecularGraphRecord,
    PreparedTrajectory, TrajectoryFormat,
};

use crate::{
    AxmolApp,
    command::Command,
    jobs::{Cancellation, Job},
    object_tree::NodeId,
    session::{self, RestoredSession},
    trajectory_command_text, trajectory_format,
    volume::Volume,
};

const IMPORT_LIMIT: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Open,
    Append,
}

pub(crate) enum Request {
    Path(PathBuf),
    Graph(GraphFormat, String),
    Session(PathBuf),
    Topology {
        gromacs: bool,
        topology: PathBuf,
        coordinates: PathBuf,
    },
    Text {
        text: String,
        format: ImportFormat,
        name: String,
    },
    Trajectory(PathBuf, TrajectoryFormat, MdcrdBox),
}

enum Prepared {
    Structure(ImportResult, String),
    Fasta(Vec<FastaRecord>, String),
    Graph(GraphFormat, Vec<MolecularGraphRecord>, String),
    Session(Box<RestoredSession>),
    Volume(Volume),
    Trajectory(TrajectoryAttachment),
}

struct TrajectoryAttachment {
    node: NodeId,
    record: usize,
    prepared: PreparedTrajectory,
    path: PathBuf,
    format: TrajectoryFormat,
}

#[derive(Default)]
pub(crate) struct ImportJobs {
    batches: VecDeque<Batch>,
    running: Option<Running>,
}

struct Batch {
    requests: VecDeque<Request>,
    mode: Mode,
    dropped: bool,
    startup: bool,
    waiting_for_dropped_structure: bool,
}

struct Running {
    job: Job<Result<Prepared, String>>,
    failure_prefix: String,
    mode: Mode,
}

fn is_volume_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("dx"))
}

impl Request {
    fn failure_prefix(&self, mode: Mode) -> String {
        match self {
            Self::Graph(format, _) => return format!("{format} load failed"),
            Self::Session(_) => "session failed",
            Self::Topology { gromacs: true, .. } => "GROMACS load failed",
            Self::Topology { .. } => "MD topology load failed",
            Self::Trajectory(_, format, _) => return format!("{format} attachment failed"),
            _ if mode == Mode::Append => "append failed",
            _ => "load failed",
        }
        .into()
    }

    fn prepare(self, mode: Mode, cancel: &Cancellation) -> Result<Prepared, String> {
        cancel.check()?;
        let prepared = match self {
            Self::Session(path) => {
                Prepared::Session(Box::new(AxmolApp::prepare_session(&path, cancel)?))
            }
            Self::Graph(format, text) => {
                let records = axmol_io::import_graph_text_cancellable(&text, format, &|| {
                    cancel.is_cancelled()
                })
                .map_err(|error| error.to_string())?;
                Prepared::Graph(format, records, "console input".into())
            }
            Self::Text { text, format, name } => {
                let result =
                    axmol_io::import_text_cancellable(format, &text, &|| cancel.is_cancelled())
                        .map_err(|error| error.to_string())?;
                Prepared::Structure(result, name)
            }
            Self::Topology {
                gromacs,
                topology,
                coordinates,
            } => {
                let cancelled = || cancel.is_cancelled();
                let result = if gromacs {
                    axmol_io::import_gromacs_topology_cancellable(
                        &topology,
                        &coordinates,
                        &cancelled,
                    )
                    .map_err(|error| error.to_string())?
                } else {
                    axmol_io::import_md_topology_cancellable(&topology, &coordinates, &cancelled)
                        .map_err(|error| error.to_string())?
                };
                let name = coordinates.file_name().unwrap_or(coordinates.as_os_str());
                Prepared::Structure(result, name.to_string_lossy().into_owned())
            }
            Self::Path(path) => Self::prepare_path(&path, mode, cancel)?,
            Self::Trajectory(..) => {
                return Err("trajectory attachment requires an active topology".into());
            }
        };
        cancel.check()?;
        Ok(prepared)
    }

    fn prepare_path(path: &Path, mode: Mode, cancel: &Cancellation) -> Result<Prepared, String> {
        if axmol_io::is_fasta_path(path) {
            let records = axmol_io::import_fasta_file_cancellable(path, &|| cancel.is_cancelled())
                .map_err(|error| format!("{}: {error}", path.display()))?;
            let name = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy();
            return Ok(Prepared::Fasta(records, name.into_owned()));
        }
        if let Some(format) = GraphFormat::from_path(path) {
            let records =
                axmol_io::import_graph_file_cancellable(path, format, &|| cancel.is_cancelled())
                    .map_err(|error| format!("{}: {error}", path.display()))?;
            let name = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy();
            return Ok(Prepared::Graph(format, records, name.into_owned()));
        }
        if mode == Mode::Open {
            if session::is_session_path(path) {
                return Ok(Prepared::Session(Box::new(AxmolApp::prepare_session(
                    path, cancel,
                )?)));
            }
            if trajectory_format(path).is_some() {
                return Err("open the matching structure, then use Attach trajectory".into());
            }
            if is_volume_path(path) {
                return Volume::load(path, cancel)
                    .map(Prepared::Volume)
                    .map_err(|error| format!("{}: {error}", path.display()));
            }
        }
        let result = axmol_app::commands::load_file(path, &|| cancel.is_cancelled()).map_err(
            |error| {
                if mode == Mode::Open
                    && matches!(&error, axmol_app::commands::CommandError::Load { source, .. }
                        if matches!(source.as_ref(), axmol_io::FileImportError::GromacsCoordinatesRequired))
                {
                    return format!("{error}. Use File > Open GROMACS or open_gromacs");
                }
                error.to_string()
            },
        )?;
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("molecule");
        Ok(Prepared::Structure(result, name.to_owned()))
    }
}

impl ImportJobs {
    fn count(&self) -> usize {
        self.batches
            .iter()
            .map(|batch| batch.requests.len())
            .sum::<usize>()
            + usize::from(
                self.running
                    .as_ref()
                    .is_some_and(|running| !running.job.is_cancelled()),
            )
    }

    fn enqueue(&mut self, batch: Batch) -> Result<(), String> {
        if self.count() + batch.requests.len() > IMPORT_LIMIT {
            return Err(format!(
                "import queue holds up to {IMPORT_LIMIT} files. Try a smaller batch or use jobs cancel"
            ));
        }
        if !batch.requests.is_empty() {
            self.batches.push_back(batch);
        }
        Ok(())
    }

    fn cancel(&mut self) -> usize {
        let count = self.count();
        self.batches.clear();
        if let Some(running) = &self.running {
            running.job.cancel();
        }
        count
    }
}

impl AxmolApp {
    pub(crate) fn queue_import(&mut self, request: Request, mode: Mode) -> Result<(), String> {
        if matches!(&request, Request::Path(path) if path.as_os_str().is_empty()) {
            return Err("usage: append <structure file>".into());
        }
        self.imports.enqueue(Batch {
            requests: [request].into(),
            mode,
            dropped: false,
            startup: false,
            waiting_for_dropped_structure: false,
        })
    }

    pub(crate) fn queue_session(&mut self, path: &Path) -> Result<(), String> {
        self.queue_import(Request::Session(path.to_path_buf()), Mode::Open)
    }

    pub(crate) fn queue_startup(&mut self, path: PathBuf) -> Result<(), String> {
        self.imports.enqueue(Batch {
            requests: [Request::Path(path)].into(),
            mode: Mode::Open,
            dropped: false,
            startup: true,
            waiting_for_dropped_structure: false,
        })
    }

    pub(crate) fn open_dropped_files(&mut self, ctx: &egui::Context) {
        let files = ctx.input_mut(|input| std::mem::take(&mut input.raw.dropped_files));
        let mut requests = VecDeque::new();
        let mut trajectories = Vec::new();
        for file in files {
            let path = file.path().to_path_buf();
            if let Some(format) = trajectory_format(&path) {
                trajectories.push(Request::Trajectory(path, format, MdcrdBox::Auto));
            } else {
                requests.push_back(Request::Path(path));
            }
        }
        let waiting_for_dropped_structure = !requests.is_empty() && !trajectories.is_empty();
        if waiting_for_dropped_structure && requests.len() > 1 {
            self.say("Drop one matching structure with the trajectory, or activate a structure and drop the trajectory by itself.");
            return;
        }
        // File managers may deliver a paired drop in either order.
        requests.extend(trajectories);
        if let Err(error) = self.imports.enqueue(Batch {
            requests,
            mode: Mode::Append,
            dropped: true,
            startup: false,
            waiting_for_dropped_structure,
        }) {
            self.say(error);
        }
    }

    pub(crate) fn imports_pending(&self) -> bool {
        self.imports.count() != 0 || self.smooth_job.is_some() || self.property_job.is_some()
    }

    pub(crate) fn imports_busy(&self) -> bool {
        self.imports_pending() || self.imports.running.is_some()
    }

    pub(crate) fn job_status(&mut self) {
        let imports = self.imports.count();
        let surface = if self.viewport.molecular_surface_pending() {
            "pending"
        } else {
            "idle"
        };
        self.say(format!("import jobs: {imports} | surface: {surface}"));
        if self.property_job.is_some() {
            self.say("calculating SASA");
        }
        if let Some((done, total)) = self.smooth_progress() {
            self.say(format!("smooth: {done}/{total} frame writes"));
        }
        if let Some(export) = &self.video_export {
            let (done, total) = export.status();
            self.say(format!("video: {done}/{total} frames"));
        }
    }

    pub(crate) fn cancel_imports(&mut self) {
        let count = self.imports.cancel();
        if count != 0 {
            self.say(format!("cancelled {count} import job(s)"));
        }
    }

    pub(crate) fn cancel_jobs(&mut self) {
        self.cancel_imports();
        self.cancel_smoothing();
        if let Some(job) = &self.property_job {
            job.cancel();
        }
        if let Some(export) = &self.video_export {
            export.cancel();
        }
        if self.viewport.cancel_surfaces() {
            self.say("cancelled surface preparation; hide and show the surface to rebuild it");
            self.dirty = true;
        }
    }

    pub(crate) fn update_imports(&mut self) -> Result<(), String> {
        if self
            .imports
            .running
            .as_ref()
            .is_some_and(|running| !running.job.is_finished())
        {
            return Ok(());
        }
        if let Some(running) = self.imports.running.take()
            && let Some(result) = running.job.finish()
        {
            let prepared = result.and_then(|prepared| prepared);
            let loaded_structure = matches!(&prepared, Ok(Prepared::Structure(..)));
            let result = prepared.and_then(|prepared| self.commit_import(prepared, running.mode));
            self.finish_import(result, &running.failure_prefix, loaded_structure)?;
        }
        while let Some(batch) = self.imports.batches.front_mut() {
            let Some(request) = batch.requests.pop_front() else {
                self.imports.batches.pop_front();
                continue;
            };
            let mode = match &request {
                Request::Path(path)
                    if batch.dropped
                        && (session::is_session_path(path) || is_volume_path(path)) =>
                {
                    Mode::Open
                }
                _ => batch.mode,
            };
            if batch.dropped {
                match &request {
                    Request::Path(path) => {
                        let command = if mode == Mode::Open {
                            Command::Load(path)
                        } else {
                            Command::Append(path)
                        };
                        self.record_command(&command.console_text(self));
                    }
                    Request::Trajectory(path, format, _) => {
                        if batch.waiting_for_dropped_structure {
                            self.say(format!("{format} attachment skipped: the structure in the same drop did not load"));
                            continue;
                        }
                        self.record_command(&trajectory_command_text(path, *format));
                    }
                    _ => {}
                }
            }
            let failure_prefix = request.failure_prefix(mode);
            match self.start_import(request, mode) {
                Ok(job) => {
                    self.imports.running = Some(Running {
                        job,
                        failure_prefix,
                        mode,
                    });
                    break;
                }
                Err(error) => self.finish_import(Err(error), &failure_prefix, false)?,
            }
        }
        Ok(())
    }

    fn finish_import(
        &mut self,
        result: Result<(), String>,
        prefix: &str,
        loaded_structure: bool,
    ) -> Result<(), String> {
        let batch = self
            .imports
            .batches
            .front_mut()
            .expect("finished import has a batch");
        match result {
            Ok(()) if loaded_structure => batch.waiting_for_dropped_structure = false,
            Ok(()) => {}
            Err(error) => {
                let message = format!("{prefix}: {error}");
                if batch.startup {
                    self.imports.cancel();
                    return Err(message);
                }
                self.say(message);
            }
        }
        Ok(())
    }

    fn start_import(
        &self,
        request: Request,
        mode: Mode,
    ) -> Result<Job<Result<Prepared, String>>, String> {
        let worker = if let Request::Trajectory(path, format, box_mode) = request {
            let file = self
                .loaded
                .as_ref()
                .ok_or("open the matching structure first")?;
            let (record, _) = file.active.ok_or("no active topology")?;
            if file.session.is_some() {
                return Err(format!(
                    "open the original structure to bind {format} by source atom order"
                ));
            }
            let binding = file
                .result
                .trajectory_binding(record, &path, format, box_mode)
                .map_err(|error| error.to_string())?;
            let node = file.node;
            Job::spawn("axmol-trajectory", move |cancel| {
                let prepared = binding
                    .prepare(&|| cancel.is_cancelled())
                    .map_err(|error| error.to_string())?;
                Ok(Prepared::Trajectory(TrajectoryAttachment {
                    node,
                    record,
                    prepared,
                    path,
                    format,
                }))
            })
        } else {
            Job::spawn("axmol-import", move |cancel| request.prepare(mode, cancel))
        };
        worker.map_err(|error| format!("cannot start import worker: {error}"))
    }

    fn commit_import(&mut self, prepared: Prepared, mode: Mode) -> Result<(), String> {
        match prepared {
            Prepared::Structure(result, name) if mode == Mode::Append => {
                self.append_result(result, name)
            }
            Prepared::Structure(result, name) => self.load_result(result, name),
            Prepared::Graph(format, records, name) => {
                self.load_graphs(records, format, &name, mode)
            }
            Prepared::Fasta(records, name) => self.load_fasta(records, &name, mode),
            Prepared::Session(restored) => {
                let message = self.commit_session(*restored);
                self.say(message);
                Ok(())
            }
            Prepared::Volume(volume) => {
                self.graph_view.visible = false;
                self.say(volume.description());
                self.volume = Some(volume);
                self.fit_volume();
                self.invalidate_geometry();
                if !self.viewport.gpu_enabled() {
                    self.say("volume display needs the wgpu viewport");
                }
                Ok(())
            }
            Prepared::Trajectory(attachment) => self.commit_trajectory(attachment),
        }
    }

    fn commit_trajectory(&mut self, attachment: TrajectoryAttachment) -> Result<(), String> {
        let TrajectoryAttachment {
            node,
            record,
            prepared,
            path,
            format,
        } = attachment;
        let file = self
            .loaded
            .as_mut()
            .filter(|file| {
                file.node == node && file.active.is_some_and(|active| active.0 == record)
            })
            .ok_or("active topology changed while indexing the trajectory")?;
        let first = file
            .result
            .install_trajectory(record, prepared)
            .map_err(|error| error.to_string())?;
        let structure = &file.result.structures()[record];
        let count = structure.frame_count();
        let notes = structure
            .trajectory_source()
            .map_or_else(Vec::new, |source| source.notes().to_vec());
        file.dssp.invalidate_record(record, count);
        self.playback.pause();
        self.apply_record_frame(record, 0, &first, crate::FrameChange::AttachTrajectory)?;
        self.say(format!(
            "attached {format} {} by source atom order ({count} frames)",
            path.display()
        ));
        for note in notes {
            self.say(note);
        }
        Ok(())
    }

    pub(crate) fn load_demo(&mut self) {
        let result = axmol_io::import_text(ImportFormat::Pdb, crate::DEMO_PDB)
            .map_err(|error| error.to_string())
            .and_then(|result| self.load_result(result, "1tii.pdb".to_owned()));
        if let Err(error) = result {
            self.say(format!("load failed: {error}"));
        }
    }

    #[cfg(test)]
    pub(crate) fn wait_for_imports(&mut self) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while self.imports_busy() {
            self.update_imports().unwrap();
            self.update_smoothing();
            assert!(
                std::time::Instant::now() < deadline,
                "import worker did not finish"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    #[cfg(test)]
    pub(crate) fn load_path(&mut self, path: &Path) -> Result<(), String> {
        self.import_now(Request::Path(path.to_path_buf()), Mode::Open)
    }

    #[cfg(test)]
    pub(crate) fn append_path(&mut self, path: &Path) -> Result<(), String> {
        self.import_now(Request::Path(path.to_path_buf()), Mode::Append)
    }

    #[cfg(test)]
    pub(crate) fn load_gromacs(
        &mut self,
        topology: &Path,
        coordinates: &Path,
    ) -> Result<(), String> {
        self.import_now(
            Request::Topology {
                gromacs: true,
                topology: topology.to_path_buf(),
                coordinates: coordinates.to_path_buf(),
            },
            Mode::Open,
        )
    }

    #[cfg(test)]
    pub(crate) fn load_text(&mut self, text: &str, format: ImportFormat, name: &str) {
        self.import_now(
            Request::Text {
                text: text.to_owned(),
                format,
                name: name.to_owned(),
            },
            Mode::Open,
        )
        .unwrap();
    }

    #[cfg(test)]
    fn import_now(&mut self, request: Request, mode: Mode) -> Result<(), String> {
        let result = request.prepare(mode, &Cancellation::default())?;
        self.commit_import(result, mode)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::Arc,
        thread,
        time::{Duration, Instant},
    };

    fn structure(directory: &Path, name: &str) -> PathBuf {
        let path = directory.join(name);
        fs::write(&path, "2\nfixture\nC 0 0 0\nO 1 0 0\n").unwrap();
        path
    }

    #[test]
    fn script_waits_for_import_while_interactive_commands_can_use_the_old_scene() {
        let directory = tempfile::tempdir().unwrap();
        let old = structure(directory.path(), "old.xyz");
        let new = structure(directory.path(), "new.xyz");
        let mut app = AxmolApp::new(None, Vec::new(), None, Arc::default());
        app.load_path(&old).unwrap();
        app.commands
            .extend([format!("open {}", new.display()), "select elem O".into()]);
        let context = egui::Context::default();
        app.run_script_commands(&context);
        app.update_imports().unwrap();
        app.run_script_commands(&context);

        assert_eq!(app.loaded.as_ref().unwrap().name, "old.xyz");
        assert_eq!(app.commands.front().unwrap(), "select elem O");
        app.run_command("projection orthographic");
        assert!(
            app.log
                .iter()
                .any(|line| line == "> projection orthographic")
        );

        app.wait_for_imports();
        app.run_script_commands(&context);
        assert_eq!(app.loaded.as_ref().unwrap().name, "new.xyz");
        assert!(app.commands.is_empty());
        assert_eq!(app.mol.as_ref().unwrap().selected, [false, true]);
    }

    #[test]
    fn cancel_and_remove_discard_completed_workers_and_queued_files() {
        let directory = tempfile::tempdir().unwrap();
        let old = structure(directory.path(), "old.xyz");
        let discarded = structure(directory.path(), "discarded.xyz");
        let queued = structure(directory.path(), "queued.xyz");
        let next = structure(directory.path(), "next.xyz");
        for command in ["jobs cancel", "remove"] {
            let mut app = AxmolApp::new(None, Vec::new(), None, Arc::default());
            app.load_path(&old).unwrap();
            app.queue_import(Request::Path(discarded.clone()), Mode::Open)
                .unwrap();
            app.queue_import(Request::Path(queued.clone()), Mode::Append)
                .unwrap();
            app.update_imports().unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            let running = app.imports.running.as_ref().unwrap();
            while !running.job.is_finished() {
                assert!(Instant::now() < deadline, "import worker did not finish");
                thread::sleep(Duration::from_millis(1));
            }
            app.run_command(command);
            if command == "jobs cancel" {
                assert_eq!(app.loaded.as_ref().unwrap().name, "old.xyz");
            } else {
                assert!(app.loaded.is_none());
            }
            app.queue_import(Request::Path(next.clone()), Mode::Open)
                .unwrap();
            app.wait_for_imports();
            assert_eq!(app.loaded.as_ref().unwrap().name, "next.xyz");
            assert!(
                app.log
                    .iter()
                    .all(|line| !line.contains("discarded.xyz") && !line.contains("queued.xyz"))
            );
        }
    }

    #[test]
    fn trajectory_result_does_not_attach_after_focus_changes() {
        let directory = tempfile::tempdir().unwrap();
        let original = directory.path().join("water.gro");
        let trajectory = directory.path().join("water.xtc");
        fs::write(
            &original,
            include_bytes!("../../../../../axmol-io/tests/fixtures/water-topology.gro"),
        )
        .unwrap();
        fs::write(
            &trajectory,
            include_bytes!("../../../../../axmol-io/tests/fixtures/water-trajectory.xtc"),
        )
        .unwrap();
        let mut app = AxmolApp::new(None, Vec::new(), None, Arc::default());
        app.load_path(&original).unwrap();
        app.append_path(&original).unwrap();
        app.attach_trajectory(&trajectory).unwrap();
        app.update_imports().unwrap();
        app.focus_object(Some("1")).unwrap();
        app.wait_for_imports();
        assert!(
            app.log
                .iter()
                .any(|line| line.contains("active topology changed"))
        );
        assert!(app.displayed_objects().all(|(file, _)| {
            file.result
                .structures()
                .iter()
                .all(|record| record.trajectory_source().is_none())
        }));
    }
}
