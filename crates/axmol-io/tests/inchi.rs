use axmol_io::{
    FileImportError, GraphBondOrder, GraphFormat, MolecularGraphRecord,
    import_graph_file_cancellable, import_graph_text_cancellable,
};
use flate2::{Compression, write::GzEncoder};
use std::{fs::File, io::Write, path::Path};

const ETHANOL: &str = "InChI=1S/C2H6O/c1-2-3/h3H,2H2,1H3";
const ACETATE: &str = "InChI=1S/C2H4O2.Na/c1-2(3)4;/h1H3,(H,3,4);/q;+1/p-1";
const ISOTOPES: &str = "InChI=1S/C2H6/c1-2/h1-2H3/i1D,2+1";
const CIS: &str = "InChI=1S/C4H8/c1-3-4-2/h3-4H,1-2H3/b4-3-";
const TRANS: &str = "InChI=1S/C4H8/c1-3-4-2/h3-4H,1-2H3/b4-3+";
const L_ALANINE: &str = "InChI=1S/C3H7NO2/c1-2(4)3(5)6/h2H,4H2,1H3,(H,5,6)/t2-/m0/s1";
const D_ALANINE: &str = "InChI=1S/C3H7NO2/c1-2(4)3(5)6/h2H,4H2,1H3,(H,5,6)/t2-/m1/s1";

// RDKit 2026.09.3 MolToInchi and MolFromInchi serve as the fixture reference.
fn read(source: &str) -> MolecularGraphRecord {
    import_graph_text_cancellable(source, GraphFormat::Inchi, &|| false)
        .unwrap()
        .pop()
        .unwrap()
}

#[test]
fn restores_bond_orders_proton_balance_and_isotopes() {
    let ethanol = read(ETHANOL);
    assert_eq!(ethanol.format, GraphFormat::Inchi);
    assert_eq!(ethanol.source, ETHANOL);
    assert_eq!(
        ethanol
            .atoms
            .iter()
            .map(|a| (a.atomic_number, a.hydrogen_count))
            .collect::<Vec<_>>(),
        [(6, Some(3)), (6, Some(2)), (8, Some(1))]
    );
    assert_eq!(ethanol.bonds[0].atoms, [0, 1]);
    assert_eq!(ethanol.bonds[1].atoms, [1, 2]);

    let acetate = read(ACETATE);
    assert_eq!(acetate.atoms.len(), 5);
    let anion = acetate
        .atoms
        .iter()
        .position(|a| a.atomic_number == 8 && a.formal_charge == -1)
        .unwrap();
    let sodium = acetate
        .atoms
        .iter()
        .position(|a| a.atomic_number == 11 && a.formal_charge == 1)
        .unwrap();
    assert!(
        acetate
            .bonds
            .iter()
            .any(|b| b.order == GraphBondOrder::Double
                && b.atoms.iter().any(|&i| acetate.atoms[i].atomic_number == 8))
    );
    assert!(
        acetate
            .bonds
            .iter()
            .any(|b| b.order == GraphBondOrder::Single && b.atoms.contains(&anion))
    );
    assert!(acetate.bonds.iter().all(|b| !b.atoms.contains(&sodium)));

    let isotopes = read(ISOTOPES);
    assert!(
        isotopes
            .atoms
            .iter()
            .any(|a| a.atomic_number == 6 && a.isotope == Some(13))
    );
    let deuterium = isotopes
        .atoms
        .iter()
        .position(|a| a.atomic_number == 1 && a.isotope == Some(2))
        .unwrap();
    assert!(
        isotopes
            .bonds
            .iter()
            .any(|b| b.atoms.contains(&deuterium) && b.order == GraphBondOrder::Single)
    );

    let fixed = read("InChI=1/C2H4O2/c1-2(3)4/h1H3,(H,3,4)/f/h3H");
    assert_eq!(fixed.atoms[2].hydrogen_count, Some(1));
    assert_eq!(fixed.atoms[3].hydrogen_count, Some(0));
}

#[test]
fn retains_opposite_tetrahedral_and_double_bond_stereo() {
    let chiral = |text| {
        let graph = read(text);
        assert_eq!(
            graph.atoms.iter().filter(|a| a.chirality.is_some()).count(),
            1
        );
        // RDKit MolFromInchi(removeHs=False) retains the stereocenter hydrogen.
        let neighbors: Vec<_> = graph
            .bonds
            .iter()
            .filter_map(|bond| match bond.atoms {
                [1, other] | [other, 1] => Some(other),
                _ => None,
            })
            .collect();
        assert_eq!(neighbors, [0, 6, 2, 3]);
        assert_eq!(graph.atoms[6].atomic_number, 1);
        graph.atoms[1].chirality.clone().unwrap()
    };
    assert_eq!(
        [chiral(L_ALANINE), chiral(D_ALANINE)],
        ["@@".to_owned(), "@".to_owned()]
    );

    let terminal_sides = |text| {
        let graph = read(text);
        assert_eq!(
            graph.bonds.iter().filter(|b| b.direction.is_some()).count(),
            4
        );
        let [a, b, c, d, _, _] = graph.drawing_positions[..].try_into().unwrap();
        let side = |p: [f64; 2], c: [f64; 2], d: [f64; 2]| {
            (d[0] - c[0]) * (p[1] - c[1]) - (d[1] - c[1]) * (p[0] - c[0])
        };
        side(a, c, d) * side(b, c, d)
    };
    assert!(terminal_sides(CIS) > 0.0);
    assert!(terminal_sides(TRANS) < 0.0);
}

#[test]
fn loads_gzip_titles_and_reports_invalid_input_without_partial_records() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("samples.InChI.GZ");
    assert_eq!(GraphFormat::from_path(&path), Some(GraphFormat::Inchi));
    assert_eq!(GraphFormat::from_path(Path::new("samples.inchikey")), None);
    let mut gzip = GzEncoder::new(File::create(&path).unwrap(), Compression::default());
    write!(
        gzip,
        "\u{feff}# fixture\r\n{ETHANOL}\tEthanol\r\n{ACETATE} Sodium acetate\r\n"
    )
    .unwrap();
    gzip.finish().unwrap();
    let records = import_graph_file_cancellable(&path, GraphFormat::Inchi, &|| false).unwrap();
    assert_eq!(records[0].name.as_deref(), Some("Ethanol"));
    assert_eq!(records[1].name.as_deref(), Some("Sodium acetate"));

    for invalid in [
        "LFQSCWFLJHTTHZ-UHFFFAOYSA-N",
        "InChI=2/C2H6",
        "InChI=1S/C2H6/c1-9/h1-2H3",
        "InChI=1S/Na/zfoo",
    ] {
        let result = import_graph_text_cancellable(
            &format!("{ETHANOL} valid\n{invalid} invalid"),
            GraphFormat::Inchi,
            &|| false,
        );
        assert!(
            matches!(result, Err(FileImportError::Inchi { line: 2, .. })),
            "{invalid}: {result:?}"
        );
    }
    assert!(matches!(
        import_graph_file_cancellable(&path, GraphFormat::Inchi, &|| true),
        Err(FileImportError::Cancelled)
    ));
}
