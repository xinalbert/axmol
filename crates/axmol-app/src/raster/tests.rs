use super::*;

#[test]
fn explicit_empty_bond_table_draws_atoms_without_distance_bonds() {
    let text = include_str!("../../../axmol-io/tests/fixtures/ligands/records.sdf");
    let result = axmol_io::import_text(axmol_io::ImportFormat::Sdf, text).unwrap();
    let molecule = Molecule::from_structure(&result.structures()[1], 0, "explicit zero bonds");
    assert_eq!(molecule.bonds.len(), 0);
    let primitives = crate::render_data::primitives(&molecule, &Style::default(), 0);
    assert_eq!(primitives.len(), 2);
    for (slot, primitive) in primitives.iter().enumerate() {
        assert!(matches!(
            primitive,
            crate::render_data::Primitive::Sphere { material, .. } if material.slot == slot
        ));
    }
}

fn junction() -> Molecule {
    let input = include_str!("../../tests/fixtures/stick_junction.pdb");
    let data = axmol_io::import_text(axmol_io::ImportFormat::Pdb, input).unwrap();
    let structure = &data.structures()[0];
    Molecule::from_structure(structure, 0, "junction")
}

#[test]
fn wireframe_keeps_bond_order_colours_and_the_visible_half() {
    use crate::render_data::{Primitive, primitives};
    use axmol_core::BondOrder;

    let mut mol = junction();
    mol.bonds.retain(|bond| bond.a == 0 && bond.b == 1);
    assert_eq!(mol.bonds.len(), 1);
    mol.atoms[0].pos = [0.0; 3];
    mol.atoms[1].pos = [2.0, 0.0, 0.0];
    mol.color[0] = [0.0, 1.0, 0.0];
    mol.color[1] = [1.0, 0.0, 0.0];
    let style = Style {
        sticks: false,
        lines: true,
        line_width: 1.0,
        ..Style::default()
    };
    let lines = |mol: &Molecule| {
        primitives(mol, &style, 2)
            .into_iter()
            .filter_map(|primitive| match primitive {
                Primitive::Line(line) => Some(line),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    for (order, expected_offsets) in [
        (BondOrder::Double, &[-1.5_f32, 1.5][..]),
        (BondOrder::Triple, &[-3.0, 0.0, 3.0][..]),
        (BondOrder::Aromatic, &[-1.5, 1.5, 1.5][..]),
    ] {
        mol.bonds[0].order = order;
        let strokes = lines(&mol);
        assert_eq!(strokes.len(), 2 * expected_offsets.len());
        for (half, strokes) in strokes.chunks_exact(expected_offsets.len()).enumerate() {
            for (stroke, offset) in strokes.iter().zip(expected_offsets) {
                assert_eq!(stroke.offset_px.to_bits(), offset.to_bits());
                assert_eq!(
                    stroke.color.map(f32::to_bits),
                    mol.color[half].map(f32::to_bits)
                );
                assert_eq!(stroke.pick_slot, Some(mol.atoms.len() + 2));
            }
            if order == BondOrder::Aromatic {
                assert!(strokes[1].ends[0][0] > strokes[0].ends[0][0]);
                assert!(strokes[1].ends[1][0] < strokes[2].ends[0][0]);
                assert!(strokes[2].ends[1][0] < strokes[0].ends[1][0]);
            }
        }
    }
    mol.visible[1] = false;
    let visible = lines(&mol);
    assert_eq!(visible.len(), 3);
    assert_eq!(
        visible[0].ends.map(|point| point.map(f32::to_bits)),
        [[0.0; 3], [1.0, 0.0, 0.0]].map(|point| point.map(f32::to_bits))
    );
    mol.atoms[1].present = false;
    assert!(lines(&mol).is_empty());
}

fn camera() -> Camera {
    let mut camera = Camera {
        distance: 12.0,
        ..Camera::default()
    };
    camera.set_angles(0.0, 0.0);
    camera
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn pick(frame: &Frame, screen_x: f32, screen_y: f32) -> i64 {
    frame.pick_id[screen_y.round() as usize * frame.width + screen_x.round() as usize]
}

#[test]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
fn stick_interiors_and_junctions_cover_every_interior_pixel() {
    let mol = junction();
    let cam = camera();
    let style = Style::default();
    let frame = render(&mol, &cam, &style, 320, 320, &[]);
    let project = |p| cam.project(p, mol.center, 320., 320.).unwrap();
    for atom in &mol.atoms {
        let screen = project(atom.pos);
        let radius = 0.85 * style.stick_radius * cam.focal_px(320.) / screen.depth;
        for pixel_y in (screen.y - radius).ceil() as usize..=(screen.y + radius).floor() as usize {
            for pixel_x in
                (screen.x - radius).ceil() as usize..=(screen.x + radius).floor() as usize
            {
                if (pixel_x as f32 - screen.x).hypot(pixel_y as f32 - screen.y) < radius {
                    assert!(
                        frame.pick_id[pixel_y * frame.width + pixel_x] >= 0,
                        "open joint at {pixel_x},{pixel_y}"
                    );
                }
            }
        }
    }
    for bond in &mol.bonds {
        let start = project(mol.atoms[bond.a].pos);
        let end = project(mol.atoms[bond.b].pos);
        let (delta_x, delta_y) = (end.x - start.x, end.y - start.y);
        let projected_length = delta_x.hypot(delta_y);
        let radius = 0.75 * style.stick_radius * cam.focal_px(320.) / start.depth.max(end.depth);
        for step in 0..=projected_length.ceil() as usize {
            let progress = step as f32 / projected_length.ceil();
            for offset in -(radius as i32)..=radius as i32 {
                let screen_x =
                    start.x + progress * delta_x - offset as f32 * delta_y / projected_length;
                let screen_y =
                    start.y + progress * delta_y + offset as f32 * delta_x / projected_length;
                assert!(
                    pick(&frame, screen_x, screen_y) >= 0,
                    "hole inside bond at {screen_x},{screen_y}"
                );
            }
        }
    }
}

#[test]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn both_halves_have_their_atoms_colour_and_pick_id() {
    let mut mol = junction();
    mol.bonds.retain(|b| b.a == 0 && b.b == 1);
    mol.color[0] = [1., 0., 0.];
    mol.color[1] = [0., 0., 1.];
    let style = Style {
        ambient: 1.,
        direct: 0.,
        specular: 0.,
        ..Style::default()
    };
    let cam = camera();
    let frame = render(&mol, &cam, &style, 320, 320, &[]);
    let start = cam
        .project(mol.atoms[0].pos, mol.center, 320., 320.)
        .unwrap();
    let end = cam
        .project(mol.atoms[1].pos, mol.center, 320., 320.)
        .unwrap();
    for (t, id, rgb) in [(0.4, 0, [255, 0, 0]), (0.6, 1, [0, 0, 255])] {
        let pixel_x = (start.x + t * (end.x - start.x)).round() as usize;
        let pixel_y = (start.y + t * (end.y - start.y)).round() as usize;
        let pixel_index = pixel_y * frame.width + pixel_x;
        assert_eq!(frame.pick_id[pixel_index], id);
        assert_eq!(frame.rgba[pixel_index * 4..pixel_index * 4 + 3], rgb);
    }
}

#[test]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn end_on_stick_has_a_round_pickable_near_end() {
    let mut mol = junction();
    mol.bonds.retain(|b| b.a == 0 && b.b == 1);
    mol.center = [0.; 3];
    mol.atoms[0].pos = [0., 0., -1.];
    mol.atoms[1].pos = [0., 0., 1.];
    let cam = camera();
    let frame = render(&mol, &cam, &Style::default(), 160, 160, &[]);
    assert_eq!(pick(&frame, 80., 80.), 1);
    assert_eq!(pick(&frame, 85., 80.), 1);
    assert!((frame.depth[80 * 160 + 80] - 10.75).abs() < 0.002);
    mol.visible[1] = false;
    let hidden = render(&mol, &cam, &Style::default(), 160, 160, &[]);
    assert!(hidden.pick_id.iter().all(|&id| id == -1));
}

#[test]
fn selection_slots_track_visible_atoms_residues_and_bonds() {
    let mut molecule = junction();
    molecule.highlight_selection = true;
    molecule.selected[0] = true;
    let residue = crate::representation::index(molecule.atoms[0].residue_key);
    let residue_slots = 1 + molecule
        .atoms
        .iter()
        .map(|atom| crate::representation::index(atom.residue_key))
        .max()
        .unwrap();
    let atom_count = molecule.atoms.len();
    let mut slots = vec![0, 1];
    crate::render_data::append_selection_slots(&mut slots, &molecule, residue_slots);
    assert_eq!(slots[2], 1);
    assert_eq!(slots[2 + atom_count + residue], 1);
    let bonds = &slots[2 + atom_count + residue_slots..];
    for (flag, bond) in bonds.iter().zip(&molecule.bonds) {
        assert_eq!(*flag, u32::from(bond.a == 0 || bond.b == 0));
    }
    molecule.visible[0] = false;
    slots.clear();
    crate::render_data::append_selection_slots(&mut slots, &molecule, residue_slots);
    assert!(slots.iter().all(|&flag| flag == 0));
}
