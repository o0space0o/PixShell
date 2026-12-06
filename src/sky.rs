use std::hash::{BuildHasher, RandomState};
use std::io::{self, Write};
use std::time::SystemTime;

use crate::astronomy::Starfield;
use crate::camera::Camera;
use crate::cosmos::Cosmos;
use crate::deep_sky::DeepSky;
use crate::galaxy_profile::SurfaceEmitter;
use crate::lensing::LensField;
use crate::motion::Motion;
use crate::render::{ProjectedStar, stabilize_compact_emitters};

pub struct Sky {
    survey: Survey,
    cosmos: Cosmos,
}

pub(crate) struct Survey {
    stars: Starfield,
    deep: DeepSky,
    lensing: LensField,
}

impl Sky {
    pub(crate) fn seeded(seed: u64) -> Self {
        Self {
            survey: Survey::seeded(seed),
            cosmos: Cosmos::new(seed),
        }
    }

    pub(crate) fn catalog_stats(&self) -> (usize, usize, usize) {
        self.cosmos.catalog_stats()
    }

    pub fn project_at(
        &self,
        camera: &Camera,
        width: u32,
        height: u32,
        particles: &mut Vec<ProjectedStar>,
        motion: Motion,
    ) {
        self.survey.stars.project(camera, width, height, particles);
        self.survey
            .deep
            .project_at(camera, width, height, particles, motion);
        self.survey
            .lensing
            .project_at(camera, width, height, particles, motion);
        self.cosmos
            .project_at(camera, width, height, particles, motion);
        stabilize_compact_emitters(particles);
        if particles.iter().any(|particle| particle.volume[0] > 0.0) {
            particles.sort_by(|first, second| second.depth.total_cmp(&first.depth));
        }
    }
}

pub(crate) fn universe_seed() -> u64 {
    // Sample time once per session so a visited region remains stable.
    RandomState::new().hash_one(SystemTime::now())
}

impl Survey {
    pub(crate) fn new() -> Self {
        Self::seeded(universe_seed())
    }

    pub(crate) fn seeded(seed: u64) -> Self {
        Self {
            stars: Starfield::new(seed),
            deep: DeepSky::new(seed),
            lensing: LensField::new(seed),
        }
    }

    /// Exchange world emitters and their origin exposure with the Blender scene.
    /// Stellar exposure is sampled at the starting camera. Lensed galaxies
    /// use their apparent starting positions.
    pub fn export(&self, mut output: impl Write, surfaces: bool) -> io::Result<()> {
        write!(output, "layer\tx\ty\tz\tr\tg\tb\tsigma")?;
        if surfaces {
            write!(output, "\tsigma_y\taxis_x\taxis_y\taxis_z\tsurface\tdetail")?;
        }
        writeln!(output)?;
        let mut result = Ok(());
        let mut record = |layer: &str, [x, y, z]: [f64; 3], [r, g, b]: [f32; 3], sigma: f64| {
            if result.is_ok() {
                result = if surfaces {
                    writeln!(
                        output,
                        "{layer}\t{x}\t{y}\t{z}\t{r}\t{g}\t{b}\t{sigma}\t{sigma}\t0\t0\t0\t0\t0"
                    )
                } else {
                    writeln!(output, "{layer}\t{x}\t{y}\t{z}\t{r}\t{g}\t{b}\t{sigma}")
                };
            }
        };
        self.stars
            .visit_emitters(|position, color, sigma| record("Star", position, color, sigma));
        if surfaces {
            self.deep
                .visit_authored_emitters(2.0, |position, color, sigma| {
                    record("Galaxy", position, color, sigma);
                });
        } else {
            self.deep.visit_emitters(|position, color, sigma| {
                record("Galaxy", position, color, sigma);
            });
        }
        self.lensing
            .visit_emitters(|position, color, sigma| record("Galaxy", position, color, sigma));
        result?;

        if surfaces {
            let mut result = Ok(());
            self.deep.visit_surfaces(|emitter| {
                if result.is_ok() {
                    let SurfaceEmitter {
                        position: [x, y, z],
                        axis: [ax, ay, az],
                        color: [r, g, b],
                        sigma: [major, minor],
                        surface,
                        detail,
                    } = emitter;
                    result = writeln!(
                        output,
                        "Surface\t{x}\t{y}\t{z}\t{r}\t{g}\t{b}\t{major}\t{minor}\t{ax}\t{ay}\t{az}\t{surface}\t{detail}"
                    );
                }
            });
            result?;
        }
        output.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_export_includes_each_world_layer_and_hdr_highlights() {
        let mut output = Vec::new();
        Survey::seeded(0).export(&mut output, false).unwrap();
        let text = std::str::from_utf8(&output).unwrap();
        let mut rows = text.lines();
        assert_eq!(rows.next(), Some("layer\tx\ty\tz\tr\tg\tb\tsigma"));
        let mut counts = [0; 2];
        let mut hdr = false;
        for row in rows {
            let mut fields = row.split('\t');
            let layer = match fields.next() {
                Some("Star") => 0,
                Some("Galaxy") => 1,
                value => panic!("Invalid emitter layer: {value:?}"),
            };
            let values: [f64; 7] = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
            assert!(fields.next().is_none());
            assert!(values.iter().all(|value| value.is_finite()));
            assert!(values[3..6].iter().all(|value| *value >= 0.0));
            assert!(values[6] > 0.0);
            counts[layer] += 1;
            hdr |= layer == 0 && values[3..6].iter().any(|value| *value > 1.0);
        }
        assert!((1_000..10_000).contains(&counts[0]));
        assert!(counts[1] > 10_000);
        assert!(hdr);
    }

    #[test]
    fn textured_scene_exports_oriented_surface_parameters() {
        let mut output = Vec::new();
        Survey::seeded(0).export(&mut output, true).unwrap();
        let text = std::str::from_utf8(&output).unwrap();
        let mut rows = text.lines();
        assert!(rows.next().unwrap().ends_with("\taxis_z\tsurface\tdetail"));
        let mut variants = [0; 5];
        for row in rows.filter(|row| row.starts_with("Surface\t")) {
            let values: Vec<_> = row
                .split('\t')
                .skip(1)
                .map(|field| field.parse::<f64>().unwrap())
                .collect();
            assert_eq!(values.len(), 13);
            assert!(values.iter().all(|value| value.is_finite()));
            let normal = [values[0], values[1], values[2]];
            let axis = [values[8], values[9], values[10]];
            assert!((crate::camera::dot(axis, axis) - 1.0).abs() < 1e-10);
            assert!(crate::camera::dot(normal, axis).abs() < 1e-3);
            assert!(values[6] >= values[7] && values[7] > 0.0);
            variants[values[11] as usize & 7] += 1;
            assert!((0.0..=1.0).contains(&values[12]));
        }
        assert!(variants[1..].iter().all(|&count| count > 1000));
    }

    #[test]
    fn new_universe_seeds_change_both_exported_populations() {
        let positions = |seed| {
            let sky = Survey::seeded(seed);
            let mut star = [0.0; 3];
            let mut galaxy = [0.0; 3];
            sky.stars.visit_emitters(|position, _, _| star = position);
            sky.deep.visit_emitters(|position, _, _| galaxy = position);
            (star, galaxy)
        };
        let (first_star, first_galaxy) = positions(1);
        let (other_star, other_galaxy) = positions(2);
        assert_ne!(first_star, other_star);
        assert_ne!(first_galaxy, other_galaxy);
    }
}
