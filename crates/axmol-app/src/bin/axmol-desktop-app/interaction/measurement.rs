//! Ordered atom measurements on original coordinates in Å.

mod scene;
pub(crate) use scene::{SceneEndpoint, SceneMeasurement};

#[cfg(test)]
mod tests;

use axmol_core::{CoordinateFrame, PositionAngstrom, Topology};
use egui::{Align2, Color32, FontId, Painter, Rect, Stroke, Ui, vec2};
use serde::{Deserialize, Serialize};

use crate::{
    AxmolApp,
    view_edit::{History, ViewEdit},
};

pub(crate) const MEASUREMENT_LIMIT: usize = 1024;
pub(crate) const HELP: &[&str] = &[
    "dist A B | angle A B C | dihedral A B C D",
    "measure NAME distance|angle|dihedral A B [C D]",
    "measure kind KIND | measure pick NAME KIND | measure point A | measure cancel",
    "measure list | measure delete [local|scene] NAME | measure clear",
    "Atom indices start at 0 in the active record. Use #SOURCE:ATOM for a scene endpoint.",
    "Find source IDs with scene list. Example: measure gap distance #1:0 #2:0",
    "Undo scene measurements with scene undo and local measurements with undo.",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "atoms", rename_all = "snake_case")]
pub(crate) enum Measurement<T = usize> {
    Distance([T; 2]),
    Angle([T; 3]),
    Dihedral([T; 4]),
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    #[default]
    Distance,
    Angle,
    Dihedral,
}

impl Kind {
    pub(crate) const ALL: [Self; 3] = [Self::Distance, Self::Angle, Self::Dihedral];

    fn parse(value: &str) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.name().eq_ignore_ascii_case(value))
            .ok_or_else(|| format!("unknown measurement kind {value}"))
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Distance => "distance",
            Self::Angle => "angle",
            Self::Dihedral => "dihedral",
        }
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Distance => "Distance",
            Self::Angle => "Angle",
            Self::Dihedral => "Dihedral",
        }
    }

    pub(crate) const fn count(self) -> usize {
        match self {
            Self::Distance => 2,
            Self::Angle => 3,
            Self::Dihedral => 4,
        }
    }

    pub(crate) fn bind<T: Copy>(self, slots: &[T]) -> Result<Measurement<T>, String> {
        match (self, slots) {
            (Self::Distance, [a, b]) => Ok(Measurement::Distance([*a, *b])),
            (Self::Angle, [a, b, c]) => Ok(Measurement::Angle([*a, *b, *c])),
            (Self::Dihedral, [a, b, c, d]) => Ok(Measurement::Dihedral([*a, *b, *c, *d])),
            _ => Err(format!(
                "{} requires {} atom indices",
                self.name(),
                self.count()
            )),
        }
    }
}

impl<T> Measurement<T> {
    pub(crate) const fn kind(&self) -> Kind {
        match self {
            Self::Distance(_) => Kind::Distance,
            Self::Angle(_) => Kind::Angle,
            Self::Dihedral(_) => Kind::Dihedral,
        }
    }

    pub(crate) fn slots(&self) -> &[T] {
        match self {
            Self::Distance(slots) => slots,
            Self::Angle(slots) => slots,
            Self::Dihedral(slots) => slots,
        }
    }

    pub(crate) fn try_map<U>(
        self,
        mut convert: impl FnMut(T) -> Result<U, String>,
    ) -> Result<Measurement<U>, String> {
        Ok(match self {
            Self::Distance([a, b]) => Measurement::Distance([convert(a)?, convert(b)?]),
            Self::Angle([a, b, c]) => Measurement::Angle([convert(a)?, convert(b)?, convert(c)?]),
            Self::Dihedral([a, b, c, d]) => {
                Measurement::Dihedral([convert(a)?, convert(b)?, convert(c)?, convert(d)?])
            }
        })
    }

    fn evaluate_positions(
        self,
        position: impl Fn(T) -> Result<PositionAngstrom, String>,
    ) -> Result<f64, String> {
        let value = match self {
            Self::Distance([a, b]) => axmol_app::cartesian_distance(position(a)?, position(b)?),
            Self::Angle([a, b, c]) => {
                let middle = position(b)?;
                let left = direction(sub(position(a)?, middle))?;
                let right = direction(sub(position(c)?, middle))?;
                length(cross(left, right))
                    .atan2(dot(left, right))
                    .to_degrees()
            }
            Self::Dihedral([a, b, c, d]) => {
                let b = position(b)?;
                let c = position(c)?;
                let axis = direction(sub(c, b))?;
                let ab = direction(sub(position(a)?, b))?;
                let cd = direction(sub(position(d)?, c))?;
                let left_normal = cross(axis, ab);
                let right_normal = cross(axis, cd);
                // Plane normals are undefined when either side is collinear with B-C.
                if length(left_normal) <= 1.0e-12 || length(right_normal) <= 1.0e-12 {
                    return Err("dihedral plane is undefined for collinear atoms".into());
                }
                dot(axis, cross(left_normal, right_normal))
                    .atan2(dot(left_normal, right_normal))
                    .to_degrees()
            }
        };
        if value.is_finite() {
            Ok(value)
        } else {
            Err("measurement exceeds the numeric range".into())
        }
    }

    pub(crate) fn format(&self, value: f64) -> String {
        let unit = match self {
            Self::Distance(_) => "Å",
            Self::Angle(_) | Self::Dihedral(_) => "°",
        };
        format!("{value:.2} {unit}")
    }
}

impl Measurement {
    pub(crate) fn evaluate(
        self,
        topology: &Topology,
        frame: &CoordinateFrame,
    ) -> Result<f64, String> {
        self.evaluate_positions(|slot| {
            let index = topology
                .atoms()
                .get(slot)
                .and_then(|atom| topology.atom_index(atom.key()))
                .ok_or_else(|| format!("atom index {slot} out of range"))?;
            frame
                .position(index)
                .ok_or_else(|| format!("coordinates missing for atom {slot} in this frame"))
        })
    }
}

fn bind_local(kind: Kind, indices: &[&str]) -> Result<Measurement, String> {
    let slots = indices
        .iter()
        .map(|value| {
            value
                .parse::<usize>()
                .map_err(|_| format!("invalid zero-based atom index {value}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    kind.bind(&slots)
}

pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn sub(a: PositionAngstrom, b: PositionAngstrom) -> PositionAngstrom {
    std::array::from_fn(|axis| a[axis] - b[axis])
}

fn length([x, y, z]: PositionAngstrom) -> f64 {
    x.hypot(y).hypot(z)
}

fn direction(v: PositionAngstrom) -> Result<PositionAngstrom, String> {
    let scale = v.into_iter().map(f64::abs).fold(0.0, f64::max);
    if scale == 0.0 || !scale.is_finite() {
        return Err("measurement needs distinct positions and finite displacement".into());
    }
    let normal = v.map(|coordinate| coordinate / scale);
    Ok(normal.map(|coordinate| coordinate / length(normal)))
}

fn dot(left: PositionAngstrom, right: PositionAngstrom) -> f64 {
    left[0] * right[0] + left[1] * right[1] + left[2] * right[2]
}

fn cross(left: PositionAngstrom, right: PositionAngstrom) -> PositionAngstrom {
    [
        left[1] * right[2] - left[2] * right[1],
        left[2] * right[0] - left[0] * right[2],
        left[0] * right[1] - left[1] * right[0],
    ]
}

pub(crate) struct PickDraft {
    kind: Kind,
    name: String,
    endpoints: Vec<SceneEndpoint>,
}

impl AxmolApp {
    pub(crate) fn clear_measurement_workspace(&mut self) {
        self.named_measurements.clear();
        self.measure_pick = None;
        self.history = History::default();
    }

    pub(crate) fn measurement_value(&self, value: Measurement) -> Result<f64, String> {
        let structure = self.active_structure().ok_or("load a molecule first")?;
        let frame = self.active_frame().ok_or("no active frame")?;
        value.evaluate(structure.topology(), frame)
    }

    pub(crate) fn measurement_command(
        &mut self,
        command: &str,
        args: &[&str],
    ) -> Result<(), String> {
        match (command.to_ascii_lowercase().as_str(), args) {
            ("undo", []) => self.apply_view_history(crate::edit_history::HistoryAction::Undo),
            ("undo", _) => Err("usage: undo".into()),
            ("measure", ["list"] | []) => {
                let mut lines = self
                    .named_measurements
                    .iter()
                    .map(|(name, &value)| format!("{name} = {}", self.measurement_text(value)))
                    .collect::<Vec<_>>();
                lines.extend(self.scene_measurements.iter().map(|(name, &value)| {
                    format!("{name} = {} [scene]", self.scene_measurement_text(value))
                }));
                if lines.is_empty() {
                    lines.push("no named measurements".into());
                }
                self.say(lines.join("\n"));
                Ok(())
            }
            ("measure", ["delete", "scene", name]) => self.edit_view(ViewEdit::SceneMeasurement {
                name: (*name).to_owned(),
                value: None,
            }),
            ("measure", ["delete", name])
                if !self.named_measurements.contains_key(*name)
                    && self.scene_measurements.contains_key(*name) =>
            {
                self.edit_view(ViewEdit::SceneMeasurement {
                    name: (*name).to_owned(),
                    value: None,
                })
            }
            ("measure", ["delete", name] | ["delete", "local", name]) => {
                self.edit_view(ViewEdit::Measurement {
                    name: (*name).to_owned(),
                    value: None,
                })
            }
            ("measure", ["kind", variant]) => {
                self.measure_kind = Kind::parse(variant)?;
                Ok(())
            }
            ("measure", ["pick", name, variant]) => {
                self.start_measurement_pick(name, Kind::parse(variant)?)
            }
            ("measure", ["cancel"]) => {
                self.cancel_measurement_pick();
                self.say("cancelled measurement picks");
                Ok(())
            }
            ("measure", ["clear"]) => {
                self.measure = crate::Measure::default();
                self.dirty = true;
                self.say("cleared measurement");
                Ok(())
            }
            ("measure", ["point", reference]) => {
                if self.measure_pick.is_none() {
                    return Err("start a measurement with measure pick first".into());
                }
                let (endpoint, label) = self.measurement_endpoint(reference)?;
                self.pick_measurement_atom(endpoint, &label)
            }
            ("measure", [name, variant, indices @ ..])
                if indices.iter().any(|reference| reference.contains(':')) =>
            {
                let value = self.bind_scene_measurement(Kind::parse(variant)?, indices)?;
                self.edit_view(ViewEdit::SceneMeasurement {
                    name: (*name).to_owned(),
                    value: Some(value),
                })
            }
            ("measure", [name, variant, indices @ ..]) => self.edit_view(ViewEdit::Measurement {
                name: (*name).to_owned(),
                value: Some(bind_local(Kind::parse(variant)?, indices)?),
            }),
            ("measure", _) => Err("usage: measure NAME distance|angle|dihedral A B [C D]".into()),
            (command, indices) if indices.iter().any(|reference| reference.contains(':')) => {
                let value = self.bind_scene_measurement(Kind::parse(command)?, indices)?;
                let number = self.scene_measurement_value(value)?;
                self.say(format!("{command} = {}", value.format(number)));
                Ok(())
            }
            (command, indices) => {
                let value = bind_local(Kind::parse(command)?, indices)?;
                let number = self.measurement_value(value)?;
                self.say(format!("{command} = {}", value.format(number)));
                Ok(())
            }
        }
    }

    fn start_measurement_pick(&mut self, name: &str, kind: Kind) -> Result<(), String> {
        if self.mol.is_none() {
            return Err("load a molecule first".into());
        }
        if !valid_name(name) {
            return Err(
                "enter a measurement name using letters, digits, underscores or hyphens".into(),
            );
        }
        self.measure_pick = Some(PickDraft {
            kind,
            name: name.to_owned(),
            endpoints: Vec::new(),
        });
        self.dirty = true;
        Ok(())
    }

    fn cancel_measurement_pick(&mut self) {
        self.measure_pick = None;
        self.dirty = true;
    }

    fn measurement_text(&self, measurement: Measurement) -> String {
        match self.measurement_value(measurement) {
            Ok(value) => measurement.format(value),
            Err(error) => format!("unavailable ({error})"),
        }
    }

    fn pick_measurement_atom(
        &mut self,
        endpoint: SceneEndpoint,
        label: &str,
    ) -> Result<(), String> {
        let mut draft = self
            .measure_pick
            .take()
            .ok_or("start a measurement with measure pick first")?;
        draft.endpoints.push(endpoint);
        self.say(format!(
            "pick {}/{}: {label}",
            draft.endpoints.len(),
            draft.kind.count()
        ));
        if draft.endpoints.len() < draft.kind.count() {
            self.measure_pick = Some(draft);
            return Ok(());
        }
        let value = draft.kind.bind(&draft.endpoints)?;
        if let Some(file) = self.loaded.as_ref()
            && draft
                .endpoints
                .iter()
                .all(|point| point.source == file.node)
        {
            let value = value.try_map(|point| point.active_slot(file))?;
            self.edit_view(ViewEdit::Measurement {
                name: draft.name,
                value: Some(value),
            })
        } else {
            self.edit_view(ViewEdit::SceneMeasurement {
                name: draft.name,
                value: Some(value),
            })
        }
    }

    pub(crate) fn measurement_controls(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for kind in Kind::ALL {
                if ui
                    .selectable_label(kind == self.measure_kind, kind.label())
                    .clicked()
                {
                    self.run_command(&format!("measure kind {}", kind.name()));
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.measure_name)
                    .hint_text("Name")
                    .desired_width(100.0)
                    .char_limit(64),
            );
            if let Some(draft) = &self.measure_pick {
                if ui
                    .button(format!(
                        "Cancel {}/{}",
                        draft.endpoints.len(),
                        draft.kind.count()
                    ))
                    .clicked()
                {
                    self.run_command("measure cancel");
                }
            } else if ui
                .add_enabled(self.mol.is_some(), egui::Button::new("Pick atoms"))
                .clicked()
            {
                let name = self.measure_name.trim().to_owned();
                if valid_name(&name) {
                    self.run_command(&format!("measure pick {name} {}", self.measure_kind.name()));
                } else {
                    self.say(
                        "enter a measurement name using letters, digits, underscores or hyphens",
                    );
                }
            }
            if ui
                .add_enabled(!self.history.is_empty(), egui::Button::new("↶"))
                .on_hover_text("Undo last view edit")
                .clicked()
            {
                self.run_command("undo");
            }
        });
        let mut remove = None;
        for (name, &value) in &self.named_measurements {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .small_button("×")
                    .on_hover_text("Delete measurement")
                    .clicked()
                {
                    remove = Some((name.clone(), "local"));
                }
                ui.label(format!("{name}  {}", self.measurement_text(value)))
                    .on_hover_text(format!("{} {:?}", value.kind().label(), value.slots()));
            });
        }
        for (name, &value) in &self.scene_measurements {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .small_button("×")
                    .on_hover_text("Delete scene measurement")
                    .clicked()
                {
                    remove = Some((name.clone(), "scene"));
                }
                ui.label(format!(
                    "{name}  {}  (scene)",
                    self.scene_measurement_text(value)
                ))
                .on_hover_text(self.scene_measurement_references(value));
            });
        }
        if let Some((name, scope)) = remove {
            self.run_command(&format!("measure delete {scope} {name}"));
        }
    }

    pub(crate) fn paint_named_measurements(
        &self,
        painter: &Painter,
        rect: Rect,
        size: [f32; 2],
        scale: f32,
        active_visible: bool,
    ) {
        let Some(mol) = &self.mol else { return };
        let [w, h] = size;
        let project = |position| {
            let pin = self.cam.project(position, mol.center, w, h)?;
            Some(rect.min + vec2(pin.x / scale, pin.y / scale))
        };
        if active_visible {
            for (name, &measurement) in &self.named_measurements {
                let Ok(value) = self.measurement_value(measurement) else {
                    continue;
                };
                let points = measurement
                    .slots()
                    .iter()
                    .map(|&slot| project(mol.atoms.get(slot)?.pos))
                    .collect::<Option<Vec<_>>>();
                if let Some(points) = points {
                    paint_measurement(
                        painter,
                        &points,
                        measurement.kind(),
                        name,
                        &measurement.format(value),
                    );
                }
            }
        }
        for (name, &measurement) in &self.scene_measurements {
            let Ok(value) = self.scene_measurement_value(measurement) else {
                continue;
            };
            let points = measurement
                .slots()
                .iter()
                .map(|&endpoint| project(self.scene_measurement_display_position(endpoint)?))
                .collect::<Option<Vec<_>>>();
            if let Some(points) = points {
                paint_measurement(
                    painter,
                    &points,
                    measurement.kind(),
                    name,
                    &measurement.format(value),
                );
            }
        }
    }
}

fn paint_measurement(
    painter: &Painter,
    points: &[egui::Pos2],
    kind: Kind,
    name: &str,
    result: &str,
) {
    let color = Color32::from_rgb(240, 230, 120);
    for pair in points.windows(2) {
        painter.line_segment([pair[0], pair[1]], Stroke::new(1.25, color));
    }
    for &point in points {
        painter.circle_filled(point, 2.0, color);
    }
    let anchor = match kind {
        Kind::Distance => points[0].lerp(points[1], 0.5),
        Kind::Angle => points[1],
        Kind::Dihedral => points[1].lerp(points[2], 0.5),
    };
    painter.text(
        anchor - vec2(0.0, 3.0),
        Align2::CENTER_BOTTOM,
        format!("{name}  {result}"),
        FontId::proportional(13.0),
        color,
    );
}
