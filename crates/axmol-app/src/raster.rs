//! Software rasterizer: draws a `Molecule` into an RGBA8 buffer with depth and a
//! per-pixel pick id. No GPU, so a saved PNG is pixel-identical to what the
//! viewport shows, and click-to-pick reads the winning atom id.

use crate::scene::{Camera, Molecule, Style};

/// A line drawn over the scene (distance measures); the label is shown by the
/// egui overlay text, not by the rasterizer, so it is kept unrendered here.
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct Overlay {
    pub a: [f32; 3],
    pub b: [f32; 3],
    pub color: [f32; 3],
    pub width: f32,
    pub label: String,
}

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
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            return;
        }
        let idx = (y as usize) * self.width + x as usize;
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
    let bg = to_u8(style.background);
    let mut fr = Frame::blank(width, height, bg);
    let w = width as f32;
    let h = height as f32;
    let light = normalize([0.4, 0.6, 0.7]);

    if style.lines {
        for b in &mol.bonds {
            if !in_range(b.a, mol) || !in_range(b.b, mol) {
                continue;
            }
            if !mol.visible[b.a] || !mol.visible[b.b] {
                continue;
            }
            let sel = mol.selected[b.a] && mol.selected[b.b];
            let col = if sel {
                style.selection_color
            } else {
                mol.color[b.a]
            };
            draw_line(
                &mut fr,
                cam,
                mol,
                mol.atoms[b.a].pos,
                mol.atoms[b.b].pos,
                style.line_width,
                col,
            );
        }
    }

    if style.sticks {
        let rad = style.stick_radius.max(0.02);
        for b in &mol.bonds {
            if !in_range(b.a, mol) || !in_range(b.b, mol) {
                continue;
            }
            if !mol.visible[b.a] || !mol.visible[b.b] {
                continue;
            }
            let sel = mol.selected[b.a] || mol.selected[b.b];
            let ca = if sel {
                style.selection_color
            } else {
                mol.color[b.a]
            };
            let cb = if sel {
                style.selection_color
            } else {
                mol.color[b.b]
            };
            draw_stick(
                &mut fr,
                cam,
                mol,
                mol.atoms[b.a].pos,
                mol.atoms[b.b].pos,
                rad,
                ca,
                cb,
                &light,
                style,
                b.a as i64,
            );
        }
    }

    if style.spheres {
        for (i, a) in mol.atoms.iter().enumerate() {
            if !mol.visible[i] {
                continue;
            }
            let sel = mol.selected[i];
            let col = if sel {
                style.selection_color
            } else {
                mol.color[i]
            };
            let r = a.vdw * style.sphere_scale.max(0.02);
            draw_sphere(
                &mut fr, cam, mol.center, a.pos, r, col, &light, style, i as i64, w, h,
            );
        }
    }
    // When spheres are off, still mark selection with a small ball so picks show.
    if !style.spheres {
        for (i, a) in mol.atoms.iter().enumerate() {
            if !mol.visible[i] || !mol.selected[i] {
                continue;
            }
            let r = style.stick_radius.max(0.25) * 1.2;
            draw_sphere(
                &mut fr,
                cam,
                mol.center,
                a.pos,
                r,
                style.selection_color,
                &light,
                style,
                i as i64,
                w,
                h,
            );
        }
    }

    for ov in overlays {
        draw_line(&mut fr, cam, mol, ov.a, ov.b, ov.width.max(1.0), ov.color);
    }
    fr
}

fn in_range(i: usize, mol: &Molecule) -> bool {
    i < mol.atoms.len()
}

fn to_u8(c: [f32; 3]) -> [u8; 3] {
    [
        (c[0].clamp(0.0, 1.0) * 255.0) as u8,
        (c[1].clamp(0.0, 1.0) * 255.0) as u8,
        (c[2].clamp(0.0, 1.0) * 255.0) as u8,
    ]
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
    [
        (base[0] * v * 255.0 + spec * style.reflect * 255.0).clamp(0.0, 255.0) as u8,
        (base[1] * v * 255.0 + spec * style.reflect * 255.0).clamp(0.0, 255.0) as u8,
        (base[2] * v * 255.0 + spec * style.reflect * 255.0).clamp(0.0, 255.0) as u8,
    ]
}

/// Shaded tube between two atoms (a "stick").
fn draw_stick(
    fr: &mut Frame,
    cam: &Camera,
    mol: &Molecule,
    pa: [f32; 3],
    pb: [f32; 3],
    radius: f32,
    ca: [f32; 3],
    cb: [f32; 3],
    light: &[f32; 3],
    style: &Style,
    pick: i64,
) {
    let Some(s0) = cam.project(pa, mol.center, fr.width as f32, fr.height as f32) else {
        return;
    };
    let Some(s1) = cam.project(pb, mol.center, fr.width as f32, fr.height as f32) else {
        return;
    };
    let dx = s1.x - s0.x;
    let dy = s1.y - s0.y;
    let len = (dx * dx + dy * dy).max(1e-3).sqrt();
    let steps = (len as usize).clamp(1, 4000);
    let ux = dx / len;
    let uy = dy / len;
    let nx = -uy;
    let ny = ux;
    let axis = normalize(sub(pb, pa));
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let cx = s0.x + dx * t;
        let cy = s0.y + dy * t;
        let base = [
            ca[0] * (1.0 - t) + cb[0] * t,
            ca[1] * (1.0 - t) + cb[1] * t,
            ca[2] * (1.0 - t) + cb[2] * t,
        ];
        let depth_center = s0.depth + (s1.depth - s0.depth) * t;
        let rpx = (radius * (s0.scale + (s1.scale - s0.scale) * t)).max(1.0);
        let hi = rpx as i64;
        for o in -hi..=hi {
            let f = (o as f32 / rpx).clamp(-1.0, 1.0);
            let bulge = (1.0 - f * f).max(0.0).sqrt();
            // Surface normal = radial component (screen perp * bulge) blended with
            // the world cylinder normal perpendicular to the bond axis.
            let n = normalize([
                nx * f + axis[0] * bulge * 0.6,
                -ny * f + axis[1] * bulge * 0.6,
                axis[2] * bulge + bulge * 0.4,
            ]);
            let rgb = shade(base, n, light, style);
            let px = (cx + nx * o as f32) as i64;
            let py = (cy + ny * o as f32) as i64;
            let depth = depth_center - bulge * 0.02;
            fr.write(px, py, depth, rgb, pick);
        }
    }
}

/// Shaded sphere (a CPK ball).
fn draw_sphere(
    fr: &mut Frame,
    cam: &Camera,
    center: [f32; 3],
    p: [f32; 3],
    radius: f32,
    col: [f32; 3],
    light: &[f32; 3],
    style: &Style,
    pick: i64,
    w: f32,
    h: f32,
) {
    let Some(s) = cam.project(p, center, w, h) else {
        return;
    };
    let r = (radius * s.scale).max(1.0);
    let ri = r as i64 + 1;
    let cx = s.x as i64;
    let cy = s.y as i64;
    let rsq = r * r;
    for py in (cy - ri)..=(cy + ri) {
        for px in (cx - ri)..=(cx + ri) {
            let ddx = px as f32 - s.x;
            let ddy = py as f32 - s.y;
            let d2 = ddx * ddx + ddy * ddy;
            if d2 > rsq {
                continue;
            }
            let nz = (rsq - d2).sqrt() / r;
            let n = normalize([ddx / r, -ddy / r, nz]);
            let rgb = shade(col, n, light, style);
            let depth = s.depth - nz * radius * 0.5;
            fr.write(px, py, depth, rgb, pick);
        }
    }
}

/// Unlit constant-width line (representation lines, measurements).
fn draw_line(
    fr: &mut Frame,
    cam: &Camera,
    mol: &Molecule,
    pa: [f32; 3],
    pb: [f32; 3],
    width: f32,
    col: [f32; 3],
) {
    let w = fr.width as f32;
    let h = fr.height as f32;
    let Some(s0) = cam.project(pa, mol.center, w, h) else {
        return;
    };
    let Some(s1) = cam.project(pb, mol.center, w, h) else {
        return;
    };
    let rgb = to_u8(col);
    let dx = s1.x - s0.x;
    let dy = s1.y - s0.y;
    let len = (dx * dx + dy * dy).max(1e-3).sqrt();
    let steps = (len as usize).clamp(1, 6000);
    let ux = dx / len;
    let uy = dy / len;
    let nx = -uy;
    let ny = ux;
    let half = (width * 0.5).max(0.5) as i64;
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let cx = s0.x + dx * t;
        let cy = s0.y + dy * t;
        let depth = (s0.depth + (s1.depth - s0.depth) * t) - 1e-3;
        for o in -half..=half {
            let px = (cx + nx * o as f32) as i64;
            let py = (cy + ny * o as f32) as i64;
            fr.write(px, py, depth, rgb, -1);
        }
    }
}

/// Nearest visible atom to a screen point, within `max_px` (fallback pick).
#[must_use]
pub fn nearest_atom(
    mol: &Molecule,
    cam: &Camera,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    max_px: f32,
) -> Option<usize> {
    let mut best: Option<(f32, usize)> = None;
    for (i, a) in mol.atoms.iter().enumerate() {
        if !mol.visible[i] {
            continue;
        }
        let Some(s) = cam.project(a.pos, mol.center, w, h) else {
            continue;
        };
        let d = ((s.x - x).powi(2) + (s.y - y).powi(2)).sqrt();
        if d <= max_px && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, i));
        }
    }
    best.map(|(_, i)| i)
}

/// Distance in angstroms between two atoms.
#[must_use]
pub fn atom_distance(mol: &Molecule, a: usize, b: usize) -> Option<f64> {
    if a >= mol.atoms.len() || b >= mol.atoms.len() {
        return None;
    }
    let pa = mol.atoms[a].pos;
    let pb = mol.atoms[b].pos;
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
