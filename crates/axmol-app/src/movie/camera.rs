//! Sample camera keyframes at integer video frames.

use std::collections::BTreeMap;

use crate::{Camera, scene::dot};

#[derive(Clone, Default)]
pub(super) struct Track(BTreeMap<usize, Camera>);

impl Track {
    pub(super) fn insert(&mut self, frame: usize, camera: Camera) {
        self.0.insert(frame, camera);
    }

    pub(super) fn remove(&mut self, frame: usize) -> bool {
        self.0.remove(&frame).is_some()
    }

    pub(super) fn frames(&self) -> impl Iterator<Item = usize> + '_ {
        self.0.keys().copied()
    }

    pub(super) fn sample(&self, frame: usize) -> Option<Camera> {
        let previous = self.0.range(..=frame).next_back();
        let next = self.0.range(frame..).next();
        match (previous, next) {
            (Some((&first, a)), Some((&last, b))) if first != last => {
                // Ease in and out at each stored camera pose.
                let t = position(frame - first, last - first);
                Some(interpolate(a, b, t * t * (3.0 - 2.0 * t)))
            }
            (Some((_, camera)), _) | (_, Some((_, camera))) => Some(camera.clone()),
            (None, None) => None,
        }
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "validated image dimensions are small"
)]
pub(super) fn dimension(pixels: u32) -> f32 {
    pixels as f32
}

pub(super) fn from_viewport(mut camera: Camera, aspect: f32, height: f32) -> Camera {
    let scale = aspect.min(1.0);
    camera.zoom *= scale;
    camera.pan = camera.pan.map(|offset| offset / (scale * height));
    camera
}

pub(super) fn for_viewport(mut camera: Camera, aspect: f32, height: f32) -> Camera {
    let scale = aspect.min(1.0);
    camera.zoom /= scale;
    camera.pan = camera.pan.map(|offset| offset * scale * height);
    camera
}

#[expect(
    clippy::cast_precision_loss,
    reason = "only a normalized interpolation weight is needed"
)]
fn position(offset: usize, span: usize) -> f32 {
    offset as f32 / span as f32
}

fn interpolate(a: &Camera, b: &Camera, t: f32) -> Camera {
    let mix = |from: f32, to: f32| (to - from).mul_add(t, from);
    let target = a
        .target
        .zip(b.target)
        .map(|(a, b)| std::array::from_fn(|axis| mix(a[axis], b[axis])));
    Camera {
        axes: slerp(a.axes, b.axes, t),
        target,
        distance: mix(a.distance, b.distance),
        zoom: mix(a.zoom, b.zoom),
        fov_deg: mix(a.fov_deg, b.fov_deg),
        pan: std::array::from_fn(|axis| mix(a.pan[axis], b.pan[axis])),
        projection: a.projection,
    }
}

fn quaternion(axes: [[f32; 3]; 3]) -> [f32; 4] {
    // Select the largest quaternion component to keep the divisor away from zero.
    let trace = axes[0][0] + axes[1][1] + axes[2][2];
    if trace > 0.0 {
        let s = (1.0 + trace).sqrt() * 2.0;
        return [
            (axes[2][1] - axes[1][2]) / s,
            (axes[0][2] - axes[2][0]) / s,
            (axes[1][0] - axes[0][1]) / s,
            s / 4.0,
        ];
    }
    let major = (0..3)
        .max_by(|&a, &b| axes[a][a].total_cmp(&axes[b][b]))
        .unwrap_or(0);
    let next = (major + 1) % 3;
    let last = (major + 2) % 3;
    let scale = (1.0 + axes[major][major] - axes[next][next] - axes[last][last]).sqrt() * 2.0;
    let mut result = [0.0; 4];
    result[major] = scale / 4.0;
    result[next] = (axes[major][next] + axes[next][major]) / scale;
    result[last] = (axes[major][last] + axes[last][major]) / scale;
    result[3] = (axes[last][next] - axes[next][last]) / scale;
    result
}

fn slerp(from: [[f32; 3]; 3], to: [[f32; 3]; 3], weight: f32) -> [[f32; 3]; 3] {
    let from = quaternion(from);
    let mut to = quaternion(to);
    let cosine: f32 = from.into_iter().zip(to).map(|(a, b)| a * b).sum();
    if cosine < 0.0 {
        to = to.map(|value| -value);
    }
    let cosine = cosine.abs().min(1.0);
    let [left, right] = if cosine > 0.9995 {
        [1.0 - weight, weight]
    } else {
        let theta = cosine.acos();
        [
            ((1.0 - weight) * theta).sin() / theta.sin(),
            (weight * theta).sin() / theta.sin(),
        ]
    };
    let rotation = std::array::from_fn::<_, 4, _>(|i| left.mul_add(from[i], right * to[i]));
    let length = rotation
        .iter()
        .map(|value| value * value)
        .sum::<f32>()
        .sqrt();
    let [x, y, z, scalar] = rotation.map(|value| value / length);
    let vector = [x, y, z];
    std::array::from_fn(|axis| {
        let unit = std::array::from_fn(|i| if i == axis { 1.0 } else { 0.0 });
        let cross = crate::scene::cross(vector, unit);
        let along = dot(vector, unit);
        // Camera axes are the rows of the rotation matrix.
        std::array::from_fn(|i| {
            (2.0 * scalar * scalar - 1.0) * unit[i] + 2.0 * (along * vector[i] - scalar * cross[i])
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_track_matches_keyframes_and_takes_the_short_arc() {
        let mut a = Camera::default();
        a.set_angles(170_f32.to_radians(), 0.0);
        let mut b = Camera::default();
        b.set_angles(-170_f32.to_radians(), 0.0);
        let mut track = Track::default();
        track.insert(1, a.clone());
        track.insert(11, b.clone());
        for (frame, expected) in [(1, a), (11, b)] {
            let actual = track.sample(frame).unwrap();
            assert_eq!(
                actual.axes.map(|axis| axis.map(f32::to_bits)),
                expected.axes.map(|axis| axis.map(f32::to_bits))
            );
        }
        let middle = track.sample(6).unwrap();
        assert!((middle.angles()[0].abs() - std::f32::consts::PI).abs() < 1e-5);
    }

    #[test]
    fn camera_track_rotates_in_the_expected_direction() {
        let mut a = Camera::default();
        a.set_angles(0.0, 0.3);
        let mut b = Camera::default();
        b.set_angles(std::f32::consts::FRAC_PI_2, 0.3);
        let middle = interpolate(&a, &b, 0.5);
        assert!((middle.angles()[0] - std::f32::consts::FRAC_PI_4).abs() < 1e-5);
        assert!((middle.angles()[1] - 0.3).abs() < 1e-5);
    }
}
