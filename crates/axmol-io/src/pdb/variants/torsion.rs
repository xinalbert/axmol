use super::PdbConnection;

/// A directed rotatable bond and its immediate rigid group, in source serials.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "session", derive(serde::Serialize, serde::Deserialize))]
pub struct PdbqtBranch {
    /// Parent and child atom serials of the BRANCH axis, in that order.
    pub axis: [i32; 2],
    /// Atoms written directly inside this branch, excluding nested branches.
    pub atoms: Vec<i32>,
}

/// The torsion tree of a ligand or flexible residue in one PDBQT pose.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "session", derive(serde::Serialize, serde::Deserialize))]
pub struct PdbqtTorsionTree {
    /// Residue label from `BEGIN_RES`, when present.
    pub flexible_residue: Option<String>,
    /// Source serials of the atoms inside ROOT.
    pub root_atoms: Vec<i32>,
    /// Branches in source order. A parent group owns the first axis serial.
    pub branches: Vec<PdbqtBranch>,
    /// TORSDOF as supplied by the source file.
    pub torsional_degrees: Option<u32>,
}

#[derive(Default)]
pub(super) struct TorsionReader {
    pub(super) trees: Vec<PdbqtTorsionTree>,
    pub(super) connections: Vec<PdbConnection>,
    current: PdbqtTorsionTree,
    root_started: bool,
    root_open: bool,
    stack: Vec<usize>,
}

impl TorsionReader {
    pub(super) fn has_records(&self) -> bool {
        self.root_started
            || self.current.flexible_residue.is_some()
            || self.current.torsional_degrees.is_some()
            || !self.trees.is_empty()
    }

    pub(super) fn add_atom(&mut self, serial: i32) -> Result<(), &'static str> {
        if self.root_open {
            self.current.root_atoms.push(serial);
        } else if let Some(index) = self.stack.last().copied() {
            self.current.branches[index].atoms.push(serial);
        } else if self.current.flexible_residue.is_some() {
            return Err("flexible residue atom is outside ROOT and BRANCH");
        }
        Ok(())
    }

    pub(super) fn read<'a>(
        &mut self,
        tag: &str,
        tokens: impl Iterator<Item = &'a str>,
        line: usize,
    ) -> Result<(), &'static str> {
        let fields = tokens.collect::<Vec<_>>();
        match (tag, fields.as_slice()) {
            ("ROOT", []) if !self.root_started => {
                self.root_started = true;
                self.root_open = true;
            }
            ("ENDROOT", []) if self.root_open && !self.current.root_atoms.is_empty() => {
                self.root_open = false;
            }
            ("BRANCH", [parent, child]) if self.root_started && !self.root_open => {
                let axis = parse_axis(parent, child)?;
                let parent_atoms = self
                    .stack
                    .last()
                    .map_or(&self.current.root_atoms, |&index| {
                        &self.current.branches[index].atoms
                    });
                if !parent_atoms.contains(&axis[0]) || axis[0] == axis[1] {
                    return Err(
                        "BRANCH parent must be in the enclosing group and differ from its child",
                    );
                }
                self.stack.push(self.current.branches.len());
                self.current.branches.push(PdbqtBranch {
                    axis,
                    atoms: Vec::new(),
                });
                self.connections.push(PdbConnection {
                    line,
                    source_serial: axis[0],
                    target_serials: vec![axis[1]],
                });
            }
            ("ENDBRANCH", [parent, child]) => {
                let axis = parse_axis(parent, child)?;
                let index = self.stack.pop().ok_or("ENDBRANCH has no matching BRANCH")?;
                let branch = &self.current.branches[index];
                if branch.axis != axis || !branch.atoms.contains(&axis[1]) {
                    return Err("ENDBRANCH must match its BRANCH and contain the child atom");
                }
            }
            ("TORSDOF", [count])
                if !self.root_open
                    && self.stack.is_empty()
                    && self.current.torsional_degrees.is_none() =>
            {
                self.current.torsional_degrees =
                    Some(count.parse().map_err(|_| "invalid TORSDOF count")?);
            }
            ("BEGIN_RES", [_, ..]) if self.current.flexible_residue.is_none() => {
                self.finish()?;
                self.current.flexible_residue = Some(fields.join(" "));
            }
            ("END_RES", [_, ..])
                if self.current.flexible_residue.as_deref() == Some(fields.join(" ").as_str()) =>
            {
                self.close_tree()?;
            }
            _ => return Err("unexpected or malformed PDBQT torsion record"),
        }
        Ok(())
    }

    fn close_tree(&mut self) -> Result<(), &'static str> {
        if self.root_open || !self.stack.is_empty() {
            return Err("unclosed ROOT or BRANCH");
        }
        if self.current.flexible_residue.is_some() && !self.root_started {
            return Err("flexible residue is missing ROOT");
        }
        if self.root_started || self.current.torsional_degrees.is_some() {
            self.trees.push(std::mem::take(&mut self.current));
            self.root_started = false;
        }
        Ok(())
    }

    pub(super) fn finish(&mut self) -> Result<(), &'static str> {
        if self.current.flexible_residue.is_some() {
            return Err("missing END_RES");
        }
        self.close_tree()
    }
}

fn parse_axis(parent: &str, child: &str) -> Result<[i32; 2], &'static str> {
    Ok([
        parent.parse().map_err(|_| "invalid BRANCH parent serial")?,
        child.parse().map_err(|_| "invalid BRANCH child serial")?,
    ])
}
