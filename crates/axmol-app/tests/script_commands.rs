use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use axmol_app::DistanceMode;
use axmol_app::commands::{
    Command, Outcome, ScriptRepresentation, SelectionQuery, Session, reference, run_cli, run_script,
};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../axmol-io/tests/fixtures/rcsb/1crn.pdb")
}

fn cli(args: &[OsString]) -> (u8, String, String) {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let code = run_cli(args, &mut stdout, &mut stderr);
    (
        code,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

#[test]
fn script_edits_bonds_in_only_the_named_object() {
    let dir = tempfile::tempdir().unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../axmol-io/tests/fixtures/ligands/basic.mol2"),
        dir.path().join("ligand.mol2"),
    )
    .unwrap();
    let script = dir.path().join("bonds.axm");
    fs::write(
        &script,
        r"
load ligand.mol2 --name sample
load ligand.mol2 --name reference
bond add sample --selection 'name C1+N3' --order single
bond set sample --selection 'name C1+N3' --order triple
bond delete sample --selection 'name C1+C2'
",
    )
    .unwrap();
    let mut session = Session::new();
    run_script(&script, |cmd| {
        session
            .execute(cmd)
            .map(|_| ())
            .map_err(|err| err.to_string())
    })
    .unwrap();
    let objects = session.document().objects();
    assert_eq!(objects[0].topology().bonds().len(), 2);
    assert_eq!(
        objects[0].topology().bonds()[1].order(),
        axmol_core::BondOrder::Triple
    );
    assert_eq!(
        objects[1].topology().bonds()[0].order(),
        axmol_core::BondOrder::Aromatic
    );
    let (code, _, error) = cli(&["run".into(), script.into()]);
    assert_eq!(code, 0, "{error}");
}

#[test]
fn runs_quoted_relative_script_and_expands_cartoon_by_residue() {
    let dir = tempfile::tempdir().unwrap();
    fs::copy(fixture(), dir.path().join("晶体 #1.pdb")).unwrap();
    let path = dir.path().join("crambin.axm");
    fs::write(
        &path,
        r#"
# The path is relative to this script even when invoked elsewhere.
load "晶体 #1.pdb" --name "trace protein"
select trace --expr 'object "trace protein" and chain "A" and name CA'
count --selection trace
hide cartoon
show cartoon --selection "trace and resi 1"
show spheres --selection trace
color cyan --selection trace
frame 1 --object "trace protein"
measure distance --from "trace and resi 1" --to "trace and resi 2"
"#,
    )
    .unwrap();
    let mut session = Session::new();
    let mut results = Vec::new();
    run_script(&path, |command| {
        results.push(
            session
                .execute(command)
                .map_err(|error| error.to_string())?,
        );
        Ok(())
    })
    .unwrap();
    assert!(matches!(results[2], Outcome::Count(46)));
    assert!(matches!(results[5], Outcome::Displayed { atoms: 46, .. }));
    assert!(matches!(results[8], Outcome::Distance(value) if (3.7..3.9).contains(&value)));
    let document = session.document();
    let atom = SelectionQuery("resi 1 and name N")
        .evaluate(document, DistanceMode::Cartesian)
        .unwrap()
        .atom_refs(document)
        .unwrap()[0];
    assert_eq!(
        session.representation_at(ScriptRepresentation::Cartoon, atom),
        Some(true)
    );
    assert_eq!(
        session.representation_at(ScriptRepresentation::Spheres, atom),
        Some(false)
    );

    let (code, output, error) = cli(&["run".into(), path.into()]);
    assert_eq!(code, 0, "{error}");
    assert_eq!(
        output.trim_end(),
        results
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn errors_report_script_line_and_do_not_apply_later_commands() {
    let dir = tempfile::tempdir().unwrap();
    fs::copy(fixture(), dir.path().join("1crn.pdb")).unwrap();
    let path = dir.path().join("test.axm");
    for (bad_line, expected_code, expected_error) in [
        ("select trace --expr", 2, "missing value"),
        ("count --selection \"trace", 2, "unterminated"),
        ("frame 2 --object crambin", 1, "out of range"),
        ("count --selection missing", 1, "unknown named selection"),
    ] {
        fs::write(
            &path,
            format!("load 1crn.pdb --name crambin\n{bad_line}\nload 1crn.pdb --name extra\n"),
        )
        .unwrap();
        let mut session = Session::new();
        let error = run_script(&path, |cmd| {
            session
                .execute(cmd)
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
        .unwrap_err();
        let (code, output, stderr) = cli(&["run".into(), path.clone().into()]);
        assert_eq!(code, expected_code);
        assert!(
            stderr.contains(&format!("{}:2:", path.display())),
            "{stderr}"
        );
        assert!(stderr.contains(expected_error), "{stderr}");
        assert_eq!(stderr.trim_end(), error.to_string());
        assert!(output.contains("loaded crambin"));
        assert!(matches!(
            session.execute(Command::Count { selection: None }).unwrap(),
            Outcome::Count(327)
        ));
    }
}

#[test]
fn generated_help_and_reference_cover_the_executable_commands() {
    assert_eq!(
        reference(),
        include_str!("../../../docs/user-guide/commands.md")
    );
    let (code, help, error) = cli(&["help".into(), "measure".into(), "distance".into()]);
    assert_eq!(code, 0, "{error}");
    assert!(help.contains("--from EXPR --to EXPR") && help.contains("Å"));
    let (code, _, error) = cli(&["help".into(), "measure".into(), "distnce".into()]);
    assert_eq!(code, 2);
    assert!(
        error.contains("did you mean \"measure distance\""),
        "{error}"
    );
}

#[test]
fn fit_validates_coordinates_and_projection_without_a_device() {
    let mut session = Session::new();
    assert!(matches!(
        session.execute(Command::Fit { selection: None }),
        Err(axmol_app::commands::CommandError::Fit(_))
    ));
    session
        .execute(Command::Load {
            path: &fixture(),
            name: None,
            replace: false,
        })
        .unwrap();
    assert!(matches!(
        session.execute(Command::Fit {
            selection: Some("chain A and ca")
        }),
        Ok(Outcome::Fitted(46))
    ));
    let (code, help, _) = cli(&["help".into(), "export".into(), "png".into()]);
    assert_eq!(code, 0);
    assert!(help.contains("--width N --height N"));
}

#[cfg(all(feature = "offscreen", target_os = "macos"))]
#[test]
#[ignore = "requires a Metal adapter; no window is opened"]
fn exports_fitted_cartoon_and_cyan_spheres_with_metal() {
    use std::process::Command as Process;

    let dir = tempfile::tempdir().unwrap();
    fs::copy(fixture(), dir.path().join("1crn.pdb")).unwrap();
    let path = dir.path().join("scene.axm");
    fs::write(
        &path,
        concat!(
            "load 1crn.pdb --name crambin\n",
            "view fit --selection \"chain A and ca\"\n",
            "export png cartoon.png --width 641 --height 480\n",
            "hide cartoon\n",
            "show spheres --selection ca\n",
            "color cyan --selection ca\n",
            "view projection orthographic\n",
            "export png \"青色 trace.png\" --width 253 --height 419\n",
            "export png repeat.png --width 253 --height 419\n",
        ),
    )
    .unwrap();
    let run = |backend| {
        Process::new(env!("CARGO_BIN_EXE_axmol"))
            .env("WGPU_BACKEND", backend)
            .arg("run")
            .arg(&path)
            .output()
            .unwrap()
    };
    let run_ok = run("metal");
    assert!(
        run_ok.status.success(),
        "{}",
        String::from_utf8_lossy(&run_ok.stderr)
    );
    assert!(String::from_utf8_lossy(&run_ok.stdout).contains("253 × 419, metal"));
    let cartoon = dir.path().join("cartoon.png");
    let spheres = dir.path().join("青色 trace.png");
    check_png(&cartoon, [641, 480], false);
    check_png(&spheres, [253, 419], true);
    let bytes = fs::read(&spheres).unwrap();
    assert_eq!(bytes, fs::read(dir.path().join("repeat.png")).unwrap());

    let missing_gpu = run("dx12");
    assert_eq!(missing_gpu.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing_gpu.stderr).contains("no windowless wgpu adapter"));

    let mut session = Session::new();
    let failure = session
        .execute(Command::ExportPng {
            quality: axmol_app::commands::PngQuality::default(),
            path: &spheres,
            width: 0,
            height: 30,
        })
        .unwrap_err();
    assert!(failure.to_string().contains("invalid PNG dimensions"));
    let failure = session
        .execute(Command::ExportPng {
            quality: axmol_app::commands::PngQuality::default(),
            path: &spheres,
            width: 253,
            height: 419,
        })
        .unwrap_err();
    assert!(failure.to_string().contains("no plottable coordinates"));
    assert_eq!(fs::read(spheres).unwrap(), bytes);
}

#[cfg(all(feature = "offscreen", target_os = "macos"))]
fn check_png(path: &Path, size: [u32; 2], cyan: bool) {
    let file = fs::File::open(path).unwrap();
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut bytes = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut bytes).unwrap();
    assert_eq!([info.width, info.height], size);
    assert_eq!(info.color_type, png::ColorType::Rgba);
    let width = size[0] as usize;
    let height = size[1] as usize;
    let foreground = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, pixel)| pixel[3] != 0);
    let mut count = 0;
    let mut matching_color = 0;
    for (index, pixel) in foreground {
        assert_eq!(pixel[3], 255);
        let (x, y) = (index % width, index / width);
        assert!(
            x > 0 && x < width - 1 && y > 0 && y < height - 1,
            "geometry clips at {x}, {y}"
        );
        if pixel[1] > pixel[0].saturating_add(20) && pixel[2] > pixel[0].saturating_add(20) {
            matching_color += 1;
        }
        count += 1;
    }
    assert_eq!(&bytes[..4], &[0; 4]);
    assert!(count > 500, "only {count} molecule pixels");
    if cyan {
        assert!(matching_color > count / 2);
    }
}
