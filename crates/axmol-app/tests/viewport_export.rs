#![cfg(feature = "desktop")]

use std::{
    fmt::Write as _,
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
        .arg("--capture-foreground")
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

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_srgb_colors_match_hex_rgb_undo_and_session_restore() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("water.pdb"),
        include_str!("../../axmol-io/tests/fixtures/water-topology.pdb"),
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command
        .current_dir(dir.path())
        .args(["--open", "water.pdb"]);
    for line in [
        "hide sticks",
        "show spheres",
        "zoom all",
        "png default.png",
        "color #3399CC, all",
        "png hex.png",
        "reinitialize colors",
        "png reinitialized.png",
        "undo",
        "png before-reset.png",
        "color rgb(51,153,204), all",
        "png rgb.png",
        "select pocket, resi 1",
        "select none",
        "color rgb(204,102,51), pocket",
        "png partial.png",
        "undo",
        "png undo.png",
        "redo",
        "png redo.png",
        "save_session colors.axmol",
        "color blue, all",
        "open_session colors.axmol",
        "png restored.png",
        "color rgb(256,0,0), all",
        "png invalid.png",
    ] {
        command.args(["--run", line]);
    }
    command.args(["--screenshot", "window.png"]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    let original = Image::read(&dir.path().join("hex.png"));
    let partial = Image::read(&dir.path().join("partial.png"));
    assert!(!original.rgba.iter().eq(&partial.rgba));
    assert!(original.rgba.chunks_exact(4).any(|pixel| pixel[3] > 0));
    assert!(
        Image::read(&dir.path().join("default.png")).rgba
            == Image::read(&dir.path().join("reinitialized.png")).rgba
    );
    for name in ["rgb.png", "undo.png", "before-reset.png"] {
        let image = Image::read(&dir.path().join(name));
        assert!(
            image.rgba.iter().eq(&original.rgba),
            "pixel mismatch in {name}"
        );
    }
    for name in ["redo.png", "restored.png", "invalid.png"] {
        let image = Image::read(&dir.path().join(name));
        assert!(
            image.rgba.iter().eq(&partial.rgba),
            "pixel mismatch in {name}"
        );
    }
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_shared_surface_and_label_colors_match_hex_rgb_and_session_restore() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("probe.xyz"),
        "2\nProbe\nC 0 0 0\nO 1.4 0 0\n",
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command
        .current_dir(dir.path())
        .args(["--open", "probe.xyz"]);
    for line in [
        "show surface",
        "label atom-name",
        "label style size 22",
        "label style line show",
        "label style offset 25 -30",
        "set surface_color, #3399CC",
        "label style color #CC6633",
        "label style background #123456",
        "label style line-color #66CC99",
        "background #203040",
        "zoom all",
        "png hex.png",
        "save_session colors.axmol",
        "set surface_color, rgb(51,153,204)",
        "label style color rgb(204,102,51)",
        "label style background rgb(18,52,86)",
        "label style line-color rgb(102,204,153)",
        "set bg_rgb, rgb(32,48,64)",
        "png rgb.png",
        "set surface_color, green",
        "label style reset",
        "open_session colors.axmol",
        "png restored.png",
    ] {
        command.args(["--run", line]);
    }
    command.args(["--screenshot", "window.png"]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    let original = Image::read(&dir.path().join("hex.png"));
    assert!(original.rgba.chunks_exact(4).any(|pixel| pixel[3] > 0));
    for name in ["rgb.png", "restored.png"] {
        assert!(
            Image::read(&dir.path().join(name))
                .rgba
                .iter()
                .eq(&original.rgba),
            "pixel mismatch in {name}"
        );
    }
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_atom_removal_keeps_trajectory_exports_undo_and_linked_restore_consistent() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("water.pdb"),
        include_str!("../../axmol-io/tests/fixtures/water-topology.pdb"),
    )
    .unwrap();
    let xtc = include_bytes!("../../axmol-io/tests/fixtures/water-trajectory.xtc");
    std::fs::write(dir.path().join("water.xtc"), xtc).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command
        .current_dir(dir.path())
        .args(["--open", "water.pdb"]);
    for line in [
        "attach_xtc water.xtc",
        "frame 2",
        "zoom all",
        "hide sticks",
        "show spheres",
        "png original.png",
        "remove resi 1",
        "png reduced.png",
        "undo",
        "png undo.png",
        "redo",
        "png redo.png",
        "save reduced.pdb",
        "save reduced.cif",
        "save_session --external-xtc linked.axmol",
        "frame 1",
        "open linked.axmol",
        "png restored.png",
        "frame 1",
        "play 12",
        "frame 2",
        "png replayed.png",
    ] {
        command.args(["--run", line]);
    }
    command.args(["--screenshot", "window.png"]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(log.contains("frame 2/3"), "{log}");
    assert!(log.contains("XTC playback finished at frame 3"), "{log}");
    assert!(log.contains("frame 2/3 | 9 atoms"), "{log}");
    let reduced = Image::read(&dir.path().join("reduced.png"));
    let original = Image::read(&dir.path().join("original.png"));
    assert!(reduced.rgba != original.rgba, "{log}");
    assert!(
        original
            .rgba
            .iter()
            .eq(&Image::read(&dir.path().join("undo.png")).rgba)
    );
    for name in ["redo.png", "restored.png", "replayed.png"] {
        let image = Image::read(&dir.path().join(name));
        assert_eq!([image.width, image.height], [reduced.width, reduced.height]);
        assert!(
            image.rgba.iter().eq(&reduced.rgba),
            "pixel mismatch in {name}"
        );
    }
    for name in ["reduced.pdb", "reduced.cif"] {
        let result = axmol_io::import_file(dir.path().join(name)).unwrap();
        assert_eq!(result.structures()[0].topology().atom_count(), 9);
        assert_eq!(result.structures()[0].frame_count(), 1);
    }
    assert_eq!(std::fs::read(dir.path().join("water.xtc")).unwrap(), xtc);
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
fn desktop_runs_ax_script_in_the_live_viewport() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../axmol-io/tests/fixtures/rcsb/1crn.pdb"),
        dir.path().join("晶体 sample.pdb"),
    )
    .unwrap();
    let script = dir.path().join("scene.axm");
    std::fs::write(
        &script,
        r#"load "晶体 sample.pdb" --name "crambin sample"
select trace --expr 'object "crambin sample" and chain A and ca'
count --selection trace
hide cartoon
hide sticks
show spheres --selection trace
color cyan --selection trace
measure distance --from "trace and resi 1" --to "trace and resi 2"
view projection orthographic
view fit --selection trace
export png explicit.png --width 253 --height 419
"#,
    )
    .unwrap();

    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args([
        "--run",
        "remove",
        "--run",
        "ax run scene.axm",
        "--run",
        "png \"sized figure.png\" --height 419 --width 253",
        "--run",
        "png spheres.png",
        "--run",
        "appearance aa on",
        "--run",
        "appearance ao on",
        "--run",
        "appearance shadows on",
        "--run",
        "png filtered.png",
        "--run",
        "appearance aa off",
        "--run",
        "appearance ao off",
        "--run",
        "appearance shadows off",
        "--run",
        "png restored.png",
        "--run",
        "png baseline_export.png --width 253 --height 419",
        "--run",
        "set light_x, -0.8",
        "--run",
        "set light_rim, 0.7",
        "--run",
        "png studio.png",
        "--run",
        "png studio_export.png --width 253 --height 419",
        "--run",
        "set light_x, 0",
        "--run",
        "set light_y, 0",
        "--run",
        "png front.png --width 253 --height 419",
        "--run",
        "png front_shadow.png --width 253 --height 419 --shadows on",
        "--run",
        "unset light_y",
        "--run",
        "set light_key, 0",
        "--run",
        "png unlit.png --width 253 --height 419",
        "--run",
        "png unlit_shadow.png --width 253 --height 419 --shadows on",
        "--run",
        "unset light_key",
        "--run",
        "unset light_x",
        "--run",
        "unset light_rim",
        "--run",
        "ax hide spheres --selection trace",
        "--run",
        "png hidden.png",
        "--run",
        "ax show spheres --selection trace",
        "--run",
        "label name CA, resn",
        "--run",
        "svg annotated.svg --width 400 --height 300",
        "--screenshot",
        "window.png",
    ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(log.contains("46 atoms"), "{log}");
    assert!(log.contains("3.793881 Å"), "{log}");
    let spheres = Image::read(&dir.path().join("spheres.png"));
    let filtered = Image::read(&dir.path().join("filtered.png"));
    let restored = Image::read(&dir.path().join("restored.png"));
    assert!(restored.rgba == spheres.rgba);
    assert!(
        filtered
            .rgba
            .chunks_exact(4)
            .any(|p| (1..255).contains(&p[3]))
    );
    assert!(filtered.rgba != spheres.rgba);
    let studio = Image::read(&dir.path().join("studio.png"));
    assert!(studio.rgba != spheres.rgba);
    let lit = Image::read(&dir.path().join("studio_export.png"));
    let explicit = Image::read(&dir.path().join("explicit.png"));
    let baseline = Image::read(&dir.path().join("baseline_export.png"));
    assert!(lit.rgba != baseline.rgba);
    for name in ["front", "unlit"] {
        let plain = Image::read(&dir.path().join(format!("{name}.png")));
        let shaded = Image::read(&dir.path().join(format!("{name}_shadow.png")));
        assert!(plain.rgba == shaded.rgba, "{name}");
    }
    assert!(
        lit.rgba
            .chunks_exact(4)
            .zip(baseline.rgba.chunks_exact(4))
            .all(|(a, b)| a[3] == b[3])
    );
    assert_eq!([explicit.width, explicit.height], [253, 419]);
    assert_eq!(explicit.pixel(0, 0), &[0; 4]);
    let sized = Image::read(&dir.path().join("sized figure.png"));
    assert_eq!([sized.width, sized.height], [253, 419]);
    assert_eq!(sized.rgba, explicit.rgba);
    let hidden = Image::read(&dir.path().join("hidden.png"));
    assert!(hidden.rgba.iter().all(|&channel| channel == 0));
    let cyan = |image: &Image| {
        image
            .rgba
            .chunks_exact(4)
            .filter(|pixel| pixel[1] > 75 && pixel[2] > 75 && pixel[0] < 40)
            .count()
    };
    assert!(cyan(&spheres) > 50);
    assert!(cyan(&explicit) > 50);
    assert_eq!(cyan(&hidden), 0);
    let svg = std::fs::read_to_string(dir.path().join("annotated.svg")).unwrap();
    assert!(svg.contains("<image ") && svg.contains("<text "), "{log}");
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_opens_fasta_without_a_structure_and_switches_records() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("reference.fa"),
        ">reference\naCGTNY-\n>reference\nMKxzoU*\n",
    )
    .unwrap();
    for record in ["1", "2"] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
        command.current_dir(dir.path()).args([
            "--open",
            "reference.fa",
            "--run",
            &format!("sequence record {record}"),
            "--screenshot",
            &format!("record-{record}.png"),
        ]);
        let output = run_desktop(command, dir.path());
        let log = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{log}");
        assert!(log.contains("molecular viewport: wgpu"), "{log}");
        assert!(
            log.contains("loaded FASTA reference.fa: 2 sequence record(s)"),
            "{log}"
        );
        assert!(!log.contains("loaded 1tii.pdb"), "{log}");
    }
    let first = Image::read(&dir.path().join("record-1.png"));
    let second = Image::read(&dir.path().join("record-2.png"));
    assert_eq!((first.width, first.height), (second.width, second.height));
    // The headers have identical text. A change inside the sequence panel
    // below the controls therefore verifies that the selected sequence changed.
    assert!((first.height / 35..first.height / 7).any(|y| {
        (first.width / 3..2 * first.width / 3).any(|x| first.pixel(x, y) != second.pixel(x, y))
    }));
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_opens_smiles_and_captures_each_graph() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("sample.smi"),
        "CCO Ethanol\nc1ccccc1 Benzene\n",
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args([
        "--open",
        "sample.smi",
        "--run",
        "png ethanol.png",
        "--run",
        "graph record 2",
        "--run",
        "png benzene.png",
        "--screenshot",
        "window.png",
    ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(
        log.contains("loaded SMILES sample.smi: 2 molecular graph(s), 9 atoms"),
        "{log}"
    );
    assert!(!log.contains("loaded 1tii.pdb"), "{log}");

    let first = Image::read(&dir.path().join("ethanol.png"));
    let second = Image::read(&dir.path().join("benzene.png"));
    assert_eq!((first.width, first.height), (second.width, second.height));
    assert_ne!(first.rgba, second.rgba);
    for graph in [&first, &second] {
        assert_eq!(graph.pixel(0, 0), &[0; 4]);
        assert!(
            graph
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[3] > 0 && p[0] < 60)
        );
    }
    assert_viewport_crop_with_background(
        &second,
        &Image::read(&dir.path().join("window.png")),
        &[249, 249, 246, 255],
    );
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_opens_inchi_and_captures_mixed_graphs() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("sample.inchi"),
        "InChI=1S/C2H6O/c1-2-3/h3H,2H2,1H3 Ethanol\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("benzene.smi"), "c1ccccc1 Benzene\n").unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args([
        "--open",
        "sample.inchi",
        "--run",
        "append benzene.smi",
        "--run",
        "png benzene.png",
        "--run",
        "graph record 1",
        "--run",
        "png ethanol.png",
        "--screenshot",
        "window.png",
    ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(
        log.contains("loaded InChI sample.inchi: 1 molecular graph(s), 3 atoms"),
        "{log}"
    );
    assert!(
        log.contains("loaded SMILES benzene.smi: 1 molecular graph(s), 6 atoms"),
        "{log}"
    );
    assert!(!log.contains("loaded 1tii.pdb"), "{log}");

    let benzene = Image::read(&dir.path().join("benzene.png"));
    let ethanol = Image::read(&dir.path().join("ethanol.png"));
    assert_eq!(
        (benzene.width, benzene.height),
        (ethanol.width, ethanol.height)
    );
    assert_ne!(benzene.rgba, ethanol.rgba);
    assert_eq!(ethanol.pixel(0, 0), &[0; 4]);
    assert!(
        ethanol
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[3] > 0 && p[0] < 60)
    );
    assert_viewport_crop_with_background(
        &ethanol,
        &Image::read(&dir.path().join("window.png")),
        &[249, 249, 246, 255],
    );
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_psf_dcd_switches_frames_and_restores_offline() {
    let dir = tempfile::tempdir().unwrap();
    let psf = dir.path().join("water.psf");
    let dcd = dir.path().join("water.dcd");
    std::fs::write(
        &psf,
        include_bytes!("../../axmol-io/tests/fixtures/md_topology/water.psf"),
    )
    .unwrap();
    std::fs::write(
        &dcd,
        include_bytes!("../../axmol-io/tests/fixtures/md_topology/water.dcd"),
    )
    .unwrap();

    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args([
        "--run",
        "open_topology water.psf water.dcd",
        "--run",
        "show spheres",
        "--run",
        "png first.png",
        "--run",
        "frame 2",
        "--run",
        "png second.png",
        "--run",
        "save_session water.axmol",
        "--screenshot",
        "window.png",
    ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(log.contains("frame 1/2 | 6 atoms, 4 bonds"), "{log}");
    let first = Image::read(&dir.path().join("first.png"));
    let second = Image::read(&dir.path().join("second.png"));
    assert_ne!(first.rgba, second.rgba);
    assert_viewport_crop(&second, &Image::read(&dir.path().join("window.png")));

    std::fs::remove_file(psf).unwrap();
    std::fs::remove_file(dcd).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args([
        "--run",
        "open_session water.axmol",
        "--run",
        "png restored.png",
        "--screenshot",
        "restored-window.png",
    ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert_eq!(
        Image::read(&dir.path().join("restored.png")).rgba,
        second.rgba
    );
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_cml_switches_records_and_restores_offline() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("molecules.cml");
    std::fs::write(
        &input,
        include_bytes!("../../axmol-io/tests/fixtures/cml/arrays.cml"),
    )
    .unwrap();

    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args([
        "--open",
        "molecules.cml",
        "--run",
        "png ring.png",
        "--run",
        "record 2",
        "--run",
        "png isolated.png",
        "--run",
        "save_session cml.axmol",
        "--screenshot",
        "window.png",
    ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(log.contains("6 atoms, 6 bonds"), "{log}");
    assert!(log.contains("2 atoms, 0 bonds"), "{log}");
    let ring = Image::read(&dir.path().join("ring.png"));
    let isolated = Image::read(&dir.path().join("isolated.png"));
    for image in [&ring, &isolated] {
        assert!(
            image
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[..3] != [0, 0, 0])
        );
    }
    assert_ne!(ring.rgba, isolated.rgba);
    assert_viewport_crop(&isolated, &Image::read(&dir.path().join("window.png")));

    std::fs::remove_file(input).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args([
        "--run",
        "open_session cml.axmol",
        "--run",
        "png restored.png",
        "--screenshot",
        "restored-window.png",
    ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert_eq!(
        Image::read(&dir.path().join("restored.png")).rgba,
        isolated.rgba
    );
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_maegz_displays_unbonded_record_and_restores_offline() {
    use std::io::Write as _;

    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("molecules.maegz");
    let mut gzip =
        flate2::write::GzEncoder::new(File::create(&input).unwrap(), flate2::Compression::fast());
    gzip.write_all(include_bytes!(
        "../../axmol-io/tests/fixtures/maestro/rdkit.mae"
    ))
    .unwrap();
    gzip.finish().unwrap();

    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args([
        "--open",
        "molecules.maegz",
        "--run",
        "png acetate.png",
        "--run",
        "record 3",
        "--run",
        "png neon.png",
        "--run",
        "save_session maestro.axmol",
        "--screenshot",
        "window.png",
    ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(log.contains("5 atoms, 3 bonds"), "{log}");
    assert!(log.contains("1 atoms, 0 bonds"), "{log}");

    let acetate = Image::read(&dir.path().join("acetate.png"));
    let neon = Image::read(&dir.path().join("neon.png"));
    assert_ne!(neon.rgba, acetate.rgba);
    assert!(
        neon.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[..3] != [0, 0, 0])
    );
    assert_viewport_crop(&neon, &Image::read(&dir.path().join("window.png")));

    std::fs::remove_file(input).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args([
        "--run",
        "open_session maestro.axmol",
        "--run",
        "png restored.png",
        "--screenshot",
        "restored-window.png",
    ]);
    let output = run_desktop(command, dir.path());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        Image::read(&dir.path().join("restored.png")).rgba,
        neon.rgba
    );
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_crystal_cif_displays_unbonded_sites_and_restores_offline() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("halite.cif");
    std::fs::write(
        &input,
        include_bytes!("../../axmol-io/tests/fixtures/crystal/9008678.cif"),
    )
    .unwrap();

    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args([
        "--open",
        "halite.cif",
        "--run",
        "png crystal.png",
        "--run",
        "save_session crystal.axmol",
        "--screenshot",
        "window.png",
    ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(log.contains("8 atoms, 0 bonds"), "{log}");
    let crystal = Image::read(&dir.path().join("crystal.png"));
    assert!(
        crystal
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[..3] != [0, 0, 0])
    );
    assert_viewport_crop(&crystal, &Image::read(&dir.path().join("window.png")));

    std::fs::remove_file(input).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args([
        "--run",
        "open_session crystal.axmol",
        "--run",
        "png restored.png",
        "--screenshot",
        "restored-window.png",
    ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert_eq!(
        Image::read(&dir.path().join("restored.png")).rgba,
        crystal.rgba
    );
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_binary_cif_matches_text_and_restores_without_the_original_file() {
    let dir = tempfile::tempdir().unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../axmol-io/tests/fixtures/rcsb");
    for name in ["1crn.bcif.gz", "1crn.cif"] {
        std::fs::copy(fixtures.join(name), dir.path().join(name)).unwrap();
    }

    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args([
        "--open",
        "1crn.bcif.gz",
        "--run",
        "png binary.png",
        "--run",
        "save_session binary.axmol",
        "--run",
        "open 1crn.cif",
        "--run",
        "png text.png",
        "--screenshot",
        "window.png",
    ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(log.contains("loaded 1crn.bcif.gz"), "{log}");
    assert!(log.contains("loaded 1crn.cif"), "{log}");
    let binary = Image::read(&dir.path().join("binary.png"));
    assert!(
        binary
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[..3] != [0, 0, 0])
    );
    assert_eq!(binary.rgba, Image::read(&dir.path().join("text.png")).rgba);

    std::fs::remove_file(dir.path().join("1crn.bcif.gz")).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args([
        "--run",
        "open_session binary.axmol",
        "--run",
        "png restored.png",
        "--screenshot",
        "restored-window.png",
    ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    let restored = Image::read(&dir.path().join("restored.png"));
    assert_eq!(restored.rgba, binary.rgba);
    assert_viewport_crop(
        &restored,
        &Image::read(&dir.path().join("restored-window.png")),
    );
}

#[test]
#[ignore = "opens a native desktop window"]
fn stick_atom_colors_preserve_the_other_end_and_blend_the_transition() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("bond.pdb"),
        concat!(
            "HETATM    1  C1  LIG A   1      -1.000   0.000   0.000  1.00  0.00           C\n",
            "HETATM    2  O1  LIG A   1       1.000   0.000   0.000  1.00  0.00           O\n",
            "CONECT    1    2\n",
            "END\n",
        ),
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args(["--open", "bond.pdb"]);
    for line in [
        "hide everything",
        "show sticks",
        "lighting flat",
        "view front",
        "zoom all",
        "set stick_color, white",
        "color_sticks by element",
        "png cpk.png",
        "select oxygen, elem O",
        "color_sticks #0033FF, oxygen",
        "png custom.png",
        "save_session sticks.axmol",
        "undo",
        "png undone.png",
        "redo",
        "color_sticks auto, all",
        "png inherited.png",
        "open_session sticks.axmol",
        "png reopened.png",
    ] {
        command.args(["--run", line]);
    }
    command.args(["--screenshot", "window.png"]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    let read = |name| Image::read(&dir.path().join(name));
    let cpk = read("cpk.png");
    let custom = read("custom.png");
    let inherited = read("inherited.png");
    let is_green = |rgb: &[u8]| rgb[1] > rgb[0].saturating_add(50);
    let is_red = |rgb: &[u8]| rgb[0] > rgb[2].saturating_add(50);
    let is_blue = |rgb: &[u8]| rgb[2] > rgb[0].saturating_add(50);
    assert_eq!(cpk.rgba.len(), custom.rgba.len());
    assert_eq!(cpk.rgba.len(), inherited.rgba.len());
    let mut carbon = 0;
    let mut oxygen = 0;
    let mut transition = 0;
    for ((before, after), white) in cpk
        .rgba
        .chunks_exact(4)
        .zip(custom.rgba.chunks_exact(4))
        .zip(inherited.rgba.chunks_exact(4))
    {
        if before[3] == 255 {
            assert_eq!(white, [255; 4]);
            carbon += usize::from(is_green(before) && before == after);
            oxygen += usize::from(is_red(before) && is_blue(after));
            transition += usize::from(is_green(before) && before != after);
        }
    }
    assert!(
        carbon > 100 && oxygen > 100 && transition > 10,
        "{carbon} carbon, {oxygen} oxygen and {transition} transition pixels\n{log}"
    );
    assert!(cpk.rgba.iter().eq(&read("undone.png").rgba));
    assert!(custom.rgba.iter().eq(&read("reopened.png").rgba));
}

#[test]
#[ignore = "opens a native desktop window"]
fn selection_lighting_isolated_within_one_structure_and_saved() {
    let dir = tempfile::tempdir().unwrap();
    let protein = include_str!("../../axmol-io/tests/fixtures/rcsb/1crn.pdb");
    let mut structure = String::new();
    for line in protein.lines().filter(|line| !line.starts_with("END")) {
        writeln!(structure, "{line}").unwrap();
    }
    structure.push_str(concat!(
        "HETATM  901  C1  LIG B 101      38.000  11.000   7.000  1.00 10.00           C\n",
        "HETATM  902  O1  LIG B 101      39.400  11.000   7.000  1.00 10.00           O\n",
        "CONECT  901  902\n",
        "END\n",
    ));
    std::fs::write(dir.path().join("complex.pdb"), structure).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command
        .current_dir(dir.path())
        .args(["--open", "complex.pdb"]);
    for line in [
        "hide everything, all",
        "show cartoon, chain A",
        "show sticks, chain B",
        "view front",
        "zoom all",
        "png baseline.png",
        "select ligand, chain B",
        "select sele, ligand",
        "appearance selection",
        "set specular, 0.9, sele",
        "set shininess, 12, ligand",
        "select none",
        "get specular, ligand",
        "png scoped.png",
        "save_session lighting.axmol",
        "unset specular, ligand",
        "png inherited.png",
        "undo",
        "png undone.png",
        "open_session lighting.axmol",
        "png reopened.png",
        "hide sticks, ligand",
        "surface_mode vdw",
        "show surface, ligand",
        "unset specular, ligand",
        "png surface-base.png",
        "set specular, 0.9, ligand",
        "png surface-lit.png",
    ] {
        command.args(["--run", line]);
    }
    command.args(["--screenshot", "window.png"]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(log.contains("specular = 0.9 (\"ligand\")"), "{log}");
    let read = |name| Image::read(&dir.path().join(name));
    let baseline = read("baseline.png");
    let scoped = read("scoped.png");
    let mut protein_pixels = 0;
    let mut ligand_changes = 0;
    assert_eq!(
        (baseline.width, baseline.height),
        (scoped.width, scoped.height)
    );
    for y in 0..baseline.height {
        for x in 0..baseline.width {
            let original = baseline.pixel(x, y);
            let lit = scoped.pixel(x, y);
            assert_eq!(original[3], lit[3], "lighting changed coverage");
            if x < baseline.width / 2 {
                protein_pixels += usize::from(original[3] > 0);
                assert_eq!(original, lit, "ligand lighting leaked onto protein");
            } else {
                ligand_changes += usize::from(original != lit);
            }
        }
    }
    assert!(protein_pixels > 100 && ligand_changes > 10, "{log}");
    assert!(baseline.rgba.iter().eq(&read("inherited.png").rgba));
    assert!(scoped.rgba.iter().eq(&read("undone.png").rgba));
    assert!(scoped.rgba.iter().eq(&read("reopened.png").rgba));
    let surface = read("surface-base.png");
    let lit_surface = read("surface-lit.png");
    let mut surface_changes = 0;
    for y in 0..surface.height {
        for x in 0..surface.width {
            let before = surface.pixel(x, y);
            let after = lit_surface.pixel(x, y);
            if x < surface.width / 2 {
                assert_eq!(before, after, "surface light leaked onto the cartoon");
            } else {
                surface_changes += usize::from(before != after);
            }
        }
    }
    assert!(surface_changes > 100, "surface ignored the selected light");
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_append_draws_both_objects_and_focus_keeps_the_scene() {
    let dir = tempfile::tempdir().unwrap();
    let left = dir.path().join("left.pdb");
    let right = dir.path().join("right.pdb");
    std::fs::write(
        &left,
        "HETATM    7  C1  LIG A   1      -3.000   0.000   0.000  1.00  0.00           C\nEND\n",
    )
    .unwrap();
    std::fs::write(
        &right,
        "HETATM    7  O1  LIG A   1       3.000   0.000   0.000  1.00  0.00           O\nEND\n",
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command
        .current_dir(dir.path())
        .arg("--open")
        .arg(&left)
        .args([
            "--run",
            "show spheres",
            "--run",
            "append right.pdb",
            "--run",
            "show spheres",
            "--run",
            "view front",
            "--run",
            "objects",
            "--run",
            "png both.png",
            "--run",
            "object 1",
            "--run",
            "png focused.png",
            "--screenshot",
            "window.png",
        ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(log.contains("1  left.pdb  (instance 1)"), "{log}");
    assert!(log.contains("2  right.pdb  (instance 2) [active]"), "{log}");
    let both = Image::read(&dir.path().join("both.png"));
    let focused = Image::read(&dir.path().join("focused.png"));
    assert_eq!(
        both.rgba
            .iter()
            .zip(&focused.rgba)
            .filter(|(a, b)| a != b)
            .count(),
        0,
        "changing focus altered the rendered scene"
    );
    let center_y = both.height / 2;
    let rgb = |x| &both.pixel(x, center_y)[..3];
    let background = rgb(0);
    assert!((0..both.width / 2).any(|x| rgb(x) != background));
    assert!((both.width / 2..both.width).any(|x| {
        let [red, green, blue] = rgb(x) else {
            unreachable!()
        };
        *red > green.saturating_add(50) && *red > blue.saturating_add(50)
    }));
    assert_viewport_crop(&focused, &Image::read(&dir.path().join("window.png")));
}

#[test]
#[ignore = "opens a native desktop window"]
#[expect(
    clippy::too_many_lines,
    reason = "checks the save, edit and reopen sequence together"
)]
fn desktop_round_trips_two_surfaces_and_a_scene_measurement() {
    let dir = tempfile::tempdir().unwrap();
    for (name, x) in [("left.pdb", "-3.000"), ("right.pdb", " 3.000")] {
        std::fs::write(
            dir.path().join(name),
            format!(
                "HETATM    7  C1  LIG A   1      {x}   0.000   0.000  1.00  0.00           C\nEND\n"
            ),
        )
        .unwrap();
    }
    let desktop = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
        command.current_dir(dir.path());
        command
    };
    let mut save = desktop();
    save.args(["--open", "left.pdb"]);
    for action in [
        "hide everything",
        "show surface, #1",
        "color cyan, #1",
        "set surface_color, red, left.pdb",
        "append right.pdb",
        "hide everything",
        "show surface, #2",
        "color red, #2",
        "set surface_color, cyan, #2",
        "scene focus 1",
        "set transparency, 0.5, #2",
        "view front",
        "measure gap distance #1:0 #2:0",
        "set transparency, 1, #2",
        "png clear-right.png",
        "undo",
        "save_session scene.axmol",
        "png both.png",
        "hide everything, #1",
        "png hidden.png",
        "scene undo",
        "scene focus 2",
        "png focus.png",
    ] {
        save.args(["--run", action]);
    }
    save.args(["--screenshot", "first-window.png"]);
    let output = run_desktop(save, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && log.contains("molecular viewport: wgpu"),
        "{log}"
    );
    assert!(
        log.contains("gap = 6.00 Å [scene]") && log.contains("saved session"),
        "{log}"
    );
    let before = Image::read(&dir.path().join("both.png"));
    let hidden = Image::read(&dir.path().join("hidden.png"));
    let focus = Image::read(&dir.path().join("focus.png"));
    assert!(
        before.rgba == focus.rgba,
        "focusing changed surface appearance"
    );
    assert_colored_surfaces_and_measurement(&before);
    let clear_right = Image::read(&dir.path().join("clear-right.png"));
    assert!(
        !clear_right
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(over_black)
            .any(|[r, g, b]| g > r.saturating_add(30) && b > r.saturating_add(30))
    );
    let mut colors = hidden
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(over_black);
    assert!(
        !colors
            .clone()
            .any(|[r, g, b]| r > g.saturating_add(25) && r > b.saturating_add(25))
    );
    assert!(colors.any(|[r, g, b]| g > r.saturating_add(30) && b > r.saturating_add(30)));
    for name in ["left.pdb", "right.pdb"] {
        std::fs::remove_file(dir.path().join(name)).unwrap();
    }
    let mut reopen = desktop();
    reopen.args([
        "--open",
        "scene.axmol",
        "--run",
        "measure list",
        "--run",
        "png restored.png",
        "--screenshot",
        "restored-window.png",
    ]);
    let output = run_desktop(reopen, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && log.contains("gap = 6.00 Å [scene]"),
        "{log}"
    );
    let restored = Image::read(&dir.path().join("restored.png"));
    assert_rebuilt_surface_pixels(&before, &restored);
    assert_viewport_crop(
        &restored,
        &Image::read(&dir.path().join("restored-window.png")),
    );
}

fn assert_rebuilt_surface_pixels(before: &Image, restored: &Image) {
    assert_eq!(
        (before.width, before.height),
        (restored.width, restored.height)
    );
    // Independently generated GPU meshes can accumulate transparent fragments
    // in different orders. Allow sparse one-level rounding after compositing.
    let mut rounded_pixels = 0;
    for (a, b) in before
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(restored.rgba.as_chunks::<4>().0)
    {
        let [ar, ag, ab] = over_black(*a);
        let [br, bg, bb] = over_black(*b);
        assert!(
            [ar, ag, ab, a[3]]
                .into_iter()
                .zip([br, bg, bb, b[3]])
                .all(|(a, b)| a.abs_diff(b) <= 1)
        );
        rounded_pixels += usize::from(a != b);
    }
    assert!(rounded_pixels <= before.rgba.len() / 4 / 10_000);
}

fn over_black([red, green, blue, alpha]: [u8; 4]) -> [u8; 3] {
    [red, green, blue]
        .map(|channel| u8::try_from((u16::from(channel) * u16::from(alpha) + 127) / 255).unwrap())
}

fn assert_colored_surfaces_and_measurement(image: &Image) {
    let span = image.width / 2;
    let red = (0..image.height).any(|y| {
        (0..span).any(|x| {
            let pixel = image.pixel(x, y);
            pixel[0] > pixel[1].saturating_add(25) && pixel[0] > pixel[2].saturating_add(25)
        })
    });
    let cyan = (0..image.height).any(|y| {
        (span..image.width).any(|x| {
            let pixel = image.pixel(x, y);
            pixel[1] > pixel[0].saturating_add(25) && pixel[2] > pixel[0].saturating_add(25)
        })
    });
    assert!(red && cyan, "both surface colors must be visible");
    assert!(
        image
            .rgba
            .chunks_exact(4)
            .any(|pixel| { pixel[0] >= 228 && pixel[1] >= 210 && (100..=145).contains(&pixel[2]) }),
        "scene measurement overlay is absent"
    );
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_frames_all_and_orients_a_named_object() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("left.xyz"),
        "2\nleft\nC -20 -10 0\nC 0 10 0\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("right.xyz"), "1\nright\nO 65 0 0\n").unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args([
        "--open",
        "left.xyz",
        "--run",
        "show spheres",
        "--run",
        "append right.xyz",
        "--run",
        "show spheres",
        "--run",
        "projection orthographic",
        "--run",
        "zoom all",
        "--run",
        "png all.png",
        "--run",
        "orient \"left.xyz\"",
        "--run",
        "png oriented.png",
        "--screenshot",
        "window.png",
    ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    let all = Image::read(&dir.path().join("all.png"));
    let oriented = Image::read(&dir.path().join("oriented.png"));
    let has_oxygen = |image: &Image| {
        image
            .rgba
            .chunks_exact(4)
            .any(|p| p[0] > p[1].saturating_add(40) && p[0] > p[2].saturating_add(40))
    };
    assert!(has_oxygen(&all));
    assert!(!has_oxygen(&oriented));
    let y = oriented.height / 2;
    let background = oriented.pixel(0, 0);
    for range in [0..oriented.width / 2, oriented.width / 2..oriented.width] {
        assert!(
            range
                .into_iter()
                .any(|x| oriented.pixel(x, y) != background)
        );
    }
    assert_viewport_crop(&oriented, &Image::read(&dir.path().join("window.png")));
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_scene_script_restores_a_hidden_active_object_and_group_style() {
    assert_desktop_scene_labels_round_trip("scene label 3 show");
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_scene_script_restores_molecular_labels() {
    assert_desktop_scene_labels_round_trip("label element, sele");
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_scene_script_restores_expression_labels() {
    assert_desktop_scene_labels_round_trip(r#"label pair, "%s-%s" % (elem,index)"#);
}

fn assert_desktop_scene_labels_round_trip(label_command: &str) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    std::fs::write(path.join("left.xyz"), "1\nleft\nC -3 0 0\n").unwrap();
    std::fs::write(path.join("right.xyz"), "1\nright\nO 3 0 0\n").unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(path).args(["--open", "left.xyz"]);
    let save_pair = if label_command.starts_with("label pair,") {
        "select pair, all"
    } else {
        "sele save pair"
    };
    let move_label = if label_command.starts_with("scene label ") {
        "label move #1 name 52 70"
    } else {
        "label move #1:1:0 selection-atom 52 70"
    };
    for action in [
        "append right.xyz",
        "scene group Complex",
        "scene move 1 3",
        "scene move 2 3",
        "scene before 2 1",
        "select sele, all",
        save_pair,
        "show spheres, pair",
        "color cyan, pair",
        label_command,
        "unselect",
        "label style font mono, #3",
        "scene label 3 style size 22",
        "scene label 3 style color magenta",
        "scene label 3 style line show",
        "scene label 3 style line-color yellow",
        "scene label 3 style line-width 3",
        "scene label 3 style offset 20 -32",
        "zoom 3",
        "scene hide 2",
        "scene list",
        "png initial-position.png",
        move_label,
        "png original.png",
        "label style background red, #3",
        "png colored.png",
        "save_session scene.axmol",
    ] {
        command.args(["--run", action]);
    }
    command.args(["--screenshot", "window.png"]);
    let output = run_desktop(command, path);
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(
        log.contains("2 object right.xyz [hidden] [active]"),
        "{log}"
    );
    std::fs::remove_file(path.join("left.xyz")).unwrap();
    std::fs::remove_file(path.join("right.xyz")).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(path).args(["--open", "scene.axmol"]);
    let label_target = if label_command.starts_with("scene label ") {
        "#3"
    } else {
        "pair"
    };
    let clear_command = if label_command.starts_with("label pair,") {
        r#"label pair, """#
    } else {
        "label clear, #3"
    };
    for action in [
        "scene list",
        "select pair",
        "unselect",
        "png restored.png",
        "label style background none, #3",
        &format!("hide labels, {label_target}"),
        "png hidden.png",
        &format!("show labels, {label_target}"),
        "png shown.png",
        clear_command,
        "png unlabelled.png",
        "scene undo",
        "scene show 2",
        "png both.png",
        "hide everything, all",
        "png blank.png",
        "scene undo",
        "png undone.png",
    ] {
        command.args(["--run", action]);
    }
    command.args(["--screenshot", "restored-window.png"]);
    let output = run_desktop(command, path);
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("(sele): 2 atoms selected"), "{log}");
    let group = log.find("3 group Complex [visible]").unwrap();
    let right = log.find("2 object right.xyz [hidden] [active]").unwrap();
    let left = log.find("1 object left.xyz [visible]").unwrap();
    assert!(group < right && right < left, "{log}");
    assert_scene_label_exports(path);
}

fn assert_scene_label_exports(path: &Path) {
    let original = Image::read(&path.join("original.png"));
    let initial = Image::read(&path.join("initial-position.png"));
    assert_ne!(
        original.rgba, initial.rgba,
        "moving the label must affect the viewport"
    );
    let colored = Image::read(&path.join("colored.png"));
    let restored = Image::read(&path.join("restored.png"));
    let unlabelled = Image::read(&path.join("unlabelled.png"));
    let both = Image::read(&path.join("both.png"));
    assert_eq!(
        (colored.width, colored.height),
        (restored.width, restored.height)
    );
    assert!(
        colored.rgba == restored.rgba,
        "reopening changed the labelled viewport"
    );
    assert!(
        colored
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(original.rgba.as_chunks::<4>().0)
            .any(|(colored, plain)| *colored == [255, 0, 0, 255] && *plain == [0; 4]),
        "a configured background must fill pixels that are transparent with the default label style"
    );
    assert_ne!(
        original.rgba, unlabelled.rgba,
        "label did not affect the viewport"
    );
    assert!(
        Image::read(&path.join("hidden.png")).rgba == unlabelled.rgba,
        "hidden and cleared labels differ"
    );
    assert!(
        Image::read(&path.join("shown.png")).rgba == original.rgba,
        "showing labels changed their position or style"
    );
    assert!(
        Image::read(&path.join("blank.png"))
            .rgba
            .iter()
            .all(|&channel| channel == 0)
    );
    assert_eq!(Image::read(&path.join("undone.png")).rgba, both.rgba);
    assert_label_colors(&original, &unlabelled);
    let cyan =
        |rgba: &[u8]| rgba[1] > rgba[0].saturating_add(25) && rgba[2] > rgba[0].saturating_add(25);
    assert!(original.rgba.chunks_exact(4).any(cyan));
    assert!(
        original
            .rgba
            .chunks_exact(4)
            .zip(both.rgba.chunks_exact(4))
            .any(|(hidden, shown)| !cyan(hidden) && cyan(shown))
    );
    assert_viewport_crop(&colored, &Image::read(&path.join("window.png")));
}

fn assert_label_colors(labelled: &Image, unlabelled: &Image) {
    for channels in [[true, false, true], [true, true, false]] {
        let color_present = |image: &Image| {
            image.rgba.chunks_exact(4).any(|pixel| {
                channels
                    .into_iter()
                    .zip(pixel)
                    .all(|(on, &channel)| if on { channel > 190 } else { channel < 60 })
            })
        };
        assert!(color_present(labelled), "label style color is missing");
        assert!(!color_present(unlabelled), "hidden label is still drawn");
    }
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_session_reopens_without_the_source_and_restores_viewport() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("model file.pdb");
    std::fs::write(
        &source,
        concat!(
            "MODEL        1\n",
            "ATOM      1  C1  LIG A   1       0.000   0.000   0.000  1.00  0.00           C\n",
            "ATOM      2  C2  LIG A   1       1.400   0.000   0.000  1.00  0.00           C\n",
            "ENDMDL\nMODEL        2\n",
            "ATOM      2  C2  LIG A   1       2.840   0.000   0.000  1.00  0.00           C\n",
            "ATOM      1  C1  LIG A   1       0.000   0.000   0.000  1.00  0.00           C\n",
            "ENDMDL\n",
        ),
    )
    .unwrap();
    let mut save = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    save.current_dir(dir.path())
        .arg("--open")
        .arg(&source)
        .args([
            "--run",
            "frame 2",
            "--run",
            "show spheres",
            "--run",
            "select carbons, elem C",
            "--run",
            "color green",
            "--run",
            "view top",
            "--run",
            "zoom 1.25",
            "--run",
            "dist 0 1",
            "--run",
            "save_session \"active session.axmol\"",
            "--run",
            "png before.png",
            "--screenshot",
            "before-window.png",
        ]);
    let output = run_desktop(save, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && log.contains("saved session"),
        "{log}"
    );
    assert!(log.contains("dist 0..1 = 2.84 A"), "{log}");
    std::fs::rename(source, dir.path().join("moved.pdb")).unwrap();

    let mut reopen = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    reopen.current_dir(dir.path()).args([
        "--run",
        "open_session \"active session.axmol\"",
        "--run",
        "png after.png",
        "--run",
        "select carbons",
        "--run",
        "dist 0 1",
        "--screenshot",
        "after-window.png",
    ]);
    let output = run_desktop(reopen, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && log.contains("molecular viewport: wgpu"),
        "{log}"
    );
    assert!(
        log.contains("record 1/1, frame 2/2") && log.contains("dist 0..1 = 2.84 A"),
        "{log}"
    );
    assert!(log.contains("selected 2"), "{log}");
    let before = Image::read(&dir.path().join("before.png"));
    let after = Image::read(&dir.path().join("after.png"));
    assert_eq!((before.width, before.height), (after.width, after.height));
    assert!(
        before.rgba == after.rgba,
        "reopened viewport differs from saved view"
    );
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_restores_named_measurements_and_view_after_undo() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("measurements.pdb"),
        include_bytes!("fixtures/measurements.pdb"),
    )
    .unwrap();
    let desktop = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
        command.current_dir(dir.path());
        command
    };
    let mut save = desktop();
    save.args([
        "--open",
        "measurements.pdb",
        "--run",
        "measure bend angle 0 1 2",
        "--run",
        "measure torsion dihedral 0 1 2 3",
        "--run",
        "frame 2",
        "--run",
        "show spheres, name C1",
        "--run",
        "undo",
        "--run",
        "save_session measurements.axmol",
        "--run",
        "png before.png",
        "--screenshot",
        "before-window.png",
    ]);
    let output = run_desktop(save, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && log.contains("saved session"),
        "{log}"
    );
    assert!(
        log.contains("torsion = -90.00") && log.contains("undid last view edit"),
        "{log}"
    );
    std::fs::rename(
        dir.path().join("measurements.pdb"),
        dir.path().join("moved.pdb"),
    )
    .unwrap();

    let mut reopen = desktop();
    reopen.args([
        "--open",
        "measurements.axmol",
        "--run",
        "measure list",
        "--run",
        "png after.png",
        "--screenshot",
        "after-window.png",
    ]);
    let output = run_desktop(reopen, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && log.contains("molecular viewport: wgpu"),
        "{log}"
    );
    assert!(
        log.contains("record 1/1, frame 2/2")
            && log.contains("bend = 90.00")
            && log.contains("torsion = 90.00"),
        "{log}"
    );
    let before = Image::read(&dir.path().join("before.png"));
    let after = Image::read(&dir.path().join("after.png"));
    assert_eq!((before.width, before.height), (after.width, after.height));
    assert!(
        before.rgba == after.rgba,
        "reopened viewport differs from saved view"
    );
    assert_viewport_crop(&after, &Image::read(&dir.path().join("after-window.png")));
    assert!(
        after
            .rgba
            .chunks_exact(4)
            .any(|pixel| pixel[0] >= 228 && pixel[1] >= 210 && (100..=145).contains(&pixel[2])),
        "named measurement overlay is absent"
    );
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

fn write_crambin_trajectory(path: &Path, second_frame_z_offset: impl Fn(u32) -> f64) {
    let source = include_str!("../../axmol-io/tests/fixtures/rcsb/1crn.pdb");
    let mut trajectory = String::new();
    for frame in 1..=2 {
        writeln!(trajectory, "MODEL     {frame:>4}").unwrap();
        for atom in source.lines().filter(|line| line.starts_with("ATOM  ")) {
            let residue: u32 = atom[22..26].trim().parse().unwrap();
            if frame == 2 {
                let z =
                    atom[46..54].trim().parse::<f64>().unwrap() + second_frame_z_offset(residue);
                writeln!(trajectory, "{}{z:8.3}{}", &atom[..46], &atom[54..]).unwrap();
            } else {
                writeln!(trajectory, "{atom}").unwrap();
            }
        }
        trajectory.push_str("ENDMDL\n");
    }
    trajectory.push_str("END\n");
    std::fs::write(path, trajectory).unwrap();
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_dssp_reuses_the_reference_during_playback_and_can_be_recalculated() {
    let dir = tempfile::tempdir().unwrap();
    write_crambin_trajectory(&dir.path().join("frames.pdb"), |residue| {
        if residue >= 23 { 100.0 } else { 0.0 }
    });
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args([
        "--open",
        "frames.pdb",
        "--run",
        "hide everything",
        "--run",
        "show cartoon",
        "--run",
        "dssp list",
        "--run",
        "png dssp.png",
        "--run",
        "dssp file",
        "--run",
        "png file.png",
        "--run",
        "dssp auto",
        "--run",
        "play 30",
        "--run",
        "dssp list",
        "--run",
        "dssp on",
        "--run",
        "dssp list",
        "--run",
        "png frame2.png",
        "--run",
        "dssp file",
        "--run",
        "png frame2-file.png",
        "--run",
        "frame 1",
        "--run",
        "png restored.png",
        "--screenshot",
        "window.png",
    ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(!log.contains("DSSP failed"), "{log}");
    assert!(
        log.contains("DSSP Rust: record 1, frame 1, 46 assigned residues"),
        "{log}"
    );
    let (first, second) = log
        .split_once("DSSP Rust: record 1, frame 2, 46 assigned residues")
        .unwrap_or_else(|| panic!("{log}"));
    assert_eq!(log.matches("DSSP Rust:").count(), 2, "{log}");
    let reused = first
        .split_once("coordinate playback finished at frame 2")
        .unwrap()
        .1;
    assert!(
        reused.contains("DSSP reference frame 1") && reused.contains("DSSP A 2 THR E"),
        "{log}"
    );
    assert!(second.contains("DSSP reference frame 2"), "{log}");
    assert!(
        first
            .split_once("> dssp file")
            .unwrap()
            .0
            .contains("DSSP A 2 THR E"),
        "{log}"
    );
    assert!(
        second.contains("DSSP A 2 THR coil") && second.contains("DSSP A 23 GLU coil"),
        "{log}"
    );
    assert!(second.contains("wrote frame2.png"), "{log}");

    let original = Image::read(&dir.path().join("file.png"));
    let calculated = Image::read(&dir.path().join("dssp.png"));
    let second_calculated = Image::read(&dir.path().join("frame2.png"));
    let second_file = Image::read(&dir.path().join("frame2-file.png"));
    let restored = Image::read(&dir.path().join("restored.png"));
    assert!(
        original.rgba != calculated.rgba,
        "DSSP did not change the cartoon"
    );
    assert!(
        second_calculated.rgba != second_file.rgba,
        "the second frame was exported without its calculated cartoon"
    );
    assert!(
        original.rgba == restored.rgba,
        "file mode did not restore the cartoon"
    );
    assert_viewport_crop(&restored, &Image::read(&dir.path().join("window.png")));
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_auto_dssp_assigns_all_visible_proteins_after_session_restore() {
    let dir = tempfile::tempdir().unwrap();
    let source = include_str!("../../axmol-io/tests/fixtures/rcsb/1crn.pdb");
    for (name, offset) in [("left.pdb", 0.0), ("right.pdb", 40.0)] {
        let mut pdb = String::new();
        for atom in source.lines().filter(|line| line.starts_with("ATOM  ")) {
            let x = atom[30..38].trim().parse::<f64>().unwrap() + offset;
            writeln!(pdb, "{}{x:8.3}{}", &atom[..30], &atom[38..]).unwrap();
        }
        pdb.push_str("END\n");
        std::fs::write(dir.path().join(name), pdb).unwrap();
    }
    let mut initial = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    initial.current_dir(dir.path()).args([
        "--open",
        "left.pdb",
        "--run",
        "append right.pdb",
        "--run",
        "save_session scene.axmol",
        "--run",
        "png original.png --width 1000 --height 800",
        "--screenshot",
        "initial-window.png",
    ]);
    let output = run_desktop(initial, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert_eq!(log.matches("46 assigned residues").count(), 2, "{log}");

    let mut restore = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    restore.current_dir(dir.path()).args([
        "--open",
        "scene.axmol",
        "--run",
        "png restored.png --width 1000 --height 800",
        "--run",
        "object 2",
        "--run",
        "dssp list",
        "--run",
        "dssp file",
        "--run",
        "png no-left-assignment.png --width 1000 --height 800",
        "--screenshot",
        "restored-window.png",
    ]);
    let output = run_desktop(restore, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(!log.contains("DSSP failed"), "{log}");
    assert_eq!(log.matches("46 assigned residues").count(), 2, "{log}");
    assert!(log.contains("DSSP A 2 THR E"), "{log}");
    let original = Image::read(&dir.path().join("original.png"));
    let restored = Image::read(&dir.path().join("restored.png"));
    let without_left = Image::read(&dir.path().join("no-left-assignment.png"));
    assert!(
        original.rgba == restored.rgba,
        "both cartoons must survive a session restore"
    );
    assert!(
        without_left.rgba != restored.rgba,
        "the inactive object's assignment must affect the cartoon"
    );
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
            "png first.png",
            "--run",
            "record 2",
            "--run",
            "png second.png",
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
            .any(|pixel| pixel[3] != 0)
    );
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_opens_gro_and_restores_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let snapshot = dir.path().join("snapshot.gro");
    std::fs::write(
        &snapshot,
        include_str!("../../axmol-io/tests/fixtures/snapshot.gro"),
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args([
        "--open",
        "snapshot.gro",
        "--run",
        "dist 0 1",
        "--run",
        "save_session snapshot.axmol",
        "--run",
        "png before.png",
        "--run",
        "open_session snapshot.axmol",
        "--run",
        "png after.png",
        "--screenshot",
        "window.png",
    ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(log.contains("GRO velocities are not retained"), "{log}");
    assert!(log.contains("dist 0..1 = 1.50 A"), "{log}");
    assert!(log.contains("saved session snapshot.axmol"), "{log}");
    assert!(log.contains("opened session snapshot.axmol"), "{log}");
    let before = Image::read(&dir.path().join("before.png"));
    let after = Image::read(&dir.path().join("after.png"));
    let window = Image::read(&dir.path().join("window.png"));
    assert!(before.rgba == after.rgba, "session changed viewport pixels");
    assert_viewport_crop(&after, &window);
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_opens_a_gromacs_pair_and_restores_the_session() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("water topology.top"),
        include_str!("../../axmol-io/tests/fixtures/water-topology.top"),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("water coordinates.gro"),
        include_str!("../../axmol-io/tests/fixtures/water-topology.gro"),
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args([
        "--run",
        "open_gromacs \"water topology.top\" \"water coordinates.gro\"",
        "--run",
        "show sticks",
        "--run",
        "save_session water.axmol",
        "--run",
        "png before.png",
        "--run",
        "open_session water.axmol",
        "--run",
        "png after.png",
        "--screenshot",
        "window.png",
    ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(log.contains("12 atoms, 8 bonds"), "{log}");
    assert!(log.contains("opened session water.axmol"), "{log}");
    let before = Image::read(&dir.path().join("before.png"));
    let after = Image::read(&dir.path().join("after.png"));
    let window = Image::read(&dir.path().join("window.png"));
    assert!(before.rgba == after.rgba, "session changed viewport pixels");
    assert_viewport_crop(&after, &window);
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_attaches_xtc_and_restores_the_active_frame() {
    let dir = tempfile::tempdir().unwrap();
    let topology = dir.path().join("water.gro");
    std::fs::write(
        &topology,
        include_bytes!("../../axmol-io/tests/fixtures/water-topology.gro"),
    )
    .unwrap();
    let packed = include_bytes!("../../axmol-io/tests/fixtures/water-trajectory.xtc");
    std::fs::write(dir.path().join("water trajectory.xtc"), packed).unwrap();
    std::fs::write(
        dir.path().join("truncated.xtc"),
        &packed[..packed.len() - 1],
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command
        .current_dir(dir.path())
        .arg("--open")
        .arg(topology)
        .args([
            "--run",
            "attach_xtc \"water trajectory.xtc\"",
            "--run",
            "dist 0 1",
            "--run",
            "png first.png",
            "--run",
            "frame 2",
            "--run",
            "attach_xtc truncated.xtc",
            "--run",
            "dist 0 1",
            "--run",
            "png second.png",
            "--run",
            "save_session water.axmol",
            "--run",
            "save_session --external-xtc \"linked session.axmol\"",
            "--run",
            "open_session water.axmol",
            "--run",
            "dist 0 1",
            "--run",
            "png restored.png",
            "--run",
            "open_session \"linked session.axmol\"",
            "--run",
            "png linked.png",
            "--screenshot",
            "window.png",
        ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(log.contains("by source atom order (3 frames)"), "{log}");
    assert!(log.contains("dist 0..1 = 1.00 A"), "{log}");
    assert!(
        log.contains("XTC attachment failed: truncated.xtc frame 3"),
        "{log}"
    );
    assert_eq!(log.matches("dist 0..1 = 2.00 A").count(), 2, "{log}");
    assert!(log.contains("opened session water.axmol"), "{log}");
    assert!(
        log.contains("opened session linked session.axmol: record 1/1, frame 2/3"),
        "{log}"
    );
    let first = Image::read(&dir.path().join("first.png"));
    let second = Image::read(&dir.path().join("second.png"));
    let restored = Image::read(&dir.path().join("restored.png"));
    assert!(
        first.rgba != second.rgba,
        "switching frames left the viewport unchanged"
    );
    assert!(
        second.rgba == restored.rgba,
        "session changed viewport pixels"
    );
    assert!(
        second.rgba == Image::read(&dir.path().join("linked.png")).rgba,
        "linked session changed viewport pixels"
    );
    assert_viewport_crop(&restored, &Image::read(&dir.path().join("window.png")));
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_keeps_protein_visible_when_a_played_frame_has_no_cartoon_spans() {
    let dir = tempfile::tempdir().unwrap();
    // Separate neighboring residues while preserving their internal geometry.
    write_crambin_trajectory(&dir.path().join("trajectory.pdb"), |residue| {
        if residue.is_multiple_of(2) { 15.0 } else { 0.0 }
    });
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).args([
        "--open",
        "trajectory.pdb",
        "--run",
        "dssp file",
        "--run",
        "hide everything",
        "--run",
        "show cartoon",
        "--run",
        "png first.png",
        "--run",
        "play 30",
        "--run",
        "png played.png",
        "--run",
        "hide cartoon",
        "--run",
        "png hidden.png",
        "--screenshot",
        "window.png",
    ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(
        log.contains("coordinate playback finished at frame 2"),
        "{log}"
    );
    let first = Image::read(&dir.path().join("first.png"));
    let played = Image::read(&dir.path().join("played.png"));
    let hidden = Image::read(&dir.path().join("hidden.png"));
    assert_ne!(first.rgba, played.rgba);
    assert!(played.rgba.chunks_exact(4).any(|pixel| pixel[3] > 0));
    assert!(hidden.rgba.chunks_exact(4).all(|pixel| pixel[3] == 0));
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_plays_xtc_to_the_last_frame_before_the_next_command() {
    let dir = tempfile::tempdir().unwrap();
    let topology = dir.path().join("water.gro");
    std::fs::write(
        &topology,
        include_bytes!("../../axmol-io/tests/fixtures/water-topology.gro"),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("water.xtc"),
        include_bytes!("../../axmol-io/tests/fixtures/water-trajectory.xtc"),
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command
        .current_dir(dir.path())
        .arg("--open")
        .arg(topology)
        .args([
            "--run",
            "attach_xtc water.xtc",
            "--run",
            "png first.png",
            "--run",
            "play 12",
            "--run",
            "png played.png",
            "--run",
            "frame 1",
            "--run",
            "frame 3",
            "--run",
            "png last.png",
            "--screenshot",
            "window.png",
        ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    let finished = log.find("XTC playback finished at frame 3").unwrap();
    assert!(finished < log.find("> png played.png").unwrap(), "{log}");
    let first = Image::read(&dir.path().join("first.png"));
    let played = Image::read(&dir.path().join("played.png"));
    let last = Image::read(&dir.path().join("last.png"));
    assert_ne!(played.rgba, first.rgba);
    assert_eq!(played.rgba, last.rgba);
    assert_viewport_crop(&played, &Image::read(&dir.path().join("window.png")));
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_plays_trr_and_reopens_the_active_frame_from_an_inline_session() {
    check_inline_trajectory(
        "trr",
        "TRR",
        "attach_trr",
        include_bytes!("../../axmol-io/tests/fixtures/water-trajectory.trr"),
    );
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_plays_dcd_and_reopens_the_active_frame_from_an_inline_session() {
    check_inline_trajectory(
        "dcd",
        "DCD",
        "attach_dcd",
        include_bytes!("../../axmol-io/tests/fixtures/water-trajectory.dcd"),
    );
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_plays_amber_netcdf_and_reopens_the_active_frame_from_an_inline_session() {
    check_inline_trajectory(
        "nc",
        "AMBER NetCDF",
        "attach_netcdf",
        include_bytes!("../../axmol-io/tests/fixtures/water-trajectory.nc"),
    );
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_plays_amber_ascii_and_reopens_the_active_frame_from_an_inline_session() {
    check_inline_trajectory(
        "mdcrd",
        "AMBER ASCII",
        "attach_mdcrd --box lengths",
        include_bytes!("../../axmol-io/tests/fixtures/water-trajectory.mdcrd"),
    );
}

fn check_inline_trajectory(extension: &str, format: &str, attach_command: &str, data: &[u8]) {
    let name = format!("water trajectory.{extension}");
    let attach = format!("{attach_command} \"{name}\"");
    let dir = tempfile::tempdir().unwrap();
    let topology = dir.path().join("water.gro");
    std::fs::write(
        &topology,
        include_bytes!("../../axmol-io/tests/fixtures/water-topology.gro"),
    )
    .unwrap();
    std::fs::write(dir.path().join(&name), data).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command
        .current_dir(dir.path())
        .arg("--open")
        .arg(topology)
        .args([
            "--run",
            &attach,
            "--run",
            "png first.png",
            "--run",
            "frame 2",
            "--run",
            "dist 0 1",
            "--run",
            "play 12",
            "--run",
            "dist 0 1",
            "--run",
            "png played.png",
            "--run",
            "save_session water.axmol",
            "--run",
            "frame 1",
            "--run",
            "open_session water.axmol",
            "--run",
            "dist 0 1",
            "--run",
            "png restored.png",
            "--screenshot",
            "window.png",
        ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(
        log.contains(&format!(
            "attached {format} {name} by source atom order (3 frames)"
        )),
        "{log}"
    );
    assert!(log.contains("dist 0..1 = 2.00 A"), "{log}");
    assert_eq!(log.matches("dist 0..1 = 3.20 A").count(), 2, "{log}");
    let finished = log
        .find(&format!("{format} playback finished at frame 3"))
        .unwrap();
    assert!(finished < log.find("> png played.png").unwrap(), "{log}");
    assert!(
        log.contains("opened session water.axmol: record 1/1, frame 3/3"),
        "{log}"
    );
    let first = Image::read(&dir.path().join("first.png"));
    let played = Image::read(&dir.path().join("played.png"));
    let restored = Image::read(&dir.path().join("restored.png"));
    assert_ne!(played.rgba, first.rgba);
    assert_eq!(played.rgba, restored.rgba);
    assert_viewport_crop(&restored, &Image::read(&dir.path().join("window.png")));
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
            "mouse",
            "--run",
            "mouse editing",
            "--run",
            "png initial.png",
            "--run",
            "set bg_rgb, #203040",
            "--run",
            "png new-background.png",
            "--run",
            "select solvent",
            "--run",
            "png selected.png",
            "--run",
            "view right",
            "--run",
            "zoom 1.15",
            "--run",
            "png unlabelled.png",
            "--run",
            "pan 32 -24",
            "--run",
            "png panned.png",
            "--run",
            "pan 0 0",
            "--run",
            "dist 0 1",
            "--run",
            "png viewport.png",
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
    assert!(log.contains("> mouse\nmouse viewing"), "{log}");
    assert!(log.contains("> mouse editing\nmouse editing"), "{log}");
    assert!(!log.contains("using CPU viewport:"), "{log}");

    let viewport = Image::read(&dir.path().join("viewport.png"));
    let window = Image::read(&dir.path().join("window.png"));
    let initial = Image::read(&dir.path().join("initial.png"));
    assert_eq!(
        initial.rgba,
        Image::read(&dir.path().join("new-background.png")).rgba
    );
    assert_eq!(initial.pixel(0, 0), &[0; 4]);
    let selected = Image::read(&dir.path().join("selected.png"));
    let unlabelled = Image::read(&dir.path().join("unlabelled.png"));
    let panned = Image::read(&dir.path().join("panned.png"));
    assert!(initial.rgba != selected.rgba, "selection highlight missing");
    assert!(selected.rgba != unlabelled.rgba, "camera change missing");
    assert_ne!(unlabelled.rgba, panned.rgba);
    let mut visible = 0;
    let mut matches = 0;
    let background = unlabelled.pixel(0, 0);
    for y in 24..unlabelled.height {
        for x in 0..unlabelled.width - 32 {
            let pixel = unlabelled.pixel(x, y);
            if pixel != background {
                visible += 1;
                let shifted = panned.pixel(x + 32, y - 24);
                matches += usize::from(pixel.iter().zip(shifted).all(|(a, b)| a.abs_diff(*b) <= 2));
            }
        }
    }
    assert!(
        visible > 100 && matches * 100 >= visible * 97,
        "matched {matches} of {visible} panned molecular pixels"
    );
    let has_label = |image: &Image| {
        image.rgba.as_chunks::<4>().0.iter().any(|pixel| {
            // Subpixel glyph coverage can leave the brightest pixels slightly blended.
            pixel[3] >= 192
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

    assert_viewport_crop_with_background(&viewport, &window, &[32, 48, 64, 255]);
}

fn assert_viewport_crop(viewport: &Image, window: &Image) {
    assert_viewport_crop_with_background(viewport, window, &[0, 0, 0, 255]);
}

fn assert_viewport_crop_with_background(viewport: &Image, window: &Image, background: &[u8]) {
    // Locate the viewport edges independently of its egui rectangle and DPI.
    // A molecule can intersect a vertical edge, so find the bottom from below.
    let middle = window.width / 2;
    let top = (0..window.height)
        .find(|&y| window.pixel(middle, y) == background)
        .unwrap();
    let left = (0..middle)
        .rev()
        .find(|&x| window.pixel(x, top) != background)
        .unwrap()
        + 1;
    let right = (middle..window.width)
        .find(|&x| window.pixel(x, top) != background)
        .unwrap();
    let bottom = (top..window.height)
        .rev()
        .find(|&y| window.pixel(right - 1, y) == background)
        .unwrap()
        + 1;
    assert_eq!(
        (viewport.width, viewport.height),
        (right - left, bottom - top)
    );
    let mut max_error = 0;
    for y in 0..viewport.height {
        for x in 0..viewport.width {
            let pixel = viewport.pixel(x, y);
            let displayed = window.pixel(left + x, top + y);
            let a = u16::from(pixel[3]);
            assert_eq!(displayed[3], 255);
            if a == 0 {
                assert_eq!(pixel, &[0; 4]);
            }
            for channel in 0..3 {
                let composed = (u16::from(pixel[channel]) * a
                    + u16::from(background[channel]) * (255 - a)
                    + 127)
                    / 255;
                max_error = max_error.max(u16::from(displayed[channel]).abs_diff(composed));
            }
        }
    }
    assert!(
        max_error <= 2,
        "maximum scene-compositing error: {max_error}"
    );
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
                "HETATM  403  O   HOH W   1      20.000  12.000  18.000  1.00 10.00           O\n",
                "HETATM  404  H1  HOH W   1      20.900  12.000  18.000  1.00 10.00           H\n",
                "CONECT  401  402\n",
                "CONECT  403  404\n",
                "END\n",
            )
        ),
    )
    .unwrap();

    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).arg("--open").arg(file);
    for action in [
        "select not solvent",
        "color cyan",
        "unselect",
        "png default.png",
        "hide water_dots",
        "png dry.png",
        "hide everything",
        "show cartoon, chain A",
        "png cartoon.png",
        "hide cartoon",
        "show ribbon, chain A",
        "png ribbon.png",
        "show putty, chain A",
        "png putty.png",
        "hide putty",
        "hide ribbon",
        "show cartoon, chain A",
        "show sticks, ligand",
        "png mixed.png",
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
    let putty = read("putty.png");
    let mixed = read("mixed.png");
    let default = read("default.png");
    assert_eq!(read("dry.png").rgba, mixed.rgba);
    assert_red_water_dots(&default, &mixed);
    let empty = [0; 4];
    let coverage = |image: &Image| {
        image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] > 0)
            .count()
    };
    assert!(coverage(&cartoon) > coverage(&ribbon));
    assert!(coverage(&ribbon) > 0);
    assert!(coverage(&putty) > coverage(&ribbon));
    assert_ne!(putty.rgba, cartoon.rgba);
    assert_eq!((cartoon.width, cartoon.height), (mixed.width, mixed.height));
    let (mut ligand_pixels, mut cartoon_pixels) = (0, 0);
    for (base, displayed) in cartoon
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(mixed.rgba.as_chunks::<4>().0)
    {
        if *base == empty && *displayed != empty {
            ligand_pixels += 1;
        } else if *base != empty && base == displayed {
            cartoon_pixels += 1;
        }
    }
    assert!(ligand_pixels > 0);
    assert!(cartoon_pixels > ligand_pixels);
    assert_viewport_crop(&mixed, &read("window.png"));
}

fn assert_red_water_dots(default: &Image, dry: &Image) {
    assert!(
        default
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dry.rgba.as_chunks::<4>().0)
            .any(|(wet, dry)| wet != dry && wet[0] > wet[1] && wet[0] > wet[2])
    );
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_exports_scoped_dna_cartoon() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/1bna.pdb");
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).arg("--open").arg(fixture);
    for action in [
        "hide everything",
        "show cartoon, chain A",
        "png chain_a.png",
        "show cartoon, chain B",
        "png duplex.png",
    ] {
        command.args(["--run", action]);
    }
    command.args(["--screenshot", "window.png"]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(!log.contains("selection matches no atoms"), "{log}");
    let chain = Image::read(&dir.path().join("chain_a.png"));
    let duplex = Image::read(&dir.path().join("duplex.png"));
    let nonblack = |image: &Image| {
        image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[3] > 0)
            .count()
    };
    assert!(nonblack(&chain) > 0);
    assert!(nonblack(&duplex) > nonblack(&chain));
    assert_viewport_crop(&duplex, &Image::read(&dir.path().join("window.png")));
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_retries_large_surfaces_before_exporting_the_first_png() {
    let dir = tempfile::tempdir().unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path());
    for action in [
        "hide everything",
        "surface_mode vdw",
        "show surface, all",
        "png default.png",
        "set surface_spacing 0.25",
        "png fine.png",
    ] {
        command.args(["--run", action]);
    }
    command.args(["--screenshot", "window.png"]);

    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(!log.contains("using CPU viewport:"), "{log}");
    let first_save = log.find("wrote default.png").unwrap();
    assert!(log[..first_save].contains("(requested 0.500 Å)"), "{log}");
    let fine_save = log.find("wrote fine.png").unwrap();
    assert!(
        log[first_save..fine_save].contains("(requested 0.250 Å)"),
        "{log}"
    );
    for name in ["default.png", "fine.png"] {
        let image = Image::read(&dir.path().join(name));
        assert!(
            image
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[..3] != [0, 0, 0]),
            "{name} has no visible surface"
        );
    }
    assert_viewport_crop(
        &Image::read(&dir.path().join("fine.png")),
        &Image::read(&dir.path().join("window.png")),
    );
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_spatial_surface_fields_recolor_and_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../axmol-io/tests/fixtures/rcsb/1crn.pdb");
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).arg("--open").arg(fixture);
    for line in [
        "hide everything",
        "show surface",
        "color_property surface hydrophobicity",
        "png kd.png",
        "color_property surface mlp",
        "png mlp.png",
        "save_session mlp.axmol",
        "color_property surface aromatic_face_edge",
        "png aromatic.png",
        "save_session aromatic.axmol",
        "undo",
        "png undo.png",
        "open_session mlp.axmol",
        "png mlp-reopened.png",
        "open_session aromatic.axmol",
        "png aromatic-reopened.png",
        "color_property surface coulombic",
        "png charge.png",
        "color_property surface ionizable_surface",
        "png ionizability.png",
        "color_property surface surface_sasa",
        "png sasa.png",
        "save_session sasa.axmol",
        "open_session sasa.axmol",
        "png sasa-reopened.png",
        "surface_display wireframe",
        "png wireframe-sasa.png",
        "surface_display dots",
        "png dots-sasa.png",
        "color_property surface mlp",
        "png dots-mlp.png",
    ] {
        command.args(["--run", line]);
    }
    command.args(["--screenshot", "window.png"]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(log.contains("using ff14SB template charges"), "{log}");
    let read = |name| Image::read(&dir.path().join(name));
    let kd = read("kd.png");
    let mlp = read("mlp.png");
    let aromatic = read("aromatic.png");
    assert_ne!(kd.rgba, mlp.rgba);
    assert_ne!(mlp.rgba, aromatic.rgba);
    for (first, second) in [(0, 2), (2, 0)] {
        assert!(
            aromatic
                .rgba
                .chunks_exact(4)
                .any(|pixel| { pixel[3] > 0 && pixel[first].saturating_sub(pixel[second]) > 30 })
        );
    }
    for image in [&mlp, &aromatic] {
        assert!(
            kd.rgba
                .iter()
                .skip(3)
                .step_by(4)
                .eq(image.rgba.iter().skip(3).step_by(4))
        );
    }
    assert_eq!(mlp.rgba, read("undo.png").rgba);
    assert_eq!(mlp.rgba, read("mlp-reopened.png").rgba);
    assert_eq!(aromatic.rgba, read("aromatic-reopened.png").rgba);
    for file in ["charge.png", "ionizability.png", "sasa.png"] {
        let image = read(file);
        assert_ne!(kd.rgba, image.rgba);
        assert!(
            kd.rgba
                .iter()
                .skip(3)
                .step_by(4)
                .eq(image.rgba.iter().skip(3).step_by(4))
        );
    }
    assert_eq!(read("sasa.png").rgba, read("sasa-reopened.png").rgba);
    let wireframe = read("wireframe-sasa.png");
    let dots = read("dots-sasa.png");
    let mlp_dots = read("dots-mlp.png");
    assert!(wireframe.rgba.chunks_exact(4).any(|pixel| pixel[3] > 0));
    assert!(dots.rgba.chunks_exact(4).any(|pixel| pixel[3] > 0));
    assert_ne!(dots.rgba, mlp_dots.rgba);
    assert!(
        dots.rgba
            .iter()
            .skip(3)
            .step_by(4)
            .eq(mlp_dots.rgba.iter().skip(3).step_by(4))
    );
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_surface_color_follows_trajectory_coordinates() {
    let dir = tempfile::tempdir().unwrap();
    write_crambin_trajectory(&dir.path().join("frames.pdb"), |residue| {
        if residue >= 23 { 4.0 } else { 0.0 }
    });
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command
        .current_dir(dir.path())
        .args(["--open", "frames.pdb"]);
    for line in [
        "hide everything",
        "show surface",
        "color_property surface mlp",
        "png first.png --width 640 --height 480",
        "frame 2",
        "png second.png --width 640 --height 480",
        "color_property surface mlp",
        "png second-reapplied.png --width 640 --height 480",
        "frame 1",
        "png first-restored.png --width 640 --height 480",
    ] {
        command.args(["--run", line]);
    }
    command.args(["--screenshot", "window.png"]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    let read = |name| Image::read(&dir.path().join(name)).rgba;
    let first = read("first.png");
    let second = read("second.png");
    assert_ne!(first, second);
    assert_eq!(first, read("first-restored.png"));
    assert_eq!(second, read("second-reapplied.png"));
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
            "png sas.png",
            "--run",
            "surface_display dots",
            "--run",
            "surface_mode ses",
            "--run",
            "png ses.png",
            "--run",
            "surface_display wireframe",
            "--run",
            "set surface_opacity 0.6",
            "--run",
            "png ses_wireframe.png",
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
    let coverage = |image: &Image| {
        image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[3] > 0)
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
fn desktop_exports_gaussian_isovalues() {
    let dir = tempfile::tempdir().unwrap();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../axmol-io/tests/fixtures/rcsb/1crn.pdb");
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command.current_dir(dir.path()).arg("--open").arg(fixture);
    for action in [
        "hide everything",
        "surface_mode vdw",
        "show surface, chain A",
        "surface_display dots",
        "surface_mode gaussian",
        "set gaussian_radius_scale 0.65",
        "png broad.png",
        "set gaussian_isovalue 0.65",
        "png narrow.png",
    ] {
        command.args(["--run", action]);
    }
    command.args(["--screenshot", "window.png"]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(log.contains("surface display: solid (GAUSSIAN)"), "{log}");
    assert!(log.contains("set gaussian_radius_scale = 0.65"), "{log}");
    assert!(log.contains("set gaussian_isovalue = 0.65"), "{log}");
    let broad = Image::read(&dir.path().join("broad.png"));
    let narrow = Image::read(&dir.path().join("narrow.png"));
    let coverage = |image: &Image| {
        image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[3] > 0)
            .count()
    };
    assert!(coverage(&narrow) > 0);
    assert!(coverage(&narrow) < coverage(&broad));
    assert_viewport_crop(&narrow, &Image::read(&dir.path().join("window.png")));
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
            "png dots_dense.png",
            "--run",
            "set surface_dot_spacing 2.5",
            "--run",
            "png dots_sparse.png",
            "--run",
            "surface_display wireframe",
            "--run",
            "png wireframe.png",
            "--run",
            "surface_display solid",
            "--run",
            "png solid.png",
            "--run",
            "set surface_opacity 0.5",
            "--run",
            "png transparent.png",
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
    let coverage = |image: &Image| {
        image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[3] > 0)
            .count()
    };
    assert!(coverage(&solid) > coverage(&wireframe));
    assert!(coverage(&wireframe) > 0);
    assert!(coverage(&dots_dense) > coverage(&dots_sparse));
    assert_ne!(wireframe.rgba, dots_dense.rgba);
    assert!(coverage(&transparent) > 0);
    assert!(
        transparent
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| (1..255).contains(&p[3]))
    );
    assert!(
        solid
            .rgba
            .iter()
            .zip(&transparent.rgba)
            .any(|(before, after)| before != after),
        "changing surface opacity must change the viewport pixels"
    );
    assert_viewport_crop(&transparent, &read("window.png"));
}

#[test]
#[ignore = "opens a native desktop window"]
fn desktop_exports_opendx_volume_at_two_levels() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/linear.dx");
    let mut command = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"));
    command
        .current_dir(dir.path())
        .arg("--open")
        .arg(fixture)
        .args([
            "--run",
            "hide everything",
            "--run",
            "volume unit arbitrary units",
            "--run",
            "volume level 5.5",
            "--run",
            "png first.png",
            "--run",
            "volume level 7.5",
            "--run",
            "png second.png",
            "--screenshot",
            "window.png",
        ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    assert!(log.contains("isovalue 7.5 arbitrary units"), "{log}");
    let first = Image::read(&dir.path().join("first.png"));
    let second = Image::read(&dir.path().join("second.png"));
    for image in [&first, &second] {
        assert!(image.rgba.as_chunks::<4>().0.iter().any(|p| p[2] > p[0]));
    }
    assert_ne!(first.rgba, second.rgba);
    assert_viewport_crop(&second, &Image::read(&dir.path().join("window.png")));
}

#[test]
#[ignore = "requires a native desktop window"]
fn orthographic_surface_png_survives_a_session_round_trip() {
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
            "show surface",
            "--run",
            "png perspective.png",
            "--run",
            "projection orthographic",
            "--run",
            "png orthographic.png",
            "--run",
            "save_session projection.axmol",
            "--run",
            "projection perspective",
            "--run",
            "open_session projection.axmol",
            "--run",
            "png restored.png",
            "--screenshot",
            "window.png",
        ]);
    let output = run_desktop(command, dir.path());
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("molecular viewport: wgpu"), "{log}");
    let perspective = Image::read(&dir.path().join("perspective.png"));
    let orthographic = Image::read(&dir.path().join("orthographic.png"));
    let restored = Image::read(&dir.path().join("restored.png"));
    assert!(
        perspective.rgba != orthographic.rgba,
        "projection did not change pixels"
    );
    assert_eq!(
        (orthographic.width, orthographic.height),
        (restored.width, restored.height)
    );
    // GPU mesh emission can order triangles of equal depth differently.
    let changed_pixels = orthographic
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(restored.rgba.as_chunks::<4>().0)
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        changed_pixels <= 16,
        "session changed {changed_pixels} pixels in the orthographic viewport\n{log}"
    );
    assert_viewport_crop(&restored, &Image::read(&dir.path().join("window.png")));
}
