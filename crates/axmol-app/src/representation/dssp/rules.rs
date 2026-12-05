//! Kabsch–Sander hydrogen-bond and geometry rules for backbone coordinates in Å.
//! Rule order and defaults were checked against PDB-REDO DSSP v4.6.1.
//! See DSSP-LICENSE for the upstream attribution and license.

use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering},
};

use axmol_core::PositionAngstrom as Point;

use super::Code;

const CA_CUTOFF: f64 = 9.0;
const TURN_LENGTHS: [usize; 3] = [3, 4, 5];
const TURN_DIGITS: [u8; 3] = *b"345";

pub(super) struct Backbone {
    pub n: Point,
    pub ca: Point,
    pub c: Point,
    pub o: Point,
    pub segment: usize,
    pub proline: bool,
}

pub(super) struct Classification {
    pub codes: Vec<Code>,
    #[cfg(test)]
    pub turns: Vec<[u8; 3]>,
    #[cfg(test)]
    pub partners: Vec<[Option<(usize, Direction)>; 2]>,
}

pub(super) fn check_cancelled(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::Relaxed) {
        Err("DSSP cancelled".into())
    } else {
        Ok(())
    }
}

pub(super) fn classify(
    residues: &[Backbone],
    cancelled: &AtomicBool,
) -> Result<Classification, String> {
    let nearby = Nearby::new(residues, cancelled)?;
    let hydrogens: Vec<_> = residues
        .iter()
        .enumerate()
        .map(|(i, residue)| {
            let previous = i.checked_sub(1)?;
            if residue.proline || !same_segment(residues, previous, i) {
                return None;
            }
            let direction = unit(sub(residues[previous].c, residues[previous].o))?;
            Some(std::array::from_fn(|axis| {
                residue.n[axis] + direction[axis]
            }))
        })
        .collect();

    let mut bonds = vec![Donor::default(); residues.len()];
    nearby.visit(cancelled, |i, j| {
        if let Some(h) = hydrogens[i] {
            bonds[i].offer(j, energy(residues[i].n, h, &residues[j]));
        }
        // Exclude donation to the immediately preceding peptide carbonyl.
        if (j != i + 1 || !same_segment(residues, i, j))
            && let Some(h) = hydrogens[j]
        {
            bonds[j].offer(i, energy(residues[j].n, h, &residues[i]));
        }
    })?;

    let ladders = beta_ladders(residues, &nearby, &bonds, cancelled)?;
    let mut codes = vec![Code(b' '); residues.len()];
    #[cfg(test)]
    let mut partners = vec![[None; 2]; residues.len()];
    for ladder in ladders {
        check_cancelled(cancelled)?;
        let ((left_start, left_end), (right_start, right_end)) = ladder.ranges();
        let code = if ladder.pairs.len() == 1 {
            Code(b'B')
        } else {
            Code(b'E')
        };
        for range in [left_start..=left_end, right_start..=right_end] {
            for i in range {
                if codes[i] != Code(b'E') {
                    codes[i] = code;
                }
            }
        }
        #[cfg(test)]
        {
            let left_slot =
                usize::from(ladder.pairs.iter().any(|&(i, _)| partners[i][0].is_some()));
            let right_slot =
                usize::from(ladder.pairs.iter().any(|&(_, j)| partners[j][0].is_some()));
            for &(i, j) in &ladder.pairs {
                partners[i][left_slot] = Some((j, ladder.direction));
                partners[j][right_slot] = Some((i, ladder.direction));
            }
        }
    }

    let turns = turn_markers(residues, &bonds, cancelled)?;
    assign_helices(&turns, &mut codes, cancelled)?;
    assign_bends_and_ppii(residues, &turns, &mut codes, cancelled)?;
    Ok(Classification {
        codes,
        #[cfg(test)]
        turns,
        #[cfg(test)]
        partners,
    })
}

fn same_segment(residues: &[Backbone], start: usize, end: usize) -> bool {
    residues[start].segment == residues[end].segment
}

// Visit qualifying pairs in residue order. Scratch space is reused per residue,
// so a structure with many overlapping coordinates cannot allocate a pair matrix.
struct Nearby<'a> {
    residues: &'a [Backbone],
    cells: Vec<[i64; 3]>,
    buckets: HashMap<[i64; 3], Vec<usize>>,
}

impl<'a> Nearby<'a> {
    fn new(residues: &'a [Backbone], cancelled: &AtomicBool) -> Result<Self, String> {
        let mut cells = Vec::with_capacity(residues.len());
        let mut buckets = HashMap::<_, Vec<_>>::new();
        for (i, residue) in residues.iter().enumerate() {
            check_cancelled(cancelled)?;
            let cell = residue.ca.map(cell_index);
            cells.push(cell);
            buckets.entry(cell).or_default().push(i);
        }
        Ok(Self {
            residues,
            cells,
            buckets,
        })
    }

    fn visit(
        &self,
        cancelled: &AtomicBool,
        mut visit_pair: impl FnMut(usize, usize),
    ) -> Result<(), String> {
        let mut candidates = Vec::new();
        for (i, &[x, y, z]) in self.cells.iter().enumerate() {
            check_cancelled(cancelled)?;
            candidates.clear();
            for x in x.saturating_sub(1)..=x.saturating_add(1) {
                for y in y.saturating_sub(1)..=y.saturating_add(1) {
                    for z in z.saturating_sub(1)..=z.saturating_add(1) {
                        if let Some(bucket) = self.buckets.get(&[x, y, z]) {
                            let start = bucket.partition_point(|&j| j <= i);
                            candidates.extend_from_slice(&bucket[start..]);
                        }
                    }
                }
            }
            candidates.sort_unstable();
            for chunk in candidates.chunks(1024) {
                check_cancelled(cancelled)?;
                for &j in chunk {
                    if distance_squared(self.residues[i].ca, self.residues[j].ca)
                        <= CA_CUTOFF.powi(2)
                    {
                        visit_pair(i, j);
                    }
                }
            }
        }
        Ok(())
    }
}

#[allow(clippy::cast_possible_truncation)]
fn cell_index(coordinate: f64) -> i64 {
    // Floor to the bucket origin and saturate at the integer bounds.
    (coordinate / CA_CUTOFF).floor() as i64
}

#[derive(Clone, Copy, Default)]
struct Donor([Option<(usize, f64)>; 2]);

impl Donor {
    fn offer(&mut self, acceptor: usize, energy: f64) {
        if energy >= -0.5 || !energy.is_finite() {
            return;
        }
        if self.0[0].is_none_or(|(_, best)| energy < best) {
            self.0[1] = self.0[0];
            self.0[0] = Some((acceptor, energy));
        } else if self.0[1].is_none_or(|(_, best)| energy < best) {
            self.0[1] = Some((acceptor, energy));
        }
    }

    fn has(self, acceptor: usize) -> bool {
        self.0.iter().flatten().any(|&(index, _)| index == acceptor)
    }
}

fn energy(n: Point, h: Point, acceptor: &Backbone) -> f64 {
    let [ho, hc, nc, no] = [
        (h, acceptor.o),
        (h, acceptor.c),
        (n, acceptor.c),
        (n, acceptor.o),
    ]
    .map(|(a, b)| distance_squared(a, b).sqrt());
    if [ho, hc, nc, no].into_iter().any(|d| d < 0.5) {
        return -9.9;
    }
    let kcal_per_mol = -27.888 * (ho.recip() - hc.recip() + nc.recip() - no.recip());
    ((kcal_per_mol * 1000.0).round() / 1000.0).max(-9.9)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Direction {
    Parallel,
    Antiparallel,
}

fn bridge(residues: &[Backbone], bonds: &[Donor], left: usize, right: usize) -> Option<Direction> {
    let before_left = left.checked_sub(1)?;
    let after_left = left + 1;
    let (before_right, after_right) = (right - 1, right + 1);
    if after_right >= residues.len()
        || !same_segment(residues, before_left, after_left)
        || !same_segment(residues, before_right, after_right)
    {
        return None;
    }
    let has = |donor: usize, acceptor| bonds[donor].has(acceptor);
    if (has(after_left, right) && has(right, before_left))
        || (has(after_right, left) && has(left, before_right))
    {
        Some(Direction::Parallel)
    } else if (has(after_left, before_right) && has(after_right, before_left))
        || (has(left, right) && has(right, left))
    {
        Some(Direction::Antiparallel)
    } else {
        None
    }
}

struct Ladder {
    direction: Direction,
    pairs: Vec<(usize, usize)>,
}

impl Ladder {
    fn ranges(&self) -> ((usize, usize), (usize, usize)) {
        let (first_i, first_j) = self.pairs[0];
        let (last_i, last_j) = self.pairs[self.pairs.len() - 1];
        (
            (first_i, last_i),
            (first_j.min(last_j), first_j.max(last_j)),
        )
    }

    fn can_merge(&self, next: &Self, residues: &[Backbone]) -> bool {
        let (i, j) = self.pairs[self.pairs.len() - 1];
        let (next_i, next_j) = next.pairs[0];
        if next_i <= i
            || self.direction != next.direction
            || !same_segment(residues, i, next_i)
            || !same_segment(residues, j, next_j)
        {
            return false;
        }
        let gap_j = match self.direction {
            Direction::Parallel => next_j.checked_sub(j),
            Direction::Antiparallel => j.checked_sub(next_j),
        };
        gap_j.is_some_and(|gap_j| gap_j < 3 || (next_i - i < 3 && gap_j < 6))
    }
}

fn beta_ladders(
    residues: &[Backbone],
    nearby: &Nearby<'_>,
    bonds: &[Donor],
    cancelled: &AtomicBool,
) -> Result<Vec<Ladder>, String> {
    let mut ladders = Vec::<Option<Ladder>>::new();
    let mut ends = HashMap::<_, usize>::new();
    nearby.visit(cancelled, |i, j| {
        let Some(direction) = bridge(residues, bonds, i, j) else {
            return;
        };
        let previous_j = match direction {
            Direction::Parallel => j - 1,
            Direction::Antiparallel => j + 1,
        };
        let index = if let Some(index) = ends.remove(&(direction, i - 1, previous_j)) {
            ladders[index].as_mut().unwrap().pairs.push((i, j));
            index
        } else {
            let index = ladders.len();
            ladders.push(Some(Ladder {
                direction,
                pairs: vec![(i, j)],
            }));
            index
        };
        ends.insert((direction, i, j), index);
    })?;
    // Ladders start in increasing i order. A beta bulge can connect their ends
    // across a gap of up to five positions on one strand and two on the other.
    for i in 0..ladders.len() {
        check_cancelled(cancelled)?;
        let (first, following) = ladders.split_at_mut(i + 1);
        let Some(ladder) = first[i].as_mut() else {
            continue;
        };
        for entry in following {
            check_cancelled(cancelled)?;
            let Some(next) = entry.as_mut() else { continue };
            if next.pairs[0]
                .0
                .saturating_sub(ladder.pairs[ladder.pairs.len() - 1].0)
                >= 6
            {
                break;
            }
            if ladder.can_merge(next, residues) {
                ladder.pairs.append(&mut next.pairs);
                *entry = None;
            }
        }
    }
    Ok(ladders.into_iter().flatten().collect())
}

fn turn_markers(
    residues: &[Backbone],
    bonds: &[Donor],
    cancelled: &AtomicBool,
) -> Result<Vec<[u8; 3]>, String> {
    let mut markers = vec![[b'.'; 3]; residues.len()];
    for (column, length) in TURN_LENGTHS.into_iter().enumerate() {
        for i in 0..residues.len().saturating_sub(length) {
            check_cancelled(cancelled)?;
            let end = i + length;
            if same_segment(residues, i, end) && bonds[end].has(i) {
                markers[end][column] = b'<';
                for row in &mut markers[i + 1..end] {
                    if row[column] == b'.' {
                        row[column] = TURN_DIGITS[column];
                    }
                }
                markers[i][column] = if markers[i][column] == b'<' {
                    b'X'
                } else {
                    b'>'
                };
            }
        }
    }
    Ok(markers)
}

fn turn_start(marker: u8) -> bool {
    matches!(marker, b'>' | b'X')
}

fn assign_helices(
    turns: &[[u8; 3]],
    codes: &mut [Code],
    cancelled: &AtomicBool,
) -> Result<(), String> {
    for (column, code) in [(1, b'H'), (0, b'G'), (2, b'I')] {
        let length = TURN_LENGTHS[column];
        for i in 1..codes.len().saturating_sub(length) {
            check_cancelled(cancelled)?;
            if !turn_start(turns[i - 1][column]) || !turn_start(turns[i][column]) {
                continue;
            }
            let stretch = &mut codes[i..i + length];
            if code == b'H'
                || stretch.iter().all(|old| {
                    matches!(old.0, b' ') || old.0 == code || (code == b'I' && old.0 == b'H')
                })
            {
                stretch.fill(Code(code));
            }
        }
    }
    Ok(())
}

fn assign_bends_and_ppii(
    residues: &[Backbone],
    turns: &[[u8; 3]],
    codes: &mut [Code],
    cancelled: &AtomicBool,
) -> Result<(), String> {
    for (i, code) in codes.iter_mut().enumerate() {
        check_cancelled(cancelled)?;
        if *code != Code(b' ') {
            continue;
        }
        let inside_turn = TURN_LENGTHS
            .into_iter()
            .enumerate()
            .any(|(column, length)| {
                turns[i.saturating_sub(length - 1)..i]
                    .iter()
                    .any(|row| turn_start(row[column]))
            });
        if inside_turn {
            *code = Code(b'T');
        } else if i >= 2 && i + 2 < residues.len() && same_segment(residues, i - 2, i + 2) {
            let before = unit(sub(residues[i].ca, residues[i - 2].ca));
            let after = unit(sub(residues[i + 2].ca, residues[i].ca));
            if before
                .zip(after)
                .is_some_and(|(a, b)| dot(a, b) < 70_f64.to_radians().cos())
            {
                *code = Code(b'S');
            }
        }
    }
    let mut stretch = 0;
    for i in 1..residues.len().saturating_sub(1) {
        check_cancelled(cancelled)?;
        let residue = &residues[i];
        let matches_ppii = same_segment(residues, i - 1, i + 1)
            && (-104.0..=-46.0).contains(&torsion(
                residues[i - 1].c,
                residue.n,
                residue.ca,
                residue.c,
            ))
            && (116.0..=174.0).contains(&torsion(
                residue.n,
                residue.ca,
                residue.c,
                residues[i + 1].n,
            ));
        stretch = if matches_ppii { stretch + 1 } else { 0 };
        if stretch >= 3 {
            for code in &mut codes[i - 2..=i] {
                if *code == Code(b' ') {
                    *code = Code(b'P');
                }
            }
        }
    }
    Ok(())
}

fn torsion(a: Point, b: Point, c: Point, d: Point) -> f64 {
    let Some(axis) = unit(sub(c, b)) else {
        return f64::NAN;
    };
    let left = cross(axis, sub(a, b));
    let right = cross(axis, sub(d, c));
    if dot(left, left) == 0.0 || dot(right, right) == 0.0 {
        return f64::NAN;
    }
    dot(axis, cross(left, right))
        .atan2(dot(left, right))
        .to_degrees()
}

pub(super) fn distance_squared(a: Point, b: Point) -> f64 {
    let delta = sub(a, b);
    dot(delta, delta)
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|axis| a[axis] - b[axis])
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(v: Point) -> Option<Point> {
    let length = dot(v, v).sqrt();
    (length > 0.0 && length.is_finite()).then(|| v.map(|x| x / length))
}
