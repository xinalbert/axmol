use std::mem;

use crate::{
    AxmolApp, Representation,
    command::{SceneTarget, show_hide, split_at_top_level_comma},
    object_tree::{Node, NodeId},
    view_edit::default_surface_mask,
};

use super::{AtomCategory, ObjectPatch, ObjectView, ScenePatch, SelectionStyle, find_object_view};

#[derive(Clone, Copy)]
pub(super) enum DisplayAction {
    Representation(Representation, bool),
    ShowAs(Representation),
    Atoms(AtomCategory, bool),
    Labels(bool),
    HideAll,
}

#[derive(Clone, Copy)]
pub(crate) struct DisplayCommand<'a> {
    target: SceneTarget<'a>,
    action: DisplayAction,
}

impl<'a> DisplayCommand<'a> {
    pub(super) fn new(target: SceneTarget<'a>, action: DisplayAction) -> Self {
        Self { target, action }
    }

    pub(crate) fn representation(
        target: SceneTarget<'a>,
        kind: Representation,
        show: bool,
    ) -> Self {
        Self::new(target, DisplayAction::Representation(kind, show))
    }

    pub(crate) fn show_as(target: SceneTarget<'a>, kind: Representation) -> Self {
        Self::new(target, DisplayAction::ShowAs(kind))
    }

    pub(crate) fn parse(verb: &str, arguments: &'a str) -> Option<Result<Self, String>> {
        let split = arguments.split_once(',');
        let (name, target) = split.map_or((arguments, ""), |(name, target)| {
            (name.trim(), target.trim())
        });
        let show = verb == "show";
        let action = match name.to_ascii_lowercase().as_str() {
            "everything" if !show && split.is_some() => DisplayAction::HideAll,
            "labels" | "label" => DisplayAction::Labels(show),
            name if let Some(category) = AtomCategory::parse(name) => {
                DisplayAction::Atoms(category, show)
            }
            _ => return None,
        };
        let target = match (split, target) {
            (None, _) => Ok(SceneTarget::Active),
            (_, "") => Err("specify a display target after the comma".into()),
            _ => SceneTarget::parse(target),
        };
        Some(target.map(|target| Self { target, action }))
    }

    pub(crate) fn console_text(self) -> String {
        let (verb, name) = match self.action {
            DisplayAction::Representation(kind, show) => (show_hide(show), kind.name()),
            DisplayAction::ShowAs(kind) => ("as", kind.name()),
            DisplayAction::Atoms(category, show) => (show_hide(show), category.name()),
            DisplayAction::Labels(show) => (show_hide(show), "labels"),
            DisplayAction::HideAll => (show_hide(false), "everything"),
        };
        format!("{verb} {name}, {}", self.target.console_text())
    }

    pub(crate) fn execute(self, app: &mut AxmolApp) -> Result<(), String> {
        if matches!(self.target, SceneTarget::Selected) {
            if let DisplayAction::Representation(kind, show) = self.action {
                return app.display_sele(kind, show);
            }
            return app.style_sele(self.selection_style());
        }
        if let Some(result) = self.execute_named(app) {
            return result;
        }
        let targets = if matches!(self.target, SceneTarget::All) {
            app.displayed_objects().map(|(file, _)| file.node).collect()
        } else {
            let id = app
                .scene_target_node(self.target)?
                .ok_or("specify a display target")?;
            app.object_tree.targets(id)?
        };
        if let DisplayAction::Atoms(category, show) = self.action {
            app.change_atom_visibility_on_sources(&targets, category, show)
        } else {
            app.change_display_on_sources(
                &targets,
                self.action,
                matches!(self.target, SceneTarget::All),
            )
        }
    }

    pub(crate) fn execute_named(self, app: &mut AxmolApp) -> Option<Result<(), String>> {
        let SceneTarget::Name(name) = self.target else {
            return None;
        };
        let key = name.to_ascii_lowercase();
        let named = app
            .saved_selection
            .saved
            .get(&key)
            .is_some_and(|atoms| !atoms.is_empty());
        if named
            && let DisplayAction::Representation(Representation::Surface, show) = self.action
            && (show || app.saved_selection.surfaces.contains_key(&key))
        {
            return Some(app.style_selection_with_surface(
                self.selection_style(),
                &[],
                Some((&key, show)),
            ));
        }
        let scopes = app.named_selection_masks(name)?;
        if scopes.iter().all(|(_, mask)| !mask.contains(&true)) {
            return Some(Err(format!("selection matches no atoms: {name}")));
        }
        let surface = match self.action {
            DisplayAction::ShowAs(kind) if named => {
                Some((key.as_str(), kind == Representation::Surface))
            }
            DisplayAction::HideAll if named => Some((key.as_str(), false)),
            _ => None,
        };
        Some(app.style_selection_with_surface(self.selection_style(), &scopes, surface))
    }

    fn selection_style(self) -> SelectionStyle {
        match self.action {
            DisplayAction::Representation(kind, show) => SelectionStyle::Representation(kind, show),
            DisplayAction::ShowAs(kind) => SelectionStyle::ShowAs(kind),
            DisplayAction::Atoms(category, show) => SelectionStyle::Atoms(category, show),
            DisplayAction::Labels(show) => SelectionStyle::Labels(show),
            DisplayAction::HideAll => SelectionStyle::HideAll,
        }
    }
}

impl AxmolApp {
    pub(crate) fn show_separate_surfaces(&mut self, mut arguments: &str) -> Result<(), String> {
        let mut targets = std::collections::BTreeSet::new();
        loop {
            let (argument, rest) = split_at_top_level_comma(arguments)
                .map_or((arguments, None), |(argument, rest)| (argument, Some(rest)));
            let argument = argument.trim();
            if argument.is_empty() {
                return Err("specify a surface target after each comma".into());
            }
            let sources = match SceneTarget::parse(argument)? {
                SceneTarget::All => self
                    .displayed_objects()
                    .map(|(file, _)| file.node)
                    .collect(),
                SceneTarget::Selected => {
                    return Err("use an object or group with surface separate. Use show surface, sele for the current selection".into());
                }
                target => {
                    let id = self
                        .scene_target_node(target)?
                        .ok_or("specify an object or group")?;
                    self.object_tree.targets(id)?
                }
            };
            if sources.is_empty() {
                return Err(format!(
                    "surface target {argument} has no molecular objects"
                ));
            }
            targets.extend(sources);
            let Some(rest) = rest else { break };
            arguments = rest;
        }
        let targets: Vec<_> = targets.into_iter().collect();
        self.change_display_on_sources(
            &targets,
            DisplayAction::Representation(Representation::Surface, true),
            false,
        )
    }

    pub(super) fn change_scene_display(
        &mut self,
        id: NodeId,
        action: DisplayAction,
    ) -> Result<(), String> {
        let targets = self.object_tree.targets(id)?;
        self.change_display_on_sources(&targets, action, false)
    }

    fn change_display_on_sources(
        &mut self,
        targets: &[NodeId],
        action: DisplayAction,
        all: bool,
    ) -> Result<(), String> {
        if targets.is_empty() {
            return Err("the display target has no molecular objects".into());
        }
        let edits: Vec<_> = match action {
            DisplayAction::Representation(kind, show) => vec![(kind, show)],
            DisplayAction::ShowAs(selected) => Representation::ALL
                .into_iter()
                .map(|kind| (kind, kind == selected))
                .collect(),
            DisplayAction::HideAll => Representation::ALL
                .into_iter()
                .map(|kind| (kind, false))
                .collect(),
            _ => Vec::new(),
        };
        let gpu = self.viewport.gpu_enabled();
        let mut patch = ScenePatch::default();
        if all && edits.contains(&(Representation::Surface, false)) {
            patch.selection_surfaces = self
                .saved_selection
                .surfaces
                .iter_mut()
                .filter(|(_, surface)| surface.shown)
                .map(|(name, surface)| {
                    let previous = *surface;
                    surface.shown = false;
                    (name.clone(), Some(previous))
                })
                .collect();
        }
        if let Some(hidden) = label_hidden(action) {
            patch.selection_labels = self.edit_labels_on_sources(targets, |label| {
                Some(super::AtomLabel {
                    hidden,
                    ..label.clone()
                })
            });
        }
        for &id in targets {
            let node = self.object_tree.node_mut(id)?;
            if let Some(hidden) = label_hidden(action)
                && node.labels_hidden != hidden
                && (node.label || node.label_content.is_some())
            {
                patch
                    .object_labels
                    .push((id, mem::replace(&mut node.labels_hidden, hidden)));
            }
            if edits.is_empty() {
                continue;
            }
            let Some(mut view) = find_object_view(
                &mut self.loaded,
                &mut self.mol,
                &mut self.style,
                &mut self.backbone,
                &mut self.other_objects,
                id,
            ) else {
                continue;
            };
            let record = view.file.active.ok_or("object has no active record")?.0;
            for (kind, show) in edits.iter().copied() {
                patch
                    .objects
                    .extend(object_representation(node, &mut view, record, kind, show));
            }
            if gpu && edits.iter().any(|(kind, show)| *show && kind.is_backbone()) {
                view.prepare_backbone(&self.document);
            }
        }
        if !patch.object_labels.is_empty()
            || !patch.objects.is_empty()
            || !patch.selection_labels.is_empty()
            || !patch.selection_surfaces.is_empty()
        {
            let geometry_changed =
                !patch.objects.is_empty() || !patch.selection_surfaces.is_empty();
            self.record_scene_patch(patch);
            if geometry_changed {
                self.invalidate_geometry();
            }
        }
        if !gpu
            && edits.iter().any(|(kind, show)| {
                *show && (kind.is_backbone() || *kind == Representation::Surface)
            })
        {
            self.say("this representation needs the wgpu viewport");
        }
        Ok(())
    }
}

fn label_hidden(action: DisplayAction) -> Option<bool> {
    match action {
        DisplayAction::Labels(show) => Some(!show),
        DisplayAction::HideAll => Some(true),
        _ => None,
    }
}

fn object_representation(
    node: &mut Node,
    view: &mut ObjectView<'_>,
    record: usize,
    kind: Representation,
    show: bool,
) -> Option<ObjectPatch> {
    let next = if show && kind == Representation::Surface {
        default_surface_mask(view.molecule)
    } else {
        None
    };
    let enabled = view.style.representation(kind);
    let mask = &mut view.molecule.representation_masks[kind as usize];
    let previous = node.representations.insert(kind, show);
    if previous == Some(show) && enabled == show && *mask == next {
        return None;
    }
    view.style.set_representation(kind, show);
    Some(ObjectPatch::Representation {
        id: node.id,
        record,
        scoped: false,
        kind,
        previous,
        enabled,
        mask: mem::replace(mask, next),
    })
}
