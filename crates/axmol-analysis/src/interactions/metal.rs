use super::{
    AtomicBool, BTreeMap, Interaction, InteractionError, Kind, Site, Status, angle_degrees, check,
    contact, pairs,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoordinationGeometry {
    Tetrahedral,
    SquarePlanar,
    TrigonalBipyramidal,
    SquarePyramidal,
    Octahedral,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SiteFit {
    pub coordination_number: usize,
    /// Absent when the metal or coordination number has no preset, or a leg is degenerate.
    pub geometry: Option<CoordinationGeometry>,
    pub angle_rms_degrees: Option<f64>,
}

fn limit(z: u8) -> f64 {
    match z {
        12 => 2.6,
        27..=30 => 2.7,
        25 | 26 => 2.8,
        _ => 3.,
    }
}

fn presets(z: u8, n: usize) -> &'static [CoordinationGeometry] {
    use CoordinationGeometry::{
        Octahedral, SquarePlanar, SquarePyramidal, Tetrahedral, TrigonalBipyramidal,
    };
    match (z, n) {
        (26 | 27 | 30, 4) => &[Tetrahedral],
        (28, 4) => &[SquarePlanar, Tetrahedral],
        (29, 4) => &[SquarePlanar],
        (30, 5) => &[TrigonalBipyramidal, SquarePyramidal],
        (29, 5) => &[SquarePyramidal],
        (12 | 25..=30, 6) => &[Octahedral],
        _ => &[],
    }
}

// Opposite vertices are consecutive pairs except in the trigonal bipyramid.
fn ideal(shape: CoordinationGeometry, i: usize, j: usize) -> f64 {
    match shape {
        CoordinationGeometry::Tetrahedral => (-1.0_f64 / 3.).acos().to_degrees(),
        CoordinationGeometry::TrigonalBipyramidal if j < 3 => 120.,
        CoordinationGeometry::TrigonalBipyramidal if i >= 3 => 180.,
        CoordinationGeometry::TrigonalBipyramidal => 90.,
        _ if i / 2 == j / 2 => 180.,
        _ => 90.,
    }
}

// At most 6! assignments. Prune partial sums already worse than the best fit.
fn fit(
    matrix: &[[f64; 6]; 6],
    shape: CoordinationGeometry,
    order: &mut [usize],
    depth: usize,
    sum: f64,
    best: &mut f64,
) {
    if depth == order.len() {
        *best = sum;
        return;
    }
    for k in depth..order.len() {
        order.swap(depth, k);
        let error = sum
            + (0..depth)
                .map(|i| (matrix[order[i]][order[depth]] - ideal(shape, i, depth)).powi(2))
                .sum::<f64>();
        if error < *best {
            fit(matrix, shape, order, depth + 1, error, best);
        }
        order.swap(depth, k);
    }
}

fn assess(s: &[Site<'_>], metal: usize, legs: &[(usize, f64)]) -> (SiteFit, Status) {
    let n = legs.len();
    let mut result = SiteFit {
        coordination_number: n,
        geometry: None,
        angle_rms_degrees: None,
    };
    if legs.iter().any(|&(_, d)| d <= 0.) {
        return (result, Status::Rejected);
    }
    let shapes = presets(s[metal].z, n);
    if shapes.is_empty() {
        return (result, Status::Uncertain);
    }
    let mut matrix = [[0.; 6]; 6];
    let mut count = 0.;
    for (i, &(a, _)) in legs.iter().enumerate() {
        for (j, &(b, _)) in legs[..i].iter().enumerate() {
            let Ok(angle) = angle_degrees([s[a].p, s[metal].p, s[b].p]) else {
                return (result, Status::Uncertain);
            };
            matrix[i][j] = angle;
            matrix[j][i] = angle;
            count += 1.;
        }
    }
    let mut best = f64::INFINITY;
    for &shape in shapes {
        let previous = best;
        fit(
            &matrix,
            shape,
            &mut [0, 1, 2, 3, 4, 5][..n],
            0,
            0.,
            &mut best,
        );
        if best < previous {
            result.geometry = Some(shape);
        }
    }
    let rms = (best / count).sqrt();
    result.angle_rms_degrees = Some(rms);
    let uncertain = legs.iter().any(|&(i, _)| {
        let a = &s[i];
        a.formal.is_none() && matches!((a.comp, a.name), ("HIS", "NE2" | "ND1") | ("CYS", "SG"))
    });
    let status = if rms > 20. {
        Status::Rejected
    } else if uncertain {
        Status::Uncertain
    } else {
        Status::Accepted
    };
    (result, status)
}

pub(super) fn detect(
    s: &[Site<'_>],
    out: &mut Vec<Interaction>,
    flag: &AtomicBool,
) -> Result<(), InteractionError> {
    if !s.iter().any(Site::metal) {
        return Ok(());
    }
    let mut sites = BTreeMap::new();
    pairs(s.iter().map(|a| a.p), 3., flag, |i, j, d| {
        let (m, a) = if s[i].metal() { (i, j) } else { (j, i) };
        if s[m].metal() && d <= limit(s[m].z) && s[a].acceptor(s) {
            sites.entry(m).or_insert_with(Vec::new).push((a, d));
        }
    })?;
    for (m, mut legs) in sites {
        check(flag)?;
        legs.sort_unstable_by_key(|&(a, _)| a);
        let (fit, status) = assess(s, m, &legs);
        let mut site = Interaction {
            status,
            site_fit: Some(fit),
            ..contact(Kind::MetalSite, &s[m], &s[legs[0].0], 0.)
        };
        site.participants[1].clear();
        for (a, d) in legs {
            site.distance_angstrom = site.distance_angstrom.max(d);
            site.participants[1].push(s[a].key);
            out.push(Interaction {
                status,
                site_fit: Some(fit),
                ..contact(Kind::MetalCoordination, &s[m], &s[a], d)
            });
        }
        out.push(site);
    }
    Ok(())
}
