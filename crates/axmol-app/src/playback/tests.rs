use super::*;
use crate::measurement::Measurement;
use crate::scene::{Molecule, Representation};

const GRO: &str = include_str!("../../../axmol-io/tests/fixtures/water-topology.gro");
const XTC: &[u8] = include_bytes!("../../../axmol-io/tests/fixtures/water-trajectory.xtc");

fn attached() -> (AxmolApp, tempfile::TempDir, mpsc::Receiver<ReadRequest>) {
    let mut app = AxmolApp::new(None, Vec::new(), None, Arc::default());
    app.load_text(GRO, axmol_io::ImportFormat::Gro, "water.gro");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.xtc");
    std::fs::write(&path, XTC).unwrap();
    app.attach_trajectory(&path).unwrap();
    app.wait_for_imports();
    let (sender, receiver) = mpsc::sync_channel(1);
    app.playback.worker = Some(sender);
    (app, dir, receiver)
}

fn due(app: &mut AxmolApp, ctx: &egui::Context) {
    app.playback.playing.as_mut().unwrap().due = Instant::now();
    app.tick_playback(ctx);
}

fn frame(app: &AxmolApp) -> usize {
    app.loaded.as_ref().unwrap().active.unwrap().1
}

#[test]
fn plays_every_frame_in_order_and_holds_the_last_frame() {
    let (mut app, _dir, requests) = attached();
    let ctx = egui::Context::default();
    let identity = app.loaded.as_ref().unwrap().identity().unwrap();
    let mol = app.mol.as_mut().unwrap();
    assert!(mol.bonds.iter().any(|bond| (bond.a, bond.b) == (0, 1)));
    mol.selected[1] = true;
    mol.visible[1] = false;
    mol.color_selected([0.0, 1.0, 1.0]);
    mol.representation_masks[Representation::Lines as usize] = Some(mol.selected.clone());
    app.run_command("play 20");
    app.tick_playback(&ctx);
    let request = requests.try_recv().unwrap();
    assert_eq!(request.frame, 1);
    request.run();
    let before_due = app
        .playback
        .playing
        .as_ref()
        .unwrap()
        .due
        .checked_sub(Duration::from_millis(1))
        .unwrap();
    assert!(
        app.playback
            .poll(&ctx, before_due, Some((identity.0, 0)))
            .unwrap()
            .is_none()
    );
    assert_eq!(frame(&app), 0);
    due(&mut app, &ctx);
    assert_eq!(frame(&app), 1);
    let distance = app
        .measurement_value(Measurement::Distance([0, 1]))
        .unwrap();
    assert!((distance - 2.0).abs() < 1e-6);
    let mol = app.mol.as_ref().unwrap();
    let current = app.active_frame().unwrap();
    let structure = app.active_structure().unwrap();
    let reference = Molecule::from_frame(structure, Some(current), "frame two");
    // The moved hydrogen is beyond the inference cutoff in frame two.
    assert!(
        !reference
            .bonds
            .iter()
            .any(|bond| (bond.a, bond.b) == (0, 1))
    );
    assert!(mol.bonds.iter().any(|bond| (bond.a, bond.b) == (0, 1)));
    assert_eq!(mol.atoms[1].pos, reference.atoms[1].pos);
    assert!(mol.selected[1]);
    assert!(!mol.visible[1]);
    assert_eq!(mol.color[1], [0.0, 1.0, 1.0]);
    assert!(
        mol.representation_masks[Representation::Lines as usize]
            .as_ref()
            .unwrap()[1]
    );
    let request = requests.try_recv().unwrap();
    assert_eq!(request.frame, 2);
    request.run();
    due(&mut app, &ctx);
    assert_eq!(frame(&app), 2);
    assert_eq!(app.loaded.as_ref().unwrap().identity(), Some(identity));
    assert!(!app.playback.is_playing());
    assert!(requests.try_recv().is_err());

    app.run_command("play");
    app.tick_playback(&ctx);
    assert_eq!(requests.try_recv().unwrap().frame, 0);
}

#[test]
fn reopening_a_gro_trajectory_uses_first_frame_connectivity() {
    let (mut app, dir, _requests) = attached();
    app.activate_record(0, 2).unwrap();
    let molecule = app.mol.as_ref().unwrap();
    let position = molecule.atoms[1].pos;
    assert!(molecule.bonds.iter().any(|bond| (bond.a, bond.b) == (0, 1)));
    for linked in [false, true] {
        let path = dir.path().join(format!("session-{linked}.axmol"));
        let option = if linked { "--external-xtc " } else { "" };
        app.run_command(&format!("save_session {option}\"{}\"", path.display()));
        assert!(path.is_file(), "{:?}", app.log);
        let mut reopened = AxmolApp::new(None, Vec::new(), None, Arc::default());
        reopened.run_command(&format!("open_session \"{}\"", path.display()));
        reopened.wait_for_imports();
        assert!(reopened.loaded.is_some(), "{:?}", reopened.log);
        assert_eq!(frame(&reopened), 2);
        let restored = reopened.mol.unwrap();
        assert_eq!(restored.atoms[1].pos, position);
        assert!(restored.bonds.iter().any(|bond| (bond.a, bond.b) == (0, 1)));
    }
}

#[test]
fn a_late_frame_keeps_the_next_scheduled_deadline() {
    let (mut app, _dir, requests) = attached();
    let ctx = egui::Context::default();
    let (object, _) = app.loaded.as_ref().unwrap().identity().unwrap();
    app.run_command("play 20");
    app.tick_playback(&ctx);
    requests.try_recv().unwrap().run();
    let scheduled = app.playback.playing.as_ref().unwrap().due;
    let slightly_late = scheduled + Duration::from_millis(5);
    assert!(
        app.playback
            .poll(&ctx, slightly_late, Some((object, 0)))
            .unwrap()
            .is_some()
    );
    assert_eq!(
        app.playback.playing.as_ref().unwrap().due,
        scheduled + Duration::from_millis(50)
    );
}

#[test]
fn pause_seek_and_restart_discard_the_outstanding_result() {
    let (mut app, _dir, requests) = attached();
    let ctx = egui::Context::default();
    app.run_command("play");
    app.tick_playback(&ctx);
    let stale = requests.try_recv().unwrap();
    app.run_command("pause");
    assert!(!app.playback.is_playing());
    assert_eq!(frame(&app), 0);
    app.run_command("frame 3");
    app.run_command("play");
    due(&mut app, &ctx);
    assert_eq!(frame(&app), 2);
    assert!(requests.try_recv().is_err());
    stale.run();
    due(&mut app, &ctx);
    assert_eq!(frame(&app), 2);
    let next = requests.try_recv().unwrap();
    assert_eq!(next.frame, 0);
    app.run_command("frame 3");
    next.run();
    app.tick_playback(&ctx);
    assert!(!app.playback.is_playing());
    assert_eq!(frame(&app), 2);

    app.run_command("play");
    app.run_command("> pause 2");
    assert!(!app.playback.is_playing());
    assert_eq!(frame(&app), 1);
}

#[test]
fn changing_objects_and_read_failures_hold_the_displayed_frame() {
    let (mut app, dir, requests) = attached();
    let ctx = egui::Context::default();
    let water = app.loaded.as_ref().unwrap().identity().unwrap().0;
    let other = dir.path().join("other.gro");
    std::fs::write(&other, GRO).unwrap();
    app.append_path(&other).unwrap();
    let other = app.loaded.as_ref().unwrap().identity().unwrap().0;
    app.focus_object(Some(&water.get().to_string())).unwrap();
    app.run_command("play");
    app.tick_playback(&ctx);
    let stale = requests.try_recv().unwrap();
    app.focus_object(Some(&other.get().to_string())).unwrap();
    stale.run();
    app.tick_playback(&ctx);
    assert!(!app.playback.is_playing());
    assert_eq!(app.loaded.as_ref().unwrap().identity().unwrap().0, other);
    app.focus_object(Some(&water.get().to_string())).unwrap();
    assert_eq!(frame(&app), 0);

    app.run_command("play");
    app.tick_playback(&ctx);
    let pending = requests.try_recv().unwrap();
    std::fs::write(dir.path().join("source.xtc"), [0; 4]).unwrap();
    pending.run();
    due(&mut app, &ctx);
    assert_eq!(frame(&app), 0);
    assert!(!app.playback.is_playing());
    assert!(app.log.last().unwrap().contains("changed since indexing"));
}

#[test]
fn smoothing_an_indexed_trajectory_plays_and_saves_edited_frames_and_undo_restores_the_source() {
    let (mut app, dir, requests) = attached();
    let original = app.active_structure().unwrap().load_frame(1).unwrap();
    let source = dir.path().join("source.xtc");
    let bytes = std::fs::read(&source).unwrap();
    app.run_command("smooth all, 1, 3, ends=1, pbc=0");
    assert!(
        app.active_structure()
            .unwrap()
            .trajectory_source()
            .is_none(),
        "{:?}",
        app.log
    );
    let edited = app.active_structure().unwrap().load_frame(1).unwrap();
    let expected = edited.present_positions().collect::<Vec<_>>();
    assert_ne!(expected, original.present_positions().collect::<Vec<_>>());
    app.run_command("play 20");
    let ctx = egui::Context::default();
    app.tick_playback(&ctx);
    requests.try_recv().unwrap().run();
    due(&mut app, &ctx);
    assert_eq!(
        app.active_frame()
            .unwrap()
            .present_positions()
            .collect::<Vec<_>>(),
        expected
    );
    app.run_command("pause");
    let session = dir.path().join("smoothed.axmol");
    app.run_command(&format!("save \"{}\"", session.display()));
    let mut reopened = AxmolApp::new(None, Vec::new(), None, Arc::default());
    reopened.run_command(&format!("open_session \"{}\"", session.display()));
    reopened.wait_for_imports();
    assert_eq!(
        reopened
            .active_structure()
            .unwrap()
            .load_frame(1)
            .unwrap()
            .present_positions()
            .collect::<Vec<_>>(),
        expected,
        "{:?}",
        reopened.log
    );
    app.run_command("undo");
    assert!(
        app.active_structure()
            .unwrap()
            .trajectory_source()
            .is_some(),
        "{:?}",
        app.log
    );
    assert_eq!(
        app.active_frame()
            .unwrap()
            .present_positions()
            .collect::<Vec<_>>(),
        original.present_positions().collect::<Vec<_>>()
    );
    app.run_command("redo");
    assert_eq!(
        app.active_frame()
            .unwrap()
            .present_positions()
            .collect::<Vec<_>>(),
        expected
    );
    assert_eq!(std::fs::read(source).unwrap(), bytes);
}
