//! Desktop controls for the current selection and viewport picking.

use axmol_app::select::SelectionExpr;
use axmol_app::{SceneAtomRef, commands::SelectionQuery};

use crate::{
    AxmolApp, LoadedFile, Molecule,
    labels::LabelContent,
    normalize_selection,
    object_panel::SelectionStyle,
    scene::Representation,
    selection::{self, SelStore},
    view_edit::ViewEdit,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum PickMode {
    Atom,
    #[default]
    Residue,
}

pub(super) struct SelectionView {
    pub mode: PickMode,
    pub highlight: bool,
    pub labels: Option<LabelContent>,
    pub needs_redraw: bool,
}

impl Default for SelectionView {
    fn default() -> Self {
        Self {
            mode: PickMode::default(),
            highlight: true,
            labels: None,
            needs_redraw: false,
        }
    }
}

pub(super) fn is_sele(text: &str) -> bool {
    let text = text.trim();
    text.eq_ignore_ascii_case("sele") || text.eq_ignore_ascii_case("(sele)")
}

fn selection_mask(molecule: &Molecule, store: &mut SelStore, expr: &SelectionExpr) -> Vec<bool> {
    store.define("sel", molecule.selected.clone());
    if molecule.selected.contains(&true) {
        store.define("previous", molecule.selected.clone());
    }
    selection::eval(molecule, store, expr)
}

impl AxmolApp {
    fn selection_molecules(&mut self) -> impl Iterator<Item = &mut Molecule> {
        self.mol.iter_mut().chain(
            self.other_objects
                .iter_mut()
                .map(|entry| &mut entry.molecule),
        )
    }

    pub(super) fn selection_count(&self) -> usize {
        self.displayed_objects()
            .flat_map(|(_, object)| &object.molecule.selected)
            .filter(|&&selected| selected)
            .count()
    }

    pub(super) fn report_sele(&mut self) {
        self.say(format!("(sele): {} atoms selected", self.selection_count()));
    }

    pub(super) fn select_scene(&mut self, expression: &str) -> Result<(), String> {
        let active = self.mol.as_mut().ok_or("load a molecule first")?;
        if expression.is_empty() {
            return Err("usage: select sele, <expression>".into());
        }
        let expr = SelectionQuery(&normalize_selection(expression))
            .parse()
            .map_err(|error| error.to_string())?;
        let mask = selection_mask(active, &mut self.sel_store, &expr);
        active.set_selection(mask);
        for entry in &mut self.other_objects {
            let mask = selection_mask(&entry.molecule, &mut entry.selections, &expr);
            entry.molecule.set_selection(mask);
        }
        self.sele.needs_redraw = true;
        self.report_sele();
        Ok(())
    }

    pub(super) fn toggle_selected(&mut self, hit: SceneAtomRef) -> Result<(), String> {
        let object = self
            .document
            .object(hit.object())
            .map_err(|error| error.to_string())?;
        let slot = object
            .topology()
            .atom_index(hit.atom())
            .ok_or("picked atom is no longer loaded")?
            .get();
        let identity = Some((hit.object(), hit.instance()));
        let molecule = if self.loaded.as_ref().and_then(LoadedFile::identity) == identity {
            self.mol.as_mut()
        } else {
            self.other_objects.iter_mut().find_map(|entry| {
                (entry.file.identity() == identity).then_some(&mut entry.molecule)
            })
        }
        .ok_or("picked record is no longer displayed")?;
        let atom = molecule
            .atoms
            .get(slot)
            .filter(|atom| atom.present)
            .ok_or("picked atom is absent from this frame")?;
        match self.sele.mode {
            PickMode::Atom => molecule.selected[slot] = !molecule.selected[slot],
            PickMode::Residue => {
                let residue = atom.residue_key;
                let includes = |atom: &crate::scene::AtomView| atom.residue_key == residue;
                let select = !molecule
                    .atoms
                    .iter()
                    .zip(&molecule.selected)
                    .filter(|(atom, _)| includes(atom))
                    .all(|(_, selected)| *selected);
                for (atom, selected) in molecule.atoms.iter().zip(&mut molecule.selected) {
                    if includes(atom) {
                        *selected = select;
                    }
                }
            }
        }
        self.sele.needs_redraw = true;
        self.report_sele();
        Ok(())
    }

    pub(super) fn clear_sele(&mut self) {
        for molecule in self.selection_molecules() {
            molecule.clear_selection();
        }
        self.sele.needs_redraw = true;
    }

    pub(super) fn highlight_sele(&mut self, show: bool) {
        self.sele.highlight = show;
        for molecule in self.selection_molecules() {
            molecule.highlight_selection = show;
        }
        self.sele.needs_redraw = true;
    }

    pub(super) fn display_sele(&mut self, kind: Representation, show: bool) -> Result<(), String> {
        if kind == Representation::Surface {
            if self
                .other_objects
                .iter()
                .any(|entry| entry.molecule.selected.contains(&true))
            {
                return Err("Surface requires a selection on the active object only".into());
            }
            let mask = self
                .mol
                .as_ref()
                .map(|mol| mol.selected.clone())
                .filter(|mask| mask.contains(&true))
                .ok_or("sele is empty")?;
            return self.edit_view(ViewEdit::Representations {
                kinds: &[kind],
                show,
                scope: Some(&mask),
            });
        }
        self.style_sele(SelectionStyle::Representation(kind, show))
    }

    pub(super) fn sele_help(&mut self) {
        for line in [
            "Click an atom or a cartoon residue to toggle its membership in (sele).",
            "Click the background or use unselect to clear (sele).",
            "sele count | sele mode atom|residue (default: residue)",
            "sele toggle NODE ATOM_INDEX   toggle the picked atom or residue (index starts at 0)",
            "select sele, EXPR   replace (sele) across the scene",
            "select EXPR   replace the active object's selection",
            "select NAME, EXPR   save or replace a named selection on the active object",
            "select NAME   make a saved selection current; create NAME, EXPR also saves it",
            "Use chain, resi, name, resn and elem or their aliases c., i., n., r. and e.",
            "Join values with +. Use not (!), and (&), or (|) and parentheses.",
            "select ca   select atoms named CA unless a saved selection named ca exists",
            "select sele, c. A & i. 10-20 & n. CA+CB",
            "select small, resn GLY+ALA & !solvent",
            "show sticks, small   display a named selection",
            "color red, small   color a named selection",
            "hide everything   hide all representations",
            "sele highlight show|hide   toggle the selection outline",
            "sele label show|hide|clear   show atom names or clear selection labels",
            "sele label by FIELD   label the current selection (help scene label)",
            "Example: sele label by residues",
            "measure pick NAME distance|angle|dihedral   measure via clicks",
        ] {
            self.say(line);
        }
    }
}
