use super::*;

#[test]
fn frame_updates_refresh_bounds_and_water_presence_without_stale_coordinates() {
    use axmol_core::{CoordinateFrame, FrameProperties};
    let imported = axmol_io::import_text(
        axmol_io::ImportFormat::Gro,
        include_str!("../../../axmol-io/tests/fixtures/water-topology.gro"),
    )
    .unwrap();
    let structure = &imported.structures()[0];
    let mut mol = Molecule::from_structure(structure, 0, "water");
    mol.selected[0] = true;
    let mut positions = vec![None; mol.atoms.len()];
    positions[0] = Some([-5.0, -2.0, 1.0]);
    positions[3] = Some([15.0, 4.0, 9.0]);
    // Valid scientific coordinates can exceed the viewport's f32 range.
    positions[6] = Some([f64::MAX, 0.0, 0.0]);
    for positions in [
        positions,
        vec![None; mol.atoms.len()],
        vec![Some([2.0; 3]); mol.atoms.len()],
    ] {
        let frame = CoordinateFrame::from_optional_positions(
            structure.topology(),
            positions,
            FrameProperties::empty(),
        )
        .unwrap();
        mol.update_frame_positions(&frame);
        let present = mol.atoms.iter().filter(|atom| atom.present).count();
        let (center, radius): ([f32; 3], f32) = match present {
            2 => ([5.0, 1.0, 5.0], 13.0),
            0 => ([0.0; 3], 10.0),
            12 => ([2.0; 3], 3.5),
            _ => panic!("unexpected presence count {present}"),
        };
        assert_eq!(mol.center.map(f32::to_bits), center.map(f32::to_bits));
        assert_eq!(mol.radius.to_bits(), radius.to_bits());
        assert!(mol.selected[0]);
        let reference = Molecule::from_frame(structure, Some(&frame), "reference");
        for (atom, expected) in mol.atoms.iter().zip(&reference.atoms) {
            assert_eq!(atom.pos, expected.pos);
            assert_eq!(atom.present, expected.present);
            assert_eq!(atom.is_water_oxygen(), expected.is_water_oxygen());
        }
    }
}

#[test]
fn scoped_sticks_distinguish_hidden_bonds_from_unbonded_residues() {
    use crate::render_data::{Primitive, primitives};
    use crate::scene::Representation;
    let input =
        include_str!("../../../axmol-io/tests/fixtures/water-topology.gro").replace("SOL", "LIG");
    let imported = axmol_io::import_text(axmol_io::ImportFormat::Gro, &input).unwrap();
    let mut mol = Molecule::from_structure(&imported.structures()[0], 0, "ligand");
    mol.bonds.retain(|bond| bond.a < 6 && bond.b < 6);
    let mut mask = vec![false; mol.atoms.len()];
    for slot in [0, 1, 6] {
        mask[slot] = true;
    }
    mol.representation_masks[Representation::Sticks as usize] = Some(mask);
    mol.visible[1] = false;
    let spheres = |mol: &Molecule| {
        primitives(mol, &Style::default(), 0)
            .into_iter()
            .map(|primitive| match primitive {
                Primitive::Sphere { material, .. } => material.slot,
                _ => panic!("no complete visible bond should be drawn"),
            })
            .collect::<Vec<_>>()
    };
    // The bonded residue stays hidden; a truly unbonded residue stays visible.
    assert_eq!(spheres(&mol), [6]);
    mol.draw_unbonded_atoms = true;
    assert_eq!(spheres(&mol), [0, 6]);
    mol.atoms[6].present = false;
    assert_eq!(spheres(&mol), [0]);
}

#[test]
fn scene_primitives_keep_order_and_pick_offsets_after_an_empty_object() {
    use crate::render_data::{Geometry, Primitive, RenderObject};
    let mut empty = junction();
    empty.visible.fill(false);
    let mol = junction();
    let style = Style::default();
    let views = [&empty, &mol, &mol].map(|molecule| RenderObject {
        node: 0,
        molecule,
        style: &style,
        backbone: None,
    });
    let per_object = crate::render_data::primitives(&mol, &style, 0);
    let scene = Geometry(views.into_iter()).primitives();
    assert_eq!(scene.len(), per_object.len() * 2);
    let stride = mol.atoms.len() + mol.bonds.len();
    for (index, primitive) in scene.iter().enumerate() {
        let offset = stride * (1 + index / per_object.len());
        match (*primitive, per_object[index % per_object.len()]) {
            (
                Primitive::Sphere {
                    center, material, ..
                },
                Primitive::Sphere {
                    center: expected,
                    material: owner,
                    ..
                },
            ) => {
                assert_eq!(center, expected);
                assert_eq!(material.slot, owner.slot + offset);
                assert_eq!(material.color, owner.color);
            }
            (
                Primitive::Cylinder {
                    ends, materials, ..
                },
                Primitive::Cylinder {
                    ends: expected,
                    materials: owners,
                    ..
                },
            ) => {
                assert_eq!(ends, expected);
                for (material, owner) in materials.into_iter().zip(owners) {
                    assert_eq!(material.slot, owner.slot + offset);
                    assert_eq!(material.color, owner.color);
                }
            }
            _ => panic!("primitive order changed"),
        }
    }
}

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
fn component_templates_allow_inference_between_adjacent_residues() {
    use axmol_core::BondSource;

    let input = include_str!("../../tests/fixtures/ring_valence.cif");
    let (columns, _) = input.split_once("HETATM").unwrap();
    let peptide = format!(
        "{columns}ATOM 1 C CA . GLY A 1 CA GLY A 1 ? 0.000 0.000 0.000 1 0 1\n\
         ATOM 2 C C . GLY A 1 C GLY A 1 ? 1.520 0.000 0.000 1 0 1\n\
         ATOM 3 N N . ALA A 2 N ALA A 2 ? 2.850 0.000 0.000 1 0 1\n\
         ATOM 4 C CA . ALA A 2 CA ALA A 2 ? 4.300 0.000 0.000 1 0 1\n\
         loop_\n_chem_comp_bond.comp_id\n_chem_comp_bond.atom_id_1\n\
         _chem_comp_bond.atom_id_2\n_chem_comp_bond.value_order\nGLY CA C sing\nALA N CA sing\n",
    );
    let imported = axmol_io::import_text(axmol_io::ImportFormat::Mmcif, &peptide).unwrap();
    let molecule = Molecule::from_structure(&imported.structures()[0], 0, "peptide");
    assert_eq!(molecule.bonds.len(), 3);
    assert!(
        molecule.bonds.iter().any(|bond| {
            [bond.a, bond.b] == [1, 2] && bond.source == BondSource::GeometryInferred
        })
    );
}

#[test]
fn component_rings_get_inner_sticks_and_untemplated_bonds_are_inferred() {
    use crate::render_data::{Primitive, primitives};
    use axmol_core::{BondOrder, BondSource};

    let input = include_str!("../../tests/fixtures/ring_valence.cif");
    let imported = axmol_io::import_text(axmol_io::ImportFormat::Mmcif, input).unwrap();
    let molecule = Molecule::from_structure(&imported.structures()[0], 0, "ring valence");
    assert_eq!(molecule.bonds.len(), 14);
    assert_eq!(
        molecule
            .bonds
            .iter()
            .filter(|bond| bond.order == BondOrder::Aromatic
                && bond.source == BondSource::ComponentDictionary)
            .count(),
        6
    );
    assert_eq!(
        molecule
            .bonds
            .iter()
            .filter(|bond| bond.order == BondOrder::Double
                && bond.source == BondSource::ComponentDictionary)
            .count(),
        3
    );
    assert!(
        molecule
            .bonds
            .iter()
            .any(|bond| [bond.a, bond.b] == [11, 12] && bond.source == BondSource::GeometryInferred)
    );

    let draw_data = primitives(&molecule, &Style::default(), 0);
    let cylinders = draw_data
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Cylinder {
                ends,
                radius,
                materials,
            } => Some((*ends, *radius, *materials)),
            Primitive::Line(_) | Primitive::Sphere { .. } => None,
        })
        .collect::<Vec<_>>();
    let inner_sticks = cylinders
        .iter()
        .filter(|(_, radius, materials)| {
            *radius < 0.1
                && materials.iter().all(|material| material.slot < 11)
                && materials[0].slot / 6 == materials[1].slot / 6
        })
        .collect::<Vec<_>>();
    assert_eq!(inner_sticks.len(), 14);
    for (ends, _, materials) in inner_sticks {
        let [a, b] = materials.map(|material| material.slot);
        let center_x = if a < 6 { 0.0 } else { 5.0 };
        let distance = |p: [f32; 3]| (p[0] - center_x).hypot(p[1]);
        let midpoint =
            |[p, q]: [[f32; 3]; 2]| std::array::from_fn(|axis| (p[axis] + q[axis]) * 0.5);
        let distance_to_center = distance(midpoint(*ends));
        if a == b {
            assert!(distance_to_center < 1.1);
        } else {
            assert!(distance_to_center < distance(midpoint([a, b].map(|i| molecule.atoms[i].pos))));
        }
    }

    let thin_bonds = |primitives: &[Primitive], first: usize, second: usize| {
        primitives
            .iter()
            .filter(|primitive| {
                matches!(
                    primitive,
                    Primitive::Cylinder {
                        radius,
                        materials,
                        ..
                    } if *radius < 0.1
                        && ((materials[0].slot == first && materials[1].slot == second)
                            || (materials[0].slot == second && materials[1].slot == first))
                )
            })
            .count()
    };
    assert_eq!(thin_bonds(&draw_data, 13, 14), 1);

    let mut triple_bond = molecule.clone();
    let bond = triple_bond
        .bonds
        .iter_mut()
        .find(|bond| [bond.a, bond.b] == [13, 14])
        .unwrap();
    bond.order = BondOrder::Triple;
    let triple_primitives = primitives(&triple_bond, &Style::default(), 0);
    assert_eq!(thin_bonds(&triple_primitives, 13, 14), 2);
}

#[test]
fn isolated_valence_and_coordination_have_distinct_geometry() {
    use crate::{
        render_data::{Primitive, primitives},
        scene::{AromaticStyle, BondValence},
    };
    use axmol_core::{BondKind, BondOrder};

    let mut mol = junction();
    mol.bonds.retain(|bond| [bond.a, bond.b] == [0, 1]);
    mol.atoms[0].pos = [0.0; 3];
    mol.atoms[1].pos = [4.0, 0.0, 0.0];
    let cylinders = |mol: &Molecule, style: &Style| {
        primitives(mol, style, 0)
            .into_iter()
            .filter_map(|primitive| match primitive {
                Primitive::Cylinder {
                    ends, materials, ..
                } => Some((ends, materials.map(|material| material.slot))),
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    let mut style = Style::default();
    mol.bonds[0].order = BondOrder::Double;
    let offset = cylinders(&mol, &style);
    assert_eq!(offset.len(), 2);
    assert!(offset[0].0[0][1].abs() < f32::EPSILON);
    assert!(offset[1].0[0][1] > 0.0);
    style.bond_display.valence = BondValence::Symmetric;
    style.bond_display.spacing = 2.0;
    let symmetric = cylinders(&mol, &style);
    assert_eq!(symmetric.len(), 2);
    assert!((symmetric[0].0[0][1] + symmetric[1].0[0][1]).abs() < f32::EPSILON);
    assert!((symmetric[1].0[0][1] - offset[1].0[0][1]).abs() < f32::EPSILON);
    style.bond_display.valence = BondValence::Off;
    assert_eq!(cylinders(&mol, &style).len(), 1);

    style.bond_display.valence = BondValence::Offset;
    mol.bonds[0].order = BondOrder::Aromatic;
    let dashed = cylinders(&mol, &style);
    assert_eq!(dashed.len(), 3);
    assert_eq!(dashed[1].1, [0, 0]);
    assert_eq!(dashed[2].1, [1, 1]);
    assert!(dashed[1].0[1][0] < dashed[2].0[0][0]);
    style.bond_display.aromatic = AromaticStyle::Solid;
    assert_eq!(cylinders(&mol, &style).len(), 2);

    mol.bonds[0].kind = BondKind::Coordination;
    let coordination = cylinders(&mol, &style);
    assert_eq!(coordination.len(), 6);
    assert!(coordination[..3].iter().all(|(_, slots)| *slots == [0, 0]));
    assert!(coordination[3..].iter().all(|(_, slots)| *slots == [1, 1]));
    style.sticks = false;
    style.lines = true;
    let lines = primitives(&mol, &style, 0);
    assert_eq!(lines.len(), 6);
    assert!(lines.iter().all(|primitive| matches!(
        primitive, Primitive::Line(line) if line.pick_slot == Some(mol.atoms.len())
    )));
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
        for strokes in strokes.chunks_exact(expected_offsets.len()) {
            for (stroke, offset) in strokes.iter().zip(expected_offsets) {
                assert_eq!(stroke.offset_px.to_bits(), offset.to_bits());
                assert_eq!(
                    stroke.colors.map(|color| color.map(f32::to_bits)),
                    stroke.ends.map(|point| crate::render_data::bond_color(
                        [mol.color[0], mol.color[1]],
                        point[0] * 0.5
                    )
                    .map(f32::to_bits))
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
    for (t, id, rgb) in [(0.2, 0, [255, 0, 0]), (0.8, 1, [0, 0, 255])] {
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
