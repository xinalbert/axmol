//! Ray intersections for the cylinder walls and spherical joints.
//! Ray depth is measured along camera Z in Å for both kinds of surface.

use super::{Camera, Frame, dot, shade, sub};
use crate::render_data::{Material, bond_color};

type Vec3 = [f32; 3];
use crate::scene::NEAR;

fn along(position: Vec3, direction: Vec3, distance: f32) -> Vec3 {
    [
        position[0] + direction[0] * distance,
        position[1] + direction[1] * distance,
        position[2] + direction[2] * distance,
    ]
}

pub(super) struct Projection {
    origin: [f32; 2],
    scale: f32,
    far: f32,
}

impl Projection {
    pub(super) fn new(cam: &Camera, w: f32, h: f32) -> Self {
        Self {
            origin: [0.5 * w + cam.pan[0], 0.5 * h + cam.pan[1]],
            scale: cam.projection_scale(h),
            far: cam.far_clip(),
        }
    }

    // The projected box of each endpoint sphere bounds the rounded segment
    // between them, since the segment is their convex hull.
    fn bounds(&self, center: Vec3, radius: f32) -> [f32; 4] {
        if self.far.is_finite() {
            let x = self.origin[0] + self.scale * center[0];
            let y = self.origin[1] - self.scale * center[1];
            let r = self.scale * radius;
            return [x - r, y - r, x + r, y + r];
        }
        if center[2] <= radius + NEAR {
            return [
                f32::NEG_INFINITY,
                f32::NEG_INFINITY,
                f32::INFINITY,
                f32::INFINITY,
            ];
        }
        let projected_x = center[0] / center[2];
        let projected_y = -center[1] / center[2];
        let expansion = self.scale * radius / (center[2] - radius);
        let radius_x = expansion * (1.0 + projected_x.abs());
        let radius_y = expansion * (1.0 + projected_y.abs());
        let center_x = self.origin[0] + self.scale * projected_x;
        let center_y = self.origin[1] + self.scale * projected_y;
        [
            center_x - radius_x,
            center_y - radius_y,
            center_x + radius_x,
            center_y + radius_y,
        ]
    }

    // Pixel bounds are clipped to the framebuffer before conversion. Frame
    // dimensions originate as u32 values, and those pixels fit precisely in f32
    // at the viewport sizes supported by the desktop application.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_precision_loss
    )]
    fn draw(
        &self,
        frame: &mut Frame,
        pixel_bounds: [f32; 4],
        light_direction: &[Vec3; 4],
        intersect: impl Fn(Vec3, Vec3) -> Option<(f32, Vec3, Material, [f32; 5])>,
    ) {
        let [left, top, right, bottom] = pixel_bounds;
        let end_x = (right.floor() as i64).min(frame.width as i64 - 1);
        let end_y = (bottom.floor() as i64).min(frame.height as i64 - 1);
        for y in (top.ceil() as i64).max(0)..=end_y {
            let ray_y = (self.origin[1] - y as f32) / self.scale;
            for x in (left.ceil() as i64).max(0)..=end_x {
                let point = [(x as f32 - self.origin[0]) / self.scale, ray_y];
                let (origin, ray) = if self.far.is_finite() {
                    ([point[0], point[1], 0.0], [0.0, 0.0, 1.0])
                } else {
                    ([0.0; 3], [point[0], point[1], 1.0])
                };
                if let Some((depth, normal, material, lighting)) = intersect(origin, ray)
                    && depth < self.far
                {
                    let n = [normal[0], normal[1], -normal[2]];
                    frame.write(
                        x,
                        y,
                        depth,
                        shade(material.color, n, light_direction, lighting),
                        i64::try_from(material.slot).expect("atom slot fits in a signed pick ID"),
                    );
                }
            }
        }
    }

    pub(super) fn sphere(
        &self,
        frame: &mut Frame,
        center: Vec3,
        radius: f32,
        material: Material,
        light_direction: &[Vec3; 4],
        lighting: [f32; 5],
    ) {
        if center[2] + radius <= NEAR {
            return;
        }
        self.draw(
            frame,
            self.bounds(center, radius),
            light_direction,
            |origin, ray| {
                let offset = offset_at_center(origin, ray, center);
                let [front, back] = roots(offset, ray, radius)?;
                let distance = if center[2] + front > NEAR {
                    front
                } else {
                    back
                };
                let depth = center[2] + distance;
                let normal = along(offset, ray, distance).map(|component| component / radius);
                (depth > NEAR).then_some((depth, normal, material, lighting))
            },
        );
    }

    pub(super) fn cylinder(
        &self,
        frame: &mut Frame,
        [start, end]: [Vec3; 2],
        radius: f32,
        end_materials: [Material; 2],
        light_direction: &[Vec3; 4],
        lighting: [[f32; 5]; 2],
    ) {
        let axis = sub(end, start);
        let length = dot(axis, axis).sqrt();
        if length <= f32::EPSILON || start[2].max(end[2]) + radius <= NEAR {
            return;
        }
        let unit_axis = axis.map(|component| component / length);
        let start_bounds = self.bounds(start, radius);
        let end_bounds = self.bounds(end, radius);
        let pixel_bounds = [
            start_bounds[0].min(end_bounds[0]),
            start_bounds[1].min(end_bounds[1]),
            start_bounds[2].max(end_bounds[2]),
            start_bounds[3].max(end_bounds[3]),
        ];
        self.draw(frame, pixel_bounds, light_direction, |origin, ray| {
            let offset = offset_at_center(origin, ray, start);
            let axial_origin = dot(offset, unit_axis);
            let axial_direction = dot(ray, unit_axis);
            let radial_origin = along(offset, unit_axis, -axial_origin);
            let radial_direction = along(ray, unit_axis, -axial_direction);
            for distance in roots(radial_origin, radial_direction, radius)? {
                let axial_position = axial_origin + distance * axial_direction;
                let depth = start[2] + distance;
                if depth > NEAR && (0.0..=length).contains(&axial_position) {
                    let end = usize::from(axial_position >= length * 0.5);
                    let normal = along(radial_origin, radial_direction, distance)
                        .map(|component| component / radius);
                    let material = Material {
                        color: bond_color(
                            end_materials.map(|material| material.color),
                            axial_position / length,
                        ),
                        ..end_materials[end]
                    };
                    return Some((depth, normal, material, lighting[end]));
                }
            }
            None
        });
    }
}

// Start the calculation on the endpoint's depth plane to avoid subtracting
// squared camera distances to recover a sub-angstrom radius.
fn offset_at_center(origin: Vec3, ray: Vec3, center: Vec3) -> Vec3 {
    [
        origin[0] + ray[0] * center[2] - center[0],
        origin[1] + ray[1] * center[2] - center[1],
        0.,
    ]
}

// Solve |p + t d| = r in the sphere or cylinder's radial coordinates.
fn roots(point: Vec3, direction: Vec3, radius: f32) -> Option<[f32; 2]> {
    let direction_length_squared = dot(direction, direction);
    if direction_length_squared <= f32::MIN_POSITIVE {
        return None;
    }
    let closest_distance = -dot(point, direction) / direction_length_squared;
    let closest_point = along(point, direction, closest_distance);
    let chord_squared = radius * radius - dot(closest_point, closest_point);
    if chord_squared < 0.0 {
        return None;
    }
    let half_chord = (chord_squared / direction_length_squared).sqrt();
    Some([closest_distance - half_chord, closest_distance + half_chord])
}
