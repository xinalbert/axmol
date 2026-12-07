//! Bounded frame cache and immutable disk passes. Memory is independent of frame count.

use std::{collections::VecDeque, sync::Arc};

use axmol_io::{CoordinateStoreWriter, ImportedStructure};

use super::{AtomIndex, CoordinateFrame, PositionAngstrom, SmoothOptions, pbc};

const CACHE_BYTES: usize = 128 * 1024 * 1024;

struct Frames<'a> {
    source: &'a ImportedStructure,
    cached: VecDeque<(usize, Arc<CoordinateFrame>)>,
    capacity: usize,
}

impl<'a> Frames<'a> {
    fn new(source: &'a ImportedStructure) -> Self {
        let bytes = source
            .topology()
            .atom_count()
            .saturating_mul(48)
            .saturating_add(std::mem::size_of::<CoordinateFrame>())
            .max(1);
        Self {
            source,
            cached: VecDeque::new(),
            capacity: (CACHE_BYTES / bytes).max(1),
        }
    }

    fn get(&mut self, index: usize) -> Result<Arc<CoordinateFrame>, String> {
        if let Some((_, frame)) = self.cached.iter().find(|(i, _)| *i == index) {
            return Ok(Arc::clone(frame));
        }
        let frame = self.source.load_frame(index).map_err(|e| e.to_string())?;
        while self.cached.len() >= self.capacity {
            self.cached.pop_front();
        }
        self.cached.push_back((index, Arc::clone(&frame)));
        Ok(frame)
    }
}

/// Smooths without materializing all frames. Progress counts completed frame writes.
/// Cancellation and I/O failure discard private scratch files before any installation.
///
/// # Errors
/// Rejects invalid parameters or atoms, unsupported records, cancellation and storage errors.
pub fn smooth_structure_streaming(
    structure: &ImportedStructure,
    atoms: &[AtomIndex],
    options: SmoothOptions,
    cancelled: &impl Fn() -> bool,
    progress: &impl Fn(usize, usize),
) -> Result<Option<ImportedStructure>, String> {
    let range = options.frame_range(structure.frame_count(), atoms.len())?;
    if options.passes == 0 || atoms.is_empty() || range.len() < options.window {
        return Ok(None);
    }
    if structure.provenance().format() == axmol_io::ImportFormat::Pdbqt {
        return Err("coordinate smoothing is unavailable for PDBQT torsion trees".into());
    }
    if atoms
        .iter()
        .any(|a| a.get() >= structure.topology().atom_count())
    {
        return Err("smooth selection contains an atom outside the topology".into());
    }
    let frames = structure.frame_count();
    let total =
        frames.saturating_mul(
            options
                .passes
                .saturating_add(if options.pbc { 2 } else { 0 }),
        );
    let mut completed = 0;
    let mut write_pass = |input: &ImportedStructure,
                          transform: &mut dyn FnMut(
        usize,
        &CoordinateFrame,
    ) -> Result<CoordinateFrame, String>| {
        let mut writer = CoordinateStoreWriter::new(input.shared_topology(), frames)
            .map_err(|e| e.to_string())?;
        for i in 0..frames {
            check_cancel(cancelled)?;
            let frame = input.load_frame(i).map_err(|e| e.to_string())?;
            writer
                .push(&transform(i, &frame)?)
                .map_err(|e| format!("smooth scratch frame {}: {e}", i + 1))?;
            completed += 1;
            progress(completed, total);
        }
        let store = writer.finish().map_err(|e| e.to_string())?;
        input
            .with_coordinate_store(store)
            .map_err(|e| e.to_string())
    };
    let first = structure.load_frame(0).map_err(|e| e.to_string())?;
    let groups = options.pbc.then(|| pbc::molecule_groups(structure, &first));
    let mut current = if let Some(groups) = &groups {
        let mut previous = None;
        write_pass(structure, &mut |_, frame| {
            pbc::unwrap_frame(frame, groups, &mut previous)
        })?
    } else {
        structure.clone()
    };
    for _ in 0..options.passes {
        let mut cache = Frames::new(&current);
        let half = options.window / 2;
        let skip = match options.ends {
            0 => 1,
            2 => half,
            _ => 0,
        };
        let next = write_pass(&current, &mut |i, frame| {
            if i < range.start + skip || i >= range.end.saturating_sub(skip) {
                return Ok(frame.clone());
            }
            average_frame(
                &mut cache,
                frame,
                atoms,
                i - range.start,
                range.clone(),
                options,
                cancelled,
            )
        })?;
        current = next;
    }
    if let Some(groups) = &groups {
        let mut reference = None;
        for i in 0..frames {
            check_cancel(cancelled)?;
            let frame = current.load_frame(i).map_err(|e| e.to_string())?;
            if frame.unit_cell().is_some() {
                reference = pbc::frame_center(&frame);
                if reference.is_some() {
                    break;
                }
            }
        }
        if let Some(reference) = reference {
            current = write_pass(&current, &mut |_, frame| {
                pbc::wrap_frame(frame, groups, reference)
            })?;
        }
    }
    check_cancel(cancelled)?;
    progress(total, total);
    Ok(Some(current))
}

fn average_frame(
    cache: &mut Frames<'_>,
    center_frame: &CoordinateFrame,
    atoms: &[AtomIndex],
    center: usize,
    range: std::ops::Range<usize>,
    options: SmoothOptions,
    cancelled: &impl Fn() -> bool,
) -> Result<CoordinateFrame, String> {
    let half = options.window / 2;
    let span = half * 2 + 1;
    let mut sum = vec![[0.; 3]; atoms.len()];
    let mut count = vec![0_u32; atoms.len()];
    let mut previous: Vec<Option<PositionAngstrom>> = vec![None; atoms.len()];
    let mut stopped = vec![false; atoms.len()];
    for sample in 0..span {
        check_cancel(cancelled)?;
        let state = if sample < half {
            center.checked_sub(half - sample).unwrap_or_else(|| {
                if options.ends == 3 {
                    range.len() - (half - sample - center)
                } else {
                    0
                }
            })
        } else {
            let state = center.saturating_add(sample - half);
            if options.ends == 3 {
                state % range.len()
            } else {
                state.min(range.len() - 1)
            }
        };
        let frame = cache.get(range.start + state)?;
        for (slot, &atom) in atoms.iter().enumerate() {
            if stopped[slot] || center_frame.position(atom).is_none() {
                continue;
            }
            let Some(position) = frame.position(atom) else {
                continue;
            };
            if options.cutoff > 0.
                && let Some(prev) = previous[slot]
            {
                let distance_sq = (0..3)
                    .map(|axis| (position[axis] - prev[axis]).powi(2))
                    .sum::<f64>();
                if distance_sq > options.cutoff * options.cutoff {
                    if sample <= half {
                        sum[slot] = position.map(|v| v * f64::from(count[slot]));
                    } else {
                        let remaining = u32::try_from(span - sample).map_err(|e| e.to_string())?;
                        for (axis, value) in prev.iter().enumerate() {
                            sum[slot][axis] += value * f64::from(remaining);
                        }
                        count[slot] += remaining;
                        stopped[slot] = true;
                        continue;
                    }
                }
            }
            for (axis, value) in position.iter().enumerate() {
                sum[slot][axis] += value;
            }
            count[slot] += 1;
            previous[slot] = Some(position);
        }
    }
    let updates = atoms
        .iter()
        .enumerate()
        .filter(|(slot, _)| count[*slot] > 0)
        .map(|(slot, &atom)| (atom, sum[slot].map(|v| v / f64::from(count[slot]))))
        .collect::<Vec<_>>();
    center_frame
        .with_updated_positions(&updates)
        .map_err(|e| e.to_string())
}

fn check_cancel(cancelled: &impl Fn() -> bool) -> Result<(), String> {
    if cancelled() {
        Err("smooth cancelled".into())
    } else {
        Ok(())
    }
}
