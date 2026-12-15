use super::{AxmolApp, Path, PathBuf, SidebarPanel};
use axmol_io::ImportFormat;
use egui::Key::{ArrowDown, ArrowUp, Enter};

#[test]
fn export_vector_graph_and_reject_invalid_formats() {
    let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
    app.run_command("open_smiles CCO ethanol");
    app.wait_for_imports();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("graph.svg");
    app.run_command(&format!(
        "svg {path:?} --width-mm 25.4 --height-mm 12.7 --dpi 300"
    ));
    let svg =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{e}: {:?}", app.log.last()));
    assert!(
        svg.contains("viewBox=\"0 0 300 150\"")
            && svg.contains("<line ")
            && svg.contains("<text ")
            && !svg.contains("<image"),
        "{svg}"
    );
    for command in [
        format!("jpg {path:?}"),
        format!("svg {path:?} --quality 80"),
        format!("svg {path:?} --aa 4"),
    ] {
        app.run_command(&command);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), svg);
    }
    let pdf = dir.path().join("graph.pdf");
    app.run_command(&format!("pdf {pdf:?}"));
    assert!(std::fs::read(pdf).unwrap().starts_with(b"%PDF-"));
}

#[test]
fn water_show_as_replaces_representations_while_show_remains_additive() {
    use crate::render_data::{Primitive, primitives};

    let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
    app.load_text(
        include_str!("../../../../axmol-io/tests/fixtures/water-topology.gro"),
        ImportFormat::Gro,
        "waters.gro",
    );
    assert_eq!(app.mol.as_ref().unwrap().bonds.len(), 8);
    let geometry = |app: &AxmolApp| primitives(app.mol.as_ref().unwrap(), &app.style, 0);
    let dots = geometry(&app);
    assert_eq!(dots.len(), 4);

    app.run_command("show sticks, water");
    let additive_sticks = geometry(&app);
    assert!(
        additive_sticks
            .iter()
            .any(|item| matches!(item, Primitive::Cylinder { .. }))
    );
    assert!(additive_sticks.len() > dots.len());
    app.run_command("show lines, water");
    let lines = geometry(&app);
    assert!(lines.len() > additive_sticks.len());
    assert!(lines.iter().any(|item| matches!(item, Primitive::Line(_))));
    app.run_command("as lines, water");
    let replaced_lines = geometry(&app);
    assert!(!replaced_lines.is_empty());
    assert!(
        replaced_lines
            .iter()
            .all(|item| matches!(item, Primitive::Line(_)))
    );
    app.run_command("undo");
    assert_eq!(geometry(&app).len(), lines.len());
    app.run_command("redo");
    assert_eq!(geometry(&app).len(), replaced_lines.len());
    app.run_command("as sticks, water");
    let sticks = geometry(&app);
    assert!(
        sticks
            .iter()
            .any(|item| matches!(item, Primitive::Cylinder { .. }))
    );
    let oxygen_radius = sticks.iter().find_map(|item| match item {
        Primitive::Sphere {
            radius, material, ..
        } if material.slot == 0 => Some(*radius),
        _ => None,
    });
    assert_eq!(
        oxygen_radius.map(f32::to_bits),
        Some(app.style.stick_radius.to_bits())
    );
    app.run_command("hide hydrogens");
    let oxygen_only = geometry(&app);
    assert!(oxygen_only.is_empty());
    app.run_command("hide water");
    assert!(geometry(&app).is_empty());
}

#[test]
fn isolated_water_oxygen_uses_the_regular_unbonded_stick_style() {
    use crate::render_data::{Primitive, primitives};
    let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
    app.load_text(
        "HETATM    1  O   HOH A   1       1.000   2.000   3.000  1.00 20.00           O\nEND\n",
        ImportFormat::Pdb,
        "water.pdb",
    );
    assert!(app.mol.as_ref().unwrap().bonds.is_empty());
    let geometry = |app: &AxmolApp| primitives(app.mol.as_ref().unwrap(), &app.style, 0);
    assert!(matches!(
        geometry(&app).as_slice(),
        [Primitive::Sphere { radius, .. }]
            if radius.to_bits() == app.style.water_dot_style.radius.to_bits()
    ));
    app.run_command("show lines, water");
    assert!(matches!(
        geometry(&app).as_slice(),
        [Primitive::Sphere { radius, .. }]
            if radius.to_bits() == app.style.water_dot_style.radius.to_bits()
    ));
    app.run_command("as sticks, water");
    assert!(matches!(
        geometry(&app).as_slice(),
        [Primitive::Sphere { radius, .. }]
            if radius.to_bits() == app.style.stick_radius.to_bits()
    ));
    app.run_command("as lines, water");
    assert!(geometry(&app).is_empty());
}

#[test]
fn sidebar_keeps_scene_controls_in_the_requested_panel() {
    let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
    let context = egui::Context::default();
    let draw = |app: &mut AxmolApp, native: bool| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 780.0),
            )),
            ..Default::default()
        };
        let mut output = context.run_ui(input, |ui| {
            if !native {
                app.fallback_menu(ui);
            }
            app.draw_sidebar(ui);
            app.draw_settings(ui.ctx(), native);
        });
        output.textures_delta.clear();
        output
            .shapes
            .into_iter()
            .filter_map(|shape| match shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect::<std::collections::HashSet<_>>()
    };
    let initial = draw(&mut app, true);
    assert!(
        SidebarPanel::ALL
            .iter()
            .all(|panel| !initial.contains(panel.title()))
    );
    assert!(initial.contains("command · Tab to complete"));
    assert!(!initial.contains("Mouse"));
    assert!(!initial.contains("AXMol"));
    assert!(!initial.contains("Secondary structure"));
    assert!(initial.iter().all(|line| !line.starts_with("5684 atoms,")));
    for panel in SidebarPanel::ALL {
        app.sidebar_panel = Some(panel);
        draw(&mut app, true);
        let visible = draw(&mut app, true);
        for candidate in SidebarPanel::ALL {
            assert_eq!(visible.contains(candidate.title()), candidate == panel);
        }
        assert_eq!(
            visible.contains("Secondary structure"),
            panel == SidebarPanel::Scene
        );
        assert!(visible.contains("command · Tab to complete"));
    }
    app.sidebar_panel = None;
    let fallback = draw(&mut app, false);
    assert!(fallback.contains("Panels"));
    assert!(!fallback.contains("Mouse"));
    assert!(!fallback.contains("Secondary structure"));
}

#[test]
fn cartoon_panel_commits_the_selected_helix_profile_and_mode() {
    use egui::{Event, FullOutput, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};

    let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
    app.load_text(
        include_str!("../../../../axmol-io/tests/fixtures/rcsb/1crn.pdb"),
        ImportFormat::Pdb,
        "1crn.pdb",
    );
    app.run_command("panel representation");
    let context = egui::Context::default();
    context.all_styles_mut(|style| style.animation_time = 0.0);
    let draw = |app: &mut AxmolApp, events| {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 780.0))),
            events,
            ..Default::default()
        };
        let mut output = context.run_ui(input, |ui| app.draw_settings(ui.ctx(), true));
        output.textures_delta.clear();
        output
    };
    let label = |output: &FullOutput, name: &str| {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == name => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
    };
    let click = |app: &mut AxmolApp, pos| {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        draw(app, vec![Event::PointerMoved(pos)]);
        draw(app, vec![button(true)]);
        draw(app, vec![button(false)]);
    };

    draw(&mut app, Vec::new());
    let output = draw(&mut app, Vec::new());
    click(&mut app, label(&output, "Cartoon").unwrap());
    let output = draw(&mut app, Vec::new());
    assert!(label(&output, "Helix style").is_some());
    click(&mut app, label(&output, "Helix arrowheads").unwrap());
    assert!(app.style.representation_styles.cartoon.arrowheads.helices);
    assert!(
        app.log
            .iter()
            .any(|line| line == "> set cartoon_helix_arrows 1")
    );
    let output = draw(&mut app, Vec::new());
    click(&mut app, label(&output, "Oval").unwrap());
    let output = draw(&mut app, Vec::new());
    click(&mut app, label(&output, "Dumbbell").unwrap());
    assert_eq!(
        app.style.representation_styles.cartoon.helix_profile,
        crate::scene::HelixProfile::Dumbbell
    );
    assert!(
        app.log
            .iter()
            .any(|line| line == "> set cartoon_helix_profile dumbbell")
    );
    let output = draw(&mut app, Vec::new());
    click(&mut app, label(&output, "Ribbon").unwrap());
    let output = draw(&mut app, Vec::new());
    assert!(label(&output, "Curved cylinder").is_some());
    click(&mut app, label(&output, "Straight cylinder").unwrap());
    let output = draw(&mut app, Vec::new());
    assert!(label(&output, "Cylinder radius (Å)").is_some());
    assert_eq!(
        app.style.representation_styles.cartoon.helix_cylinder.mode,
        crate::scene::HelixMode::Straight
    );
    assert!(
        app.log
            .iter()
            .any(|line| line == "> set cartoon_cylindrical_helices 2")
    );
}

#[derive(Debug)]
struct DroppedPath(PathBuf);

impl egui::DroppedFile for DroppedPath {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|error| error.to_string())
    }
}

fn drop_files_on_viewport(app: &mut AxmolApp, paths: Vec<PathBuf>) {
    let input = egui::RawInput {
        dropped_files: paths
            .into_iter()
            .map(|path| std::sync::Arc::new(DroppedPath(path)) as egui::DroppedFileHandle)
            .collect(),
        ..Default::default()
    };
    egui::Context::default()
        .run_ui(input, |ui| {
            app.open_dropped_files(ui.ctx());
            assert!(ui.ctx().input(|input| input.raw.dropped_files.is_empty()));
        })
        .drop_without_applying_deltas();
}

#[test]
fn dropped_xtc_binds_after_structure_load_and_logs_the_attach_command() {
    let dir = tempfile::tempdir().unwrap();
    let topology = dir.path().join("水体系.gro");
    let trajectory = dir.path().join("water trajectory.XTC");
    std::fs::write(
        &topology,
        include_bytes!("../../../../axmol-io/tests/fixtures/water-topology.gro"),
    )
    .unwrap();
    std::fs::write(
        &trajectory,
        include_bytes!("../../../../axmol-io/tests/fixtures/water-trajectory.xtc"),
    )
    .unwrap();
    for separate in [true, false] {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        if separate {
            drop_files_on_viewport(&mut app, vec![topology.clone()]);
            // Simulate dropping the trajectory before the structure import has finished.
            drop_files_on_viewport(&mut app, vec![trajectory.clone()]);
        } else {
            drop_files_on_viewport(&mut app, vec![trajectory.clone(), topology.clone()]);
        }
        app.wait_for_imports();
        assert_eq!(app.active_structure().unwrap().frame_count(), 3);
        let commands: Vec<_> = app
            .log
            .iter()
            .filter(|line| line.starts_with("> "))
            .collect();
        assert_eq!(
            commands,
            [
                &format!("> append \"{}\"", topology.display()),
                &format!("> attach_xtc \"{}\"", trajectory.display()),
            ]
        );
        let mut replay = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        for command in commands {
            replay.run_command(command);
            replay.wait_for_imports();
        }
        assert_eq!(replay.active_structure().unwrap().frame_count(), 3);
    }
}

#[test]
fn dropped_xtc_preserves_the_scene_after_a_failed_structure_or_count_check() {
    let dir = tempfile::tempdir().unwrap();
    let trajectory = dir.path().join("water.xtc");
    std::fs::write(
        &trajectory,
        include_bytes!("../../../../axmol-io/tests/fixtures/water-trajectory.xtc"),
    )
    .unwrap();
    let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
    drop_files_on_viewport(&mut app, vec![trajectory.clone()]);
    app.wait_for_imports();
    assert!(
        app.log
            .last()
            .unwrap()
            .contains("open the matching structure first")
    );

    app.load_text(super::DEMO_PDB, ImportFormat::Pdb, "demo.pdb");
    drop_files_on_viewport(&mut app, vec![trajectory.clone()]);
    app.wait_for_imports();
    assert!(app.log.last().unwrap().contains("topology has 5684"));
    assert_eq!(app.loaded.as_ref().unwrap().name, "demo.pdb");
    assert_eq!(app.active_structure().unwrap().frame_count(), 1);

    app.load_text(
        include_str!("../../../../axmol-io/tests/fixtures/water-topology.gro"),
        ImportFormat::Gro,
        "old.gro",
    );
    drop_files_on_viewport(&mut app, vec![dir.path().join("missing.gro"), trajectory]);
    app.wait_for_imports();
    assert!(
        app.log
            .last()
            .unwrap()
            .contains("structure in the same drop did not load")
    );
    assert_eq!(app.loaded.as_ref().unwrap().name, "old.gro");
    assert_eq!(app.active_structure().unwrap().frame_count(), 1);
}

#[test]
fn dropped_structures_append_across_batches_and_keep_the_scene() {
    let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing.pdb");
    let first = dir.path().join("带空格 structure.pdb");
    let second = dir.path().join("second.pdb");
    let third = dir.path().join("third.pdb");
    let pdb = include_str!("../../../../axmol-io/tests/fixtures/rcsb/1crn.pdb");
    std::fs::write(&first, pdb).unwrap();
    std::fs::write(&second, pdb).unwrap();
    std::fs::write(&third, pdb).unwrap();
    let original = app.loaded.as_ref().unwrap().node;
    for command in [
        "show spheres",
        "set stick_radius, 0.45",
        "set cartoon_flat_sheets, off",
        "set stick_color, cyan",
        "color red",
        "select name CA",
        "color blue",
    ] {
        app.run_command(command);
    }

    drop_files_on_viewport(&mut app, vec![missing.clone()]);
    app.wait_for_imports();
    assert_eq!(app.loaded.as_ref().unwrap().name, "1tii.pdb");
    assert!(app.log.last().unwrap().contains("missing.pdb"));

    drop_files_on_viewport(&mut app, vec![missing, first.clone(), second.clone()]);
    drop_files_on_viewport(&mut app, vec![third.clone()]);
    app.wait_for_imports();
    assert_eq!(app.loaded.as_ref().unwrap().name, "third.pdb");
    let displayed: Vec<_> = app.displayed_objects().collect();
    assert_eq!(displayed.len(), 4);
    let (_, original_view) = displayed
        .iter()
        .find(|(file, _)| file.node == original)
        .unwrap();
    assert!(original_view.style.spheres);
    let red = crate::named_color("red").unwrap();
    let blue = crate::named_color("blue").unwrap();
    assert!(original_view.molecule.color.contains(&blue));
    for (file, view) in displayed.iter().filter(|(file, _)| file.node != original) {
        assert!(view.style.spheres, "{}", file.name);
        assert_eq!(view.style.stick_radius.to_bits(), 0.45_f32.to_bits());
        assert!(!view.style.representation_styles.cartoon.flat_sheets);
        assert_eq!(
            view.style.representation_styles.stick_material.color,
            crate::named_color("cyan"),
        );
        assert!(view.molecule.color.iter().all(|color| *color == red));
        assert!(view.molecule.selected.iter().all(|selected| !selected));
    }
    for path in [first, second, third] {
        assert!(
            app.log
                .iter()
                .any(|line| line == &format!("> append \"{}\"", path.display()))
        );
    }
    assert!(app.log.last().unwrap().starts_with("added third.pdb"));

    let fasta = dir.path().join("reference sequence.fasta");
    std::fs::write(&fasta, ">reference\naC-N\n").unwrap();
    drop_files_on_viewport(&mut app, vec![fasta]);
    app.wait_for_imports();
    assert_eq!(app.loaded.as_ref().unwrap().name, "third.pdb");
    assert_eq!(app.other_objects.len(), 3);
    assert!(
        app.log
            .last()
            .unwrap()
            .starts_with("loaded FASTA reference sequence.fasta")
    );
}

#[test]
fn smiles_imports_keep_the_scene_and_reject_invalid_replacements() {
    let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("two records.smi");
    let second = dir.path().join("additional.smiles");
    std::fs::write(&first, "CCO Ethanol\nCC(=O)O Acetic acid\n").unwrap();
    std::fs::write(&second, "C1CCCCC1 Cyclohexane\n").unwrap();

    let input = egui::RawInput {
        dropped_files: vec![std::sync::Arc::new(DroppedPath(first))],
        ..Default::default()
    };
    egui::Context::default()
        .run_ui(input, |ui| app.open_dropped_files(ui.ctx()))
        .drop_without_applying_deltas();
    app.wait_for_imports();
    assert!(app.graph_view.visible);
    assert_eq!(app.loaded.as_ref().unwrap().name, "1tii.pdb");

    app.run_command(&format!("append \"{}\"", second.display()));
    app.wait_for_imports();
    app.run_command("graph hide");
    assert!(!app.graph_view.visible);
    app.run_command("graph record 3");
    assert!(app.graph_view.visible);
    assert!(!app.log.last().unwrap().contains("must be between"));

    app.run_command("open_smiles C1 invalid ring");
    app.wait_for_imports();
    assert!(app.log.last().unwrap().contains("SMILES line 1"));
    app.run_command("graph record 3");
    assert!(!app.log.last().unwrap().contains("must be between"));

    app.run_command(r"open_smiles C/C=C\C 2-butene");
    app.wait_for_imports();
    assert!(
        app.log
            .last()
            .unwrap()
            .contains("1 molecular graph(s), 4 atoms")
    );
    app.run_command("graph record 3");
    assert!(app.log.last().unwrap().contains("must be between 1 and 1"));
    app.run_command("graph clear");
    assert!(!app.graph_view.visible);
    assert_eq!(app.loaded.as_ref().unwrap().name, "1tii.pdb");
}

#[test]
fn inchi_drop_keeps_the_scene_and_mixes_with_smiles() {
    let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ethanol.inchi");
    let ethanol = "InChI=1S/C2H6O/c1-2-3/h3H,2H2,1H3";
    std::fs::write(&path, format!("{ethanol} Ethanol")).unwrap();
    let input = egui::RawInput {
        dropped_files: vec![std::sync::Arc::new(DroppedPath(path.clone()))],
        ..Default::default()
    };
    egui::Context::default()
        .run_ui(input, |ui| app.open_dropped_files(ui.ctx()))
        .drop_without_applying_deltas();
    app.wait_for_imports();
    assert!(app.graph_view.visible);
    assert!(
        app.log
            .last()
            .unwrap()
            .contains("loaded InChI ethanol.inchi")
    );

    app.run_command("open_smiles CC Ethane");
    app.wait_for_imports();
    app.run_command(&format!("append \"{}\"", path.display()));
    app.wait_for_imports();
    assert!(
        app.log
            .last()
            .unwrap()
            .contains("loaded InChI ethanol.inchi")
    );

    app.run_command("open_inchi LFQSCWFLJHTTHZ-UHFFFAOYSA-N");
    app.wait_for_imports();
    assert!(app.log.last().unwrap().contains("InChI line 1"));
    app.run_command("graph record 2");
    assert_eq!(app.log.last().unwrap(), "> graph record 2");
    assert!(app.graph_view.visible);

    app.run_command(&format!("open_inchi {ethanol} Ethanol"));
    app.wait_for_imports();
    assert!(
        app.log
            .last()
            .unwrap()
            .contains("loaded InChI console input")
    );
    app.run_command("graph record 2");
    assert!(app.log.last().unwrap().contains("between 1 and 1"));
    app.run_command("graph hide");
    assert!(!app.graph_view.visible);
    assert_eq!(app.loaded.as_ref().unwrap().name, "1tii.pdb");
}

#[test]
fn console_accepts_and_recalls_commands_at_the_bottom_of_a_small_window() {
    let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
    app.log
        .extend((0..80).map(|index| format!("Log line {index}")));
    let context = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(720.0, 480.0));
    let other_field = egui::Id::new("other_input");
    let mut other_input = String::new();
    let mut draw = |events| {
        let input = egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        context
            .run_ui(input, |ui| {
                app.draw_sidebar(ui);
                ui.add(egui::TextEdit::singleline(&mut other_input).id(other_field));
            })
            .drop_without_applying_deltas();
        context
            .read_response(egui::Id::new("console_command"))
            .unwrap()
    };
    let response = draw(Vec::new());
    assert!(screen.contains_rect(response.rect));
    assert!(response.rect.bottom() > screen.bottom() - 24.0);
    assert!(response.has_focus());
    let key = |key| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    assert!(draw(vec![egui::Event::Text("help".into()), key(Enter)]).has_focus());
    draw(vec![
        egui::Event::Text("projection orthographic".into()),
        key(Enter),
    ]);
    draw(vec![key(ArrowUp)]);
    draw(vec![key(ArrowUp)]);
    draw(vec![key(ArrowUp), key(Enter)]);
    draw(vec![egui::Event::Text("show cartoon".into())]);
    draw(vec![key(ArrowUp)]);
    draw(vec![key(ArrowUp)]);
    draw(vec![key(ArrowDown)]);
    draw(vec![key(ArrowDown), key(Enter)]);
    draw(vec![
        egui::Event::Text("objects".into()),
        egui::Event::Key {
            key: ArrowUp,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::SHIFT,
        },
        key(Enter),
    ]);
    context.memory_mut(|memory| memory.request_focus(other_field));
    assert!(
        !draw(vec![
            egui::Event::Text("other field draft".into()),
            key(ArrowUp)
        ])
        .has_focus()
    );
    assert_eq!(other_input, "other field draft");
    let submitted: Vec<_> = app
        .log
        .iter()
        .filter(|line| line.starts_with("> "))
        .collect();
    assert_eq!(
        submitted,
        [
            "> help",
            "> projection orthographic",
            "> help",
            "> show cartoon",
            "> objects"
        ]
    );
}

#[test]
fn pointer_drag_rotates_the_viewport_in_the_drag_direction() {
    let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
    app.mol = None;
    app.cam.set_angles(0.0, 0.0);
    let context = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 200.0));
    let start = screen.center();
    let finish = start + egui::vec2(24.0, 17.0);

    let mut draw = |events| {
        let input = egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        context
            .run_ui(input, |ui| app.draw_viewport(ui))
            .drop_without_applying_deltas();
        app.cam
            .project([0.0, 0.0, 10.0], [0.0; 3], 300.0, 200.0)
            .unwrap()
    };
    draw(vec![egui::Event::PointerMoved(start)]);
    let before = draw(vec![egui::Event::PointerButton {
        pos: start,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    }]);
    let after = draw(vec![egui::Event::PointerMoved(finish)]);
    assert!(after.x > before.x && after.y > before.y);
    let stationary = draw(Vec::new());
    assert!((stationary.x - after.x).abs() < 1e-4 && (stationary.y - after.y).abs() < 1e-4);
    draw(vec![egui::Event::PointerButton {
        pos: finish,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    let mut commands = app
        .log
        .iter()
        .filter(|line| line.starts_with("> orientation "));
    let command = commands.next().unwrap();
    assert!(commands.next().is_none());
    let mut replay = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
    replay.run_command(command);
    assert_eq!(
        app.cam.axes.map(|axis| axis.map(f32::to_bits)),
        replay.cam.axes.map(|axis| axis.map(f32::to_bits))
    );
    assert_eq!(app.cam.pan.map(f32::to_bits), [0; 2]);
}

#[test]
fn right_drag_zooms_and_alt_left_drag_pans() {
    use egui::{Event, Modifiers, PointerButton};

    let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
    let context = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 200.0));
    let start = screen.center();
    let end = start + egui::vec2(24.0, 17.0);
    for (button, modifiers) in [
        (PointerButton::Secondary, Modifiers::NONE),
        (PointerButton::Primary, Modifiers::ALT),
    ] {
        let event = |pos, pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers,
        };
        let mut draw = |events| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            context
                .run_ui(input, |ui| app.draw_viewport(ui))
                .drop_without_applying_deltas();
        };
        draw(vec![Event::PointerMoved(start)]);
        draw(vec![event(start, true)]);
        draw(vec![Event::PointerMoved(end)]);
        draw(vec![event(end, false)]);
    }
    assert!(app.cam.zoom > 1.0);
    assert_eq!(
        app.cam.pan.map(f32::to_bits),
        [24.0_f32, 17.0].map(f32::to_bits)
    );
    let commands: Vec<_> = app
        .log
        .iter()
        .filter(|line| line.starts_with("> "))
        .collect();
    assert_eq!(commands.len(), 2);
    assert!(commands[0].starts_with("> zoom "));
    assert_eq!(commands[1], "> pan 24 17");
}

#[test]
fn middle_drag_pans_the_whole_viewport_and_logs_the_final_offset() {
    use std::sync::Arc;

    let mut app = AxmolApp::new(None, Vec::new(), None, Arc::default());
    app.mol = None;
    let axes = app.cam.axes.map(|axis| axis.map(f32::to_bits));
    let context = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 200.0));
    let start = screen.center();
    let finish = start + egui::vec2(24.0, -17.0);
    let press = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Middle,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let mut draw = |events| {
        let mut input = egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(2.0);
        context
            .run_ui(input, |ui| app.draw_viewport(ui))
            .drop_without_applying_deltas();
        app.cam.pan.map(f32::to_bits)
    };
    draw(vec![egui::Event::PointerMoved(start)]);
    assert_eq!(draw(vec![press(start, true)]), [0; 2]);
    let midway = draw(vec![egui::Event::PointerMoved(
        start + egui::vec2(12.0, -6.0),
    )]);
    assert_eq!(midway, [24.0_f32, -12.0].map(f32::to_bits));
    let outside = egui::pos2(10.0, -5.0);
    assert_eq!(draw(vec![egui::Event::PointerMoved(outside)]), midway);
    assert_eq!(
        draw(vec![egui::Event::PointerMoved(
            start + egui::vec2(12.0, -6.0)
        )]),
        midway
    );
    let final_pan = draw(vec![
        egui::Event::PointerMoved(finish),
        press(finish, false),
    ]);
    assert_eq!(final_pan, [48.0_f32, -34.0].map(f32::to_bits));
    assert_eq!(axes, app.cam.axes.map(|axis| axis.map(f32::to_bits)));

    let commands: Vec<_> = app
        .log
        .iter()
        .filter(|line| line.starts_with("> "))
        .collect();
    assert_eq!(commands, ["> pan 48 -34"]);
    let mut replay = AxmolApp::new(None, Vec::new(), None, Arc::default());
    replay.run_command(commands[0]);
    replay.run_command("pan NaN 12");
    assert_eq!(final_pan, replay.cam.pan.map(f32::to_bits));
}

#[test]
fn sidebar_and_overlaid_controls_do_not_move_the_viewport_camera() {
    let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
    app.mol = None;
    let context = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 600.0));
    let sidebar = egui::pos2(180.0, 300.0);
    let viewport = egui::pos2(390.0, 300.0);
    let settings = egui::Id::new("settings");
    let mut draw = |events| {
        let input = egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        context
            .run_ui(input, |ui| {
                app.draw_sidebar(ui);
                egui::CentralPanel::default().show(ui, |ui| app.draw_viewport(ui));
                egui::Window::new("Settings")
                    .id(settings)
                    .fixed_rect(egui::Rect::from_min_size(
                        egui::pos2(700.0, 140.0),
                        egui::vec2(140.0, 125.0),
                    ))
                    .show(ui.ctx(), |ui| ui.label("Settings panel"));
            })
            .drop_without_applying_deltas();
        (
            app.cam.zoom.to_bits(),
            app.cam.axes.map(|axis| axis.map(f32::to_bits)),
        )
    };
    let moved = egui::Event::PointerMoved;
    let wheel = || egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, 1.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    };
    let press = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };

    draw(Vec::new());
    draw(Vec::new());
    let covered = context
        .memory(|memory| memory.area_rect(settings))
        .unwrap()
        .center();
    assert!(covered.x > viewport.x);
    let initial = draw(vec![moved(sidebar)]);
    assert_eq!(draw(vec![wheel()]), initial);
    assert_eq!(draw(vec![moved(viewport)]), initial);
    assert_eq!(draw(vec![moved(covered), wheel()]), initial);
    assert_eq!(draw(vec![moved(viewport)]), initial);
    let zoomed = draw(vec![wheel()]);
    assert!(f32::from_bits(zoomed.0) > f32::from_bits(initial.0));

    let at_sidebar = draw(vec![moved(sidebar)]);
    draw(vec![press(sidebar, true)]);
    assert_eq!(draw(vec![moved(viewport)]), at_sidebar);
    draw(vec![press(viewport, false)]);
    draw(vec![moved(sidebar)]);
    draw(vec![moved(viewport)]);
    let pressed = draw(vec![press(viewport, true)]);
    let rotated = draw(vec![moved(viewport + egui::vec2(30.0, 8.0))]);
    assert_ne!(rotated.1, pressed.1);
    assert_eq!(draw(vec![moved(sidebar)]).1, rotated.1);
    assert_eq!(draw(vec![moved(viewport)]).1, rotated.1);
    assert_ne!(
        draw(vec![moved(viewport + egui::vec2(15.0, 0.0))]).1,
        rotated.1
    );
    let overlaid = draw(vec![moved(covered)]);
    assert_eq!(
        draw(vec![moved(covered + egui::vec2(10.0, 0.0)), wheel()]),
        overlaid
    );
    draw(vec![press(covered, false)]);
    let mut commands = app.log.iter().filter(|line| line.starts_with("> zoom "));
    let command = commands.next().unwrap();
    assert!(commands.next().is_none());
    let mut replay = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
    replay.run_command(command);
    assert_eq!(app.cam.zoom.to_bits(), replay.cam.zoom.to_bits());
}
