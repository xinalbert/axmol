use std::time::{Duration, Instant};

use axmol_io::ImportFormat;
use eframe::egui_wgpu::{RenderState, RendererOptions, WgpuConfiguration};
use egui::{Context, Event, Modifiers, RawInput, vec2};

use super::*;
use crate::{scene::ProjectionMode, viewport::Viewport};

const SAMPLE: &str = "3\nasymmetric\nC 0 0 0\nO 2 0 0\nN 0 2 0\n";
const EDIT_KEYS: Modifiers = Modifiers::CTRL;

fn viewer() -> AxmolApp {
    let mut app = AxmolApp::new_empty(None, Vec::new(), None, Arc::default());
    app.load_text(SAMPLE, ImportFormat::Xyz, "sample.xyz");
    app.run_command("hide everything");
    app.run_command("show spheres");
    app.cam.set_angles(0.0, 0.0);
    app
}

fn draw(app: &mut AxmolApp, context: &Context, events: Vec<Event>) -> Rect {
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(500.0, 360.0));
    let mut input = RawInput {
        screen_rect: Some(screen),
        events,
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(2.0);
    let mut rect = Rect::NOTHING;
    context
        .run_ui(input, |ui| {
            rect = ui.available_rect_before_wrap();
            app.draw_viewport(ui);
        })
        .drop_without_applying_deltas();
    rect
}

fn pointer_button(pos: Pos2, pressed: bool, modifiers: Modifiers) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers,
    }
}

fn coordinates(app: &AxmolApp) -> Vec<PositionAngstrom> {
    app.active_frame()
        .unwrap()
        .present_positions()
        .map(|(_, position)| position)
        .collect()
}

#[test]
fn coordinate_drag_requires_editing_mode_and_chord_at_button_press() {
    let mut app = viewer();
    let context = Context::default();
    let rect = draw(&mut app, &context, Vec::new());
    let start = rect.center();
    let finish = start + vec2(28.0, -20.0);
    let before = coordinates(&app);
    for (mode, press_keys) in [
        ("viewing", EDIT_KEYS),
        ("editing", Modifiers::SHIFT),
        ("editing", Modifiers::CTRL.plus(Modifiers::SHIFT)),
        ("editing", Modifiers::NONE),
    ] {
        app.run_command(&format!("mouse {mode}"));
        draw(&mut app, &context, vec![Event::PointerMoved(start)]);
        draw(
            &mut app,
            &context,
            vec![pointer_button(start, true, press_keys)],
        );
        draw(
            &mut app,
            &context,
            vec![
                Event::ModifiersChanged(EDIT_KEYS),
                Event::PointerMoved(finish),
            ],
        );
        assert!(app.atom_drag.is_none());
        draw(
            &mut app,
            &context,
            vec![pointer_button(finish, false, EDIT_KEYS)],
        );
        assert_eq!(coordinates(&app), before);
    }
    assert!(app.log.iter().all(|line| !line.starts_with("> move ")));
}

#[test]
fn editing_drag_moves_the_picked_atom_and_can_be_cancelled() {
    exercise_drag(Viewport::default(), ProjectionMode::Perspective, false);
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn editing_drag_uses_gpu_pick_to_move_a_selected_group() {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle().with_env());
    let state = pollster::block_on(RenderState::create(
        &WgpuConfiguration::default(),
        &instance,
        None,
        RendererOptions::default(),
    ))
    .unwrap();
    eprintln!("drag GPU adapter: {:?}", state.adapter.get_info());
    exercise_drag(
        Viewport::with_gpu(state).unwrap(),
        ProjectionMode::Orthographic,
        true,
    );
}

fn exercise_drag(viewport: Viewport, projection: ProjectionMode, group: bool) {
    let mut app = viewer();
    app.run_command("mouse editing");
    app.viewport = viewport;
    app.cam.projection = projection;
    app.cam.set_angles(0.2, 0.3);
    if group {
        app.run_command("select sele, elem C+O");
    }
    let before = coordinates(&app);
    let axes = app.cam.axes.map(|axis| axis.map(f32::to_bits));
    let context = Context::default();
    let rect = draw(&mut app, &context, Vec::new());
    let size = rect.size() * 2.0;
    let center = app.mol.as_ref().unwrap().center;
    let projected = app.cam.project([0.0; 3], center, size.x, size.y).unwrap();
    let start = rect.min + vec2(projected.x, projected.y) / 2.0;
    let finish = start + vec2(28.0, -20.0);
    let drag = |app: &mut AxmolApp| {
        draw(app, &context, vec![Event::PointerMoved(start)]);
        draw(app, &context, vec![pointer_button(start, true, EDIT_KEYS)]);
        draw(app, &context, vec![Event::PointerMoved(finish)]);
    };
    let release = |app: &mut AxmolApp| {
        draw(
            app,
            &context,
            vec![pointer_button(finish, false, EDIT_KEYS)],
        );
    };
    drag(&mut app);

    let deadline = Instant::now() + Duration::from_secs(3);
    while app.atom_drag.as_ref().and_then(AtomDrag::preview).is_none() {
        assert!(
            app.atom_drag.is_some(),
            "drag lost its target: {:?}",
            app.log
        );
        assert!(Instant::now() < deadline, "GPU pick did not finish");
        std::thread::sleep(Duration::from_millis(5));
        draw(&mut app, &context, Vec::new());
    }
    assert_eq!(coordinates(&app), before);
    let preview = app.atom_drag.as_ref().and_then(AtomDrag::preview).unwrap();
    let projected = app
        .cam
        .project(preview.molecule.atoms[0].pos, center, size.x, size.y)
        .unwrap();
    assert!((projected.x - 2.0 * (finish.x - rect.min.x)).abs() < 1e-3);
    assert!((projected.y - 2.0 * (finish.y - rect.min.y)).abs() < 1e-3);

    if !group {
        draw(
            &mut app,
            &context,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: EDIT_KEYS,
            }],
        );
        release(&mut app);
        assert_eq!(coordinates(&app), before);
        assert!(app.log.iter().all(|line| !line.starts_with("> move ")));
        drag(&mut app);
        assert!(app.atom_drag.as_ref().and_then(AtomDrag::preview).is_some());
        app.run_command("mouse viewing");
        assert!(app.atom_drag.is_none());
        release(&mut app);
        assert_eq!(coordinates(&app), before);
        app.run_command("mouse editing");
        drag(&mut app);
    }
    release(&mut app);
    let after = coordinates(&app);
    assert_eq!(app.cam.axes.map(|axis| axis.map(f32::to_bits)), axes);
    assert!(after[0][0] > 0.0 && after[0][1] > 0.0);
    assert_eq!(after[2], before[2]);
    if group {
        assert_eq!(after[1], translated(before[1], after[0]));
    } else {
        assert_eq!(after[1], before[1]);
    }
    let moves: Vec<_> = app
        .log
        .iter()
        .filter(|line| line.starts_with("> move "))
        .collect();
    assert_eq!(moves.len(), 1);
    let mut replay = viewer();
    replay.run_command(moves[0]);
    assert_eq!(coordinates(&replay), after);
    app.run_command("undo");
    assert_eq!(coordinates(&app), before);
}

#[test]
fn move_updates_only_the_current_inline_frame_and_survives_a_session() {
    let mut app = viewer();
    app.load_text(
        concat!(
            "MODEL        1\n",
            "ATOM      1  CA  GLY A   1       1.000   0.000   0.000  1.00 20.00           C\n",
            "ENDMDL\nMODEL        2\n",
            "ATOM      1  CA  GLY A   1       4.000   0.000   0.000  0.75 25.00           C\n",
            "ENDMDL\nEND\n",
        ),
        ImportFormat::Pdb,
        "frames.pdb",
    );
    app.run_command("frame 2");
    app.run_command("select sele, ca");
    app.run_command("move 1 -2 3");
    assert_eq!(coordinates(&app), [[5.0, -2.0, 3.0]]);
    let frame = app.active_frame().unwrap();
    let index = frame.present_positions().next().unwrap().0;
    assert_eq!(frame.occupancy(index), Some(0.75));
    assert_eq!(frame.b_factor(index), Some(25.0));
    let node = app.loaded.as_ref().unwrap().node;
    app.run_command(&format!("move #{node}:0,99 1 1 1"));
    assert_eq!(coordinates(&app), [[5.0, -2.0, 3.0]]);
    app.run_command("frame 1");
    assert_eq!(coordinates(&app), [[1.0, 0.0, 0.0]]);
    app.run_command("undo");
    assert_eq!(coordinates(&app), [[1.0, 0.0, 0.0]]);
    app.run_command("frame 2");
    let temp = tempfile::tempdir().unwrap();
    let session = temp.path().join("moved.axmol");
    app.run_command(&format!("save_session \"{}\"", session.display()));
    assert!(session.is_file());
    let mut reopened = viewer();
    reopened.run_command(&format!("open_session \"{}\"", session.display()));
    reopened.wait_for_imports();
    assert_eq!(coordinates(&reopened), [[5.0, -2.0, 3.0]]);
    app.run_command("undo");
    assert_eq!(coordinates(&app), [[4.0, 0.0, 0.0]]);
}
