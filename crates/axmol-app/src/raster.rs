//! Draws the molecular layer into RGBA8 with depth and per-pixel picking IDs.
//! egui composes this texture with measurement labels for display and PNG export.

mod solids;

use crate::{
    render_data::{self, Overlay, Primitive},
    scene::{Camera, Molecule, Style},
};
use solids::Projection;

/// An RGBA8 framebuffer with a depth buffer and a pick id per pixel.
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    depth: Vec<f32>,
    /// Per-pixel atom slot id (-1 for background), for exact click picking.
    pub pick_id: Vec<i64>,
}

impl Frame {
    #[must_use]
    pub fn blank(width: u32, height: u32, bg: [u8; 3]) -> Self {
        let w = width.max(1) as usize;
        let h = height.max(1) as usize;
        let mut rgba = vec![0u8; w * h * 4];
        for px in rgba.chunks_exact_mut(4) {
            px[0] = bg[0];
            px[1] = bg[1];
            px[2] = bg[2];
            px[3] = 255;
        }
        Self {
            width: w,
            height: h,
            rgba,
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
            self.rgba[p] = rgb[0];
            self.rgba[p + 1] = rgb[1];
            self.rgba[p + 2] = rgb[2];
            self.pick_id[idx] = pick;
        }
    }

    /// Reads the frame back as an egui image.
    #[must_use]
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
    render_primitives(
        mol.center,
        cam,
        style,
        [width, height],
        render_data::primitives(mol, style)
            .into_iter()
            .chain(overlays.iter().map(Overlay::line)),
    )
}

pub fn render_primitives(
    center: [f32; 3],
    cam: &Camera,
    style: &Style,
    size: [u32; 2],
    primitives: impl IntoIterator<Item = Primitive>,
) -> Frame {
    let bg = to_u8(style.background);
    let mut fr = Frame::blank(size[0], size[1], bg);
    let [w, h] = projection_size(size);
    let line_size = projection_size(size.map(|edge| edge.max(1)));
    let light = normalize([0.4, 0.6, 0.7]);

    let projection = Projection::new(cam, w, h);
    let view = cam.view_transform(center);
    for primitive in primitives {
        match primitive {
            Primitive::Line { ends, width, color } => {
                draw_line(&mut fr, cam, center, ends, line_size, width, color);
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
                    style,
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
                    style,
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

pub(crate) fn to_u8(color: [f32; 3]) -> [u8; 3] {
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

fn shade(base: [f32; 3], n: [f32; 3], light: &[f32; 3], style: &Style) -> [u8; 3] {
    let lambert = dot(n, *light).max(0.0);
    let halfway = normalize([light[0], light[1], light[2] + 1.0]);
    // `shininess` is the specular exponent of the target's movable lights
    // (CSettingInfo row 86, default 55.0, evidence
    // ev_979b4b54d7faf5244ec8f8fc2507e10994fdabc78b94510746cf5109fee308a0,
    // label: observed).  An earlier build hardcoded 48.0, which was estimated.
    let spec = dot(n, halfway).max(0.0).powf(style.shininess) * style.specular;
    let v = style.ambient + style.direct * lambert;
    base.map(|channel| channel_byte(channel * v * 255.0 + spec * style.reflect * 255.0))
}

/// Unlit constant-width line (representation lines, measurements).
fn draw_line(
    fr: &mut Frame,
    cam: &Camera,
    center: [f32; 3],
    [pa, pb]: [[f32; 3]; 2],
    [w, h]: [f32; 2],
    width: f32,
    col: [f32; 3],
) {
    let Some(s0) = cam.project(pa, center, w, h) else {
        return;
    };
    let Some(s1) = cam.project(pb, center, w, h) else {
        return;
    };
    let rgb = to_u8(col);
    let dx = s1.x - s0.x;
    let dy = s1.y - s0.y;
    let len = (dx * dx + dy * dy).max(1e-3).sqrt();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped line length yields a whole sample count in 1..=6000"
    )]
    let steps = len.clamp(1.0, 6000.0) as u16;
    let ux = dx / len;
    let uy = dy / len;
    let nx = -uy;
    let ny = ux;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "line offsets use whole pixels"
    )]
    let half = (width * 0.5).max(0.5) as i64;
    for s in 0..=steps {
        let t = f32::from(s) / f32::from(steps);
        let cx = s0.x + dx * t;
        let cy = s0.y + dy * t;
        let depth = (s0.depth + (s1.depth - s0.depth) * t) - 1e-3;
        for o in -half..=half {
            #[expect(
                clippy::cast_precision_loss,
                reason = "line interpolation uses f32 pixels"
            )]
            let offset = o as f32;
            #[expect(
                clippy::cast_possible_truncation,
                reason = "projected samples truncate to pixel coordinates before clipping"
            )]
            let [px, py] = [cx + nx * offset, cy + ny * offset].map(|pixel| pixel as i64);
            fr.write(px, py, depth, rgb, -1);
        }
    }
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
