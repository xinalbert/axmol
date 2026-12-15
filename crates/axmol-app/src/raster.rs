//! Draws the molecular layer into RGBA8 with depth and per-pixel picking IDs.
//! egui composes this texture with measurement labels for display and PNG export.

mod solids;

use crate::{
    render_data::{self, DrawLighting, Geometry, Line, Overlay, Primitive, RenderObject},
    scene::{Camera, Molecule, NEAR, Style},
};
use solids::Projection;

/// An RGBA8 framebuffer with a depth buffer and a pick id per pixel.
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    depth: Vec<f32>,
    /// Per-pixel pick slot (-1 for background).
    pub pick_id: Vec<i64>,
}

impl Frame {
    #[must_use]
    pub fn blank(width: u32, height: u32, bg: [u8; 3]) -> Self {
        let [r, g, b] = bg;
        Self::cleared([width, height], [r, g, b, 255])
    }

    fn cleared([width, height]: [u32; 2], color: [u8; 4]) -> Self {
        let w = width.max(1) as usize;
        let h = height.max(1) as usize;
        Self {
            width: w,
            height: h,
            rgba: color.repeat(w * h),
            depth: vec![f32::MAX; w * h],
            pick_id: vec![-1i64; w * h],
        }
    }

    #[inline]
    fn write(&mut self, x: i64, y: i64, depth: f32, rgb: [u8; 3], pick: i64) {
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
            return;
        };
        if x >= self.width || y >= self.height {
            return;
        }
        let idx = y * self.width + x;
        if depth < self.depth[idx] {
            self.depth[idx] = depth;
            let p = idx * 4;
            self.rgba[p..p + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            self.pick_id[idx] = pick;
        }
    }

    pub fn outline_selection(&mut self, slots: &[u32], color: [f32; 3]) {
        if !slots.contains(&1) {
            return;
        }
        let is_selected = |id| {
            usize::try_from(id)
                .ok()
                .and_then(|slot| slots.get(slot))
                .is_some_and(|&flag| flag != 0)
        };
        let color = to_u8(color);
        for (index, &center) in self.pick_id.iter().enumerate() {
            let center_selected = is_selected(center);
            if center >= 0 && !center_selected {
                continue;
            }
            let x = index % self.width;
            let y = index / self.width;
            let edge = (y.saturating_sub(1)..=(y + 1).min(self.height - 1)).any(|row| {
                (x.saturating_sub(1)..=(x + 1).min(self.width - 1)).any(|column| {
                    let neighbor = self.pick_id[row * self.width + column];
                    if neighbor == center {
                        return false;
                    }
                    if center_selected {
                        neighbor >= 0 && !is_selected(neighbor)
                    } else {
                        is_selected(neighbor)
                    }
                })
            });
            if edge {
                self.rgba[index * 4..index * 4 + 4]
                    .copy_from_slice(&[color[0], color[1], color[2], 255]);
            }
        }
    }

    /// Reads the frame back as an egui image.
    #[must_use]
    #[cfg(feature = "desktop")]
    pub fn to_color_image(&self) -> egui::ColorImage {
        let pixels = self
            .rgba
            .chunks_exact(4)
            .map(|p| egui::Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]))
            .collect();
        egui::ColorImage::new([self.width, self.height], pixels)
    }
}

/// Renders the whole scene for one camera position.
#[must_use]
pub fn render(
    mol: &Molecule,
    cam: &Camera,
    style: &Style,
    width: u32,
    height: u32,
    overlays: &[Overlay],
) -> Frame {
    let lighting = Geometry(std::iter::once(RenderObject {
        node: 0,
        molecule: mol,
        style,
        backbone: None,
    }))
    .lighting(style);
    let [r, g, b] = to_u8(style.background);
    render_lit_primitives(
        mol.center,
        cam,
        &lighting,
        [width, height],
        render_data::primitives(mol, style, 0)
            .into_iter()
            .chain(overlays.iter().map(Overlay::line)),
        [r, g, b, 255],
    )
}

pub fn render_primitives(
    center: [f32; 3],
    cam: &Camera,
    style: &Style,
    size: [u32; 2],
    primitives: impl IntoIterator<Item = Primitive>,
) -> Frame {
    let [r, g, b] = to_u8(style.background);
    render_primitives_with_clear(center, cam, style, size, primitives, [r, g, b, 255])
}

pub fn render_primitives_with_clear(
    center: [f32; 3],
    cam: &Camera,
    style: &Style,
    size: [u32; 2],
    primitives: impl IntoIterator<Item = Primitive>,
    clear: [u8; 4],
) -> Frame {
    render_lit_primitives(
        center,
        cam,
        &DrawLighting {
            lights: style.lights,
            viewport: style.lighting(),
            ..Default::default()
        },
        size,
        primitives,
        clear,
    )
}

pub fn render_lit_primitives(
    center: [f32; 3],
    cam: &Camera,
    lighting: &DrawLighting,
    size: [u32; 2],
    primitives: impl IntoIterator<Item = Primitive>,
    clear: [u8; 4],
) -> Frame {
    let mut fr = Frame::cleared(size, clear);
    let [w, h] = projection_size(size);
    let line_size = projection_size(size.map(|edge| edge.max(1)));
    let rig = lighting.lights;
    let light = [
        normalize([rig.x, rig.y, 0.7]),
        normalize([-0.45, -0.35, 0.82]),
        normalize([-0.65, 0.6, -0.48]),
        [rig.key, rig.fill, rig.rim],
    ];

    let projection = Projection::new(cam, w, h);
    let view = cam.view_transform(center);
    for primitive in primitives {
        match primitive {
            Primitive::Line(line) => {
                draw_line(&mut fr, cam, center, line_size, line);
            }
            Primitive::Cylinder {
                ends,
                radius,
                materials,
            } => {
                projection.cylinder(
                    &mut fr,
                    ends.map(|p| view.position(p)),
                    radius,
                    materials,
                    &light,
                    materials.map(|material| lighting.for_slot(material.slot)),
                );
            }
            Primitive::Sphere {
                center,
                radius,
                material,
            } => {
                projection.sphere(
                    &mut fr,
                    view.position(center),
                    radius,
                    material,
                    &light,
                    lighting.for_slot(material.slot),
                );
            }
        }
    }
    fr
}

#[expect(
    clippy::cast_precision_loss,
    reason = "screen projection uses f32 dimensions"
)]
fn projection_size(size: [u32; 2]) -> [f32; 2] {
    size.map(|edge| edge as f32)
}

pub fn to_u8(color: [f32; 3]) -> [u8; 3] {
    color.map(|channel| channel_byte(channel.clamp(0.0, 1.0) * 255.0))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped color channels are quantized to RGBA8 by truncation"
)]
fn channel_byte(value: f32) -> u8 {
    value.clamp(0.0, 255.0) as u8
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).max(1e-9).sqrt();
    [v[0] / l, v[1] / l, v[2] / l]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn shade(
    base: [f32; 3],
    n: [f32; 3],
    &[light, fill, rim, [key_gain, fill_gain, rim_gain]]: &[[f32; 3]; 4],
    [ambient, direct, reflect, specular, shininess]: [f32; 5],
) -> [u8; 3] {
    let lambert = dot(n, light).max(0.0) * key_gain
        + dot(n, fill).max(0.0) * fill_gain
        + dot(n, rim).max(0.0) * rim_gain;
    let halfway = normalize([light[0], light[1], light[2] + 1.0]);
    // `shininess` is the specular exponent of the target's movable lights
    // (CSettingInfo row 86, default 55.0, evidence
    // ev_979b4b54d7faf5244ec8f8fc2507e10994fdabc78b94510746cf5109fee308a0,
    // label: observed).  An earlier build hardcoded 48.0, which was estimated.
    let spec = dot(n, halfway).max(0.0).powf(shininess) * specular * key_gain;
    let v = ambient + direct * lambert;
    base.map(|channel| channel_byte(channel * v * 255.0 + spec * reflect * 255.0))
}

/// Unlit constant-width line (representation lines, measurements).
fn draw_line(
    frame: &mut Frame,
    cam: &Camera,
    center: [f32; 3],
    [width, height]: [f32; 2],
    line: Line,
) {
    let Some(s0) = cam.project(line.ends[0], center, width, height) else {
        return;
    };
    let Some(s1) = cam.project(line.ends[1], center, width, height) else {
        return;
    };
    let dx = s1.x - s0.x;
    let dy = s1.y - s0.y;
    let len2 = dx * dx + dy * dy;
    let offset = line.offset_px / len2.sqrt().max(1e-3);
    let [x0, x1] = [s0.x - dy * offset, s1.x - dy * offset];
    let [y0, y1] = [s0.y + dx * offset, s1.y + dx * offset];
    let radius = (line.width * 0.5).floor().max(0.0) + 0.5;
    let pick = line
        .pick_slot
        .and_then(|id| i64::try_from(id).ok())
        .unwrap_or(-1);
    // Bound the inner loop along the line to keep long diagonals inexpensive.
    let (x0, x1, y0, dx, dy, width, height, transposed) = if dy.abs() > dx.abs() {
        (y0, y1, x0, dy, dx, height, width, true)
    } else {
        (x0, x1, y0, dx, dy, width, height, false)
    };
    let outer = pixel_range(x0.min(x1) - radius, x0.max(x1) + radius, width);
    for x in outer {
        let along = pixel_coordinate(x) - x0;
        let t = if dx.abs() > 1e-3 {
            (along / dx).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let row = y0 + dy * t;
        for y in pixel_range(row - 2.0 * radius, row + 2.0 * radius, height) {
            let cross = pixel_coordinate(y) - y0;
            let t = ((along * dx + cross * dy) / len2.max(1e-6)).clamp(0.0, 1.0);
            if (along - dx * t).powi(2) + (cross - dy * t).powi(2) <= radius * radius {
                let depth = s0.depth + (s1.depth - s0.depth) * t - NEAR;
                let (x, y) = if transposed { (y, x) } else { (x, y) };
                let rgb = to_u8(crate::render_data::mix_color(line.colors, t));
                frame.write(x, y, depth, rgb, pick);
            }
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "rounded, clipped viewport pixels"
)]
fn pixel_range(low: f32, high: f32, limit: f32) -> std::ops::Range<i64> {
    (low.ceil().clamp(0.0, limit) as i64)..((high.floor() + 1.0).clamp(0.0, limit) as i64)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "viewport pixels fit exactly in f32"
)]
fn pixel_coordinate(pixel: i64) -> f32 {
    pixel as f32
}

/// Nearest visible atom to a screen point, within `max_px` (fallback pick).
#[must_use]
pub fn nearest_atom(
    mol: &Molecule,
    cam: &Camera,
    pixel: [f32; 2],
    size: [f32; 2],
    max_px: f32,
) -> Option<(f32, usize)> {
    let mut best: Option<(f32, usize)> = None;
    for (slot, atom) in mol.atoms.iter().enumerate() {
        if !mol.visible[slot] || !atom.present {
            continue;
        }
        let Some(projected) = cam.project(atom.pos, mol.center, size[0], size[1]) else {
            continue;
        };
        let distance = (projected.x - pixel[0]).hypot(projected.y - pixel[1]);
        if distance <= max_px && best.is_none_or(|(closest, _)| distance < closest) {
            best = Some((distance, slot));
        }
    }
    best
}

/// Distance in angstroms between two atoms.
#[must_use]
pub fn atom_distance(mol: &Molecule, a: usize, b: usize) -> Option<f64> {
    let a = mol.atoms.get(a)?;
    let b = mol.atoms.get(b)?;
    if !a.present || !b.present {
        return None;
    }
    let pa = a.pos;
    let pb = b.pos;
    let dx = f64::from(pa[0] - pb[0]);
    let dy = f64::from(pa[1] - pb[1]);
    let dz = f64::from(pa[2] - pb[2]);
    Some((dx * dx + dy * dy + dz * dz).sqrt())
}

/// Human-readable atom label: /chain/residueResidueNameAtomNumber.
#[must_use]
pub fn describe_atom(mol: &Molecule, i: usize) -> String {
    let Some(a) = mol.atoms.get(i) else {
        return String::new();
    };
    format!("/{}/{}/{}/{}", a.chain, a.residue_name, a.residue, a.name)
}

#[cfg(test)]
mod tests;
