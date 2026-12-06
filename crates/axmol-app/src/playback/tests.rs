use super::*;
use crate::measurement::Measurement;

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
