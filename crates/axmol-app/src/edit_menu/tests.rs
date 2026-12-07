use std::sync::Arc;

use axmol_io::ImportFormat;
use egui::{FullOutput, OutputCommand, PointerButton, Pos2, RawInput, Rect, vec2};

use super::*;

fn viewer() -> AxmolApp {
    let mut app = AxmolApp::new_empty(None, Vec::new(), None, Arc::default());
    app.load_text("1\nprobe\nO 0 0 0\n", ImportFormat::Xyz, "probe.xyz");
    app
}

fn first_coordinate(app: &AxmolApp) -> [f64; 3] {
    app.active_frame()
        .unwrap()
        .present_positions()
        .next()
        .unwrap()
        .1
}

fn text_center(output: &FullOutput, label: &str) -> Option<Pos2> {
    output.shapes.iter().find_map(|shape| {
        if let egui::Shape::Text(text) = &shape.shape
            && text.galley.text() == label
        {
            return Some(text.visual_bounding_rect().center());
        }
        None
    })
}

fn pointer(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn edit_history_reverses_scene_and_coordinate_edits_in_order() {
    let mut app = viewer();
    let ctx = Context::default();
    app.run_command("select sele, all");
    app.run_command("move 1 0 0");
    app.run_command("scene group Preview");
    app.run_edit_action(&ctx, EditAction::History(HistoryAction::Undo));
    assert_eq!(app.object_tree.nodes().len(), 1);
    assert_eq!(first_coordinate(&app), [1.0, 0.0, 0.0]);
    app.run_edit_action(&ctx, EditAction::History(HistoryAction::Undo));
    assert_eq!(first_coordinate(&app), [0.0, 0.0, 0.0]);
    app.run_edit_action(&ctx, EditAction::History(HistoryAction::Redo));
    assert_eq!(first_coordinate(&app), [1.0, 0.0, 0.0]);
    app.run_edit_action(&ctx, EditAction::History(HistoryAction::Redo));
    assert_eq!(app.object_tree.nodes().len(), 2);

    let echoed: Vec<_> = app
        .log
        .iter()
        .filter_map(|line| line.strip_prefix("> "))
        .collect();
    assert_eq!(&echoed[3..], ["scene undo", "undo", "redo", "scene redo"]);
    let mut replay = viewer();
    for command in echoed {
        replay.run_command(command);
    }
    assert_eq!(replay.object_tree, app.object_tree);
    assert_eq!(first_coordinate(&replay), first_coordinate(&app));

    app.run_command("undo");
    assert_eq!(app.object_tree.nodes().len(), 1);
    app.run_command("undo");
    assert_eq!(first_coordinate(&app), [0.0, 0.0, 0.0]);
    app.run_command("redo");
    assert_eq!(first_coordinate(&app), [1.0, 0.0, 0.0]);
    app.run_command("scene rename 1 Final");
    assert!(app.history_command(HistoryAction::Redo).is_none());
}

#[test]
fn scene_redo_restores_display_changes_and_keeps_appended_sources() {
    let mut app = viewer();
    app.run_command("scene color 1 cyan");
    let cyan = app.mol.as_ref().unwrap().color.clone();
    app.run_command("scene redo");
    app.run_command("scene undo");
    assert_ne!(app.mol.as_ref().unwrap().color, cyan);
    app.run_command("scene redo");
    assert_eq!(app.mol.as_ref().unwrap().color, cyan);

    app.run_command("scene group Group");
    app.run_command("scene undo");
    let added = axmol_io::import_text(ImportFormat::Xyz, "1\nother\nC 1 0 0\n").unwrap();
    app.append_result(added, "other.xyz".into()).unwrap();
    let nodes = app.object_tree.nodes().len();
    app.run_command("scene redo");
    assert_eq!(app.object_tree.nodes().len(), nodes + 1);
    assert!(
        app.object_tree
            .nodes()
            .iter()
            .any(|node| node.name == "Group" && node.group)
    );
}

#[test]
fn edit_actions_use_text_and_keyboard_undo_after_console_submission() {
    let mut app = viewer();
    let ctx = Context::default();
    let draw = |app: &mut AxmolApp, events| {
        let mut output = ctx.run_ui(
            RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                app.handle_edit_actions(ui.ctx());
                if let Some(command) = app.console.show(ui, &[]) {
                    app.run_command(&command);
                }
            },
        );
        output.textures_delta.clear();
        output
    };
    let key = |key, modifiers| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    draw(&mut app, Vec::new());
    draw(
        &mut app,
        vec![
            Event::Text("scene group Saved".into()),
            key(Key::Enter, Modifiers::NONE),
        ],
    );
    assert_eq!(app.object_tree.nodes().len(), 2);
    draw(&mut app, vec![key(Key::Z, Modifiers::COMMAND)]);
    assert_eq!(app.object_tree.nodes().len(), 1);
    draw(
        &mut app,
        vec![key(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT)],
    );
    assert_eq!(app.object_tree.nodes().len(), 2);

    let draft = "select chain 蛋白";
    draw(&mut app, vec![Event::Paste(draft.into())]);
    app.pending_edit_actions
        .extend([EditAction::SelectAll, EditAction::Cut].map(EditRequest::from));
    let cut = draw(&mut app, Vec::new());
    assert!(
        cut.platform_output
            .commands
            .contains(&OutputCommand::CopyText(draft.into()))
    );
    app.pending_edit_actions
        .push(EditAction::History(HistoryAction::Undo).into());
    draw(&mut app, Vec::new());
    app.pending_edit_actions
        .extend([EditAction::SelectAll, EditAction::Copy].map(EditRequest::from));
    let copy = draw(&mut app, Vec::new());
    assert!(
        copy.platform_output
            .commands
            .contains(&OutputCommand::CopyText(draft.into()))
    );
    assert_eq!(app.object_tree.nodes().len(), 2);
}

#[test]
fn log_context_menu_copies_the_exact_line_or_log() {
    let mut app = viewer();
    let command = "> open \"蛋白 structure.pdb\"";
    app.log = vec!["previous result".into(), command.into()];
    let ctx = Context::default();
    let draw = |app: &mut AxmolApp, events| {
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 480.0))),
                events,
                ..Default::default()
            },
            |ui| {
                app.handle_edit_actions(ui.ctx());
                console::show_log(ui, &app.log);
            },
        );
        output.textures_delta.clear();
        output
    };
    let first = draw(&mut app, Vec::new());
    let row = text_center(&first, command).unwrap();
    draw(
        &mut app,
        vec![
            Event::PointerMoved(row),
            pointer(row, PointerButton::Secondary, true),
        ],
    );
    draw(
        &mut app,
        vec![pointer(row, PointerButton::Secondary, false)],
    );
    let menu = draw(&mut app, Vec::new());
    let copy_line = text_center(&menu, "Copy Line").unwrap();
    draw(
        &mut app,
        vec![
            Event::PointerMoved(copy_line),
            pointer(copy_line, PointerButton::Primary, true),
        ],
    );
    let copied = draw(
        &mut app,
        vec![pointer(copy_line, PointerButton::Primary, false)],
    );
    assert!(
        copied
            .platform_output
            .commands
            .contains(&OutputCommand::CopyText(command.into()))
    );
    app.pending_edit_actions.push(EditAction::CopyLog.into());
    let copied = draw(&mut app, Vec::new());
    assert!(
        copied
            .platform_output
            .commands
            .contains(&OutputCommand::CopyText(app.log.join("\n")))
    );
}

#[test]
fn fallback_edit_menu_copies_the_focused_console_selection() {
    let mut app = viewer();
    let ctx = Context::default();
    let draw = |app: &mut AxmolApp, events| {
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 480.0))),
                events,
                ..Default::default()
            },
            |ui| {
                app.handle_edit_actions(ui.ctx());
                app.fallback_edit_menu(ui);
                app.console.show(ui, &[]);
            },
        );
        output.textures_delta.clear();
        output
    };
    let click = |app: &mut AxmolApp, pos| {
        draw(
            app,
            vec![
                Event::PointerMoved(pos),
                pointer(pos, PointerButton::Primary, true),
            ],
        );
        draw(app, vec![pointer(pos, PointerButton::Primary, false)]);
        draw(app, Vec::new())
    };
    let draft = "select chain 蛋白";
    draw(&mut app, Vec::new());
    draw(&mut app, vec![Event::Paste(draft.into())]);
    app.pending_edit_actions.push(EditAction::SelectAll.into());
    let output = draw(&mut app, Vec::new());
    let edit = text_center(&output, "Edit").unwrap();
    let menu = click(&mut app, edit);
    let copy = text_center(&menu, "Copy").unwrap();
    draw(
        &mut app,
        vec![
            Event::PointerMoved(copy),
            pointer(copy, PointerButton::Primary, true),
        ],
    );
    draw(&mut app, vec![pointer(copy, PointerButton::Primary, false)]);
    let copied = draw(&mut app, Vec::new());
    assert!(
        copied
            .platform_output
            .commands
            .contains(&OutputCommand::CopyText(draft.into()))
    );
}
