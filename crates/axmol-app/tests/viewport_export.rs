#![cfg(feature = "desktop")]

use std::{
    fs::File,
    path::Path,
    process::{Command, Output},
    thread,
    time::{Duration, Instant},
};

fn run_desktop(mut command: Command, dir: &Path) -> Output {
    let stdout_path = dir.join("desktop.stdout.log");
    let stderr_path = dir.join("desktop.stderr.log");
    command
        .stdout(File::create(&stdout_path).unwrap())
        .stderr(File::create(&stderr_path).unwrap());
    let mut child = command.spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let (status, timed_out) = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break (status, false);
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            break (child.wait().unwrap(), true);
        }
        thread::sleep(Duration::from_millis(50));
    };

    let stdout = std::fs::read(stdout_path).unwrap();
    let mut stderr = std::fs::read(stderr_path).unwrap();
    if timed_out {
        stderr.extend_from_slice(
            b"\nDesktop subprocess exceeded the 20 second test deadline and was terminated.\n",
        );
    }
    Output {
        status,
        stdout,
        stderr,
    }
}

struct Image {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

impl Image {
    fn read(path: &Path) -> Self {
        let mut reader = png::Decoder::new(File::open(path).unwrap())
            .read_info()
            .unwrap();
        let mut rgba = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut rgba).unwrap();
        assert_eq!(info.color_type, png::ColorType::Rgba);
        assert_eq!(info.bit_depth, png::BitDepth::Eight);
        Self {
            width: info.width as usize,
            height: info.height as usize,
            rgba,
        }
    }

    fn row(&self, y: usize) -> &[u8] {
        &self.rgba[y * self.width * 4..(y + 1) * self.width * 4]
    }

    fn pixel(&self, x: usize, y: usize) -> &[u8] {
        &self.row(y)[x * 4..x * 4 + 4]
    }
}

#[test]
#[ignore = "opens a native desktop window"]
fn viewport_matches_the_displayed_frame() {
    check_viewport(&[], true);
}

#[test]
#[ignore = "opens a native desktop window"]
fn cpu_viewport_matches_the_displayed_frame() {
    check_viewport(&["--cpu-viewport"], false);
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_opens_and_switches_molecular_records() {
    let dir = tempfile::tempdir().unwrap();
    let sdf = dir.path().join("molecular records.SDF");
    let mol2 = dir.path().join("ligand file.mol2");
    let models = dir.path().join("model file.pdb");
    std::fs::write(
        &sdf,
        include_str!("../../axmol-io/tests/fixtures/ligands/records.sdf"),
    )
    .unwrap();
    std::fs::write(
        &mol2,
        include_str!("../../axmol-io/tests/fixtures/ligands/basic.mol2"),
    )
    .unwrap();
    std::fs::write(
        &models,
        concat!(
            "MODEL        1\n",
            "ATOM      1  C1  LIG A   1       0.000   0.000   0.000  1.00  0.00           C\n",
            "ATOM      2  C2  LIG A   1       1.420   0.000   0.000  1.00  0.00           C\n",
            "ENDMDL\nMODEL        2\n",
            "ATOM      2  C2  LIG A   1       2.840   0.000   0.000  1.00  0.00           C\n",
            "ATOM      1  C1  LIG A   1       0.000   0.000   0.000  1.00  0.00           C\n",
            "ENDMDL\n",
        ),
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command
        .current_dir(dir.path())
        .arg("--open")
        .arg(sdf)
        .args([
            "--run",
            "properties",
            "--run",
            "atoms",
            "--run",
            "save first.png",
            "--run",
            "record 2",
            "--run",
            "save second.png",
            "--run",
            "open \"ligand file.mol2\"",
            "--run",
            "atoms",
            "--run",
            "open model file.pdb",
            "--run",
            "select elem C",
            "--run",
            "frame 2",
            "--run",
            "dist 0 1",
            "--screenshot",
            "window.png",
        ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(log.contains("LABEL: first line\nsecond line"), "{log}");
    assert!(log.contains("formal_charge=+1"), "{log}");
    assert!(
        log.contains("record 2/3, frame 1/1 | 2 atoms, 0 bonds"),
        "{log}"
    );
    assert!(
        log.contains("Tripos fields: record 1/1, frame 1/1 | 4 atoms, 2 bonds"),
        "{log}"
    );
    assert!(log.contains("partial_charge=-0.125 type=C.ar"), "{log}");
    assert!(
        log.contains("frame 2/2 | 2 atoms, 0 bonds | selected 2"),
        "{log}"
    );
    assert!(log.contains("dist 0..1 = 2.84 A"), "{log}");
    let first = Image::read(&dir.path().join("first.png"));
    let second = Image::read(&dir.path().join("second.png"));
    assert_ne!(first.rgba, second.rgba);
    assert!(
        second
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| *pixel != [0, 0, 0, 255])
    );
}

fn check_viewport(viewport_args: &[&str], gpu: bool) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/classify_fixture.pdb");
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command
        .current_dir(dir.path())
        .args(viewport_args)
        .arg("--open")
        .arg(fixture)
        .args([
            "--run",
            "save initial.png",
            "--run",
            "select solvent",
            "--run",
            "save selected.png",
            "--run",
            "view right",
            "--run",
            "zoom 1.15",
            "--run",
            "png unlabelled.png",
            "--run",
            "dist 0 1",
            "--run",
            "save viewport.png",
            "--screenshot",
            "window.png",
        ]);
    let output = run_desktop(command, dir.path());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let log = String::from_utf8_lossy(&output.stderr);
    assert_eq!(log.contains("molecular viewport: wgpu"), gpu, "{log}");
    assert!(!log.contains("using CPU viewport:"), "{log}");

    let viewport = Image::read(&dir.path().join("viewport.png"));
    let window = Image::read(&dir.path().join("window.png"));
    let initial = Image::read(&dir.path().join("initial.png"));
    let selected = Image::read(&dir.path().join("selected.png"));
    let unlabelled = Image::read(&dir.path().join("unlabelled.png"));
    assert!(initial.rgba != selected.rgba, "selection highlight missing");
    assert!(selected.rgba != unlabelled.rgba, "camera change missing");
    let has_label = |image: &Image| {
        image.rgba.as_chunks::<4>().0.iter().any(|pixel| {
            // Subpixel glyph coverage can leave the brightest pixels slightly blended.
            pixel[3] == 255
                && pixel[..3]
                    .iter()
                    .zip([240_u8, 230, 120])
                    .all(|(actual, expected)| actual.abs_diff(expected) <= 3)
        })
    };
    assert!(!has_label(&unlabelled));
    assert!(
        has_label(&viewport),
        "measurement text missing from viewport"
    );

    assert_viewport_crop(&viewport, &window);
}

fn assert_viewport_crop(viewport: &Image, window: &Image) {
    // The fixtures leave the viewport borders black. Locate them in the
    // window independently of the app's egui rectangle and DPI calculation.
    let black = [0, 0, 0, 255];
    let middle = window.width / 2;
    let top = (0..window.height)
        .find(|&y| window.pixel(middle, y) == black)
        .unwrap();
    let left = (0..middle)
        .rev()
        .find(|&x| window.pixel(x, top) != black)
        .unwrap()
        + 1;
    let right = (middle..window.width)
        .find(|&x| window.pixel(x, top) != black)
        .unwrap();
    let bottom = (top..window.height)
        .find(|&y| window.pixel(right - 1, y) != black)
        .unwrap();
    assert_eq!(
        (viewport.width, viewport.height),
        (right - left, bottom - top)
    );
    for y in 0..viewport.height {
        assert!(
            viewport.row(y) == &window.row(top + y)[left * 4..right * 4],
            "pixel mismatch on row {y}"
        );
    }
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_composes_cartoon_ribbon_and_scoped_ligand_sticks() {
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("protein and ligand.pdb");
    let pdb = include_str!("../../axmol-io/tests/fixtures/rcsb/1crn.pdb");
    let (body, _) = pdb.rsplit_once("\nEND").unwrap();
    fs::write(
        &file,
        format!(
            "{body}\n{}",
            concat!(
                "HETATM  401  C1  LIG L   1      19.000   5.000  18.000  1.00 10.00           C\n",
                "HETATM  402  C2  LIG L   1      20.400   5.000  18.000  1.00 10.00           C\n",
                "CONECT  401  402\n",
                "END\n",
            )
        ),
    )
    .unwrap();

    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).arg("--open").arg(file);
    for action in [
        "hide everything",
        "show cartoon, chain A",
        "color cyan",
        "save cartoon.png",
        "hide cartoon",
        "show ribbon, chain A",
        "save ribbon.png",
        "hide ribbon",
        "show cartoon, chain A",
        "show sticks, ligand",
        "save mixed.png",
    ] {
        command.args(["--run", action]);
    }
    command.args(["--screenshot", "window.png"]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(!log.contains("using CPU viewport:"), "{log}");
    assert!(!log.contains("selection matches no atoms:"), "{log}");
    let read = |path| Image::read(&dir.path().join(path));
    let cartoon = read("cartoon.png");
    let ribbon = read("ribbon.png");
    let mixed = read("mixed.png");
    let black = [0, 0, 0, 255];
    let coverage = |image: &Image| {
        image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|&&p| p != black)
            .count()
    };
    assert!(coverage(&cartoon) > coverage(&ribbon));
    assert!(coverage(&ribbon) > 0);
    assert_eq!((cartoon.width, cartoon.height), (mixed.width, mixed.height));
    let (mut ligand_pixels, mut cartoon_pixels) = (0, 0);
    for (base, displayed) in cartoon
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(mixed.rgba.as_chunks::<4>().0)
    {
        if *base == black && *displayed != black {
            ligand_pixels += 1;
        } else if *base != black && base == displayed {
            cartoon_pixels += 1;
        }
    }
    assert!(ligand_pixels > 0);
    assert!(cartoon_pixels > ligand_pixels);
    assert_viewport_crop(&mixed, &read("window.png"));
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_renders_and_exports_sas_and_ses_surfaces() {
    let dir = tempfile::tempdir().unwrap();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../axmol-io/tests/fixtures/rcsb/1crn.pdb");
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command
        .current_dir(dir.path())
        .arg("--open")
        .arg(fixture)
        .args([
            "--run",
            "hide everything",
            "--run",
            "surface_mode sas",
            "--run",
            "show surface, chain A",
            "--run",
            "save sas.png",
            "--run",
            "surface_display dots",
            "--run",
            "surface_mode ses",
            "--run",
            "save ses.png",
            "--run",
            "surface_display wireframe",
            "--run",
            "set surface_opacity 0.6",
            "--run",
            "save ses_wireframe.png",
            "--screenshot",
            "window.png",
        ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(!log.contains("using CPU viewport:"), "{log}");

    assert!(log.contains("surface display: solid (SES)"), "{log}");
    let sas = Image::read(&dir.path().join("sas.png"));
    let ses = Image::read(&dir.path().join("ses.png"));
    let ses_wireframe = Image::read(&dir.path().join("ses_wireframe.png"));
    let window = Image::read(&dir.path().join("window.png"));
    let black = [0, 0, 0, 255];
    let coverage = |image: &Image| {
        image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|&&pixel| pixel != black)
            .count()
    };
    assert!(coverage(&sas) > coverage(&ses), "{log}");
    assert!(coverage(&ses) > 0, "{log}");
    assert!(coverage(&ses_wireframe) > 0, "{log}");
    assert_ne!(ses.rgba, ses_wireframe.rgba);
    assert_viewport_crop(&ses_wireframe, &window);
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_exports_scoped_surface_styles_and_transparency() {
    let dir = tempfile::tempdir().unwrap();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../axmol-io/tests/fixtures/rcsb/1crn.pdb");
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command
        .current_dir(dir.path())
        .arg("--open")
        .arg(fixture)
        .args([
            "--run",
            "hide everything",
            "--run",
            "surface_mode sas",
            "--run",
            "show surface, chain A",
            "--run",
            "surface_display dots",
            "--run",
            "set surface_dot_spacing 0.75",
            "--run",
            "save dots_dense.png",
            "--run",
            "set surface_dot_spacing 2.5",
            "--run",
            "save dots_sparse.png",
            "--run",
            "surface_display wireframe",
            "--run",
            "save wireframe.png",
            "--run",
            "surface_display solid",
            "--run",
            "save solid.png",
            "--run",
            "set surface_opacity 0.5",
            "--run",
            "save transparent.png",
        ])
        .args(["--screenshot", "window.png"]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(!log.contains("using CPU viewport:"), "{log}");

    let read = |name| Image::read(&dir.path().join(name));
    let solid = read("solid.png");
    let wireframe = read("wireframe.png");
    let dots_dense = read("dots_dense.png");
    let dots_sparse = read("dots_sparse.png");
    let transparent = read("transparent.png");
    let black = [0, 0, 0, 255];
    let coverage = |image: &Image| {
        image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|&&pixel| pixel != black)
            .count()
    };
    assert!(coverage(&solid) > coverage(&wireframe));
    assert!(coverage(&wireframe) > 0);
    assert!(coverage(&dots_dense) > coverage(&dots_sparse));
    assert_ne!(wireframe.rgba, dots_dense.rgba);
    assert!(coverage(&transparent) > 0);
    assert_ne!(solid.rgba, transparent.rgba);
    assert_viewport_crop(&transparent, &read("window.png"));
}
