use std::fs;

use axmol_core::BondOrder;
use axmol_io::{import_file, repair_ligand_sdf};

const ETHANOL: &str = "\
ethanol
  AXMol             3D

  9  8  0  0  0  0  0  0  0  0999 V2000
   -0.9146    0.2843    0.0609 C   0  0  0  0  0  0  0  0  0  0  0  0
    0.4221   -0.3660   -0.2141 C   0  0  0  0  0  0  0  0  0  0  0  0
    1.4491    0.5462    0.0586 O   0  0  0  0  0  0  0  0  0  0  0  0
   -1.6953   -0.0825   -0.6504 H   0  0  0  0  0  0  0  0  0  0  0  0
   -0.8821    1.3943   -0.0768 H   0  0  0  0  0  0  0  0  0  0  0  0
   -1.2254    0.0578    1.0968 H   0  0  0  0  0  0  0  0  0  0  0  0
    0.4846   -1.2293    0.4964 H   0  0  0  0  0  0  0  0  0  0  0  0
    0.4771   -0.7856   -1.2262 H   0  0  0  0  0  0  0  0  0  0  0  0
    1.8846    0.1807    0.8821 H   0  0  0  0  0  0  0  0  0  0  0  0
  1  2  2  0
  2  3  1  0
  1  4  1  0
  1  5  1  0
  1  6  1  0
  2  7  1  0
  2  8  1  0
  3  9  1  0
M  END
>  <SOURCE>
synthetic valence regression

$$$$
";

#[test]
fn repairs_bond_order_with_a_reordered_template_and_preserves_sdf_data() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("bad.sdf");
    let output = directory.path().join("repaired.sdf.gz");
    fs::write(&input, ETHANOL).unwrap();

    assert_eq!(repair_ligand_sdf(&input, "OCC", &output).unwrap(), 9);
    let original = import_file(&input).unwrap();
    let repaired = import_file(&output).unwrap();
    let before = &original.structures()[0];
    let after = &repaired.structures()[0];
    assert_eq!(before.topology().bonds()[0].order(), BondOrder::Double);
    assert!(
        after
            .topology()
            .bonds()
            .iter()
            .all(|bond| bond.order() == BondOrder::Single)
    );
    assert!(
        before.frames()[0]
            .present_positions()
            .eq(after.frames()[0].present_positions())
    );
    assert_eq!(
        before.record().unwrap().properties,
        after.record().unwrap().properties
    );

    let written = fs::read(&output).unwrap();
    let mismatch = repair_ligand_sdf(&input, "CC=O", &output).unwrap_err();
    assert!(mismatch.to_string().contains("hydrogen counts"));
    assert_eq!(fs::read(output).unwrap(), written);
}

#[test]
fn transfers_formal_charge_and_rejects_ambiguous_assignments() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.sdf");
    let output = directory.path().join("output.sdf");
    let ammonium = "\
ammonium
  AXMol             3D

  0  0  0  0  0  0            999 V3000
M  V30 BEGIN CTAB
M  V30 COUNTS 5 4 0 0 0
M  V30 BEGIN ATOM
M  V30 1 N 0 0 0 0
M  V30 2 H 1 0 0 0
M  V30 3 H 0 1 0 0
M  V30 4 H 0 0 1 0
M  V30 5 H -1 -1 -1 0
M  V30 END ATOM
M  V30 BEGIN BOND
M  V30 1 1 1 2
M  V30 2 1 1 3
M  V30 3 1 1 4
M  V30 4 1 1 5
M  V30 END BOND
M  V30 END CTAB
M  END
$$$$
";
    fs::write(&input, ammonium).unwrap();
    assert_eq!(repair_ligand_sdf(&input, "[NH4+]", &output).unwrap(), 5);
    let result = import_file(&output).unwrap();
    assert_eq!(
        result.structures()[0].topology().atoms()[0].formal_charge(),
        Some(1)
    );

    let nitrite = "\
nitrite
  AXMol             3D

  0  0  0  0  0  0            999 V3000
M  V30 BEGIN CTAB
M  V30 COUNTS 3 2 0 0 0
M  V30 BEGIN ATOM
M  V30 1 N 0 0 0 0
M  V30 2 O 1 0 0 0
M  V30 3 O 0 1 0 0
M  V30 END ATOM
M  V30 BEGIN BOND
M  V30 1 1 1 2
M  V30 2 1 1 3
M  V30 END BOND
M  V30 END CTAB
M  END
$$$$
";
    fs::write(&input, nitrite).unwrap();
    let ambiguous = repair_ligand_sdf(&input, "O=N[O-]", &output).unwrap_err();
    assert!(ambiguous.to_string().contains("unambiguous"), "{ambiguous}");
}
