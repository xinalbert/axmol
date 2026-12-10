//! Desktop controls for the current selection and viewport picking.

use std::collections::HashMap;

use axmol_app::select::SelectionExpr;
use axmol_app::{SceneAtomRef, commands::SelectionQuery};

use crate::{
    AxmolApp, LoadedFile, Molecule, normalize_selection,
    object_panel::SelectionStyle,
    object_tree::NodeId,
    saved_selection::saved_mask,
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
    pub needs_redraw: bool,
}

impl Default for SelectionView {
    fn default() -> Self {
        Self {
            mode: PickMode::default(),
            highlight: true,
            needs_redraw: false,
        }
    }
}

pub(super) fn is_sele(text: &str) -> bool {
    let text = text.trim();
    text.eq_ignore_ascii_case("sele") || text.eq_ignore_ascii_case("(sele)")
}

pub(super) fn remember_selection(molecule: &Molecule, store: &mut SelStore) {
    store.define("sel", molecule.selected.clone());
    if molecule.selected.contains(&true) {
        store.define("previous", molecule.selected.clone());
    }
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
        if expression.is_empty() {
            return Err("usage: select sele, <expression>".into());
        }
        let mut masks = self.selection_scopes(expression, true)?;
        if let Some((file, molecule)) = self.loaded.as_ref().zip(self.mol.as_mut()) {
            remember_selection(molecule, &mut self.sel_store);
            molecule.set_selection(
                masks
                    .remove(&file.node)
                    .ok_or("missing active selection mask")?,
            );
        }
        for entry in &mut self.other_objects {
            remember_selection(&entry.molecule, &mut entry.selections);
            entry.molecule.set_selection(
                masks
                    .remove(&entry.file.node)
                    .ok_or("missing object selection mask")?,
            );
        }
        self.sele.needs_redraw = true;
        self.report_sele();
        Ok(())
    }

    pub(super) fn selection_scopes(
        &self,
        expression: &str,
        scene: bool,
    ) -> Result<HashMap<NodeId, Vec<bool>>, String> {
        let expr = SelectionQuery(&normalize_selection(expression))
            .parse()
            .map_err(|error| error.to_string())?;
        let active = self
            .loaded
            .as_ref()
            .zip(self.mol.as_ref())
            .ok_or("load a molecule first")?;
        let mut sources = HashMap::new();
        let mut masks = HashMap::new();
        let mut instances = Vec::new();
        let others = self
            .other_objects
            .iter()
            .filter(|_| scene)
            .map(|entry| (&entry.file, &entry.molecule, &entry.selections));
        for (file, molecule, store) in
            std::iter::once((active.0, active.1, &self.sel_store)).chain(others)
        {
            let (_, instance) = file.identity().ok_or("object has no active record")?;
            instances.push(instance);
            sources.insert(instance, (file, molecule, store));
            masks.insert(file.node, vec![false; molecule.atoms.len()]);
        }
        let evaluated = self
            .document
            .evaluate_in_instances(&expr, &instances, |instance, leaf| {
                let (file, molecule, store) = sources[&instance];
                let size = molecule.atoms.len();
                match leaf {
                    SelectionExpr::Named(name) => {
                        if name.eq_ignore_ascii_case("sel")
                            || (name.eq_ignore_ascii_case("previous")
                                && molecule.selected.contains(&true))
                        {
                            return Some(molecule.selected.clone());
                        }
                        if let Some(atoms) =
                            self.saved_selection.saved.get(&name.to_ascii_lowercase())
                        {
                            return Some(saved_mask(file, size, atoms));
                        }
                        return Some(selection::named(molecule, store, name));
                    }
                    SelectionExpr::Object(name) => {
                        let matches = self
                            .object_tree
                            .node(file.node)
                            .is_ok_and(|node| node.name.eq_ignore_ascii_case(name));
                        return Some(vec![
                            matches || molecule.name.eq_ignore_ascii_case(name);
                            size
                        ]);
                    }
                    SelectionExpr::Instance(raw) => {
                        return Some(vec![instance.get() == *raw; size]);
                    }
                    _ => {}
                }
                None
            })
            .map_err(|error| error.to_string())?;
        for atom in evaluated
            .atom_refs(&self.document)
            .map_err(|error| error.to_string())?
        {
            let file = sources[&atom.instance()].0;
            let record = file.active.ok_or("object has no active record")?.0;
            let endpoint = crate::measurement::SceneEndpoint {
                source: file.node,
                record,
                atom: atom.atom(),
            };
            let mask = masks
                .get_mut(&file.node)
                .ok_or("missing object selection mask")?;
            mask[endpoint.slot(file)?] = true;
        }
        Ok(masks)
    }

    pub(super) fn define_selection(&mut self, name: &str, expression: &str) -> Result<(), String> {
        axmol_app::commands::validate_selection_name(name).map_err(|error| error.to_string())?;
        let scopes = self.selection_scopes(expression, true)?;
        let atoms = self.atoms_in_masks(|file, _| scopes.get(&file.node).map(Vec::as_slice));
        if atoms.is_empty() {
            return Err(format!("selection matches no atoms: {expression}"));
        }
        self.update_saved_selection(name, Some(atoms), true);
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
            let active_only = !self
                .other_objects
                .iter()
                .any(|entry| entry.molecule.selected.contains(&true));
            if active_only {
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
        }
        self.style_sele(SelectionStyle::Representation(kind, show))
    }

    pub(super) fn sele_help(&mut self) {
        for line in [
            "Click an atom or a cartoon residue to toggle its membership in (sele).",
            "Click the background or use unselect to clear (sele).",
            "sele count | sele mode atom|residue (default: residue)",
            "sele toggle NODE ATOM_INDEX   toggle the picked atom or residue (index starts at 0)",
            "select NAME, EXPR   save matching atoms across the scene without changing (sele)",
            "create NAME, SELECTION   copy a selection into an independent object",
            "select (EXPR) | select sele, EXPR   replace (sele) across the scene",
            "select EXPR   update the active object's selection",
            "select NAME   recall a saved selection across the scene",
            "sele save NAME   save the current selection, like (sele) → A → Save selection as…",
            "Saved selections appear in Objects. Click a row to recall it. Use sele delete NAME to delete it.",
            "Saved selections retain the same atoms across frame changes and can be restored from a session.",
            "Use chain, resi, name, resn and elem or their aliases c., i., n., r. and e.",
            "Join values with +. Use not (!), and (&), or (|) and parentheses.",
            "select ca   select atoms named CA unless a saved selection named ca exists",
            "A within 5 of B   atoms in A no farther than 5 Å from B, including shared atoms",
            "B around 5   atoms no farther than 5 Å from B, excluding B itself",
            "byres (EXPR)   expand the matching atoms to their complete residues",
            "Scene distances use the current frames of all loaded sources and include neighbors in other objects.",
            "select chA, chain A",
            "select (resn HIS)",
            "select near142, resi 142 around 5",
            "select pocket, byres (polymer.protein within 5 of organic)",
            "show sticks, pocket",
            "color cyan, pocket",
            "label pocket, \"%s-%s\" % (resn,resi)",
            "hide everything   hide all representations",
            "sele highlight show|hide   toggle the selection outline",
            "sele label show|hide|clear   show atom names or clear selection labels",
            "sele label by FIELD   attach labels to the currently selected atoms (help label fields)",
            "Example: sele label by residues",
            "measure pick NAME distance|angle|dihedral   measure via clicks",
        ] {
            self.say(line);
        }
    }
}
