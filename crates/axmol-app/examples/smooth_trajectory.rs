//! Reproducible streaming smooth probe; run a Release build under `/usr/bin/time -l`.
//! Usage: `smooth_trajectory topology.gro trajectory.xtc [output.cif]`

use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

use axmol_app::smooth::{SmoothOptions, smooth_structure_streaming};
use axmol_io::{TrajectoryFormat, import_file};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    if !(2..=3).contains(&arguments.len()) {
        return Err("usage: smooth_trajectory topology.gro trajectory.xtc [output.cif]".into());
    }
    let mut result = import_file(std::path::Path::new(&arguments[0]))?;
    result.attach_indexed_trajectory(
        0,
        std::path::Path::new(&arguments[1]),
        TrajectoryFormat::Xtc,
    )?;
    let original = &result.structures()[0];
    #[cfg(feature = "desktop")]
    let sha_before = original
        .xtc_source()
        .ok_or("missing XTC")?
        .indexed_sha256(std::path::Path::new(&arguments[1]))?;
    let atoms = original
        .topology()
        .atoms()
        .iter()
        .filter_map(|a| original.topology().atom_index(a.key()))
        .collect::<Vec<_>>();
    eprintln!("atoms={} frames={}", atoms.len(), original.frame_count());
    let started = Instant::now();
    let reported = AtomicUsize::new(0);
    let edited = smooth_structure_streaming(
        original,
        &atoms,
        SmoothOptions::default(),
        &|| false,
        &|done, total| {
            if done / 100 > reported.load(Ordering::Relaxed) {
                reported.store(done / 100, Ordering::Relaxed);
                eprintln!("{done}/{total} {:.3}s", started.elapsed().as_secs_f64());
            }
        },
    )?
    .ok_or("no smoothed coordinates")?;
    eprintln!(
        "smooth_seconds={:.3} disk_bytes={}",
        started.elapsed().as_secs_f64(),
        edited
            .coordinate_store()
            .ok_or("missing store")?
            .disk_bytes()
    );
    let mut changed = 0;
    for state in [
        0,
        1,
        original.frame_count() / 2,
        original.frame_count() - 2,
        original.frame_count() - 1,
    ] {
        let old = original.load_frame(state)?;
        let new = edited.load_frame(state)?;
        assert_eq!(old.unit_cell(), new.unit_cell());
        assert_eq!(old.time_ps(), new.time_ps());
        assert_eq!(old.present(), new.present());
        changed += old
            .present_positions()
            .filter(|(a, p)| new.position(*a) != Some(*p))
            .count();
    }
    assert!(changed > 0);
    eprintln!("sampled_changed_positions={changed}");
    if let Some(path) = arguments.get(2) {
        axmol_io::export_structure_file(
            &edited,
            edited.frame_count() / 2,
            None,
            std::path::Path::new(path),
        )?;
    }
    #[cfg(feature = "desktop")]
    assert_eq!(
        sha_before,
        original
            .xtc_source()
            .ok_or("missing XTC")?
            .indexed_sha256(std::path::Path::new(&arguments[1]))?
    );
    Ok(())
}
