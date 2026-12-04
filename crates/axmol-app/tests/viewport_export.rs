#![cfg(feature = "desktop")]

use std::{fs::File, path::Path, process::Command};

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

fn check_viewport(viewport_args: &[&str], gpu: bool) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/classify_fixture.pdb");
    let output = Command::new(env!("CARGO_BIN_EXE_axmol-desktop-app"))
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
        ])
        .output()
        .unwrap();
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
        image
            .rgba
            .as_chunks::<4>()
            .0
            .contains(&[240, 230, 120, 255])
    };
    assert!(!has_label(&unlabelled));
    assert!(
        has_label(&viewport),
        "measurement text missing from viewport"
    );

    // This fixture leaves the viewport borders black. Locate them in the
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
