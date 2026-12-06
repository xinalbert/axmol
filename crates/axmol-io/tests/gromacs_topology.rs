use std::{fs, path::Path};

use axmol_core::{BondOrder, BondSource};
use axmol_io::{ImportFormat, import_gromacs_topology};

const TOP: &str = include_str!("fixtures/water-topology.top");
const GRO: &str = include_str!("fixtures/water-topology.gro");

#[test]
fn expands_molecules_using_explicit_connectivity_and_gro_coordinates() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let imported = import_gromacs_topology(
        fixtures.join("water-topology.top"),
        fixtures.join("water-topology.gro"),
    )
    .unwrap();
    assert!(imported.diagnostics().is_empty());
    let [structure] = imported.structures() else {
        panic!("expected one record");
    };
    assert_eq!(structure.provenance().format(), ImportFormat::GroTopology);
    assert!(structure.has_explicit_bond_table());
    let topology = structure.topology();
    assert_eq!(topology.chains().len(), 4);
    assert_eq!(topology.residues()[3].auth_sequence().unwrap().raw(), "4");
    assert_eq!(topology.residues()[3].label_sequence().unwrap().raw(), "1");
    let sites: Vec<_> = topology
        .atoms()
        .iter()
        .map(|atom| (atom.name(), atom.element().symbol().unwrap()))
        .collect();
    assert_eq!(sites, [("OW", "O"), ("HW1", "H"), ("HW2", "H")].repeat(4));
    assert_eq!(topology.atoms()[11].source_ids().serial, Some(12));
    let endpoints: Vec<_> = topology
        .bonds()
        .iter()
        .map(|bond| {
            assert_eq!(bond.order(), BondOrder::Unknown);
            assert_eq!(bond.source(), BondSource::ExplicitFile);
            let serial = |atom| topology.atom(atom).unwrap().source_ids().serial.unwrap();
            (serial(bond.atom_a()), serial(bond.atom_b()))
        })
        .collect();
    assert_eq!(
        endpoints,
        [
            (1, 2),
            (1, 3),
            (4, 5),
            (4, 6),
            (7, 8),
            (7, 9),
            (10, 11),
            (10, 12)
        ]
    );
    let frame = &structure.frames()[0];
    let (_, position) = frame.present_positions().nth(3).unwrap();
    assert_eq!(
        position.map(f64::to_bits),
        [4.0_f64, 1.0, 0.0].map(f64::to_bits)
    );
    assert_eq!(
        frame
            .unit_cell()
            .unwrap()
            .lengths_angstrom()
            .map(f64::to_bits),
        [20.0_f64; 3].map(f64::to_bits)
    );
    let oxygen = &structure.record().unwrap().atoms[0];
    assert_eq!(oxygen.source_type.as_deref(), Some("OW"));
    assert_eq!(
        oxygen.partial_charge.map(f64::to_bits),
        Some((-0.834_f64).to_bits())
    );
}

#[test]
fn distinguishes_covalent_and_non_covalent_interactions_in_a_standalone_itp() {
    let dir = tempfile::tempdir().unwrap();
    let itp = dir.path().join("molecule.itp");
    let gro = dir.path().join("coordinates.gro");
    let modified_top = TOP.split("[ system ]").next().unwrap().replace(
        "[ settles ]\n1 1 0.1 0.1633",
        "[ bonds ]\n1 2 1\n2 1 5\n2 3 6 0.1 10\n[ constraints ]\n1 3 1 0.1\n2 3 2 0.16",
    );
    let snapshot: Vec<_> = GRO.lines().collect();
    fs::write(&itp, modified_top).unwrap();
    fs::write(
        &gro,
        format!(
            "fragment t=2.5\n3\n{}\n{}\n",
            snapshot[2..5].join("\n"),
            snapshot.last().unwrap()
        ),
    )
    .unwrap();
    let imported = import_gromacs_topology(itp, gro).unwrap();
    let structure = &imported.structures()[0];
    let topology = structure.topology();
    let [first, second] = topology.bonds() else {
        panic!("expected the bond and covalent constraint");
    };
    assert_eq!(first.atom_a(), second.atom_a());
    assert_eq!(first.atom_a(), topology.atoms()[0].key());
    assert_eq!(first.atom_b(), topology.atoms()[1].key());
    assert_eq!(second.atom_b(), topology.atoms()[2].key());
    assert_eq!(
        structure.frames()[0].time_ps().map(f64::to_bits),
        Some(2.5_f64.to_bits())
    );
}

#[test]
fn rejects_unexpanded_or_inconsistent_pairs_with_a_diagnostic() {
    let dir = tempfile::tempdir().unwrap();
    let top = dir.path().join("molecule.top");
    let gro = dir.path().join("coordinates.gro");
    for (topology, coordinates, message) in [
        (
            format!("#include \"ff.itp\"\n{TOP}"),
            GRO.to_owned(),
            "line 1: preprocessor directive",
        ),
        (
            format!("[ defaults\n{TOP}"),
            GRO.to_owned(),
            "line 1: expected a closing `]`",
        ),
        (
            TOP.replace("SOL 4", "SOL 3"),
            GRO.to_owned(),
            "atom count mismatch: topology has 9, GRO has 12",
        ),
        (
            TOP.to_owned(),
            GRO.replacen("HW1", "HW2", 1),
            "GRO line 4: atom order or name mismatch",
        ),
        (
            TOP.to_owned(),
            GRO.replacen("1SOL    HW2", "9SOL    HW2", 1),
            "GRO line 5: residue boundary",
        ),
        (
            TOP.replace("1 1 0.1 0.1633", "2 1 0.1 0.1633"),
            GRO.to_owned(),
            "SETTLE requires an oxygen",
        ),
    ] {
        fs::write(&top, topology).unwrap();
        fs::write(&gro, coordinates).unwrap();
        let error = import_gromacs_topology(&top, &gro).unwrap_err().to_string();
        assert!(error.contains(message), "{error}");
    }
}
