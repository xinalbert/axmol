use super::{
    AxmolApp, NodeId, ObjectPatch, ObjectView, Palette, Representation, ScenePatch, SceneTarget,
    SelectionState, Style, find_object_view, replace_atom_paint, residue_scope, selection_color,
};
use axmol_app::commands::ResetScope as R;
use std::{collections::BTreeMap, mem};

#[derive(Default)]
struct Panels {
    objects: super::ObjectPanel,
    sequence: crate::sequence_panel::SequencePanel,
    graph: crate::graph_view::GraphView,
    appearance: crate::appearance::AppearanceWindow,
    sidebar: Option<crate::SidebarPanel>,
    width: Option<f32>,
    mouse: crate::mouse_mode::MouseMode,
}

type Measurements = (crate::Measure, BTreeMap<String, crate::Measurement>);

#[derive(Default)]
pub(super) struct ResetPatch {
    styles: Vec<(Option<NodeId>, Style)>,
    camera: Option<crate::Camera>,
    effects: Option<[bool; 3]>,
    panels: Option<Panels>,
    animation: Option<(crate::playback::PlaybackRate, crate::movie::Controls)>,
    images: Option<crate::view::image_export::Controls>,
    labels: Option<SelectionState>,
    measurements: Option<BTreeMap<String, crate::measurement::SceneMeasurement>>,
    local: BTreeMap<NodeId, Measurements>,
}

impl ResetPatch {
    pub(super) fn bytes(&self) -> usize {
        mem::size_of_val(self)
            + mem::size_of_val(self.styles.as_slice())
            + self.labels.as_ref().map_or(0, |s| {
                s.labels
                    .values()
                    .flat_map(BTreeMap::values)
                    .map(|label| mem::size_of_val(label) + label.content.text_bytes())
                    .sum::<usize>()
                    + s.label_offsets.len()
                        * mem::size_of::<(crate::labels::LabelTarget, [f32; 2])>()
            })
            + self
                .measurements
                .iter()
                .flat_map(|m| m.iter())
                .map(|(name, value)| name.len() + mem::size_of_val(value))
                .sum::<usize>()
            + self
                .local
                .values()
                .flat_map(|(_, m)| m.iter())
                .map(|(name, value)| name.len() + mem::size_of_val(value))
                .sum::<usize>()
    }

    pub(super) fn exchange(&mut self, app: &mut AxmolApp) {
        use mem::swap;
        for (id, style) in &mut self.styles {
            let current = if *id == app.loaded.as_ref().map(|f| f.node) {
                &mut app.style
            } else if let Some(other) = app
                .other_objects
                .iter_mut()
                .find(|o| Some(o.file.node) == *id)
            {
                &mut other.style
            } else {
                continue;
            };
            // Representation flags and masks travel together in ObjectPatch.
            for kind in Representation::ALL {
                style.set_representation(kind, current.representation(kind));
            }
            swap(style, current);
        }
        if let Some(camera) = &mut self.camera {
            swap(camera, &mut app.cam);
        }
        if let Some(effects) = &mut self.effects {
            swap(effects, &mut app.viewport.effects);
            app.viewport.invalidate_lighting();
        }
        if let Some(ui) = &mut self.panels {
            swap(&mut ui.objects, &mut app.object_panel);
            swap(&mut ui.sequence, &mut app.sequence_panel);
            swap(&mut ui.graph, &mut app.graph_view);
            swap(&mut ui.appearance, &mut app.appearance_window);
            swap(&mut ui.sidebar, &mut app.sidebar_panel);
            swap(&mut ui.width, &mut app.console_width);
            swap(&mut ui.mouse, &mut app.mouse_mode);
        }
        if let Some((rate, video)) = &mut self.animation {
            app.playback.pause();
            swap(rate, &mut app.playback.rate);
            swap(video, &mut app.video_controls);
        }
        if let Some(images) = &mut self.images {
            swap(images, &mut app.image_controls);
        }
        if let Some(labels) = &mut self.labels {
            swap(&mut labels.labels, &mut app.saved_selection.labels);
            swap(
                &mut labels.label_offsets,
                &mut app.saved_selection.label_offsets,
            );
        }
        if let Some(scene) = &mut self.measurements {
            app.measure_pick = None;
            swap(scene, &mut app.scene_measurements);
            if let Some(file) = &app.loaded
                && let Some((measure, named)) = self.local.get_mut(&file.node)
            {
                swap(measure, &mut app.measure);
                swap(named, &mut app.named_measurements);
            }
            for other in &mut app.other_objects {
                if let Some((measure, named)) = self.local.get_mut(&other.file.node) {
                    swap(measure, &mut other.measure);
                    swap(named, &mut other.measurements);
                }
            }
        }
        app.invalidate_geometry();
    }
}

impl AxmolApp {
    fn clear_session(&mut self) {
        self.cancel_jobs();
        if let Some(video) = self.video_export.take() {
            video.cancel_and_wait();
        }
        self.viewport.clear();
        let mut fresh = Self::new_empty(
            self.shot.take(),
            Vec::new(),
            self.batch_result.take(),
            self.occluded_frames.clone(),
        );
        self.viewport.effects = fresh.viewport.effects;
        mem::swap(&mut fresh.viewport, &mut self.viewport);
        fresh.startup_failure = self.startup_failure.take();
        fresh.deadline = self.deadline.take();
        fresh.commands = mem::take(&mut self.commands);
        fresh.log = mem::take(&mut self.log);
        fresh.console = mem::take(&mut self.console);
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            fresh.native_menu = self.native_menu.take();
        }
        *self = fresh;
    }

    pub(crate) fn reinitialize(&mut self, scope: R, target: Option<&str>) -> Result<(), String> {
        R::parse(scope.name(), target)?;
        match scope {
            R::Everything => self.clear_session(),
            R::Selections => {
                self.execute_delete(crate::deletion::DeleteCommand::Selections(None))?;
            }
            _ => self.reset_parts(scope, SceneTarget::parse(target.unwrap_or_default())?)?,
        }
        self.say(format!("reinitialized {}", scope.name()));
        Ok(())
    }

    fn reset_parts(&mut self, scope: R, target: SceneTarget<'_>) -> Result<(), String> {
        let mut patch = ScenePatch::default();
        let mut reset = ResetPatch::default();
        if matches!(
            scope,
            R::Style | R::Colors | R::Representations | R::Lighting | R::Settings
        ) {
            self.reset_display(scope, target, &mut patch, &mut reset)?;
        }
        if matches!(scope, R::Lighting | R::Settings) {
            reset.effects = Some(Default::default());
        }
        if matches!(scope, R::Ui | R::Settings) {
            reset.panels = Some(Panels::default());
        }
        if matches!(scope, R::Animation | R::Settings) {
            reset.animation = Some(Default::default());
        }
        if scope == R::Settings {
            reset.images = Some(crate::view::image_export::Controls::default());
        }
        if scope == R::Measurements {
            reset.measurements = Some(BTreeMap::new());
            reset.local = self
                .displayed_objects()
                .map(|(file, _)| (file.node, Measurements::default()))
                .collect();
        }
        if scope == R::Settings {
            let ids: Vec<_> = self.object_tree.nodes().iter().map(|n| n.id).collect();
            for id in ids {
                patch.label_styles.push((
                    id,
                    mem::take(&mut self.object_tree.node_mut(id)?.label_style),
                ));
            }
        }
        if scope == R::Labels {
            let mut tree = self.object_tree.clone();
            for node in self.object_tree.nodes() {
                let next = tree.node_mut(node.id)?;
                next.label_style = super::LabelStyle::default();
                next.label = false;
                next.label_content = None;
                next.labels_hidden = false;
            }
            patch.tree = Some(mem::replace(&mut self.object_tree, tree));
            reset.labels = Some(SelectionState::default());
        }
        reset.exchange(self);
        if matches!(scope, R::Camera | R::Settings) {
            reset.camera = Some(mem::take(&mut self.cam));
            self.fit_scene();
        }
        patch.reset = Some(Box::new(reset));
        self.record_scene_patch(patch);
        Ok(())
    }

    fn reset_display(
        &mut self,
        scope: R,
        target: SceneTarget<'_>,
        patch: &mut ScenePatch,
        reset: &mut ResetPatch,
    ) -> Result<(), String> {
        let scopes = self.atom_style_targets(target)?;
        let selection = matches!(target, SceneTarget::Selected)
            || matches!(target,SceneTarget::Name(name) if self.saved_selection.saved.contains_key(&name.to_ascii_lowercase()) || self.sel_store.get(name).is_some());
        if !matches!(target, SceneTarget::All) && !scopes.iter().any(|(_, m)| m.contains(&true)) {
            return Err("reinitialize target has no atoms".into());
        }
        let colors = matches!(scope, R::Style | R::Colors | R::Settings);
        let reps = matches!(scope, R::Style | R::Representations | R::Settings);
        if colors {
            self.cancel_property_colors_for(
                scopes
                    .iter()
                    .filter(|(_, mask)| mask.contains(&true))
                    .map(|(id, _)| *id),
            );
        }
        if reps {
            let surfaces = &mut self.saved_selection.surfaces;
            if matches!(target, SceneTarget::All) {
                patch.selection_surfaces.extend(
                    mem::take(surfaces)
                        .into_iter()
                        .map(|(name, s)| (name, Some(s))),
                );
            } else if let SceneTarget::Name(name) = target
                && let Some((key, value)) = surfaces.remove_entry(&name.to_ascii_lowercase())
            {
                patch.selection_surfaces.push((key, Some(value)));
            }
        }
        if self.loaded.is_none() {
            reset.styles.push((None, reset_style(scope, &self.style)));
        }
        for (id, mask) in scopes {
            if !mask.contains(&true) {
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
            let Some((record, _)) = view.file.active else {
                continue;
            };
            let node = self.object_tree.node_mut(id)?;
            if !selection && scope != R::Representations {
                reset
                    .styles
                    .push((Some(id), reset_style(scope, view.style)));
            }
            if reps {
                reset_representations(
                    &mut view,
                    node,
                    record,
                    selection.then_some(mask.as_slice()),
                    &mut patch.objects,
                    &self.document,
                    self.viewport.gpu_enabled(),
                );
            }
            if matches!(scope, R::Lighting | R::Settings | R::Style) {
                reset_atom_lights(&mut view, id, record, &mask, patch);
            }
            if colors {
                patch.objects.push(selection_color(
                    node,
                    view.molecule,
                    record,
                    Palette::Element,
                    &mask,
                ));
                for (explicit, &hit) in view.molecule.explicit_color.iter_mut().zip(&mask) {
                    if hit {
                        *explicit = false;
                    }
                }
                if !selection {
                    node.palette = None;
                }
                replace_atom_paint(&mut patch.objects, view, id, record, &mask, None);
            }
        }
        Ok(())
    }
}

fn reset_atom_lights(
    view: &mut ObjectView<'_>,
    id: NodeId,
    record: usize,
    mask: &[bool],
    patch: &mut ScenePatch,
) {
    for field in 0..5 {
        let values: Vec<_> = view
            .molecule
            .lighting
            .iter()
            .filter(|(slot, _)| mask[**slot])
            .filter_map(|(&slot, v)| v[field].map(|value| (slot, Some(value))))
            .collect();
        for &(slot, _) in &values {
            super::exchange_atom_light(view.molecule, slot, field, None);
        }
        if !values.is_empty() {
            patch.objects.push(ObjectPatch::Lighting {
                id,
                record,
                field,
                values,
            });
        }
    }
}

fn reset_style(scope: R, current: &Style) -> Style {
    let mut defaults = Style::default();
    crate::appearance::Lighting::Soft.apply(&mut defaults);
    let mut next = current.clone();
    match scope {
        R::Settings => defaults,
        R::Style => {
            crate::appearance::copy_appearance(current, &mut defaults);
            defaults
        }
        R::Lighting => {
            crate::appearance::copy_appearance(&defaults, &mut next);
            next.background = current.background;
            next
        }
        R::Colors => {
            next.surface_color = None;
            next.bond_appearance.line_color = None;
            next.representation_styles.stick_material.color = None;
            next.representation_styles.sphere_material.color = None;
            next.representation_styles.cartoon_material.color = None;
            next.water_dot_style.material.color = None;
            next.selection_color = defaults.selection_color;
            next
        }
        _ => next,
    }
}

fn reset_representations(
    view: &mut ObjectView<'_>,
    node: &mut super::Node,
    record: usize,
    scope: Option<&[bool]>,
    patches: &mut Vec<ObjectPatch>,
    document: &crate::Document,
    gpu: bool,
) {
    let id = node.id;
    let residues = scope.map(|s| residue_scope(view.molecule, s));
    for kind in Representation::ALL {
        let (mut show, mut mask) = view.default_representation(kind, document, gpu);
        let enabled = view.style.representation(kind);
        let old = &mut view.molecule.representation_masks[kind as usize];
        let previous = node.representations.get(&kind).copied();
        if let Some(scope) = scope {
            let members = if kind.is_backbone() {
                residues.as_deref().unwrap_or(scope)
            } else {
                scope
            };
            let mut merged = old.clone().unwrap_or_else(|| vec![enabled; scope.len()]);
            for (slot, &hit) in members.iter().enumerate() {
                if hit {
                    merged[slot] = mask.as_ref().map_or(show, |v| v[slot]);
                }
            }
            mask = Some(merged);
            show = enabled;
        } else {
            node.representations.remove(&kind);
        }
        patches.push(ObjectPatch::Representation {
            id,
            record,
            scoped: scope.is_some(),
            kind,
            previous,
            enabled,
            mask: mem::replace(old, mask),
        });
        view.style.set_representation(kind, show);
    }
    let mol = &mut *view.molecule;
    patches.push(ObjectPatch::AtomVisibility {
        id,
        record,
        visible: mol.visible.clone(),
    });
    for (slot, v) in mol.visible.iter_mut().enumerate() {
        if scope.is_none_or(|s| s[slot]) {
            *v = true;
        }
    }
    patches.push(ObjectPatch::CartoonMode {
        id,
        record,
        mask: mol.cartoon_dash.clone(),
    });
    if let (Some(mask), Some(residues)) = (&mut mol.cartoon_dash, residues) {
        for (v, hit) in mask.iter_mut().zip(residues) {
            if hit {
                *v = false;
            }
        }
    } else {
        mol.cartoon_dash = None;
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::ATOM_CATEGORIES;
    use super::*;
    use axmol_io::{ImportFormat, import_text};

    #[test]
    fn reinitialize_selection_and_object_are_isolated() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(ATOM_CATEGORIES, ImportFormat::Pdb, "first.pdb");
        app.append_result(
            import_text(ImportFormat::Pdb, ATOM_CATEGORIES).unwrap(),
            "second.pdb".into(),
        )
        .unwrap();
        app.run_command("color blue, all");
        app.run_command("reinitialize colors, #2");
        for (file, view) in app.displayed_objects() {
            assert_eq!(view.molecule.explicit_color, [file.node != 2; 4]);
        }
        app.run_command("undo");
        app.run_command("select name C1");
        let active = app.loaded.as_ref().unwrap().node;
        app.run_command("reinitialize style, sele");
        for (file, view) in app.displayed_objects() {
            assert_eq!(
                view.molecule.explicit_color,
                [file.node != active, true, true, true]
            );
        }
        app.run_command("undo");
        for (_, view) in app.displayed_objects() {
            assert_eq!(view.molecule.explicit_color, [true; 4]);
        }
        app.run_command("redo");
        for (file, view) in app.displayed_objects() {
            assert_eq!(
                view.molecule.explicit_color,
                [file.node != active, true, true, true]
            );
        }
    }

    #[test]
    fn reinitialize_settings_is_one_edit_and_everything_keeps_queue() {
        let mut app = AxmolApp::new(None, vec!["demo".into()], None, std::sync::Arc::default());
        app.run_command("color blue, all");
        app.run_command("show spheres, all");
        app.viewport.effects = [true; 3];
        app.object_panel.open = false;
        app.run_command("reinitialize settings");
        assert!(!app.style.spheres && app.object_panel.open);
        assert_eq!(app.viewport.effects, [false; 3]);
        app.run_command("undo");
        assert!(app.style.spheres && !app.object_panel.open);
        assert_eq!(app.viewport.effects, [true; 3]);
        assert!(app.mol.as_ref().unwrap().explicit_color.iter().all(|&v| v));
        app.run_command("redo");
        assert!(!app.style.spheres && app.object_panel.open);
        app.run_command("reinitialize everything, sele");
        assert!(app.mol.is_some());
        app.run_command("reinitialize");
        app.run_command("undo");
        assert!(app.mol.is_none() && app.object_tree.nodes().is_empty());
        assert_eq!(app.commands.front().unwrap(), "demo");
    }
}
