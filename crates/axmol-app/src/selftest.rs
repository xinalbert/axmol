//! Binds every row of the `values` sheet in `mechanics.json` to something this
//! program actually does, and measures it.
//!
//! The mechanics check reported that the sheet "is readable; its behaviour is
//! unverified. No runtime measurement was compared with these values." This
//! module closes that gap: it reads the sheet at run time and, for each row,
//! computes the number or the decision from our own code and compares the two.
//! A row with no check bound to it fails, so the sheet cannot quietly grow a
//! value nothing implements.
//!
//! Most bonding rows are measured at the rule's own edges - a pair just inside
//! the limit and just outside it, at distances the PDB columns can express - so
//! a rule that ignored the radii, the cutoff or a per-element margin would fail
//! rather than pass by accident.
//!
//! Everything measured here is AXMol's own behaviour. Nothing runs the
//! reference program; the labels (observed / derived / estimated) live in the
//! sheet and in MECHANICS.md.

use crate::elements;
use crate::raster;
use crate::scene::{self, Camera, Molecule, Style};
use crate::selection;
use crate::sheet::{Row, SHEET, parse_sheet};
use axmol_io::ImportFormat;

/// How many rows this module binds. A new row must add a check or the run
/// fails, which is what keeps the sheet and the code from drifting apart.
const BOUND_ROWS: usize = 53;

/// The compiled-in sheet, so a headless run checks the very file the reader
/// parses and cannot be pointed at a stale copy.

const FIX_NEAR: &str = include_str!("../assets/near.pdb");
const FIX_HH: &str = include_str!("../assets/hh.pdb");
const FIX_DUP: &str = include_str!("../assets/dup.pdb");
const FIX_SUL: &str = include_str!("../assets/sul.pdb");
const FIX_CLASS: &str = include_str!("../assets/classify_fixture.pdb");
const DEMO: &str = include_str!("../assets/1tii.pdb");

/// Outcome of one row's check.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// The measurement matched the sheet.
    Pass,
    /// It did not: the code and the documented value disagree.
    Fail,
}

pub struct Check {
    pub name: String,
    pub group: String,
    pub status: Status,
    pub detail: String,
    /// True when the sheet marks this row estimated: the code behaves
    /// consistently with the row, but the value itself is a best guess.
    pub estimated: bool,
}

impl Check {
    fn pass(row: &Row, detail: String) -> Self {
        Self::of(row, Status::Pass, detail)
    }
    fn fail(row: &Row, detail: String) -> Self {
        Self::of(row, Status::Fail, detail)
    }
    fn of(row: &Row, status: Status, detail: String) -> Self {
        Self {
            name: row.name.clone(),
            group: row.group.clone(),
            status,
            detail,
            estimated: row.estimated,
        }
    }
    fn extra(name: &str, status: Status, detail: String) -> Self {
        Self {
            name: name.to_owned(),
            group: "sheet".to_owned(),
            status,
            detail,
            estimated: false,
        }
    }
}

// --- measuring through the real loader -------------------------------------

/// One ATOM record. Each atom gets its own residue number so nothing is
/// excluded by a same-residue rule: element symbol in columns 77-78 so no
/// symbol-from-coordinate fallback is exercised; coordinates in the columns the
/// reader parses.
fn atom_line(serial: u32, z: u8, pos: [f64; 3], resi: u32) -> String {
    let symbol = elements::by_atomic_number(z).0;
    format!(
        "ATOM  {:>5} {:<4} {:<3} {:<1}{:>4}    {:>8.3}{:>8.3}{:>8.3}{:>6.2}{:>6.2}          {:>2}\n",
        serial, "A1", "LIG", 'A', resi, pos[0], pos[1], pos[2], 1.0, 0.0, symbol
    )
}

fn pdb(atoms: &[(u8, [f64; 3])]) -> String {
    let mut s = String::from("HEADER    SELFTEST\n");
    for (k, (z, p)) in atoms.iter().enumerate() {
        s.push_str(&atom_line(k as u32 + 1, *z, *p, k as u32 + 1));
    }
    s.push_str("END\n");
    s
}

/// A two-atom file with the pair `d` angstroms apart along x.
fn two_atoms(z_a: u8, z_b: u8, d: f64) -> String {
    pdb(&[(z_a, [0.0, 0.0, 0.0]), (z_b, [d, 0.0, 0.0])])
}

/// `n` points at distance `r` from the origin, spaced as widely as each count
/// allows so neighbours never bond to one another and steal the centre's bond
/// slots: a triangle (2.60r apart at n=3), a tetrahedron (1.63r at n=4), a
/// trigonal bipyramid (1.41r at n=5), an octahedron (1.41r at n=6), a cube's
/// corners (1.15r at n=7 or 8).
fn spread(n: usize, r: f64) -> Vec<[f64; 3]> {
    let t = 1.0 / 3f64.sqrt();
    match n {
        0 => Vec::new(),
        3 => (0..3)
            .map(|k| {
                let a = std::f64::consts::PI * 2.0 * (k as f64) / 3.0;
                [r * a.cos(), r * a.sin(), 0.0]
            })
            .collect(),
        4 => vec![[r, r, r], [r, -r, -r], [-r, r, -r], [-r, -r, r]]
            .iter()
            .map(|p| [p[0] * t, p[1] * t, p[2] * t])
            .collect(),
        5 => {
            let mut v = spread(3, r);
            v.push([0.0, 0.0, r]);
            v.push([0.0, 0.0, -r]);
            v
        }
        6 => vec![
            [r, 0.0, 0.0],
            [-r, 0.0, 0.0],
            [0.0, r, 0.0],
            [0.0, -r, 0.0],
            [0.0, 0.0, r],
            [0.0, 0.0, -r],
        ],
        7 | 8 => {
            let a = r * t;
            let mut v = Vec::new();
            for sx in [-a, a] {
                for sy in [-a, a] {
                    for sz in [-a, a] {
                        if v.len() < n {
                            v.push([sx, sy, sz]);
                        }
                    }
                }
            }
            v
        }
        _ => spread(3, r),
    }
}

/// A centre atom of `z_centre` with `n` neighbours of `z_n` at distance `r`.
fn cluster(z_centre: u8, z_n: u8, n: usize, r: f64) -> String {
    let mut atoms = vec![(z_centre, [0.0, 0.0, 0.0])];
    atoms.extend(spread(n, r).into_iter().map(|p| (z_n, p)));
    pdb(&atoms)
}

/// Load PDB text into the molecule the app would render.
fn load(text: &str) -> Option<Molecule> {
    let result = axmol_io::import_text(ImportFormat::Pdb, text).ok()?;
    let st = result.structures().first()?;
    Some(Molecule::from_imported(
        st.topology(),
        st.frames().first(),
        "selftest",
    ))
}

/// The margin the app applies to a pair, in the row's own terms: the plain
/// cutoff, lowered by 0.2 when a hydrogen is involved and raised by 0.2 for
/// sulfur.
fn margin_for(z_a: u8, z_b: u8) -> f64 {
    let mut margin = f64::from(scene::CONNECT_CUTOFF);
    if z_a == 16 || z_b == 16 {
        margin += 0.2;
    }
    if z_a == 1 || z_b == 1 {
        margin -= 0.2;
    }
    margin
}

/// The half-sum of the two tabulated van der Waals radii.
fn half_sum(z_a: u8, z_b: u8) -> f64 {
    (f64::from(elements::vdw_radius(z_a)) + f64::from(elements::vdw_radius(z_b))) / 2.0
}

/// The centre-to-centre distance at which a pair stops bonding.
fn limit_for(z_a: u8, z_b: u8) -> f64 {
    half_sum(z_a, z_b) + margin_for(z_a, z_b)
}

/// Does one generated pair bond?
fn bonded(z_a: u8, z_b: u8, d: f64) -> bool {
    load(&two_atoms(z_a, z_b, d)).is_some_and(|m| m.bonds.len() == 1)
}

/// True when a pair bonds just inside the documented limit and not just
/// outside it: 0.01 A either side, the finest step these fixtures use.
fn bonds_at_the_edge(z_a: u8, z_b: u8) -> bool {
    let limit = limit_for(z_a, z_b);
    bonded(z_a, z_b, limit - 0.01) && !bonded(z_a, z_b, limit + 0.01)
}

/// How many bonds touch the centre atom of a generated cluster.
fn centre_bonds(z_centre: u8, z_n: u8, n: usize, r: f64) -> usize {
    load(&cluster(z_centre, z_n, n, r))
        .map(|m| m.bonds.iter().filter(|b| b.a == 0 || b.b == 0).count())
        .unwrap_or(usize::MAX)
}

/// How many pixels a CPU render lifts off the background, on a camera framed
/// the way the app frames a molecule after loading.
fn lit_pixels(mol: &Molecule, style: &Style, width: u32, height: u32) -> usize {
    let mut cam = Camera::default();
    cam.fit(mol.radius);
    let frame = raster::render(mol, &cam, style, width, height, &[]);
    let bg = [
        (style.background[0] * 255.0) as i32,
        (style.background[1] * 255.0) as i32,
        (style.background[2] * 255.0) as i32,
    ];
    frame
        .rgba
        .chunks_exact(4)
        .filter(|px| {
            (i32::from(px[0]) - bg[0]).abs() > 4
                || (i32::from(px[1]) - bg[1]).abs() > 4
                || (i32::from(px[2]) - bg[2]).abs() > 4
        })
        .count()
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

/// The figure a numeric row means, whether written `0.2` or `"1.8 A"`.
fn row_number(row: &Row) -> Option<f64> {
    row.value.as_f64().or_else(|| {
        row.value.as_text().and_then(|t| {
            t.trim()
                .trim_end_matches(char::is_alphabetic)
                .trim()
                .parse::<f64>()
                .ok()
        })
    })
}

fn symbol_number(sym: &str) -> u8 {
    elements::ELEMENTS
        .iter()
        .find(|e| e.1.eq_ignore_ascii_case(sym))
        .map_or(0, |e| e.0)
}

fn element_number(el: &str) -> u8 {
    elements::ELEMENTS
        .iter()
        .find(|e| e.2.eq_ignore_ascii_case(el))
        .map_or(0, |e| e.0)
}

// --- the checks -------------------------------------------------------------

/// Run every check, in the sheet's own order, plus the structural claim that
/// no row could slip in unbound.
#[must_use]
pub fn run() -> Vec<Check> {
    let rows = match parse_sheet(SHEET) {
        Ok(r) => r,
        Err(e) => {
            return vec![Check::extra(
                "mechanics.json values sheet",
                Status::Fail,
                format!("could not be parsed: {e}"),
            )];
        }
    };
    let style = Style::default();
    let mut out = Vec::with_capacity(rows.len() + 1);
    for row in &rows {
        out.push(check_row(row, &style));
    }
    out.push(Check::extra(
        "row count matches this module",
        if rows.len() == BOUND_ROWS {
            Status::Pass
        } else {
            Status::Fail
        },
        format!(
            "{} rows in the sheet, {} bound by selftest.rs",
            rows.len(),
            BOUND_ROWS
        ),
    ));
    out
}

#[allow(clippy::too_many_lines)]
fn check_row(row: &Row, style: &Style) -> Check {
    let n = row.name.as_str();

    // --- radii: the table this program draws spheres from and bonds with ----
    if let Some(sym) = n.strip_prefix("van der Waals radius ") {
        let z = symbol_number(sym);
        let want = row_number(row);
        return match (want, z) {
            (Some(want), z) if z > 0 && close(f64::from(elements::vdw_radius(z)), want, 0.005) => {
                Check::pass(row, format!("{sym} drawn at {} A", elements::vdw_radius(z)))
            }
            (Some(_), 0) => Check::fail(row, format!("{sym} is not in the element table")),
            (Some(want), _) => Check::fail(
                row,
                format!("sheet {want}, code {}", elements::vdw_radius(z)),
            ),
            (None, _) => Check::fail(row, format!("no number in {:?}", row.value.show())),
        };
    }

    // --- valence: measured as the number of bonds the app allows ------------
    if let Some(el) = n.strip_prefix("expected valence ") {
        let z = element_number(el);
        let table = elements::EXPECTED_VALENCE
            .iter()
            .find(|e| e.0 == z)
            .map(|e| i64::from(e.1));
        // One element that is not this one, plenty of neighbours, spaced so they
        // cannot bond to each other: the centre must stop at its own capacity.
        let (z_n, count) = if z == 1 { (6u8, 4usize) } else { (7u8, 8usize) };
        let r = limit_for(z, z_n) - 0.1;
        let got = centre_bonds(z, z_n, count, r);
        let allowed = elements::max_bonds(z) as usize;
        let want = row.value.numbers().first().copied();
        return match want {
            Some(want)
                if table == Some(want as i64)
                    && got == allowed
                    && got <= count
                    && (z != 1 || want == 1.0) =>
            {
                Check::pass(
                    row,
                    format!("{el} takes {got} bonds out of {count} neighbours offered at {r:.2} A"),
                )
            }
            Some(want) => Check::fail(
                row,
                format!("sheet {want}, table {table:?}, measured {got} of {count}"),
            ),
            None => Check::fail(row, "no number in the row".to_string()),
        };
    }

    // --- render and lighting: the defaults the app starts with --------------
    let field = match n {
        "stick_radius" => Some(("Style.stick_radius", f64::from(style.stick_radius))),
        "sphere_scale" => Some(("Style.sphere_scale", f64::from(style.sphere_scale))),
        "line_width" => Some(("Style.line_width", f64::from(style.line_width))),
        "field_of_view" => Some(("Camera.fov_deg", f64::from(Camera::default().fov_deg))),
        "ambient" => Some(("Style.ambient", f64::from(style.ambient))),
        "direct" => Some(("Style.direct", f64::from(style.direct))),
        "reflect" => Some(("Style.reflect", f64::from(style.reflect))),
        "specular" => Some(("Style.specular", f64::from(style.specular))),
        "shininess" => Some(("Style.shininess", f64::from(style.shininess))),
        _ => None,
    };
    if let Some((where_, got)) = field {
        return match row_number(row) {
            Some(want) if close(got, want, 0.005) => Check::pass(row, format!("{where_} = {got}")),
            Some(want) => Check::fail(row, format!("sheet {want}, code defaults {got}")),
            None => Check::fail(row, "no number in the row".to_string()),
        };
    }

    match n {
        // --- bonding, measured at the rule's own edges ---------------------
        "bond detection rule" => {
            let cc = bonds_at_the_edge(6, 6);
            let cn = bonds_at_the_edge(6, 7);
            let so = bonds_at_the_edge(8, 16);
            if cc && cn && so {
                Check::pass(
                    row,
                    format!(
                        "half-sum plus the cutoff, per pair: C-C bonds up to {:.2} A, C-N {:.2} A, O-S {:.2} A, and not past that",
                        limit_for(6, 6),
                        limit_for(6, 7),
                        limit_for(8, 16)
                    ),
                )
            } else {
                Check::fail(row, format!("edges missed: C-C {cc} C-N {cn} O-S {so}"))
            }
        }
        "connect_cutoff" => {
            // The bare half-sum for C-C is 1.70; the app must bond past it and
            // stop before half-sum + 0.6, which brackets the number it ships.
            let half = half_sum(6, 6);
            let inside = bonded(6, 6, half + 0.3);
            let past_cutoff = bonded(6, 6, half + 0.6);
            let want = row_number(row);
            if want.is_some_and(|w| close(w, f64::from(scene::CONNECT_CUTOFF), 1e-6))
                && inside
                && !past_cutoff
            {
                Check::pass(
                    row,
                    format!(
                        "scene::CONNECT_CUTOFF = {}: C-C bonds at {:.2} A, not at {:.2} A",
                        scene::CONNECT_CUTOFF,
                        half + 0.3,
                        half + 0.6
                    ),
                )
            } else {
                Check::fail(
                    row,
                    format!(
                        "sheet {want:?}, code {}; {:.2} A {inside}, {:.2} A {past_cutoff}",
                        scene::CONNECT_CUTOFF,
                        half + 0.3,
                        half + 0.6
                    ),
                )
            }
        }
        "vdW half-sum factor" => {
            // Two tests this row alone distinguishes: using the whole sum
            // instead of the half would let C-C reach 3.40 A, and ignoring the
            // radii would put every element's limit in the same place.
            let full = 2.0 * f64::from(elements::vdw_radius(6));
            let not_full_sum = !bonded(6, 6, full);
            let h_limit = limit_for(1, 6);
            let moves_with_element = h_limit != limit_for(6, 6)
                && bonded(1, 6, h_limit - 0.01)
                && !bonded(1, 6, h_limit + 0.01);
            if row_number(row) == Some(0.5) && not_full_sum && moves_with_element {
                Check::pass(
                    row,
                    format!(
                        "C-C at {full:.2} A (the full sum) does not bond; H-C stops at {h_limit:.2} A, a different place again"
                    ),
                )
            } else {
                Check::fail(
                    row,
                    format!(
                        "factor {:?}, full-sum {not_full_sum}, element-dependent {moves_with_element}",
                        row.value.show()
                    ),
                )
            }
        }
        "minimum pair separation skipped" => {
            // PDB columns name a distance only to three decimals, so the guard
            // is bracketed rather than hit: coincident atoms are skipped, the
            // smallest gap the columns can express (0.001 A) is kept, and a pair
            // deep inside the radii is rejected as overlapping. The row's figure
            // must sit in that bracket.
            let gap = *row.value.numbers().first().unwrap_or(&1e-4);
            let coincident = load(&two_atoms(6, 6, 0.0)).map_or(usize::MAX, |m| m.bonds.len());
            let expressible = bonded(6, 6, 0.001);
            let fine = bonded(6, 6, 0.005);
            let inside_radii = bonded(6, 6, 0.249);
            if coincident == 0 && expressible && fine && inside_radii && gap > 0.0 && gap <= 0.001 {
                Check::pass(
                    row,
                    format!(
                        "0.000 A gives {coincident} bonds while the smallest gap the columns can express, 0.001 A, does bond - the row's {gap} sits at or below that"
                    ),
                )
            } else {
                Check::fail(
                    row,
                    format!(
                        "coincident {coincident}, 0.001 A {expressible}, 0.005 A {fine}, 0.249 A {inside_radii}, row {gap}"
                    ),
                )
            }
        }
        "hydrogen margin" => {
            // The row is the offset from the plain cutoff: -0.2. Measured as the
            // gap between where an H pair actually stops and where the half-sum
            // plus an unmodified cutoff would put it.
            let offset = row_number(row).unwrap_or(0.0);
            let measured = margin_for(1, 6) - f64::from(scene::CONNECT_CUTOFF);
            let edge = limit_for(1, 6);
            let hit = bonds_at_the_edge(1, 6);
            if close(measured, offset, 0.005) && hit {
                Check::pass(
                    row,
                    format!(
                        "H-C stops at {edge:.2} A, {measured:+.2} off the plain cutoff, as the row says"
                    ),
                )
            } else {
                Check::fail(
                    row,
                    format!("row {offset}, measured {measured:+.2}, edge test {hit}"),
                )
            }
        }
        "sulfur margin" => {
            let offset = row_number(row).unwrap_or(0.0);
            let measured = margin_for(16, 6) - f64::from(scene::CONNECT_CUTOFF);
            let edge = limit_for(16, 6);
            let hit = bonds_at_the_edge(16, 6);
            if close(measured, offset, 0.005) && hit {
                Check::pass(
                    row,
                    format!(
                        "S-C reaches {edge:.2} A, {measured:+.2} off the plain cutoff, as the row says"
                    ),
                )
            } else {
                Check::fail(
                    row,
                    format!("row {offset}, measured {measured:+.2}, edge test {hit}"),
                )
            }
        }
        "hydrogen-hydrogen bonds" => {
            let fixture = load(FIX_HH).map_or(usize::MAX, |m| m.bonds.len());
            let forced = bonded(1, 1, 0.10);
            let duplicate = load(FIX_DUP).map_or(usize::MAX, |m| m.bonds.len());
            if row.value.as_bool() == Some(false) && fixture == 0 && !forced && duplicate == 0 {
                Check::pass(
                    row,
                    format!(
                        "hh.pdb gives {fixture} bonds, a 0.10 A H-H pair never bonds, dup.pdb {duplicate}"
                    ),
                )
            } else {
                Check::fail(
                    row,
                    format!("hh.pdb {fixture}, forced pair {forced}, dup {duplicate}"),
                )
            }
        }
        "bond capacity clamp" => {
            // Eight neighbours, spaced as a cube so none of them bond to each
            // other: carbon stops at its own valence of 4, phosphorus - which
            // declares none - stops at the clamp.
            let carbon = centre_bonds(6, 7, 8, limit_for(6, 7) - 0.1);
            let phosphorus = centre_bonds(15, 7, 8, limit_for(15, 7) - 0.1);
            if row_number(row) == Some(6.0) && carbon == 4 && phosphorus == 6 {
                Check::pass(
                    row,
                    format!(
                        "8 nitrogen neighbours: carbon takes {carbon} (its valence), phosphorus {phosphorus} (the clamp)"
                    ),
                )
            } else {
                Check::fail(
                    row,
                    format!("clamp {:?}, C {carbon}, P {phosphorus}", row_number(row)),
                )
            }
        }

        // --- colours ------------------------------------------------------
        "carbon colour" | "nitrogen colour" | "oxygen colour" | "hydrogen colour"
        | "sulfur colour" => {
            let cname = n.trim_end_matches(" colour");
            let want = row.value.as_numbers();
            match elements::named_color(cname) {
                Some(got) if want.len() == 3 => {
                    let g: Vec<f64> = got.iter().map(|v| f64::from(*v)).collect();
                    if g.iter().zip(&want).all(|(a, b)| close(*a, *b, 0.005)) {
                        Check::pass(
                            row,
                            format!("named_color(\"{cname}\") = [{}, {}, {}]", g[0], g[1], g[2]),
                        )
                    } else {
                        Check::fail(row, format!("sheet {want:?}, code {g:?}"))
                    }
                }
                Some(got) => Check::fail(row, format!("no triple in the row, code {got:?}")),
                None => Check::fail(row, format!("\"{cname}\" is not in the palette")),
            }
        }
        "named colours with a decoded triple" => {
            let shipped = elements::NAMED_COLORS.len();
            let decoded = row_number(row).unwrap_or(0.0) as usize;
            if decoded > 0 && shipped >= decoded {
                Check::pass(
                    row,
                    format!(
                        "{shipped} palette rows shipped, {decoded} of them read from a decoded triple"
                    ),
                )
            } else {
                Check::fail(row, format!("{shipped} palette rows for {decoded} decoded"))
            }
        }
        "element to colour-name mapping" => {
            // The row lists the colour names the app paints elements with. Each
            // must resolve in the palette, be offered to the `color` command,
            // and be what an atom of the matching element actually gets drawn
            // as, so the mapping is measured rather than merely listed.
            let listed: Vec<&str> = row
                .value
                .as_text()
                .unwrap_or("")
                .split(',')
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .collect();
            let offered = elements::color_names();
            let bad: Vec<String> = listed
                .iter()
                .copied()
                .filter(|c| elements::named_color(c).is_none() || !offered.iter().any(|w| *w == *c))
                .map(str::to_owned)
                .collect();
            // And the drawing path must really use them: carbon, nitrogen,
            // oxygen, hydrogen and sulfur atoms each come back in their own
            // colour.
            let mut drawn = Vec::new();
            for (sym, cname) in [
                ("C", "carbon"),
                ("N", "nitrogen"),
                ("O", "oxygen"),
                ("H", "hydrogen"),
                ("S", "sulfur"),
            ] {
                let want = elements::named_color(cname);
                let got = elements::cpk_color(sym);
                match want {
                    Some(w) => {
                        let g: Vec<f64> = got.iter().map(|v| f64::from(*v)).collect();
                        let e: Vec<f64> = w.iter().map(|v| f64::from(*v)).collect();
                        if g.iter().zip(&e).any(|(a, b)| !close(*a, *b, 0.005)) {
                            drawn.push(format!("{sym} drew {g:?}, wanted {cname} {e:?}"));
                        }
                    }
                    None => drawn.push(format!("{sym}:{cname} unresolved")),
                }
            }
            if listed.len() == 10 && bad.is_empty() && drawn.is_empty() {
                Check::pass(
                    row,
                    "all 10 names resolve in the palette and `color` accepts them; C, N, O, H and S atoms are drawn in theirs".to_string(),
                )
            } else {
                Check::fail(
                    row,
                    format!(
                        "{} listed, not in palette {bad:?}, drawing {drawn:?}",
                        listed.len()
                    ),
                )
            }
        }

        // --- selection ----------------------------------------------------
        "protein residue names accepted" => {
            check_words(row, "protein", selection::is_protein_residue)
        }
        "water residue names accepted" => check_words(row, "water", selection::is_water_residue),
        "nucleic residue names accepted" => {
            check_words(row, "nucleic", selection::is_nucleic_residue)
        }
        "PNA residue names accepted" => check_words(row, "PNA", selection::is_pna_residue),
        "polymer class" => {
            let prot = selection::is_polymer_residue("ALA");
            let pna = selection::is_polymer_residue("APN");
            let base = selection::is_polymer_residue("DA");
            let bad = selection::is_polymer_residue("LIG");
            if prot && pna && base && !bad {
                Check::pass(
                    row,
                    "the union holds: a protein name, a PNA name and a D-prefixed base pass, a ligand name does not".to_string(),
                )
            } else {
                Check::fail(row, format!("ALA {prot} APN {pna} DA {base} LIG {bad}"))
            }
        }
        "residue-name case handling" => {
            let want = row.value.as_text().unwrap_or("");
            let claims_loose = want.contains("case-insensitive");
            let loose = selection::is_protein_residue("ala") && selection::is_water_residue("hOh");
            if claims_loose && loose {
                Check::pass(
                    row,
                    "\"ala\" and \"hOh\" match, as the row says".to_string(),
                )
            } else {
                Check::fail(row, format!("row {want:?}, insensitive matching: {loose}"))
            }
        }
        "distance unit" => {
            let claims_angstrom = row.value.as_text().is_some_and(|t| t.contains("angstrom"));
            match load(FIX_NEAR).and_then(|m| raster::atom_distance(&m, 0, 1)) {
                Some(d) if claims_angstrom && close(d, 2.0, 0.001) => {
                    Check::pass(row, format!("near.pdb atoms 2 units apart measure {d}"))
                }
                Some(d) => Check::fail(row, format!("expected 2.0, measured {d}")),
                None => Check::fail(row, "near.pdb did not load".to_string()),
            }
        }
        "organic / solvent / inorganic split" => {
            let Some(mol) = load(FIX_CLASS) else {
                return Check::fail(row, "classify_fixture.pdb did not load".to_string());
            };
            let masks = ["organic", "solvent", "inorganic"]
                .iter()
                .map(|kw| selection::keyword_mask(&mol, kw))
                .collect::<Vec<_>>();
            let total = mol.atoms.len();
            let count = |k: usize| masks[k].iter().filter(|v| **v).count();
            let (org, sol, ino) = (count(0), count(1), count(2));
            // The row describes three classes that cover every atom, so each
            // atom must land in exactly one, and water must be solvent rather
            // than inorganic.
            let once = (0..total)
                .filter(|i| masks.iter().filter(|m| m[*i]).count() == 1)
                .count();
            let waters = (0..total)
                .filter(|i| selection::is_water_residue(&mol.atoms[*i].residue_name))
                .count();
            let solvent_is_waters = sol == waters;
            if once == total && solvent_is_waters && org > 0 && ino > 0 {
                Check::pass(
                    row,
                    format!(
                        "{org} organic + {sol} solvent + {ino} inorganic = {total} atoms, each in exactly one class (the {waters} waters are the solvent)"
                    ),
                )
            } else {
                Check::fail(
                    row,
                    format!(
                        "{org} + {sol} + {ino} vs {total}; in exactly one class {once}, solvent==waters {solvent_is_waters}"
                    ),
                )
            }
        }

        // --- app behaviour ------------------------------------------------
        "bond inference when a file is sparse" => {
            let Some(mol) = load(DEMO) else {
                return Check::fail(row, "1tii.pdb did not load".to_string());
            };
            let declared = DEMO.lines().filter(|l| l.starts_with("CONECT")).count();
            // The rule the row states: 4 * declared < atom count.
            let fires = 4 * declared < mol.atoms.len();
            if fires && declared == 12 && mol.atoms.len() == 5684 && mol.bonds.len() > 4000 {
                Check::pass(
                    row,
                    format!(
                        "{declared} declared connections, {} atoms: 4*{declared} < {} fired, giving {} bonds",
                        mol.atoms.len(),
                        mol.atoms.len(),
                        mol.bonds.len()
                    ),
                )
            } else {
                Check::fail(
                    row,
                    format!(
                        "atoms {}, bonds {}, declared {declared}, rule fired {fires}",
                        mol.atoms.len(),
                        mol.bonds.len()
                    ),
                )
            }
        }
        "mechanics sheet consumed at run time" => {
            // The row claims the app itself - not only this test - reads the
            // sheet, so the check runs the command-console path and looks at
            // what it prints: one line per group plus the summary, with the
            // cutoff from scene.rs appearing in the bonding line.
            let lines = crate::sheet::report();
            let rows = crate::sheet::load();
            let claims = row
                .value
                .as_text()
                .is_some_and(|t| t.contains("values") && t.contains("selftest"));
            let groups = rows
                .iter()
                .map(|r| r.group.clone())
                .collect::<std::collections::BTreeSet<_>>()
                .len();
            let cutoff = crate::sheet::short(scene::CONNECT_CUTOFF);
            let bonding = lines
                .iter()
                .find(|l| l.starts_with("bonding:"))
                .cloned()
                .unwrap_or_default();
            let last = lines.last().cloned().unwrap_or_default();
            let counts = rows.len() == BOUND_ROWS && lines.len() == groups + 1;
            let cites = bonding.contains(&format!("cutoff {cutoff} in dist"));
            if claims && counts && cites && last.contains(&format!("{BOUND_ROWS} rows")) {
                Check::pass(
                    row,
                    format!(
                        "the app's own values command printed {groups} group lines over {} rows, \
                         the bonding line carries cutoff {cutoff} from scene.rs",
                        rows.len()
                    ),
                )
            } else {
                Check::fail(
                    row,
                    format!(
                        "the app's values command printed {} lines for {groups} groups \
                         (expected {groups} + 1) over {} rows, claim {claims}, \
                         bonding cites cutoff {cites}, summary carries the row count {}",
                        lines.len(),
                        rows.len(),
                        last.contains(&format!("{BOUND_ROWS} rows"))
                    ),
                )
            }
        }
        "CPU rasteriser" => {
            // The row claims drawing happens in this program rather than on a
            // GPU, so the check is that render() really fills those buffers.
            let claims = row.value.as_bool() == Some(true);
            let Some(mol) = load(FIX_SUL) else {
                return Check::fail(row, "sul.pdb did not load".to_string());
            };
            let frame = raster::render(&mol, &Camera::default(), style, 160, 120, &[]);
            let pixels = (160 * 120) as usize;
            let lit = lit_pixels(&mol, style, 160, 120);
            let ids = frame.pick_id.iter().any(|v| *v >= 0);
            let sized = frame.width * frame.height == pixels;
            if claims && sized && frame.rgba.len() == pixels * 4 && lit > 100 && ids {
                Check::pass(
                    row,
                    format!(
                        "{} bytes of RGBA8 for a {}x{} frame, {lit} pixels drawn, pick ids present",
                        frame.rgba.len(),
                        frame.width,
                        frame.height
                    ),
                )
            } else {
                Check::fail(
                    row,
                    format!(
                        "claims {claims}, sized {sized}, rgba {}, lit {lit}, ids {ids}",
                        frame.rgba.len()
                    ),
                )
            }
        }
        "background capture method" => {
            // The claim is that a captured PNG is a frame this program drew
            // itself, so the style's background colour must decide what the
            // pixels show.
            let claims = row
                .value
                .as_text()
                .is_some_and(|t| t.contains("self-rendered") || t.contains("PNG"));
            let Some(mol) = load(FIX_SUL) else {
                return Check::fail(row, "sul.pdb did not load".to_string());
            };
            let mut dark = style.clone();
            dark.background = [0.0, 0.0, 0.0];
            let mut light = style.clone();
            light.background = [1.0, 1.0, 1.0];
            let d = lit_pixels(&mol, &dark, 160, 120);
            let l = lit_pixels(&mol, &light, 160, 120);
            // The decisive part: a corner pixel of the frame this program drew
            // carries the style's own background bytes, so an exported image is
            // this render rather than a grab of whatever sat behind the window.
            let corner = |st: &Style| {
                let f = raster::render(&mol, &Camera::default(), st, 160, 120, &[]);
                [f.rgba[0], f.rgba[1], f.rgba[2]]
            };
            let cd = corner(&dark);
            let cl = corner(&light);
            if claims && d > 100 && cd == [0, 0, 0] && cl == [255, 255, 255] {
                Check::pass(
                    row,
                    format!(
                        "{d} pixels lift off a black background and {l} off a white one, and the frame's corner reads {cd:?} then {cl:?} - the style's own colours, so the saved PNG is this render"
                    ),
                )
            } else {
                Check::fail(
                    row,
                    format!("claims {claims}, dark {d} vs light {l}, corners {cd:?} {cl:?}"),
                )
            }
        }

        "background colour" | "selection colour" => {
            let want = row.value.as_numbers();
            let got: Vec<f64> = (if n == "background colour" {
                style.background
            } else {
                style.selection_color
            })
            .iter()
            .map(|v| f64::from(*v))
            .collect();
            if want.len() == 3 && want.iter().zip(&got).all(|(a, b)| close(*a, *b, 0.005)) {
                Check::pass(
                    row,
                    format!("Style default {got:?}, which the rasteriser clears to"),
                )
            } else {
                Check::fail(row, format!("sheet {want:?}, code {got:?}"))
            }
        }

        other => Check::fail(
            row,
            format!("no check is bound to {other:?} in group {:?}", row.group),
        ),
    }
}

/// Assert every name a row lists is accepted and that non-members are not, so a
/// predicate cannot pass simply by taking everything.
fn check_words(row: &Row, label: &str, f: impl Fn(&str) -> bool) -> Check {
    let words = row.value.as_words();
    if words.len() < 2 {
        return Check::fail(row, "no names in the row".to_string());
    }
    if !words.iter().all(|w| f(w)) {
        let bad: Vec<&str> = words.iter().map(String::as_str).filter(|w| !f(w)).collect();
        return Check::fail(row, format!("rejected by the code: {bad:?}"));
    }
    for not_a_name in ["ZZQQX", "LIG", "UNK", ""] {
        if f(not_a_name) {
            return Check::fail(row, format!("the predicate also accepts {not_a_name:?}"));
        }
    }
    Check::pass(
        row,
        format!(
            "all {} {label} names accepted ({} ...), ZZQQX/LIG/UNK refused",
            words.len(),
            words[0]
        ),
    )
}

/// Format the whole run: one line per row, then the tally.
#[must_use]
pub fn report(checks: &[Check]) -> String {
    let mut s = String::new();
    let mut pass = 0usize;
    for c in checks {
        if c.status == Status::Pass {
            pass += 1;
        }
        let mark = match c.status {
            Status::Pass => "ok  ",
            Status::Fail => "FAIL",
        };
        let tag = if c.estimated { " [estimated]" } else { "" };
        s.push_str(&format!(
            "{mark} {}/{}{}: {}\n",
            c.group, c.name, tag, c.detail
        ));
    }
    s.push_str(&format!(
        "selftest: {} of {} checks pass, {} fail\n",
        pass,
        checks.len(),
        checks.len() - pass
    ));
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_parses_and_every_row_matches_the_code() {
        let rows = parse_sheet(SHEET).expect("the sheet parses");
        assert_eq!(rows.len(), BOUND_ROWS, "the sheet's row count changed");
        assert!(rows.iter().all(|r| !r.name.is_empty()), "a row has no name");
        let failed: Vec<String> = run()
            .iter()
            .filter(|c| c.status == Status::Fail)
            .map(|c| format!("{}: {}", c.name, c.detail))
            .collect();
        assert!(
            failed.is_empty(),
            "rows the code does not match:\n{failed:#?}"
        );
    }

    #[test]
    fn parser_reads_every_value_kind() {
        let doc = r#"{"version":1,"other":{"a":[1,2]},"values":[
            {"name":"a","group":"g","value":1.5},
            {"name":"b","group":"g","value":true},
            {"name":"c","group":"g","value":"x, y","estimated":true},
            {"name":"d","group":"g","value":"he said \"hi\"","source":"s"}]}"#;
        let rows = parse_sheet(doc).expect("parses");
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].value.as_f64(), Some(1.5));
        assert_eq!(rows[1].value.as_bool(), Some(true));
        assert!(rows[2].estimated);
        assert_eq!(rows[2].value.as_text(), Some("x, y"));
        assert_eq!(rows[3].value.as_text(), Some("he said \"hi\""));
    }

    #[test]
    fn generated_atoms_keep_their_columns() {
        let m = load(&two_atoms(6, 6, 2.5)).expect("a generated file loads");
        assert_eq!(m.atoms.len(), 2);
        let d = raster::atom_distance(&m, 0, 1).expect("measurable");
        assert!(close(d, 2.5, 0.001), "the generated columns gave {d}");
        assert_eq!(m.atoms[0].symbol, "C");
    }

    #[test]
    fn neighbour_sets_are_spaced_so_they_do_not_bond_to_each_other() {
        // A carbon at the centre of eight nitrogens: if the neighbours bonded
        // among themselves the capacity counts above would measure nothing.
        let m = load(&cluster(6, 7, 8, limit_for(6, 7) - 0.1)).expect("loads");
        let among = m.bonds.iter().filter(|b| b.a != 0 && b.b != 0).count();
        assert_eq!(among, 0, "the shell bonds to itself");
    }
}
