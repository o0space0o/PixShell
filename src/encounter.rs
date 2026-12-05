use crate::camera::dot;

const INFLUENCE_RADII: f64 = 24.0;
const FULL_INFLUENCE_RADII: f64 = 3.0;
const CENTRAL_FADE_RADII: f64 = 0.75;
const DISTANCE_SOFTENING_RADII: f64 = 10.0;
const MAX_DEFLECTION: f64 = 1.6;
const DEFLECTION_CONE: f64 = 0.55;

/// A camera-space render transform for a close approach. Positions and camera
/// movement remain in world space. `center` is right, up and forward.
pub(crate) struct Encounter {
    pub(crate) center: [f64; 3],
    pub(crate) scale: f64,
    pub(crate) transmission: f64,
    softening: f64,
}

impl Encounter {
    pub(crate) fn new(mut center: [f64; 3], radius: f64) -> Self {
        let distance_squared = dot(center, center);
        if distance_squared >= (INFLUENCE_RADII * radius).powi(2) {
            return Self {
                center,
                scale: 1.0,
                transmission: 1.0,
                softening: 0.0,
            };
        }

        let distance = distance_squared.sqrt();
        let radii = distance / radius;
        let influence = 1.0
            - smoothstep((radii - FULL_INFLUENCE_RADII) / (INFLUENCE_RADII - FULL_INFLUENCE_RADII));
        let transmission =
            smoothstep((radii - CENTRAL_FADE_RADII) / (FULL_INFLUENCE_RADII - CENTRAL_FADE_RADII));
        let softening = DISTANCE_SOFTENING_RADII * radius * influence;

        if center[2] > 0.0 {
            // A monotonic radial remap in the forward viewing cone bends a
            // nearby object's apparent center without folding the image.
            let tangent = center[0].hypot(center[1]) / center[2];
            let deflection =
                1.0 + MAX_DEFLECTION * influence * (-(tangent / DEFLECTION_CONE).powi(2)).exp();
            center[0] *= deflection;
            center[1] *= deflection;
        }

        Self {
            center,
            scale: distance / distance.hypot(softening),
            transmission,
            softening,
        }
    }

    /// Smoothly bounds the inverse-square gain as the camera passes the source.
    pub(crate) fn distance(&self, distance: f64) -> f64 {
        if self.softening == 0.0 {
            distance
        } else {
            distance.hypot(self.softening)
        }
    }
}

fn smoothstep(value: f64) -> f64 {
    let t = value.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distant_sources_keep_their_coordinates_and_exposure() {
        let center = [5.0, 3.0, 51.0];
        let distance = dot(center, center).sqrt();
        let encounter = Encounter::new(center, 2.0);
        assert_eq!(encounter.center, center);
        assert_eq!(encounter.scale, 1.0);
        assert_eq!(encounter.transmission, 1.0);
        assert_eq!(encounter.distance(distance), distance);
    }

    #[test]
    fn near_objects_bend_outward_without_folding_the_view() {
        let mut previous = 0.0;
        for sample in 1..160 {
            let theta = 0.008 * f64::from(sample);
            let (sine, cosine) = theta.sin_cos();
            let encounter = Encounter::new([2.0 * sine, 0.0, 2.0 * cosine], 1.0);
            let remapped = encounter.center[0].atan2(encounter.center[2]);
            assert!(remapped > previous && remapped >= theta);
            assert!((0.0..1.0).contains(&encounter.scale));
            previous = remapped;
        }
    }

    #[test]
    fn direct_flythrough_has_a_finite_core_and_continuous_edges() {
        let center = Encounter::new([0.0; 3], 1.0);
        assert_eq!(center.center, [0.0; 3]);
        assert_eq!(center.scale, 0.0);
        assert_eq!(center.transmission, 0.0);
        assert_eq!(center.distance(0.0), DISTANCE_SOFTENING_RADII);

        for radius in [CENTRAL_FADE_RADII, FULL_INFLUENCE_RADII, INFLUENCE_RADII] {
            let before = Encounter::new([0.0, 0.0, radius - 1e-6], 1.0);
            let after = Encounter::new([0.0, 0.0, radius + 1e-6], 1.0);
            assert!((after.scale - before.scale).abs() < 1e-6);
            assert!((after.transmission - before.transmission).abs() < 1e-6);
        }
    }
}
