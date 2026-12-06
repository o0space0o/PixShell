use std::f64::consts::TAU;

use crate::camera::{Camera, REGION_SIZE, cross, dot};

/// The playhead for seeded galaxy motion, in display seconds.
#[derive(Clone, Copy, Default)]
pub(crate) struct Motion {
    seconds: f64,
    cache_pressure: f32,
}

impl Motion {
    pub(crate) fn new(seconds: f64) -> Self {
        Self {
            seconds,
            cache_pressure: 0.0,
        }
    }

    pub(crate) fn for_travel(seconds: f64, camera: &Camera, level: u8) -> Self {
        let mut motion = Self::new(seconds);
        if level > 0 {
            let regions_per_second = camera.travel_speed() / REGION_SIZE;
            let t = ((regions_per_second - 3.0) / 3.0).clamp(0.0, 1.0) as f32;
            motion.cache_pressure = t * t * (3.0 - 2.0 * t) * (f32::from(level.min(100)) / 100.0);
        }
        motion
    }

    pub(crate) fn cache_pressure(self) -> f32 {
        self.cache_pressure
    }

    pub(crate) fn is_static(self) -> bool {
        self.seconds == 0.0
    }

    /// Circular motion in a seeded three-dimensional plane. Subtract the
    /// initial point so zero time uses the authored galaxy position.
    pub(crate) fn orbit(self, seed: u32, radius: f64) -> [f64; 3] {
        if self.is_static() {
            return [0.0; 3];
        }
        let axis = direction(seed ^ 0x7d90_41c5);
        let reference = if axis[1].abs() < 0.85 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let tangent = cross(axis, reference);
        let inverse_length = dot(tangent, tangent).sqrt().recip();
        let tangent = tangent.map(|value| value * inverse_length);
        let second = cross(axis, tangent);
        let phase = TAU * unit_sample(seed ^ 0xac38_56f1);
        let angle = self.angle(seed ^ 0x180b_91cd, 44.0, 135.0);
        // The chord identity keeps very small displacements accurate.
        let amplitude = 2.0 * radius * (angle * 0.5).sin();
        let (sine, cosine) = (phase + angle * 0.5).sin_cos();
        std::array::from_fn(|i| amplitude * (cosine * second[i] - sine * tangent[i]))
    }

    pub(crate) fn spin(self, seed: u32) -> Rotation {
        if self.is_static() {
            return Rotation::IDENTITY;
        }
        let axis = direction(seed ^ 0xad08_6e2b);
        let angle = self.angle(seed ^ 0xd97c_4317, 17.0, 85.0);
        let (sine, cosine) = angle.sin_cos();
        Rotation { axis, sine, cosine }
    }

    fn angle(self, seed: u32, shortest: f64, longest: f64) -> f64 {
        let period = shortest + (longest - shortest) * unit_sample(seed);
        let hand = if mix(seed ^ 0x749e_db18) & 1 == 0 {
            1.0
        } else {
            -1.0
        };
        hand * TAU * (self.seconds % period) / period
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Rotation {
    axis: [f64; 3],
    sine: f64,
    cosine: f64,
}

impl Rotation {
    const IDENTITY: Self = Self {
        axis: [0.0, 1.0, 0.0],
        sine: 0.0,
        cosine: 1.0,
    };

    pub(crate) fn apply(self, vector: [f64; 3]) -> [f64; 3] {
        if self.sine == 0.0 && self.cosine == 1.0 {
            return vector;
        }
        let normal = cross(self.axis, vector);
        let along = (1.0 - self.cosine) * dot(self.axis, vector);
        std::array::from_fn(|i| {
            self.cosine * vector[i] + self.sine * normal[i] + along * self.axis[i]
        })
    }
}

fn direction(seed: u32) -> [f64; 3] {
    let vertical = 2.0 * unit_sample(seed) - 1.0;
    let radial = (1.0 - vertical * vertical).sqrt();
    let (sine, cosine) = (TAU * unit_sample(seed ^ 0x1fa8_7279)).sin_cos();
    [radial * cosine, vertical, radial * sine]
}

fn unit_sample(seed: u32) -> f64 {
    (f64::from(mix(seed)) + 0.5) * (1.0 / 4_294_967_296.0)
}

fn mix(mut bits: u32) -> u32 {
    bits = (bits ^ (bits >> 16)).wrapping_mul(0x7feb_352d);
    bits = (bits ^ (bits >> 15)).wrapping_mul(0x846c_a68b);
    bits ^ (bits >> 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_starts_exactly_at_the_catalog_pose() {
        let motion = Motion::default();
        assert_eq!(motion.orbit(145, 8.0), [0.0; 3]);
        let point = [1.0, -0.5, 4.0];
        assert_eq!(motion.spin(145).apply(point), point);
    }

    #[test]
    fn independent_tracks_are_bounded_and_rotations_preserve_distances() {
        let point = [1.0, -0.5, 4.0];
        for seed in 0..100 {
            let motion = Motion::new(8.75);
            let displacement = motion.orbit(seed, 8.0);
            let adjacent = motion.orbit(seed + 1, 8.0);
            assert_ne!(displacement, adjacent);
            assert!(dot(displacement, displacement) <= 16.0_f64.powi(2));
            let rotated = motion.spin(seed).apply(point);
            assert_ne!(rotated, point);
            assert!((dot(rotated, rotated) - dot(point, point)).abs() < 1e-12);
        }
    }

    #[test]
    fn displacements_join_continuously_at_the_orbital_period() {
        let seed = 251;
        let period = 44.0 + 91.0 * unit_sample(seed ^ 0x180b_91cd);
        let left = Motion::new(period - 1e-6).orbit(seed, 8.0);
        let right = Motion::new(period + 1e-6).orbit(seed, 8.0);
        assert!(left.iter().zip(right).all(|(a, b)| (a - b).abs() < 1e-5));
    }
}
