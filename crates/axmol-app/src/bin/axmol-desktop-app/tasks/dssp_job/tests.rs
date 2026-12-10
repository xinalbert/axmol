use super::*;
use crate::jobs::Cancellation;
use std::{
    sync::{atomic::AtomicUsize, mpsc},
    time::{Duration, Instant},
};

fn unannotated_crambin() -> String {
    include_str!("../../../../../../axmol-io/tests/fixtures/rcsb/1crn.pdb")
        .lines()
        .filter(|line| !line.starts_with("HELIX ") && !line.starts_with("SHEET "))
        .collect::<Vec<_>>()
        .join("\n")
}

fn protein_app() -> AxmolApp {
    let mut app = AxmolApp::new(None, Vec::new(), None, Arc::new(AtomicUsize::new(0)));
    app.load_text(
        &unannotated_crambin(),
        axmol_io::ImportFormat::Pdb,
        "first.pdb",
    );
    app
}

fn active_target(app: &AxmolApp) -> Target {
    let file = app.loaded.as_ref().unwrap();
    let (record, index) = file.active.unwrap();
    let object = file.identity().unwrap().0;
    Target {
        object,
        frame: app.document.object(object).unwrap().shared_frame(),
        index,
        generation: Arc::clone(&file.dssp.records[record].generation),
    }
}

fn control_job(
    app: &mut AxmolApp,
    target: Target,
) -> (mpsc::Sender<Result<Assignment, String>>, Cancellation) {
    let (sender, result) = mpsc::channel();
    let (token_sender, token) = mpsc::channel();
    let work = Job::spawn("test-dssp", move |cancel| {
        token_sender.send(cancel.clone()).unwrap();
        result.recv().unwrap()
    })
    .unwrap();
    app.dssp_job = Some(ReferenceJob { target, work });
    (sender, token.recv_timeout(Duration::from_secs(5)).unwrap())
}

fn wait_for_worker(app: &AxmolApp) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !app.dssp_job.as_ref().unwrap().work.is_finished() {
        assert!(Instant::now() < deadline, "DSSP test worker did not finish");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn switching_focus_keeps_the_previous_objects_result_and_schedules_the_next() {
    let mut app = protein_app();
    let object = app.loaded.as_ref().unwrap().identity().unwrap().0;
    let frame = app.document.object(object).unwrap().shared_frame();
    let assignment = dssp::calculate_cancellable(
        app.document.object(object).unwrap().topology(),
        &frame,
        &[],
        &Cancellation::default(),
    )
    .unwrap();
    let target = active_target(&app);
    let (sender, _) = control_job(&mut app, target);
    app.append_result(
        axmol_io::import_text(axmol_io::ImportFormat::Pdb, &unannotated_crambin()).unwrap(),
        "second.pdb".into(),
    )
    .unwrap();
    sender.send(Ok(assignment)).unwrap();
    wait_for_worker(&app);
    app.update_dssp();

    let first = &app.other_objects[0].file;
    let data = app.document.object(object).unwrap().frame();
    let assignment = first.dssp.assignment(0, object, data).unwrap();
    assert_eq!(assignment.assigned_count(), 46);
    let residue = app.document.object(object).unwrap().topology().residues()[1].key();
    assert_eq!(assignment.describe(residue).unwrap(), "E");
    assert!(app.dssp_pending());
    assert_ne!(app.dssp_job.as_ref().unwrap().target.object, object);

    app.focus_object(Some(&object.get().to_string())).unwrap();
    assert_eq!(app.dssp_assignment().unwrap().assigned_count(), 46);
}

#[test]
fn visible_protein_is_computed_even_when_the_active_object_is_a_ligand() {
    let mut app = protein_app();
    app.append_result(
        axmol_io::import_text(
            axmol_io::ImportFormat::Pdb,
            "HETATM    1  C1  LIG A   1       0.000   0.000   0.000  1.00  0.00           C\nEND\n",
        )
        .unwrap(),
        "ligand.pdb".into(),
    )
    .unwrap();
    assert!(app.dssp_pending());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.dssp_pending() {
        app.update_dssp();
        assert!(std::time::Instant::now() < deadline, "DSSP did not finish");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let file = &app.other_objects[0].file;
    let object = file.identity().unwrap().0;
    let assignment = file
        .dssp
        .assignment(0, object, app.document.object(object).unwrap().frame())
        .unwrap();
    assert_eq!(assignment.assigned_count(), 46);
    app.other_objects[0].style.cartoon = true;
    app.other_objects[0].prepare_backbone(&app.document);
    assert!(app.other_objects[0].backbone.as_ref().unwrap().is_ok());
    assert!(app.dssp_job.is_none());
    app.focus_object(Some(&object.get().to_string())).unwrap();
    assert!(
        !app.dssp_pending(),
        "switching focus must reuse the cached assignment"
    );
}

#[test]
fn hidden_sources_are_deferred_and_deleted_jobs_are_cancelled() {
    let mut app = protein_app();
    let node = app.loaded.as_ref().unwrap().node;
    let target = active_target(&app);
    let (sender, cancel) = control_job(&mut app, target);
    app.append_result(
        axmol_io::import_text(axmol_io::ImportFormat::Pdb, &unannotated_crambin()).unwrap(),
        "second.pdb".into(),
    )
    .unwrap();
    app.set_dssp(Action::Set(Mode::File)).unwrap();
    assert!(
        app.dssp_pending(),
        "the visible inactive protein still needs DSSP"
    );
    app.run_command(&format!("scene hide {node}"));
    assert!(!app.dssp_pending());
    app.run_command(&format!("scene show {node}"));
    assert!(app.dssp_pending());
    app.delete_source(node).unwrap();
    app.update_dssp();
    assert!(cancel.is_cancelled());
    sender.send(Err("deleted object result".into())).unwrap();
    wait_for_worker(&app);
    app.update_dssp();
    assert!(app.dssp_job.is_none());
    assert!(!app.dssp_pending());
    assert!(
        app.loaded.as_ref().unwrap().dssp.records[0]
            .cached
            .is_none()
    );
}

#[test]
fn editing_an_inactive_objects_coordinates_rejects_its_old_snapshot() {
    let mut app = protein_app();
    let object = app.loaded.as_ref().unwrap().identity().unwrap().0;
    let frame = app.document.object(object).unwrap().shared_frame();
    let replacement = Arc::new((*frame).clone());
    let target = active_target(&app);
    let (sender, cancel) = control_job(&mut app, target);
    app.append_result(
        axmol_io::import_text(axmol_io::ImportFormat::Pdb, &unannotated_crambin()).unwrap(),
        "second.pdb".into(),
    )
    .unwrap();
    app.set_dssp(Action::Set(Mode::File)).unwrap();
    app.document
        .set_object_frame(object, Arc::clone(&replacement))
        .unwrap();
    app.update_dssp();
    assert!(cancel.is_cancelled());
    sender.send(Err("old snapshot".into())).unwrap();
    wait_for_worker(&app);
    app.update_dssp();
    assert!(app.other_objects[0].file.dssp.records[0].cached.is_none());
    assert!(Arc::ptr_eq(
        &app.dssp_job.as_ref().unwrap().target.frame,
        &replacement
    ));
}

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
fn reference_result_survives_frame_changes_and_rejects_an_explicitly_replaced_reference() {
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
    let first = active_target(&app);
    let (sender, cancel) = control_job(&mut app, first.clone());

    app.activate_record(0, 1).unwrap();
    let assignment = dssp::calculate_cancellable(
        app.document.object(first.object).unwrap().topology(),
        &first.frame,
        &[],
        &cancel,
    )
    .unwrap();
    sender.send(Ok(assignment)).unwrap();
    wait_for_worker(&app);
    app.update_dssp();
    assert_eq!(app.dssp_current().unwrap().target.index, 0);
    assert!(!app.dssp_pending());
    assert!(app.dssp_job.is_none());

    app.run_command("dssp on");
    assert!(app.dssp_pending());
    app.store_dssp(Completed {
        target: active_target(&app),
        result: Err("current frame result".into()),
    });
    app.store_dssp(Completed {
        target: first,
        result: Err("stale frame result".into()),
    });
    assert_eq!(app.dssp_current().unwrap().target.index, 1);
    assert_eq!(
        app.dssp_current().unwrap().result.as_ref().err().unwrap(),
        "current frame result"
    );
}
