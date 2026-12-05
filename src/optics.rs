use crate::render::{ProjectedStar, STAR_SUPPORT};

pub const MAX_SPIKE_SIGMA: f64 = 69.0;
const GLARE_THRESHOLD: f64 = 0.62;

/// Approximate the diffraction of a four-vane telescope aperture in screen space.
/// The two Gaussian scales give the cross a narrow bright base and fainter wings.
pub fn append_diffraction(
    particles: &mut Vec<ProjectedStar>,
    center: [f32; 2],
    color: [f32; 3],
    flux: f64,
    scale: f32,
    viewport: [f32; 2],
) {
    if flux <= GLARE_THRESHOLD {
        return;
    }
    let strength = (flux / GLARE_THRESHOLD).ln() as f32;
    let extent = strength.min(5.2);
    let light = 1.0 - (-strength * 0.56).exp();
    let long = (6.0 + extent * 4.0 + 0.39 * extent.powi(3)).min(MAX_SPIKE_SIGMA as f32);
    let short = 2.4 + extent * 1.35;
    let thin = 0.44 + extent * 0.045;
    let color = color.map(|channel| 0.26 + 0.74 * channel);
    let profiles = [
        ([3.2 + 1.4 * extent; 2], 0.041),
        ([short, thin * 1.35], 0.30),
        ([thin * 1.35, short * 1.13], 0.30),
        ([long * 0.86, thin], 0.054),
        ([thin, long], 0.054),
    ];
    for (radii, intensity) in profiles {
        let radii = radii.map(|radius| radius * scale);
        if (0..2).all(|axis| {
            let support = radii[axis] * STAR_SUPPORT;
            center[axis] + support >= 0.0 && center[axis] - support <= viewport[axis]
        }) {
            particles.push(ProjectedStar::gaussian(
                center,
                radii,
                color.map(|channel| channel * light * intensity),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diffraction_is_brightness_gated_and_can_cross_a_frame_edge() {
        let mut particles = Vec::new();
        append_diffraction(&mut particles, [40.0, 40.0], [1.0; 3], 0.5, 1.0, [80.0; 2]);
        assert!(particles.is_empty());
        append_diffraction(&mut particles, [-16.0, 40.0], [1.0; 3], 2.0, 1.0, [80.0; 2]);
        assert_eq!(particles.len(), 1);
        assert!(particles[0].radii[0] > 15.0 * particles[0].radii[1]);
    }
}
