//! Normalize coreCIF atom sites and explicit symmetry into a single unit cell.

mod symmetry;

use std::collections::{HashMap, HashSet};

use axmol_core::{
    AtomKey, AtomSpec, BondKind, BondOrder, BondSource, BondSpec, ChainSpec, CoordinateFrame,
    Element, FrameProperties, ResidueSpec, TopologyBuilder, UnitCell,
};

use super::{CifDocument, CifLoop, CifToken, MmcifImportError};
use crate::{
    AtomAnnotation, BondAnnotation, CoordinateDimension, ImportDiagnostic, ImportDiagnosticCode,
    ImportFormat, ImportProvenance, ImportedStructure, RecordMetadata,
};
use symmetry::{Op, Symmetry, TOLERANCE, same_position};

type Result<T> = std::result::Result<T, MmcifImportError>;

const LABEL: &str = "_atom_site_label";
const FRACTIONAL: [&str; 3] = [
    "_atom_site_fract_x",
    "_atom_site_fract_y",
    "_atom_site_fract_z",
];
const MAX_SITE_IMAGES: usize = 2_000_000;
const MAX_BOND_IMAGE_CHECKS: usize = 20_000_000;

pub(super) fn site_loop<'a, 'text>(document: &'a CifDocument<'text>) -> Option<&'a CifLoop<'text>> {
    document.loops.iter().find(|table| {
        FRACTIONAL.iter().any(|tag| has_column(table, tag))
            && (has_column(table, LABEL)
                || !(table.has_column("_atom_site.label_atom_id")
                    || table.has_column("_atom_site.auth_atom_id")))
    })
}

struct Site<'a> {
    token: &'a CifToken<'a>,
    fractional: [f64; 3],
    element: Element,
    occupancy: Option<f32>,
    b_factor: Option<f32>,
}

struct Image {
    fractional: [f64; 3],
    key: AtomKey,
}

pub(super) fn normalize(
    document: &CifDocument<'_>,
    table: &CifLoop<'_>,
    name: &str,
    line: usize,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<ImportedStructure> {
    let cell = read_cell(document, line)?;
    let symmetry = Symmetry::read(document, line, diagnostics)?;
    let row_count = table.rows().len();
    if row_count == 0 {
        return Err(invalid(line, "no fractional atom sites"));
    }
    if row_count.saturating_mul(symmetry.operations.len()) > MAX_SITE_IMAGES {
        return Err(invalid(
            line,
            "too many candidate symmetry images in one crystal cell",
        ));
    }
    let mut crystal = Crystal::new(cell, line)?;
    let mut sites = HashMap::new();
    for row in table.rows() {
        let site = parse_site(table, row, diagnostics)?;
        if sites.contains_key(site.token.value.as_ref()) {
            return Err(invalid(
                site.token.line,
                format!("duplicate site label {:?}", site.token.value),
            ));
        }
        let images = crystal.add_images(&site, &symmetry)?;
        sites.insert(site.token.value.as_ref(), (site, images));
    }
    crystal.add_bonds(document, &sites, &symmetry, diagnostics)?;
    crystal.finish(name)
}

struct Crystal {
    builder: TopologyBuilder,
    residue: axmol_core::ResidueKey,
    cell: UnitCell,
    line: usize,
    positions: Vec<Option<[f64; 3]>>,
    occupancies: Vec<Option<f32>>,
    b_factors: Vec<Option<f32>>,
}

impl Crystal {
    fn new(cell: UnitCell, line: usize) -> Result<Self> {
        let mut builder = TopologyBuilder::new();
        let chain = builder
            .add_chain(ChainSpec::default())
            .map_err(|error| invalid(line, error))?;
        let residue = builder
            .add_residue(ResidueSpec {
                chain,
                name: "LIG".into(),
                auth_sequence: None,
                label_sequence: None,
                insertion_code: None,
            })
            .map_err(|error| invalid(line, error))?;
        Ok(Self {
            builder,
            residue,
            cell,
            line,
            positions: Vec::new(),
            occupancies: Vec::new(),
            b_factors: Vec::new(),
        })
    }

    fn add_images(&mut self, site: &Site<'_>, symmetry: &Symmetry) -> Result<Vec<Image>> {
        let mut images: Vec<Image> = Vec::new();
        for (_, op) in &symmetry.operations {
            let mut fractional = op.apply(site.fractional);
            if symmetry.expands_cell {
                fractional = fractional.map(symmetry::wrap);
            }
            if images
                .iter()
                .any(|image| same_position(image.fractional, fractional))
            {
                continue;
            }
            let mut spec = AtomSpec::new(site.token.value.as_ref(), site.element, self.residue);
            spec.source_ids.file_atom_id = Some(site.token.value.as_ref().to_owned());
            let key = self
                .builder
                .add_atom(spec)
                .map_err(|error| invalid(site.token.line, error))?;
            self.positions
                .push(Some(self.cell.fractional_to_cartesian(fractional)));
            self.occupancies.push(site.occupancy);
            self.b_factors.push(site.b_factor);
            images.push(Image { fractional, key });
        }
        Ok(images)
    }

    fn finish(self, name: &str) -> Result<ImportedStructure> {
        let topology = self
            .builder
            .build()
            .map_err(|error| invalid(self.line, error))?;
        let mut properties = FrameProperties::empty().with_occupancy(self.occupancies);
        if self.b_factors.iter().any(Option::is_some) {
            properties = properties.with_b_factor(self.b_factors);
        }
        let frame = CoordinateFrame::from_optional_positions(&topology, self.positions, properties)
            .map_err(|error| invalid(self.line, error))?
            .with_unit_cell(self.cell);
        let mut structure = ImportedStructure::new(
            topology,
            vec![frame],
            ImportProvenance::new(ImportFormat::CrystalCif, vec![None]),
        );
        structure.record = Some(RecordMetadata {
            name: name.to_owned(),
            dimension: Some(CoordinateDimension::Three),
            properties: Vec::new(),
            atoms: vec![AtomAnnotation::default(); structure.topology.atoms().len()],
            bonds: vec![
                BondAnnotation {
                    source_type: "geom_bond".into(),
                    stereo_code: None,
                };
                structure.topology.bonds().len()
            ],
        });
        structure.coordinate_records =
            vec![crate::CoordinateRecord::Hetatm; structure.topology.atoms().len()];
        Ok(structure)
    }

    fn add_bonds(
        &mut self,
        document: &CifDocument<'_>,
        sites: &HashMap<&str, (Site<'_>, Vec<Image>)>,
        symmetry: &Symmetry,
        diagnostics: &mut Vec<ImportDiagnostic>,
    ) -> Result<()> {
        let mut pairs = HashSet::new();
        let mut image_checks = 0_usize;
        for table in document
            .loops
            .iter()
            .filter(|table| has_column(table, "_geom_bond_atom_site_label_1"))
        {
            for row in table.rows() {
                let line = row[0].line;
                let endpoints = bond_endpoints(table, row, sites, symmetry);
                let Some([(a, a_images), (b, b_images)]) = endpoints else {
                    diagnostics.push(ImportDiagnostic::warning(
                        ImportDiagnosticCode::UnresolvedConnection,
                        line,
                        "crystal bond refers to an unknown atom site or symmetry code",
                    ));
                    continue;
                };
                image_checks = image_checks
                    .saturating_add(symmetry.operations.len() * (a_images.len() + b_images.len()));
                if image_checks > MAX_BOND_IMAGE_CHECKS {
                    return Err(invalid(
                        line,
                        "too many symmetry images to check for crystal bonds",
                    ));
                }
                let mut resolved = false;
                for (_, op) in &symmetry.operations {
                    let Some((first, second)) =
                        bond_image_pair(op, a, a_images, b, b_images, symmetry.expands_cell)
                    else {
                        continue;
                    };
                    if first == second {
                        continue;
                    }
                    resolved = true;
                    let pair = if first < second {
                        (first, second)
                    } else {
                        (second, first)
                    };
                    if pairs.insert(pair) {
                        self.builder
                            .add_bond(BondSpec {
                                atom_a: first,
                                atom_b: second,
                                order: BondOrder::Unknown,
                                kind: BondKind::Covalent,
                                source: BondSource::ExplicitFile,
                            })
                            .map_err(|error| invalid(line, error))?;
                    }
                }
                if !resolved {
                    diagnostics.push(ImportDiagnostic::warning(
                        ImportDiagnosticCode::UnresolvedConnection,
                        line,
                        "crystal bond has no distinct endpoints in the displayed cell",
                    ));
                }
            }
        }
        Ok(())
    }
}

type BondEndpoint<'a> = ([f64; 3], &'a [Image]);

fn bond_endpoints<'a>(
    table: &CifLoop<'_>,
    row: &[CifToken<'_>],
    sites: &'a HashMap<&str, (Site<'_>, Vec<Image>)>,
    symmetry: &Symmetry,
) -> Option<[BondEndpoint<'a>; 2]> {
    let endpoint = |label_tag, op_tag| {
        let label = value(column(table, row, label_tag))?;
        let (site, images) = sites.get(label)?;
        let transform = symmetry.resolve(column(table, row, op_tag))?;
        Some((transform.apply(site.fractional), images.as_slice()))
    };
    Some([
        endpoint("_geom_bond_atom_site_label_1", "_geom_bond_site_symmetry_1")?,
        endpoint("_geom_bond_atom_site_label_2", "_geom_bond_site_symmetry_2")?,
    ])
}

fn bond_image_pair(
    op: &Op,
    a: [f64; 3],
    a_images: &[Image],
    b: [f64; 3],
    b_images: &[Image],
    wrap: bool,
) -> Option<(AtomKey, AtomKey)> {
    let mut a = op.apply(a);
    let mut b = op.apply(b);
    if wrap {
        for axis in 0..3 {
            let wrapped = symmetry::wrap(a[axis]);
            b[axis] += (wrapped - a[axis]).round();
            a[axis] = wrapped;
            if b[axis] < -TOLERANCE || b[axis] >= 1.0 - TOLERANCE {
                return None;
            }
        }
    }
    let find = |images: &[Image], position| {
        images
            .iter()
            .find(|image| same_position(image.fractional, position))
            .map(|image| image.key)
    };
    Some((find(a_images, a)?, find(b_images, b)?))
}

fn parse_site<'a>(
    table: &CifLoop<'_>,
    row: &'a [CifToken<'a>],
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<Site<'a>> {
    let token = column(table, row, LABEL)
        .filter(|token| !token.is_missing() && !token.value.is_empty())
        .ok_or_else(|| invalid(row[0].line, "missing atom-site label"))?;
    let coordinate = |tag| {
        number(value(column(table, row, tag)))
            .filter(|coordinate| coordinate.abs() <= 1.0e6)
            .ok_or_else(|| invalid(token.line, format!("missing or invalid {tag}")))
    };
    let element = element(table, row, token, diagnostics);
    let occupancy_token = column(table, row, "_atom_site_occupancy");
    let occupancy = match occupancy_token {
        None => Some(1.0),
        Some(token) if token.is_missing() && !token.quoted && token.value == "." => Some(1.0),
        Some(token) => scalar(value(Some(token)), 1.0),
    };
    let b = column(table, row, "_atom_site_b_iso_or_equiv").and_then(|token| value(Some(token)));
    let u = column(table, row, "_atom_site_u_iso_or_equiv").and_then(|token| value(Some(token)));
    let b_factor = if b.is_some() {
        scalar(b, 1.0)
    } else {
        scalar(u, 8.0 * std::f64::consts::PI.powi(2))
    };
    for (invalid, tag) in [
        (
            value(occupancy_token).is_some() && occupancy.is_none(),
            "_atom_site_occupancy",
        ),
        (
            (b.is_some() || u.is_some()) && b_factor.is_none(),
            "isotropic displacement",
        ),
    ] {
        if invalid {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::InvalidOptionalField,
                token.line,
                format!("invalid crystal CIF {tag} omitted"),
            ));
        }
    }
    Ok(Site {
        token,
        fractional: [
            coordinate(FRACTIONAL[0])?,
            coordinate(FRACTIONAL[1])?,
            coordinate(FRACTIONAL[2])?,
        ],
        element,
        occupancy,
        b_factor,
    })
}

fn element(
    table: &CifLoop<'_>,
    row: &[CifToken<'_>],
    label: &CifToken<'_>,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Element {
    let source = value(column(table, row, "_atom_site_type_symbol"));
    let element = source
        .and_then(|symbol| {
            let end = symbol
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(symbol.len());
            Element::from_symbol(&symbol[..end])
        })
        .or_else(|| {
            if source.is_some() {
                return None;
            }
            let mut chars = label.value.chars();
            let first = chars.next()?.to_string();
            if let Some(second) = chars.next().filter(char::is_ascii_lowercase) {
                return Element::from_symbol(&format!("{first}{second}"));
            }
            Element::from_symbol(&first)
        });
    element.unwrap_or_else(|| {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::UnknownElement,
            label.line,
            format!("unknown element for crystal site {:?}", label.value),
        ));
        Element::UNKNOWN
    })
}

fn read_cell(document: &CifDocument<'_>, line: usize) -> Result<UnitCell> {
    let read = |tag| {
        let token = item(document, tag);
        number(value(token)).ok_or_else(|| {
            invalid(
                token.map_or(line, |token| token.line),
                format!("missing or invalid {tag}"),
            )
        })
    };
    let lengths = [
        read("_cell_length_a")?,
        read("_cell_length_b")?,
        read("_cell_length_c")?,
    ];
    let angles = [
        read("_cell_angle_alpha")?,
        read("_cell_angle_beta")?,
        read("_cell_angle_gamma")?,
    ];
    UnitCell::new(lengths, angles).map_err(|error| invalid(line, error))
}

fn number(text: Option<&str>) -> Option<f64> {
    let text = text?;
    let number = if let Some((mantissa, uncertainty)) = text.split_once('(') {
        let (digits, exponent) = uncertainty.split_once(')')?;
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if exponent.is_empty() {
            return number(Some(mantissa));
        }
        if !exponent.starts_with(['e', 'E']) {
            return None;
        }
        format!("{mantissa}{exponent}").parse::<f64>().ok()?
    } else {
        text.parse().ok()?
    };
    number.is_finite().then_some(number)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "frame properties use f32; out-of-range values are omitted"
)]
fn scalar(text: Option<&str>, scale: f64) -> Option<f32> {
    let value = (number(text)? * scale) as f32;
    value.is_finite().then_some(value)
}

fn invalid(line: usize, message: impl std::fmt::Display) -> MmcifImportError {
    MmcifImportError::Crystal {
        line,
        message: message.to_string(),
    }
}

fn value<'a>(token: Option<&'a CifToken<'_>>) -> Option<&'a str> {
    token
        .filter(|token| !token.is_missing())
        .map(|token| token.value.as_ref())
}

fn item<'a, 'text>(document: &'a CifDocument<'text>, tag: &str) -> Option<&'a CifToken<'text>> {
    document.item(tag).or_else(|| document.item(&dotted(tag)))
}

fn has_column(table: &CifLoop<'_>, tag: &str) -> bool {
    table.has_column(tag) || table.has_column(&dotted(tag))
}

fn column<'a, 'text>(
    table: &CifLoop<'_>,
    row: &'a [CifToken<'text>],
    tag: &str,
) -> Option<&'a CifToken<'text>> {
    let index = table
        .columns
        .get(tag)
        .or_else(|| table.columns.get(&dotted(tag)))?;
    row.get(*index)
}

fn dotted(tag: &str) -> String {
    let prefix = [
        "_atom_site",
        "_space_group_symop",
        "_symmetry_equiv",
        "_geom_bond",
        "_space_group",
        "_symmetry",
        "_cell",
    ]
    .into_iter()
    .find(|prefix| tag.starts_with(prefix))
    .unwrap_or_default();
    format!(
        "{prefix}.{}",
        tag.get(prefix.len() + 1..).unwrap_or_default()
    )
}
