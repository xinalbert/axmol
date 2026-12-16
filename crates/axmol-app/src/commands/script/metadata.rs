use super::super::{
    AtomInput, BondEdit, Color, Command, ProjectionMode, ScriptRepresentation, StructureEdit,
    parse_bond_order,
};
use std::path::Path;

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Reinitialize,
    Load,
    Select,
    Count,
    Show,
    Hide,
    Color,
    Frame,
    Distance,
    Fit,
    Projection,
    ExportPng,
    ExportImage,
    DeleteObject,
    AddAtom,
    AddHydrogens,
    ChangeAtom,
    DeleteAtoms,
    AddBond,
    SetBond,
    DeleteBond,
    AddResidue,
    RenameResidue,
    DeleteResidues,
}

pub(super) struct OptionSpec {
    pub flag: &'static str,
    pub value: Option<&'static str>,
    pub detail: &'static str,
    pub required: bool,
}

const fn option(
    flag: &'static str,
    value: &'static str,
    detail: &'static str,
    required: bool,
) -> OptionSpec {
    OptionSpec {
        flag,
        value: Some(value),
        detail,
        required,
    }
}

const SELECTION: OptionSpec = option(
    "--selection",
    "EXPR",
    "Selection name or expression. Default: all.",
    false,
);

const BOND_SELECTION: OptionSpec = option(
    "--selection",
    "EXPR",
    "Select exactly two atoms in the named object.",
    true,
);
const BOND_ORDER: OptionSpec = option(
    "--order",
    "ORDER",
    "One of single, double, triple or aromatic.",
    true,
);

pub(super) struct Spec {
    pub kind: Kind,
    pub name: &'static str,
    pub positional: Option<(&'static str, &'static str)>,
    pub options: &'static [OptionSpec],
    pub summary: &'static str,
    pub result: &'static str,
    pub python: &'static str,
    pub example: &'static str,
}

pub(super) const COMMANDS: &[Spec] = &[
    Spec {
        kind: Kind::DeleteObject,
        name: "delete object",
        positional: Some(("OBJECT", "Exact object name.")),
        options: &[],
        summary: "Remove one named object.",
        result: "Reports the deleted object.",
        python: "delete_object(\"sample\")",
        example: "delete object sample",
    },
    Spec {
        kind: Kind::AddHydrogens,
        name: "h_add",
        positional: Some(("OBJECT", "Exact object name.")),
        options: &[option(
            "--selection",
            "EXPR",
            "Protein parent atoms to hydrogenate (default all).",
            false,
        )],
        summary: "Add missing hydrogens to standard protein residues in one inline frame using fixed protonation templates.",
        result: "Reports atom and residue totals. Existing coordinates are preserved.",
        python: "h_add(\"sample\", selection=\"chain A\")",
        example: "h_add sample --selection \"chain A\"",
    },
    Spec {
        kind: Kind::AddAtom,
        name: "atom add",
        positional: Some(("OBJECT", "Exact object name.")),
        options: &[
            option(
                "--selection",
                "EXPR",
                "Selection evaluated against the named object.",
                true,
            ),
            option("--name", "NAME", "Atom name.", true),
            option("--element", "SYMBOL", "Element symbol.", true),
            option("--position", "X,Y,Z", "Cartesian coordinates in Å.", true),
        ],
        summary: "Add an atom to a uniquely selected residue.",
        result: "Reports the remaining atom and residue totals.",
        python: "add_atom(\"sample\", selection=\"chain A and resi 10\", name=\"OXT\", element=\"O\", position=(1, 2, 3))",
        example: "atom add sample --selection \"chain A and resi 10\" --name OXT --element O --position 1,2,3",
    },
    Spec {
        kind: Kind::ChangeAtom,
        name: "atom set",
        positional: Some(("OBJECT", "Exact object name.")),
        options: &[
            option(
                "--selection",
                "EXPR",
                "Selection evaluated against the named object.",
                true,
            ),
            option("--name", "NAME", "New atom name.", false),
            option("--element", "SYMBOL", "New element symbol.", false),
            option(
                "--position",
                "X,Y,Z",
                "New Cartesian coordinates in Å.",
                false,
            ),
        ],
        summary: "Change one atom’s name, element or current-frame coordinates.",
        result: "Reports the remaining atom and residue totals.",
        python: "set_atom(\"sample\", selection=\"chain A and resi 10 and name CA\", position=(1, 2, 3))",
        example: "atom set sample --selection \"chain A and resi 10 and name CA\" --position 1,2,3",
    },
    Spec {
        kind: Kind::DeleteAtoms,
        name: "atom delete",
        positional: Some(("OBJECT", "Exact object name.")),
        options: &[option(
            "--selection",
            "EXPR",
            "Selection evaluated against the named object.",
            true,
        )],
        summary: "Delete selected atoms and bonds incident to them.",
        result: "Reports the remaining atom and residue totals.",
        python: "delete_atoms(\"sample\", selection=\"elem H\")",
        example: "atom delete sample --selection \"elem H\"",
    },
    Spec {
        kind: Kind::AddBond,
        name: "bond add",
        positional: Some(("OBJECT", "Exact object name.")),
        options: &[BOND_SELECTION, BOND_ORDER],
        summary: "Add a covalent bond between two selected atoms.",
        result: "Reports the atom and residue totals.",
        python: "add_bond(\"sample\", selection=\"chain A and resi 10 and name C+OXT\", order=\"single\")",
        example: "bond add sample --selection \"chain A and resi 10 and name C+OXT\" --order single",
    },
    Spec {
        kind: Kind::SetBond,
        name: "bond set",
        positional: Some(("OBJECT", "Exact object name.")),
        options: &[BOND_SELECTION, BOND_ORDER],
        summary: "Set the order of an existing covalent bond.",
        result: "Reports the atom and residue totals.",
        python: "set_bond(\"sample\", selection=\"chain A and resi 10 and name C+OXT\", order=\"double\")",
        example: "bond set sample --selection \"chain A and resi 10 and name C+OXT\" --order double",
    },
    Spec {
        kind: Kind::DeleteBond,
        name: "bond delete",
        positional: Some(("OBJECT", "Exact object name.")),
        options: &[BOND_SELECTION],
        summary: "Delete the bond between two selected atoms.",
        result: "Reports the atom and residue totals.",
        python: "delete_bond(\"sample\", selection=\"chain A and resi 10 and name C+OXT\")",
        example: "bond delete sample --selection \"chain A and resi 10 and name C+OXT\"",
    },
    Spec {
        kind: Kind::AddResidue,
        name: "residue add",
        positional: Some(("OBJECT", "Exact object name.")),
        options: &[
            option("--chain", "ID", "Author chain identifier.", true),
            option("--number", "N", "Author residue number.", true),
            option(
                "--insertion",
                "CODE",
                "Optional residue insertion code.",
                false,
            ),
            option("--name", "NAME", "Residue name.", true),
            option("--atom-name", "NAME", "Name of the first atom.", true),
            option("--element", "SYMBOL", "Element symbol.", true),
            option("--position", "X,Y,Z", "Cartesian coordinates in Å.", true),
        ],
        summary: "Add a residue with its first atom. Create the named chain if needed.",
        result: "Reports the remaining atom and residue totals.",
        python: "add_residue(\"sample\", chain=\"A\", number=101, name=\"GLY\", atom_name=\"CA\", element=\"C\", position=(1, 2, 3))",
        example: "residue add sample --chain A --number 101 --name GLY --atom-name CA --element C --position 1,2,3",
    },
    Spec {
        kind: Kind::RenameResidue,
        name: "residue rename",
        positional: Some(("OBJECT", "Exact object name.")),
        options: &[
            option(
                "--selection",
                "EXPR",
                "Selection evaluated against the named object.",
                true,
            ),
            option("--name", "NAME", "Residue name.", true),
        ],
        summary: "Change the name of one selected residue.",
        result: "Reports the remaining atom and residue totals.",
        python: "rename_residue(\"sample\", selection=\"chain A and resi 10\", name=\"ALA\")",
        example: "residue rename sample --selection \"chain A and resi 10\" --name ALA",
    },
    Spec {
        kind: Kind::DeleteResidues,
        name: "residue delete",
        positional: Some(("OBJECT", "Exact object name.")),
        options: &[option(
            "--selection",
            "EXPR",
            "Selection evaluated against the named object.",
            true,
        )],
        summary: "Delete every residue touched by the selection and its atoms and bonds.",
        result: "Reports the remaining atom and residue totals.",
        python: "delete_residues(\"sample\", selection=\"resn HOH\")",
        example: "residue delete sample --selection \"resn HOH\"",
    },
    Spec {
        kind: Kind::Load,
        name: "load",
        positional: Some((
            "PATH",
            "Local structure file. In scripts, paths are relative to the script directory.",
        )),
        options: &[
            option(
                "--name",
                "NAME",
                "Object name. Defaults to the file stem.",
                false,
            ),
            OptionSpec {
                flag: "--replace",
                value: None,
                detail: "Replace an object with the same name. Default: off.",
                required: false,
            },
        ],
        summary: "Load the first coordinate-bearing record.",
        result: "Object name, atom, bond and frame totals, source record and diagnostics.",
        python: "load(path, *, name=None, replace=False)",
        example: "load \"1crn.pdb\" --name crambin",
    },
    Spec {
        kind: Kind::Select,
        name: "select",
        positional: Some((
            "NAME",
            "Name to assign or update. Reserved selection keywords are excluded.",
        )),
        options: &[option(
            "--expr",
            "EXPR",
            "Selection expression, quoted when it contains spaces.",
            true,
        )],
        summary: "Save a selection by atom identity.",
        result: "Number of selected atoms.",
        python: "select(name, *, expr)",
        example: "select trace --expr \"object crambin and chain A and name CA\"",
    },
    Spec {
        kind: Kind::Count,
        name: "count",
        positional: None,
        options: &[SELECTION],
        summary: "Count selected members, including atoms with missing coordinates.",
        result: "Number of atoms.",
        python: "count(*, selection=None)",
        example: "count --selection trace",
    },
    Spec {
        kind: Kind::Show,
        name: "show",
        positional: Some((
            "REP",
            "sticks, spheres or cartoon. Cartoon applies to complete residues.",
        )),
        options: &[SELECTION],
        summary: "Enable a representation for a selection.",
        result: "Number of affected atoms after expanding cartoon selections to residues.",
        python: "show(rep, *, selection=None)",
        example: "show sticks --selection \"object crambin\"",
    },
    Spec {
        kind: Kind::Hide,
        name: "hide",
        positional: Some((
            "REP",
            "sticks, spheres or cartoon. Cartoon applies to complete residues.",
        )),
        options: &[SELECTION],
        summary: "Disable a representation for a selection.",
        result: "Number of affected atoms after expanding cartoon selections to residues.",
        python: "hide(rep, *, selection=None)",
        example: "hide cartoon --selection \"object crambin\"",
    },
    Spec {
        kind: Kind::Color,
        name: "color",
        positional: Some((
            "COLOR",
            "Named color, element, chain, or r,g,b (finite components from 0 to 1).",
        )),
        options: &[SELECTION],
        summary: "Set colors for selected atoms.",
        result: "Number of affected atoms.",
        python: "color(color, *, selection=None)",
        example: "color cyan --selection trace",
    },
    Spec {
        kind: Kind::Frame,
        name: "frame",
        positional: Some((
            "N",
            "Integer frame number from 1 to the object's frame count.",
        )),
        options: &[option(
            "--object",
            "NAME",
            "Object named at load time.",
            true,
        )],
        summary: "Set an object's active frame.",
        result: "One-based frame number.",
        python: "frame(number, *, object_name)",
        example: "frame 1 --object crambin",
    },
    Spec {
        kind: Kind::Distance,
        name: "measure distance",
        positional: None,
        options: &[
            option(
                "--from",
                "EXPR",
                "First endpoint. Must match one atom with coordinates.",
                true,
            ),
            option(
                "--to",
                "EXPR",
                "Second endpoint. Must match one atom with coordinates.",
                true,
            ),
        ],
        summary: "Measure Cartesian distance between two atoms in the active frames.",
        result: "Distance in ångströms (Å).",
        python: "distance(*, start, end)",
        example: "measure distance --from \"resi 1 and name CA\" --to \"resi 2 and name CA\"",
    },
    Spec {
        kind: Kind::Reinitialize,
        name: "reinitialize",
        positional: None,
        options: &[
            option(
                "--scope",
                "NAME",
                "everything (default, clears session), settings, style, camera, colors, representations or selections.",
                false,
            ),
            option(
                "--target",
                "EXPR",
                "Object or selection for style, colors or representations.",
                false,
            ),
        ],
        summary: "Reset the session or restore selected defaults.",
        result: "Reset scope.",
        python: "reinitialize(scope='everything', target=None)",
        example: "reinitialize --scope colors --target trace",
    },
    Spec {
        kind: Kind::Fit,
        name: "view fit",
        positional: None,
        options: &[SELECTION],
        summary: "Frame the selected coordinates in the active frames.",
        result: "Number of atoms with coordinates used to fit the camera.",
        python: "fit(*, selection=None)",
        example: "view fit --selection trace",
    },
    Spec {
        kind: Kind::Projection,
        name: "view projection",
        positional: Some(("MODE", "perspective (default) or orthographic.")),
        options: &[],
        summary: "Set the camera projection.",
        result: "Active projection mode.",
        python: "projection(mode)",
        example: "view projection orthographic",
    },
    Spec {
        kind: Kind::ExportPng,
        name: "export png",
        positional: Some((
            "PATH",
            "PNG destination. In scripts, paths are relative to the script directory.",
        )),
        options: &[
            option("--width", "N", "Image width in pixels.", true),
            option("--height", "N", "Image height in pixels.", true),
            option(
                "--aa",
                "N",
                "Samples per pixel: 1 (default), 4 or 16.",
                false,
            ),
            option(
                "--ao",
                "on|off",
                "Screen-space ambient occlusion (default off).",
                false,
            ),
        ],
        summary: "Render the scene with wgpu to a PNG at the requested pixel size.",
        result: "Path, dimensions and actual GPU backend.",
        python: "png(path, *, width, height, aa=1, ao=False)",
        example: "export png crambin.png --width 641 --height 480",
    },
    Spec {
        kind: Kind::ExportImage,
        name: "export image",
        positional: Some((
            "PATH",
            "Output filename ending in .png, .jpg, .jpeg, .tif, .tiff, .svg or .pdf.",
        )),
        options: &[
            option(
                "--width",
                "N",
                "Pixel width, paired with --height. Default size 2400 by 1600.",
                false,
            ),
            option("--height", "N", "Pixel height.", false),
            option(
                "--width-mm",
                "W",
                "Physical width, paired with --height-mm instead of pixel dimensions.",
                false,
            ),
            option("--height-mm", "H", "Physical height in millimetres.", false),
            option("--dpi", "N", "Pixels per inch (default 300).", false),
            option(
                "--bg",
                "COLOR",
                "white, black, #RRGGBB or transparent. JPEG defaults to white and requires opaque color.",
                false,
            ),
            option("--quality", "N", "JPEG only, 1 to 100 (default 95).", false),
            option(
                "--aa",
                "N",
                "Samples per pixel: 1 (default), 4 or 16.",
                false,
            ),
            option(
                "--ao",
                "on|off",
                "Screen-space ambient occlusion (default off).",
                false,
            ),
            option(
                "--shadows",
                "on|off",
                "Screen-space contact shadows (default off).",
                false,
            ),
        ],
        summary: "Render a molecular image. The filename selects the format.",
        result: "Path, dimensions and rendering backend.",
        python: "image(path, *, width=None, height=None, width_mm=None, height_mm=None, dpi=300, bg=None, quality=None, aa=1, ao=False, shadows=False)",
        example: "export image figure.tiff --width-mm 180 --height-mm 120 --dpi 600 --aa 4",
    },
];

impl Spec {
    pub fn usage(&self) -> String {
        let mut parts = vec![self.name.to_owned()];
        if let Some((name, _)) = self.positional {
            parts.push(name.to_owned());
        }
        for option in self.options {
            let term = option.value.map_or_else(
                || option.flag.to_owned(),
                |value| format!("{} {value}", option.flag),
            );
            parts.push(if option.required {
                term
            } else {
                format!("[{term}]")
            });
        }
        parts.join(" ")
    }

    pub fn parse<'a>(&self, args: &'a [String]) -> Result<Command<'a>, String> {
        let (argument, options) = self.parse_args(args)?;
        let value = |index: usize| options.get(index).copied().flatten();
        let required = |index: usize| value(index).unwrap_or_default();
        let edit = |edit| Command::Edit {
            object_name: argument,
            edit,
        };
        Ok(match self.kind {
            Kind::Reinitialize => parse_reset(value(0), value(1))?,
            Kind::DeleteObject => Command::DeleteObject {
                object_name: argument,
            },
            Kind::AddHydrogens => edit(StructureEdit::AddHydrogens {
                selection: value(0).unwrap_or("all"),
            }),
            Kind::AddAtom => edit(StructureEdit::AddAtom {
                selection: required(0),
                atom: atom(required(1), required(2), required(3))?,
            }),
            Kind::ChangeAtom => edit(StructureEdit::ChangeAtom {
                selection: required(0),
                name: value(1),
                element: value(2),
                position: value(3).map(position).transpose()?,
            }),
            Kind::DeleteAtoms => edit(StructureEdit::DeleteAtoms {
                selection: required(0),
            }),
            Kind::AddBond | Kind::SetBond | Kind::DeleteBond => edit(StructureEdit::Bond {
                selection: required(0),
                action: bond_edit(self.kind, required(1))?,
            }),
            Kind::AddResidue => edit(StructureEdit::AddResidue {
                chain: required(0),
                number: required(1).parse().map_err(|_| "invalid residue number")?,
                insertion: value(2),
                name: required(3),
                atom: atom(required(4), required(5), required(6))?,
            }),
            Kind::RenameResidue => edit(StructureEdit::RenameResidue {
                selection: required(0),
                name: required(1),
            }),
            Kind::DeleteResidues => edit(StructureEdit::DeleteResidues {
                selection: required(0),
            }),
            Kind::Load => Command::Load {
                path: Path::new(argument),
                name: value(0),
                replace: value(1).is_some(),
            },
            Kind::Select => Command::Select {
                name: argument,
                expression: required(0),
            },
            Kind::Count => Command::Count {
                selection: value(0),
            },
            Kind::Show | Kind::Hide => Command::Display {
                representation: ScriptRepresentation::parse(argument).ok_or_else(|| {
                    format!(
                        "unknown representation {argument:?}; expected sticks, spheres or cartoon"
                    )
                })?,
                selection: value(0),
                show: matches!(self.kind, Kind::Show),
            },
            Kind::Color => Command::Color {
                color: Color::parse(argument).map_err(|error| error.to_string())?,
                selection: value(0),
            },
            Kind::Frame => Command::Frame {
                object_name: required(0),
                number: argument
                    .parse::<usize>()
                    .ok()
                    .filter(|number| *number > 0)
                    .ok_or_else(|| format!("frame {argument:?} must be a positive integer"))?,
            },
            Kind::Fit => Command::Fit {
                selection: value(0),
            },
            Kind::Projection => Command::Projection {
                mode: ProjectionMode::parse(argument).ok_or_else(|| {
                    format!("unknown projection {argument:?}, expected perspective or orthographic")
                })?,
            },
            Kind::ExportImage => parse_image(Path::new(argument), &options)?,
            Kind::ExportPng => Command::ExportPng {
                path: Path::new(argument),
                width: pixels(required(0), "--width")?,
                height: pixels(required(1), "--height")?,
                quality: png_quality(value(2), value(3))?,
            },
            Kind::Distance => Command::Distance {
                start: required(0),
                end: required(1),
            },
        })
    }
    fn parse_args<'a>(
        &self,
        args: &'a [String],
    ) -> Result<(&'a str, Vec<Option<&'a str>>), String> {
        let mut options = vec![None; self.options.len()];
        let mut positional = None;
        let mut args = args.iter().map(String::as_str);
        while let Some(value) = args.next() {
            if value.starts_with("--") {
                let index = self
                    .options
                    .iter()
                    .position(|option| option.flag == value)
                    .ok_or_else(|| format!("unknown option {value}"))?;
                if options[index].is_some() {
                    return Err(format!("duplicate option {value}"));
                }
                options[index] = Some(if self.options[index].value.is_some() {
                    args.next()
                        .filter(|value| !value.starts_with("--"))
                        .ok_or_else(|| format!("missing value for {value}"))?
                } else {
                    value
                });
            } else if self.positional.is_none() || positional.replace(value).is_some() {
                return Err(format!("unexpected argument {value:?}"));
            }
        }
        if let Some((name, _)) = self.positional
            && positional.is_none()
        {
            return Err(format!("missing {name}"));
        }
        for (option, value) in self.options.iter().zip(&options) {
            if option.required && value.is_none() {
                return Err(format!("missing {}", option.flag));
            }
        }
        Ok((positional.unwrap_or_default(), options))
    }
}

fn parse_reset<'a>(scope: Option<&str>, target: Option<&'a str>) -> Result<Command<'a>, String> {
    Ok(Command::Reinitialize {
        scope: super::super::ResetScope::parse(scope.unwrap_or("everything"), target)?,
        target,
    })
}

fn parse_image<'a>(path: &'a Path, options: &[Option<&str>]) -> Result<Command<'a>, String> {
    use crate::commands::Figure;
    let dpi = options[4]
        .unwrap_or("300")
        .parse()
        .map_err(|_| "invalid --dpi")?;
    let mm = |s: &str| Figure::pixels(s.parse().map_err(|_| "invalid millimetres")?, dpi);
    let size = match options[..4] {
        [None, None, None, None] => [2400, 1600],
        [Some(w), Some(h), None, None] => [pixels(w, "--width")?, pixels(h, "--height")?],
        [None, None, Some(w), Some(h)] => [mm(w)?, mm(h)?],
        [Some(_), None, None, None] => return Err("missing --height".into()),
        [None, Some(_), None, None] => return Err("missing --width".into()),
        _ => {
            return Err("provide either --width and --height or --width-mm and --height-mm".into());
        }
    };
    let quality = options[6]
        .map(str::parse)
        .transpose()
        .map_err(|_| "invalid --quality")?;
    let mut sampling = png_quality(options[7], options[8])?;
    sampling.shadows = match options[9].unwrap_or("off") {
        "on" => true,
        "off" => false,
        _ => return Err("--shadows expects on or off".into()),
    };
    let figure = Figure::new(path, size, sampling, dpi, options[5], quality)?;
    Ok(Command::ExportImage { path, figure })
}

fn png_quality(aa: Option<&str>, ao: Option<&str>) -> Result<crate::commands::PngQuality, String> {
    let samples = aa
        .unwrap_or("1")
        .parse()
        .map_err(|_| "--aa expects 1, 4 or 16")?;
    let occlusion = match ao.unwrap_or("off") {
        "on" => true,
        "off" => false,
        _ => return Err("--ao expects on or off".into()),
    };
    crate::commands::PngQuality::new(samples, occlusion)
}

fn bond_edit(kind: Kind, input: &str) -> Result<BondEdit, String> {
    if matches!(kind, Kind::DeleteBond) {
        return Ok(BondEdit::Delete);
    }
    let order = parse_bond_order(input).map_err(|error| error.to_string())?;
    Ok(if matches!(kind, Kind::AddBond) {
        BondEdit::Add(order)
    } else {
        BondEdit::SetOrder(order)
    })
}

fn pixels(input: &str, flag: &str) -> Result<u32, String> {
    input
        .parse::<u32>()
        .ok()
        .filter(|&size| size > 0)
        .ok_or_else(|| format!("{flag} must be a positive pixel count"))
}

fn atom<'a>(name: &'a str, element: &'a str, xyz: &str) -> Result<AtomInput<'a>, String> {
    Ok(AtomInput {
        name,
        element,
        position: position(xyz)?,
    })
}

fn position(input: &str) -> Result<[f64; 3], String> {
    let invalid =
        || format!("invalid position {input:?}; expected three finite Å coordinates X,Y,Z");
    let coordinates = input
        .split(',')
        .map(str::parse::<f64>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| invalid())?;
    match coordinates.as_slice() {
        &[x, y, z] if [x, y, z].into_iter().all(f64::is_finite) => Ok([x, y, z]),
        _ => Err(invalid()),
    }
}
