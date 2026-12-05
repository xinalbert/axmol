//! Adapter for the fixed-column output from mkdssp 4.

use std::{
    collections::{BTreeMap, HashSet},
    fmt::Write as _,
    fs::File,
    io::{ErrorKind, Read as _},
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use axmol_core::{CoordinateFrame, PositionAngstrom, ResidueKey, Topology};
use axmol_io::SecondaryStructureKind;

use super::{Annotation, choose_guide, index, protein_atom_slots, protein_chains, sort_chain};

const CHAIN_IDS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
const MAX_OUTPUT: usize = 8 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Code(u8);

impl Code {
    fn parse(value: u8) -> Result<Self, String> {
        match value {
            b'H' | b'G' | b'I' | b'B' | b'E' | b'T' | b'S' | b'P' | b' ' => Ok(Self(value)),
            _ => Err(format!("unknown DSSP code {:?}", char::from(value))),
        }
    }

    fn shape(self) -> Option<SecondaryStructureKind> {
        match self.0 {
            b'H' | b'G' | b'I' | b'P' => Some(SecondaryStructureKind::Helix),
            b'B' | b'E' => Some(SecondaryStructureKind::Strand),
            _ => None,
        }
    }
}

#[derive(Debug)]
enum ResidueState {
    NonProtein,
    MissingBackbone,
    Complete {
        alt: Option<String>,
        code: Option<Code>,
    },
}

pub(crate) struct Assignment {
    pub(crate) version: String,
    states: Vec<ResidueState>,
    segments: Vec<Vec<usize>>,
}

impl Assignment {
    pub(crate) fn assigned_count(&self) -> usize {
        self.states
            .iter()
            .filter(|state| matches!(state, ResidueState::Complete { code: Some(_), .. }))
            .count()
    }

    pub(crate) fn describe(&self, key: ResidueKey) -> Option<String> {
        match &self.states[index(key)] {
            ResidueState::NonProtein => None,
            ResidueState::MissingBackbone => Some("missing backbone".into()),
            ResidueState::Complete { alt, code } => {
                let code = match code {
                    Some(Code(b' ')) => "coil".into(),
                    Some(Code(code)) => char::from(*code).to_string(),
                    None => "unassigned".into(),
                };
                Some(match alt {
                    Some(alt) => format!("{code} (alt {alt})"),
                    None => code,
                })
            }
        }
    }

    pub(super) fn annotate(&self, shapes: &mut [Option<Annotation>]) {
        let mut segment = 0;
        for chain in &self.segments {
            let mut previous: Option<(usize, SecondaryStructureKind)> = None;
            for &slot in chain {
                let shape = match self.states[slot] {
                    ResidueState::Complete {
                        code: Some(code), ..
                    } => code.shape(),
                    _ => None,
                };
                if let Some(kind) = shape {
                    if let Some((previous_slot, previous_kind)) = previous
                        && previous_kind == kind
                        && let Some(annotation) = &mut shapes[previous_slot]
                    {
                        annotation.last = false;
                    } else {
                        segment += 1;
                    }
                    shapes[slot] = Some(Annotation {
                        kind,
                        segment,
                        last: true,
                    });
                }
                previous = shape.map(|kind| (slot, kind));
            }
        }
    }
}

struct Input {
    pdb: String,
    residues: BTreeMap<(u8, usize), usize>,
    states: Vec<ResidueState>,
    segments: Vec<Vec<usize>>,
}

impl Input {
    fn new(
        topology: &Topology,
        frame: &CoordinateFrame,
        terminated: &[ResidueKey],
    ) -> Result<Self, String> {
        let mut input = Self {
            // The PDB reader requires a CRYST1 record. DSSP uses Cartesian distances.
            pdb: concat!(
                "HEADER    AXMOL COORDINATE FRAME\n",
                "CRYST1    1.000    1.000    1.000  90.00  90.00  90.00 P 1           1\n",
            )
            .into(),
            residues: BTreeMap::new(),
            states: topology
                .residues()
                .iter()
                .map(|_| ResidueState::NonProtein)
                .collect(),
            segments: Vec::new(),
        };
        let atoms = protein_atom_slots(topology);
        let terminated: HashSet<_> = terminated.iter().copied().collect();
        let position = |slot: usize| {
            topology
                .atom_index(topology.atoms()[slot].key())
                .and_then(|i| frame.position(i))
        };
        for residues in protein_chains(topology).values_mut() {
            sort_chain(residues);
            let mut previous = None;
            for residue in residues {
                let slot = index(residue.key());
                let complete = choose_guide(&atoms[slot], frame, true).and_then(|guide| {
                    Some((
                        [
                            position(guide.n?)?,
                            position(guide.ca)?,
                            position(guide.c?)?,
                            position(guide.o?)?,
                        ],
                        guide.alt,
                    ))
                });
                let Some((positions, alt)) = complete else {
                    input.states[slot] = ResidueState::MissingBackbone;
                    previous = None;
                    continue;
                };
                let continuous = previous.is_some_and(
                    |(carbon, previous_alt): (PositionAngstrom, Option<&str>)| {
                        !matches!((previous_alt, alt), (Some(a), Some(b)) if a != b)
                            && (0.81..=3.61).contains(&distance_squared(carbon, positions[0]))
                    },
                );
                if !continuous {
                    input.end_segment()?;
                    input.segments.push(Vec::new());
                }
                input.write_residue(&residue.name().to_ascii_uppercase(), slot, alt, positions)?;
                previous = (!terminated.contains(&residue.key())).then_some((positions[2], alt));
            }
        }
        input.end_segment()?;
        input.pdb.push_str("END\n");
        Ok(input)
    }

    fn end_segment(&mut self) -> Result<(), String> {
        if self.segments.is_empty() {
            return Ok(());
        }
        let serial = self.residues.len() * 4 + self.segments.len();
        // The preceding line is the last O ATOM row written by write_residue.
        // A bare TER can cause mkdssp's PDB reader to drop the next residue.
        let residue_columns = self
            .pdb
            .lines()
            .next_back()
            .and_then(|line| line.get(17..26))
            .ok_or("DSSP PDB segment has no terminal residue")?
            .to_owned();
        writeln!(self.pdb, "TER   {serial:5}      {residue_columns}").map_err(|err| err.to_string())
    }

    fn write_residue(
        &mut self,
        name: &str,
        slot: usize,
        alt: Option<&str>,
        positions: [PositionAngstrom; 4],
    ) -> Result<(), String> {
        let chain = CHAIN_IDS
            .get(self.segments.len() - 1)
            .copied()
            .ok_or("DSSP PDB input supports at most 62 continuous peptide segments")?;
        let serial = self.residues.len() * 4 + self.segments.len();
        let segment = self
            .segments
            .last_mut()
            .ok_or("missing DSSP peptide segment")?;
        let sequence = segment.len() + 1;
        // Leave room for the three remaining atoms and the segment's TER.
        if sequence > 9_999 || serial + 4 > 99_999 {
            return Err("DSSP input exceeds the PDB residue or atom-number range".into());
        }
        if name.len() != 3
            || !name
                .bytes()
                .all(|v| v.is_ascii_uppercase() || v.is_ascii_digit())
        {
            return Err(format!("invalid DSSP PDB component name {name:?}"));
        }
        for (offset, ((atom, element), xyz)) in
            [(" N  ", 'N'), (" CA ", 'C'), (" C  ", 'C'), (" O  ", 'O')]
                .into_iter()
                .zip(positions)
                .enumerate()
        {
            let [x, y, z] = xyz.map(|n| format!("{n:8.3}"));
            if [&x, &y, &z].into_iter().any(|value| value.len() != 8) {
                return Err("coordinate outside the DSSP PDB field range (Å)".into());
            }
            let chain = char::from(chain);
            writeln!(self.pdb,
                "ATOM  {:5} {atom} {name} {chain}{sequence:4}    {x}{y}{z}  1.00  0.00          {element:>2}",
                serial + offset).map_err(|err| err.to_string())?;
        }
        self.residues.insert((chain, sequence), slot);
        self.states[slot] = ResidueState::Complete {
            alt: alt.map(str::to_owned),
            code: None,
        };
        segment.push(slot);
        Ok(())
    }

    fn read_result(mut self, text: &str) -> Result<Assignment, String> {
        let mut lines = text.lines();
        let version = lines
            .next()
            .and_then(|line| line.split_once("version "))
            .and_then(|(_, rest)| rest.split_whitespace().next())
            .ok_or("mkdssp output has no version header")?;
        let header = lines
            .by_ref()
            .any(|line| line.trim_start().starts_with("#  RESIDUE AA STRUCTURE"));
        if !header {
            return Err("mkdssp output has no residue table".into());
        }
        for row in lines.filter(|line| !line.trim().is_empty()) {
            let bytes = row.as_bytes();
            if bytes.get(13) == Some(&b'!') {
                continue;
            }
            let sequence = row
                .get(5..10)
                .and_then(|field| field.trim().parse().ok())
                .ok_or("invalid residue number in mkdssp output")?;
            let chain = *bytes.get(11).ok_or("truncated mkdssp residue row")?;
            let code = Code::parse(*bytes.get(16).ok_or("truncated mkdssp residue row")?)?;
            let slot = *self
                .residues
                .get(&(chain, sequence))
                .ok_or("unknown residue in mkdssp output")?;
            if let ResidueState::Complete {
                code: assignment, ..
            } = &mut self.states[slot]
                && assignment.replace(code).is_some()
            {
                return Err("duplicate residue in mkdssp output".into());
            }
        }
        Ok(Assignment {
            version: version.to_owned(),
            states: self.states,
            segments: self.segments,
        })
    }
}

fn distance_squared(a: PositionAngstrom, b: PositionAngstrom) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum()
}

pub(crate) fn calculate(
    program: &Path,
    topology: &Topology,
    frame: &CoordinateFrame,
    terminated: &[ResidueKey],
    cancelled: &AtomicBool,
) -> Result<Assignment, String> {
    let input = Input::new(topology, frame, terminated)?;
    if input.residues.is_empty() {
        return Ok(Assignment {
            version: "not run".into(),
            states: input.states,
            segments: input.segments,
        });
    }
    let output = run_mkdssp(program, &input.pdb, cancelled)?;
    input.read_result(&output)
}

fn run_mkdssp(program: &Path, pdb_content: &str, cancelled: &AtomicBool) -> Result<String, String> {
    let work = tempfile::tempdir().map_err(|err| err.to_string())?;
    let pdb = work.path().join("frame.pdb");
    let output = work.path().join("frame.dssp");
    let diagnostics = work.path().join("diagnostics");
    std::fs::write(&pdb, pdb_content).map_err(|err| err.to_string())?;
    let stderr = File::create(&diagnostics).map_err(|err| err.to_string())?;
    if cancelled.load(Ordering::Relaxed) {
        return Err("DSSP cancelled".into());
    }
    let mut child = Command::new(program)
        .arg("--output-format=dssp")
        .arg(pdb)
        .arg(&output)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr)
        .spawn()
        .map_err(|err| {
            let message = format!("cannot launch {}: {err}", program.display());
            if err.kind() == ErrorKind::NotFound {
                return format!(
                    "{message}. Start AXMol with mkdssp on PATH or set AXMOL_MKDSSP to its absolute path"
                );
            }
            message
        })?;
    let started = Instant::now();
    loop {
        let reason = match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(status)) => {
                let mut detail = String::new();
                if let Ok(file) = File::open(&diagnostics) {
                    let _ = file.take(4096).read_to_string(&mut detail);
                }
                detail.retain(|character| character != '\0');
                return Err(format!("mkdssp exited with {status}: {}", detail.trim()));
            }
            Ok(None) if cancelled.load(Ordering::Relaxed) => "DSSP cancelled",
            Ok(None) if started.elapsed() >= TIMEOUT => "mkdssp timed out after 30 seconds",
            Ok(None) => {
                thread::sleep(Duration::from_millis(15));
                continue;
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("cannot wait for mkdssp: {err}"));
            }
        };
        let _ = child.kill();
        let _ = child.wait();
        return Err(reason.into());
    }
    let mut text = String::new();
    File::open(output)
        .and_then(|file| file.take(MAX_OUTPUT as u64 + 1).read_to_string(&mut text))
        .map_err(|err| format!("cannot read mkdssp output: {err}"))?;
    if text.len() > MAX_OUTPUT {
        return Err("mkdssp output exceeds the 8 MiB limit".into());
    }
    Ok(text)
}

#[cfg(test)]
mod tests;
