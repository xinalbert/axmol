//! Ordered atom measurements on the active record's original coordinates.

#[cfg(test)]
mod tests;

use axmol_core::{CoordinateFrame, PositionAngstrom, Topology};
use egui::{Align2, Color32, FontId, Painter, Rect, Stroke, Ui, vec2};

use crate::{
    AxmolApp,
    view_edit::{History, ViewEdit},
};

pub(super) const MEASUREMENT_LIMIT: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Measurement {
    Distance([usize; 2]),
    Angle([usize; 3]),
    Dihedral([usize; 4]),
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    #[default]
    Distance,
    Angle,
    Dihedral,
}

impl Kind {
    pub(super) const ALL: [Self; 3] = [Self::Distance, Self::Angle, Self::Dihedral];

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Distance => "distance",
            Self::Angle => "angle",
            Self::Dihedral => "dihedral",
        }
    }

    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Distance => "Distance",
            Self::Angle => "Angle",
            Self::Dihedral => "Dihedral",
        }
    }

    pub(super) const fn count(self) -> usize {
        match self {
            Self::Distance => 2,
            Self::Angle => 3,
            Self::Dihedral => 4,
        }
    }

    pub(super) fn bind(self, slots: &[usize]) -> Result<Measurement, String> {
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

impl Measurement {
    pub(super) const fn kind(self) -> Kind {
        match self {
            Self::Distance(_) => Kind::Distance,
            Self::Angle(_) => Kind::Angle,
            Self::Dihedral(_) => Kind::Dihedral,
        }
    }

    pub(super) fn slots(&self) -> &[usize] {
        match self {
            Self::Distance(slots) => slots,
            Self::Angle(slots) => slots,
            Self::Dihedral(slots) => slots,
        }
    }

    pub(super) fn evaluate(
        self,
        topology: &Topology,
        frame: &CoordinateFrame,
    ) -> Result<f64, String> {
        let position = |slot: usize| {
            let index = topology
                .atoms()
                .get(slot)
                .and_then(|atom| topology.atom_index(atom.key()))
                .ok_or_else(|| format!("atom index {slot} out of range"))?;
            frame
                .position(index)
                .ok_or_else(|| format!("coordinates missing for atom {slot} in this frame"))
        };
        let value = match self {
            Self::Distance([a, b]) => length(sub(position(a)?, position(b)?)),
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

    pub(super) fn format(self, value: f64) -> String {
        let unit = match self {
            Self::Distance(_) => "Å",
            Self::Angle(_) | Self::Dihedral(_) => "°",
        };
        format!("{value:.2} {unit}")
    }
}

pub(super) fn valid_name(name: &str) -> bool {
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

pub(super) struct PickDraft {
    kind: Kind,
    name: String,
    slots: Vec<usize>,
}

impl AxmolApp {
    pub(super) fn clear_measurement_workspace(&mut self) {
        self.named_measurements.clear();
        self.measure_pick = None;
        self.history = History::default();
    }

    pub(super) fn measurement_value(&self, value: Measurement) -> Result<f64, String> {
        let structure = self.active_structure().ok_or("load a molecule first")?;
        let frame = self.active_frame().ok_or("no active frame")?;
        value.evaluate(structure.topology(), frame)
    }

    pub(super) fn measurement_command(
        &mut self,
        command: &str,
        args: &[&str],
    ) -> Result<(), String> {
        let kind = |value: &str| {
            Kind::ALL
                .into_iter()
                .find(|kind| kind.name().eq_ignore_ascii_case(value))
                .ok_or_else(|| format!("unknown measurement kind {value}"))
        };
        let bind = |kind: Kind, slots: &[&str]| {
            let slots = slots
                .iter()
                .map(|value| {
                    value
                        .parse::<usize>()
                        .map_err(|_| format!("invalid zero-based atom index {value}"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            kind.bind(&slots)
        };
        match (command.to_ascii_lowercase().as_str(), args) {
            ("undo", []) => self.edit_view(ViewEdit::Undo),
            ("undo", _) => Err("usage: undo".into()),
            ("measure", ["list"] | []) => {
                let mut lines = self
                    .named_measurements
                    .iter()
                    .map(|(name, &value)| format!("{name} = {}", self.measurement_text(value)))
                    .collect::<Vec<_>>();
                if lines.is_empty() {
                    lines.push("no named measurements".into());
                }
                self.say(lines.join("\n"));
                Ok(())
            }
            ("measure", ["delete", name]) => self.edit_view(ViewEdit::Measurement {
                name: (*name).to_owned(),
                value: None,
            }),
            ("measure", ["kind", variant]) => {
                self.measure_kind = kind(variant)?;
                Ok(())
            }
            ("measure", ["pick", name, variant]) => {
                self.start_measurement_pick(name, kind(variant)?)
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
            ("measure", ["point", index]) => {
                let slot = index
                    .parse::<usize>()
                    .map_err(|_| "expected a zero-based atom index")?;
                let atom = self
                    .mol
                    .as_ref()
                    .and_then(|mol| mol.atoms.get(slot))
                    .ok_or("atom index is outside the active record")?;
                if !atom.present {
                    return Err("atom is absent from the active frame".into());
                }
                let label = format!("{} {}", atom.symbol, atom.name);
                if !self.pick_measurement_atom(slot, &label) {
                    return Err("start a measurement with measure pick first".into());
                }
                Ok(())
            }
            ("measure", [name, variant, indices @ ..]) => self.edit_view(ViewEdit::Measurement {
                name: (*name).to_owned(),
                value: Some(bind(kind(variant)?, indices)?),
            }),
            ("measure", _) => Err("usage: measure NAME distance|angle|dihedral A B [C D]".into()),
            (command, indices) => {
                let value = bind(kind(command)?, indices)?;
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
            slots: Vec::new(),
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

    pub(super) fn pick_measurement_atom(&mut self, slot: usize, label: &str) -> bool {
        let Some(mut draft) = self.measure_pick.take() else {
            return false;
        };
        draft.slots.push(slot);
        self.say(format!(
            "pick {}/{}: {label}",
            draft.slots.len(),
            draft.kind.count()
        ));
        if draft.slots.len() == draft.kind.count() {
            let applied = draft.kind.bind(&draft.slots).and_then(|value| {
                self.edit_view(ViewEdit::Measurement {
                    name: draft.name,
                    value: Some(value),
                })
            });
            if let Err(error) = applied {
                self.say(error);
            }
        } else {
            self.measure_pick = Some(draft);
        }
        true
    }

    pub(super) fn measurement_controls(&mut self, ui: &mut Ui) {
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
                        draft.slots.len(),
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
                    remove = Some(name.clone());
                }
                ui.label(format!("{name}  {}", self.measurement_text(value)))
                    .on_hover_text(format!("{} {:?}", value.kind().label(), value.slots()));
            });
        }
        if let Some(name) = remove {
            self.run_command(&format!("measure delete {name}"));
        }
    }

    pub(super) fn paint_named_measurements(
        &self,
        painter: &Painter,
        rect: Rect,
        w: f32,
        h: f32,
        scale: f32,
    ) {
        let Some(mol) = &self.mol else { return };
        let color = Color32::from_rgb(240, 230, 120);
        for (name, &measurement) in &self.named_measurements {
            let Ok(value) = self.measurement_value(measurement) else {
                continue;
            };
            let projected = measurement
                .slots()
                .iter()
                .map(|&slot| {
                    let atom = mol.atoms.get(slot)?;
                    let pin = self.cam.project(atom.pos, mol.center, w, h)?;
                    Some(rect.min + vec2(pin.x / scale, pin.y / scale))
                })
                .collect::<Option<Vec<_>>>();
            let Some(points) = projected else { continue };
            for pair in points.windows(2) {
                painter.line_segment([pair[0], pair[1]], Stroke::new(1.25, color));
            }
            for &point in &points {
                painter.circle_filled(point, 2.0, color);
            }
            let anchor = match measurement {
                Measurement::Angle(_) => points[1],
                Measurement::Distance(_) => points[0].lerp(points[1], 0.5),
                Measurement::Dihedral(_) => points[1].lerp(points[2], 0.5),
            };
            painter.text(
                anchor - vec2(0.0, 3.0),
                Align2::CENTER_BOTTOM,
                format!("{name}  {}", measurement.format(value)),
                FontId::proportional(13.0),
                color,
            );
        }
    }
}
