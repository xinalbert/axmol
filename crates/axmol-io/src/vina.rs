//! Prepare `AutoDock` Vina PDBQT input files using an installed Meeko CLI.

use std::{
    error::Error,
    fmt,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
};

use crate::{
    FileImportError, PdbVariantImportError, StructureExportError,
    export::write_output,
    file::{inner_extension, read_structure_bytes},
    import_pdbqt_text,
};

/// Meeko executable paths for ligand and rigid receptor preparation.
#[derive(Debug, Clone)]
pub struct Meeko {
    ligand: PathBuf,
    receptor: PathBuf,
}

impl Default for Meeko {
    /// Finds the standard Meeko scripts on PATH when a preparation is run.
    fn default() -> Self {
        Self::new("mk_prepare_ligand.py", "mk_prepare_receptor.py")
    }
}

impl Meeko {
    /// Selects explicit Meeko executables, such as the scripts in a Conda environment.
    pub fn new(ligand: impl Into<PathBuf>, receptor: impl Into<PathBuf>) -> Self {
        Self {
            ligand: ligand.into(),
            receptor: receptor.into(),
        }
    }

    /// Prepares a single 3D SDF or MOL2 ligand with explicit hydrogen atoms.
    /// Input may be gzip-compressed. Returns the number of written PDBQT atoms.
    ///
    /// # Errors
    /// Returns an error for invalid paths, preparation or validation failures,
    /// or a write failure. On failure the destination file is preserved.
    pub fn prepare_ligand(
        &self,
        input: impl AsRef<Path>,
        output: impl AsRef<Path>,
    ) -> Result<usize, PreparationError> {
        self.prepare(Role::Ligand, input.as_ref(), output.as_ref())
    }

    /// Prepares a rigid receptor from a single PDB model with complete heavy atoms.
    /// Input may be gzip-compressed. Returns the number of written PDBQT atoms.
    ///
    /// # Errors
    /// Returns an error for invalid paths, preparation or validation failures,
    /// or a write failure. On failure the destination file is preserved.
    pub fn prepare_rigid_receptor(
        &self,
        input: impl AsRef<Path>,
        output: impl AsRef<Path>,
    ) -> Result<usize, PreparationError> {
        self.prepare(Role::RigidReceptor, input.as_ref(), output.as_ref())
    }

    fn prepare(&self, role: Role, input: &Path, output: &Path) -> Result<usize, PreparationError> {
        if !output
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdbqt"))
        {
            return Err(PreparationError::Invalid(
                "expected an uncompressed .pdbqt destination",
            ));
        }
        let extension = inner_extension(input)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let (program, input_flag, output_flag, input_name) = match (role, extension.as_str()) {
            (Role::Ligand, "sdf") => (&self.ligand, "-i", "-o", "ligand.sdf"),
            (Role::Ligand, "mol2") => (&self.ligand, "-i", "-o", "ligand.mol2"),
            (Role::RigidReceptor, "pdb" | "ent") => {
                (&self.receptor, "--read_pdb", "-p", "receptor.pdb")
            }
            (Role::Ligand, _) => {
                return Err(PreparationError::Invalid(
                    "expected .sdf or .mol2 ligand input (optional .gz)",
                ));
            }
            (Role::RigidReceptor, _) => {
                return Err(PreparationError::Invalid(
                    "expected .pdb or .ent receptor input (optional .gz)",
                ));
            }
        };
        let bytes = read_structure_bytes(input, &|| false).map_err(PreparationError::Input)?;
        let text = std::str::from_utf8(&bytes)
            .map_err(|source| PreparationError::Input(FileImportError::InvalidText(source)))?;
        validate_single_input(role, &extension, text)?;
        let staging = tempfile::tempdir()?;
        let staged_input = staging.path().join(input_name);
        let staged_output = staging.path().join("prepared.pdbqt");
        fs::write(&staged_input, bytes)?;
        run_backend(
            Command::new(program)
                .arg(input_flag)
                .arg(staged_input)
                .arg(output_flag)
                .arg(&staged_output),
            &staged_output,
        )?;
        let prepared = read_structure_bytes(&staged_output, &|| false)
            .map_err(PreparationError::PreparedFile)?;
        let atom_count = validate_prepared(role, &prepared)?;
        write_output(output, false, |writer| Ok(writer.write_all(&prepared)?))
            .map_err(PreparationError::Output)?;
        Ok(atom_count)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Ligand,
    RigidReceptor,
}

fn validate_single_input(role: Role, extension: &str, text: &str) -> Result<(), PreparationError> {
    let mut lines = text.lines();
    // Meeko can skip invalid input records and still write a later valid ligand.
    // Inspect the delimiters before RDKit attempts to parse the chemistry.
    let extra_record = match (role, extension) {
        (Role::Ligand, "sdf") => {
            lines.find(|line| line.starts_with("$$$$")).is_some()
                && lines.any(|line| !line.trim().is_empty())
        }
        (Role::Ligand, _) => lines
            .filter(|line| line.contains("@<TRIPOS>MOLECULE"))
            .nth(1)
            .is_some(),
        (Role::RigidReceptor, _) => lines
            .filter(|line| line.starts_with("MODEL "))
            .nth(1)
            .is_some(),
    };
    if extra_record {
        return Err(PreparationError::Invalid(match role {
            Role::Ligand => "ligand preparation requires a single input molecule",
            Role::RigidReceptor => "rigid receptor preparation requires a single PDB model",
        }));
    }
    Ok(())
}

fn validate_prepared(role: Role, bytes: &[u8]) -> Result<usize, PreparationError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|source| PreparationError::PreparedFile(FileImportError::InvalidText(source)))?;
    let parsed = import_pdbqt_text(text).map_err(PreparationError::InvalidPdbqt)?;
    let [structure] = parsed.structures() else {
        return Err(PreparationError::Invalid(
            "Meeko must produce exactly one PDBQT record",
        ));
    };
    match (role, structure.pdbqt_torsion_trees()) {
        (Role::Ligand, [tree])
            if tree.flexible_residue.is_none()
                && !tree.root_atoms.is_empty()
                && tree.torsional_degrees.is_some() => {}
        (Role::RigidReceptor, []) => {}
        (Role::Ligand, _) => {
            return Err(PreparationError::Invalid(
                "prepared ligand requires a single ROOT tree and TORSDOF",
            ));
        }
        (Role::RigidReceptor, _) => {
            return Err(PreparationError::Invalid(
                "prepared rigid receptor contains torsion records",
            ));
        }
    }
    Ok(structure.topology().atom_count())
}

fn diagnostic_tail(log: &mut File) -> String {
    const LIMIT: u64 = 8192;
    let mut bytes = Vec::new();
    if let Ok(len) = log.metadata().map(|metadata| metadata.len())
        && log.seek(SeekFrom::Start(len.saturating_sub(LIMIT))).is_ok()
    {
        let _ = log.take(LIMIT).read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

fn run_backend(command: &mut Command, output: &Path) -> Result<(), PreparationError> {
    let program = PathBuf::from(command.get_program());
    let mut log = tempfile::tempfile()?;
    let status = command
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log.try_clone()?)
        .status()
        .map_err(|source| PreparationError::Start {
            program: program.clone(),
            source,
        })?;
    if !status.success() || !output.is_file() {
        return Err(PreparationError::Backend {
            program,
            status,
            details: diagnostic_tail(&mut log),
        });
    }
    Ok(())
}

/// Failure during Meeko PDBQT preparation.
#[derive(Debug)]
pub enum PreparationError {
    Invalid(&'static str),
    Input(FileImportError),
    PreparedFile(FileImportError),
    InvalidPdbqt(PdbVariantImportError),
    Staging(io::Error),
    Start {
        program: PathBuf,
        source: io::Error,
    },
    Backend {
        program: PathBuf,
        status: ExitStatus,
        details: String,
    },
    Output(StructureExportError),
}

impl fmt::Display for PreparationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(reason) => f.write_str(reason),
            Self::Input(source) => write!(f, "could not read preparation input: {source}"),
            Self::PreparedFile(source) => write!(f, "could not read Meeko PDBQT: {source}"),
            Self::InvalidPdbqt(source) => write!(f, "Meeko produced invalid PDBQT: {source}"),
            Self::Staging(source) => write!(f, "could not stage Meeko preparation: {source}"),
            Self::Start { program, source } => write!(
                f,
                "could not start Meeko script {}: {source}",
                program.display()
            ),
            Self::Backend {
                program,
                status,
                details,
            } => {
                write!(
                    f,
                    "Meeko script {} did not produce PDBQT ({status})",
                    program.display()
                )?;
                if !details.is_empty() {
                    write!(f, ": {details}")?;
                }
                Ok(())
            }
            Self::Output(source) => write!(f, "could not write prepared PDBQT: {source}"),
        }
    }
}

impl Error for PreparationError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Input(source) | Self::PreparedFile(source) => Some(source),
            Self::Staging(source) | Self::Start { source, .. } => Some(source),
            Self::InvalidPdbqt(source) => Some(source),
            Self::Output(source) => Some(source),
            _ => None,
        }
    }
}

impl From<io::Error> for PreparationError {
    fn from(source: io::Error) -> Self {
        Self::Staging(source)
    }
}
