#![cfg(unix)]

use std::{fs, os::unix::fs::PermissionsExt, path::Path};

use axmol_io::vina::{Meeko, PreparationError};

const LIGAND: &str = concat!(
    "REMARK SMILES C\n",
    "ROOT\n",
    "HETATM12345   C1 LIG A   1       0.000   0.000   0.000  1.00  0.00     0.125 A\n",
    "ENDROOT\n",
    "TORSDOF 0\n",
);

fn script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\nset -eu\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn validates_roles_and_preserves_meeko_output_bytes() {
    let directory = tempfile::tempdir().unwrap();
    let ligand_script = directory.path().join("prepare ligand");
    let receptor_script = directory.path().join("prepare receptor");
    script(
        &ligand_script,
        &format!(
            r#"test "$1" = "-i"
test "$(cat "$2")" = "ligand input"
test "$3" = "-o"
cat > "$4" <<'PDBQT'
{LIGAND}PDBQT"#
        ),
    );
    let receptor = LIGAND
        .lines()
        .find(|line| line.starts_with("HETATM"))
        .unwrap();
    script(
        &receptor_script,
        &format!(
            r#"test "$1" = "--read_pdb"
test "$(cat "$2")" = "receptor input"
test "$3" = "-p"
printf '%s\n' '{receptor}' > "$4""#
        ),
    );
    let meeko = Meeko::new(&ligand_script, &receptor_script);
    let ligand_input = directory.path().join("original ligand.SDF");
    let receptor_input = directory.path().join("original receptor.pdb");
    let output = directory.path().join("result.pdbqt");
    fs::write(&ligand_input, "ligand input\n").unwrap();
    fs::write(&receptor_input, "receptor input\n").unwrap();

    assert_eq!(meeko.prepare_ligand(&ligand_input, &output).unwrap(), 1);
    assert_eq!(fs::read_to_string(&output).unwrap(), LIGAND);
    assert_eq!(
        meeko
            .prepare_rigid_receptor(&receptor_input, &output)
            .unwrap(),
        1
    );
    assert_eq!(
        fs::read_to_string(&output).unwrap(),
        format!("{receptor}\n")
    );

    script(
        &receptor_script,
        &format!(
            r#"cat > "$4" <<'PDBQT'
{LIGAND}PDBQT"#
        ),
    );
    assert!(matches!(
        meeko.prepare_rigid_receptor(&receptor_input, &output),
        Err(PreparationError::Invalid(_))
    ));
    assert_eq!(fs::read_to_string(output).unwrap(), format!("{receptor}\n"));
}

#[test]
fn propagates_backend_failure_and_keeps_existing_destination() {
    let directory = tempfile::tempdir().unwrap();
    let failing = directory.path().join("fails");
    let input = directory.path().join("ligand.sdf");
    let output = directory.path().join("result.pdbqt");
    fs::write(&input, "synthetic input").unwrap();
    fs::write(&output, "existing output").unwrap();
    script(
        &failing,
        r#"echo 'Explicit valence for atom # 0 C, 5, is greater than permitted' >&2
printf 'incomplete\n' > "$4"
exit 7"#,
    );

    let meeko = Meeko::new(&failing, &failing);
    let error = meeko.prepare_ligand(&input, &output).unwrap_err();
    assert!(matches!(
        error,
        PreparationError::Backend { status, details, .. }
            if status.code() == Some(7) && details.contains("atom # 0 C, 5")
    ));
    script(&failing, r#"printf 'incomplete\n' > "$4""#);
    assert!(matches!(
        meeko.prepare_ligand(&input, &output),
        Err(PreparationError::InvalidPdbqt(_))
    ));
    assert_eq!(fs::read_to_string(output).unwrap(), "existing output");
}

#[test]
fn rejects_additional_input_records_before_starting_meeko() {
    let directory = tempfile::tempdir().unwrap();
    let nonexistent = directory.path().join("not installed");
    let meeko = Meeko::new(&nonexistent, &nonexistent);
    let output = directory.path().join("result.pdbqt");
    fs::write(&output, "existing output").unwrap();
    for (name, body) in [
        ("mixed.sdf", "invalid record\n$$$$\nvalid record\n$$$$\n"),
        ("unterminated.sdf", "invalid record\n$$$$ \nsecond record\n"),
        (
            "mixed.mol2",
            "@<TRIPOS>MOLECULE\ninvalid\n@<TRIPOS>MOLECULE\nvalid\n",
        ),
    ] {
        let input = directory.path().join(name);
        fs::write(&input, body).unwrap();
        assert!(matches!(
            meeko.prepare_ligand(input, &output),
            Err(PreparationError::Invalid(
                "ligand preparation requires a single input molecule"
            ))
        ));
    }
    assert_eq!(fs::read_to_string(output).unwrap(), "existing output");
}
