use crate::camera::{Camera, REGION_SIZE, View, dot};
use crate::render::{ProjectedStar, STAR_SUPPORT};
use std::collections::HashMap;
use std::sync::Mutex;

const REGIONS_PER_CELL: i64 = 8;
const CELL_SIZE: f64 = REGION_SIZE * REGIONS_PER_CELL as f64;
const POSITION_UNIT: f64 = 1.0 / (u32::MAX as f64 + 1.0);
const MAX_CELL_OFFSET: i64 = 3;
const SOURCES_PER_CELL: usize = 180;
const INNER_CUTOFF: f64 = 0.60;
const INNER_FULL: f64 = 1.05;
const OUTER_FULL: f64 = 1.80;
const OUTER_CUTOFF: f64 = 2.45;
const DIFFRACTION_FLUX_LIMIT: f64 = 1.5;
pub(crate) const HALF_VERTICAL_FOV: f64 = std::f64::consts::PI / 6.0;
const MIN_SIGMA: f64 = 0.53;
const MAX_SIGMA: f64 = 1.12;
const STELLAR_EXPOSURE_FLOOR: f64 = 0.010;
const STELLAR_EXPOSURE_FULL: f64 = 0.028;
const LINEAR_LUMA: [f64; 3] = [0.2126, 0.7152, 0.0722];

type CellKey = [i64; 3];

/// Travel changes which distant, world-fixed stellar sources contribute to the view.
pub struct Starfield {
    seed: u64,
    cache: Mutex<StellarCache>,
}

#[derive(Default)]
struct StellarCache {
    center: Option<CellKey>,
    sources: HashMap<CellKey, Vec<Star>>,
    spare: Vec<Vec<Star>>,
}

struct Star {
    local: [u32; 3],
    luminosity: f32,
    tint: [f32; 3],
}

impl StellarCache {
    fn recenter(&mut self, center: CellKey) {
        if self.center == Some(center) {
            return;
        }
        self.center = Some(center);
        self.sources.retain(|key, sources| {
            let nearby = key
                .iter()
                .zip(center)
                .all(|(&axis, origin)| axis.abs_diff(origin) <= MAX_CELL_OFFSET as u64);
            if !nearby {
                sources.clear();
                self.spare.push(std::mem::take(sources));
            }
            nearby
        });
    }

    fn cell(&mut self, seed: u64, key: CellKey) -> &[Star] {
        self.sources.entry(key).or_insert_with(|| {
            let mut stars = self.spare.pop().unwrap_or_default();
            let seed = key
                .into_iter()
                .fold(seed ^ 0x519d_2754_0ebe_3ba3, |state, axis| {
                    Random(state ^ axis as u64).bits()
                });
            let mut random = Random(seed);
            let white_reference = spectrum(6500.0);
            stars.extend((0..SOURCES_PER_CELL).map(|_| {
                let local = std::array::from_fn(|_| (random.bits() >> 32) as u32);
                let intensity = random.unit();
                // A faint population and a sparse luminous tail at 1.65 cells.
                let luminosity = 1.65_f64.powi(2)
                    * (0.008 + 0.046 * intensity.powi(6) + 2.1 * intensity.powi(300));
                let temperature = stellar_temperature(&mut random);
                Star {
                    local,
                    luminosity: luminosity as f32,
                    tint: stellar_color(temperature, white_reference),
                }
            }));
            stars
        })
    }
}

impl Starfield {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            cache: Mutex::default(),
        }
    }

    fn visit_sources(
        &self,
        (center, local): (CellKey, [f64; 3]),
        mut visible: impl FnMut([f64; 3]) -> bool,
        mut visit: impl FnMut(&Star, [f64; 3]),
    ) {
        let mut cache = self.cache.lock().expect("stellar cache lock poisoned");
        cache.recenter(center);
        let [x, y, z] = center;
        for cx in (x - MAX_CELL_OFFSET)..=(x + MAX_CELL_OFFSET) {
            for cy in (y - MAX_CELL_OFFSET)..=(y + MAX_CELL_OFFSET) {
                for cz in (z - MAX_CELL_OFFSET)..=(z + MAX_CELL_OFFSET) {
                    let key = [cx, cy, cz];
                    let corner =
                        std::array::from_fn(|axis| (key[axis] - center[axis]) as f64 - local[axis]);
                    let nearest = corner.map(|axis| axis.max(-axis - 1.0).max(0.0));
                    let farthest = corner.map(|axis| axis.abs().max((axis + 1.0).abs()));
                    if dot(nearest, nearest) >= OUTER_CUTOFF * OUTER_CUTOFF
                        || dot(farthest, farthest) <= INNER_CUTOFF * INNER_CUTOFF
                        || !visible(corner)
                    {
                        continue;
                    }
                    for star in cache.cell(self.seed, key) {
                        let relative = std::array::from_fn(|axis| {
                            corner[axis] + f64::from(star.local[axis]) * POSITION_UNIT
                        });
                        visit(star, relative);
                    }
                }
            }
        }
    }

    pub(crate) fn visit_emitters(&self, mut visit: impl FnMut([f64; 3], [f32; 3], f64)) {
        let focal_length = 540.0 / HALF_VERTICAL_FOV.tan();
        self.visit_sources(
            ([0; 3], [0.0; 3]),
            |_| true,
            |star, relative| {
                let Some(light) = StellarLight::observe(star, relative) else {
                    return;
                };
                let exposure = (light.peak.min(1.0) + light.peak.max(1.0).ln()) as f32;
                let color = star
                    .tint
                    .map(|channel| channel * exposure * light.visibility);
                visit(
                    relative.map(|axis| axis * CELL_SIZE),
                    color,
                    light.sigma / focal_length,
                );
            },
        );
    }

    pub fn project(
        &self,
        camera: &Camera,
        width: u32,
        height: u32,
        stars: &mut Vec<ProjectedStar>,
    ) {
        stars.clear();
        if width == 0 || height == 0 {
            return;
        }

        let (region, offset) = camera.region();
        let center = region.map(|axis| axis.div_euclid(REGIONS_PER_CELL));
        let local = std::array::from_fn(|axis| {
            (region[axis].rem_euclid(REGIONS_PER_CELL) as f64 * REGION_SIZE + offset[axis])
                / CELL_SIZE
        });
        let view = camera.view();
        let projection = StellarProjection::new([width, height], &view);
        self.visit_sources(
            (center, local),
            |corner| projection.cell_visible(corner),
            |star, relative| {
                projection.append(star, relative, stars);
            },
        );
    }
}

struct StellarProjection<'a> {
    viewport: [f32; 2],
    half: [f64; 2],
    focal: f64,
    pixel_scale: f64,
    limits: [f64; 2],
    view: &'a View,
}

impl<'a> StellarProjection<'a> {
    fn new([width, height]: [u32; 2], view: &'a View) -> Self {
        let half = [f64::from(width) * 0.5, f64::from(height) * 0.5];
        let focal = half[1] / HALF_VERTICAL_FOV.tan();
        let pixel_scale = (f64::from(height) / 1080.0).max(1.0);
        let margin = crate::optics::MAX_SPIKE_SIGMA * pixel_scale * f64::from(STAR_SUPPORT);
        Self {
            viewport: [width as f32, height as f32],
            half,
            focal,
            pixel_scale,
            limits: half.map(|axis| (axis + margin) / focal),
            view,
        }
    }

    fn cell_visible(&self, corner: [f64; 3]) -> bool {
        let center = corner.map(|axis| axis + 0.5);
        let radius = 3.0_f64.sqrt() * 0.5;
        let far = dot(center, self.view.forward) + radius;
        far > 0.0
            && dot(center, self.view.right).abs() <= far * self.limits[0] + radius
            && dot(center, self.view.up).abs() <= far * self.limits[1] + radius
    }

    fn append(&self, star: &Star, relative: [f64; 3], stars: &mut Vec<ProjectedStar>) {
        let depth = dot(relative, self.view.forward);
        if depth <= 0.0 {
            return;
        }
        let x = dot(relative, self.view.right);
        let y = dot(relative, self.view.up);
        if x.abs() > depth * self.limits[0] || y.abs() > depth * self.limits[1] {
            return;
        }
        let Some(light) = StellarLight::observe(star, relative) else {
            return;
        };
        let scale = self.focal / depth;
        let center = [
            (self.half[0] + x * scale) as f32,
            (self.half[1] - y * scale) as f32,
        ];
        let first = stars.len();
        let radius = (light.sigma * self.pixel_scale) as f32;
        let support = radius * STAR_SUPPORT;
        if (0..2).all(|axis| {
            center[axis] + support >= 0.0 && center[axis] - support <= self.viewport[axis]
        }) {
            stars.push(ProjectedStar::gaussian(
                center,
                [radius; 2],
                star.tint.map(|channel| {
                    (channel * light.peak.min(1.0) as f32).min(1.0) * light.visibility
                }),
            ));
        }

        let glare_start = stars.len();
        crate::optics::append_diffraction(
            stars,
            center,
            star.tint,
            light.flux.min(DIFFRACTION_FLUX_LIMIT),
            self.pixel_scale as f32,
            self.viewport,
        );
        // The optics library places its optional circular halo first.
        // Distant emitters keep only the narrow diffraction spikes.
        if stars
            .get(glare_start)
            .is_some_and(|glare| glare.radii[0] == glare.radii[1])
        {
            stars.remove(glare_start);
        }
        for emitter in &mut stars[first..] {
            emitter.depth = (depth * CELL_SIZE) as f32;
        }
    }
}

struct StellarLight {
    flux: f64,
    sigma: f64,
    peak: f64,
    visibility: f32,
}

impl StellarLight {
    fn observe(star: &Star, relative: [f64; 3]) -> Option<Self> {
        let distance_squared = dot(relative, relative);
        if distance_squared <= INNER_CUTOFF * INNER_CUTOFF
            || distance_squared >= OUTER_CUTOFF * OUTER_CUTOFF
        {
            return None;
        }
        let distance = distance_squared.sqrt();
        let inner = smoothstep((distance - INNER_CUTOFF) / (INNER_FULL - INNER_CUTOFF));
        let outer = smoothstep((OUTER_CUTOFF - distance) / (OUTER_CUTOFF - OUTER_FULL));
        let flux = f64::from(star.luminosity) / distance_squared * inner * outer;
        let sigma = (MIN_SIGMA + 0.45 * flux.sqrt()).min(MAX_SIGMA);
        let peak = 0.74 * flux / (sigma * sigma);
        let visibility = stellar_visibility(peak);
        (visibility > 0.0).then_some(Self {
            flux,
            sigma,
            peak,
            visibility,
        })
    }
}

fn smoothstep(value: f64) -> f64 {
    let t = value.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn stellar_visibility(peak: f64) -> f32 {
    smoothstep((peak - STELLAR_EXPOSURE_FLOOR) / (STELLAR_EXPOSURE_FULL - STELLAR_EXPOSURE_FLOOR))
        as f32
}

fn stellar_temperature(random: &mut Random) -> f64 {
    let stratum = random.unit();
    let [lower, upper] = match stratum {
        value if value < 0.18 => [3600.0, 5100.0],
        value if value < 0.62 => [5100.0, 6700.0],
        value if value < 0.87 => [6700.0, 10_400.0],
        value if value < 0.98 => [10_400.0, 19_500.0],
        _ => [19_500.0, 28_000.0],
    };
    lower + (upper - lower) * random.unit()
}

fn stellar_color(temperature: f64, white_reference: [f64; 3]) -> [f32; 3] {
    let samples = spectrum(temperature);
    let corrected = std::array::from_fn(|channel| samples[channel] / white_reference[channel]);
    let luminance = dot(corrected, LINEAR_LUMA);
    // Keep visual intensity consistent across temperatures. The white blend is
    // a display approximation for the width of the RGB sensitivity bands.
    corrected.map(|channel| (0.25 + 0.75 * channel / luminance) as f32)
}

fn spectrum(temperature: f64) -> [f64; 3] {
    // Sample Planck's law at representative RGB wavelengths. White reference
    // normalization in the catalog keeps the display approximation neutral.
    const SECOND_RADIATION_CONSTANT: f64 = 1.438_776_877e7;
    [610.0_f64, 550.0, 460.0].map(|wavelength| {
        1.0 / (wavelength.powi(5)
            * (SECOND_RADIATION_CONSTANT / (wavelength * temperature)).exp_m1())
    })
}

#[derive(Clone)]
pub(crate) struct Random(pub(crate) u64);

impl Random {
    pub(crate) fn bits(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let bits = self.0;
        let mixed = (bits ^ (bits >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    /// SplitMix64 followed by an exact conversion of the high 53 bits to [0, 1).
    pub(crate) fn unit(&mut self) -> f64 {
        (self.bits() >> 11) as f64 / (1_u64 << 53) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::f64::consts::{FRAC_PI_2, PI};

    fn star_with_luminosity(luminosity: f32) -> Star {
        Star {
            local: [0; 3],
            luminosity,
            tint: [1.0; 3],
        }
    }

    #[test]
    fn stellar_exposure_has_a_soft_detection_knee() {
        assert_eq!(stellar_visibility(STELLAR_EXPOSURE_FLOOR), 0.0);
        assert_eq!(stellar_visibility(STELLAR_EXPOSURE_FULL), 1.0);
        assert_eq!(stellar_visibility(0.019), 0.5);
        assert!(stellar_visibility(0.011) < stellar_visibility(0.027));
    }

    #[test]
    fn full_sphere_export_is_seeded_and_stays_within_the_distant_shell() {
        let sky = Starfield::new(0);
        let mut first = Vec::new();
        sky.visit_emitters(|position, color, size| first.push((position, color, size)));
        let mut repeated = Vec::new();
        Starfield::new(0)
            .visit_emitters(|position, color, size| repeated.push((position, color, size)));
        assert_eq!(first, repeated);
        assert!((1_000..15_000).contains(&first.len()), "{}", first.len());
        let mut octants = [0; 8];
        for (position, _, _) in first {
            let distance = dot(position, position).sqrt();
            assert!((INNER_CUTOFF * CELL_SIZE..OUTER_CUTOFF * CELL_SIZE).contains(&distance));
            let i = position
                .iter()
                .enumerate()
                .fold(0, |bits, (axis, coordinate)| {
                    bits | (usize::from(*coordinate < 0.0) << axis)
                });
            octants[i] += 1;
        }
        assert!(octants.iter().all(|count| *count > 300), "{octants:?}");
    }

    #[test]
    fn projection_populates_ultrawide_views_throughout_the_sphere() {
        let sky = Starfield::new(0);
        let mut visible = Vec::new();
        let headings = [
            (0.0, 0.0),
            (FRAC_PI_2, 0.0),
            (PI, 0.0),
            (-FRAC_PI_2, 0.0),
            (0.0, FRAC_PI_2),
            (0.0, -FRAC_PI_2),
        ];
        for (yaw, pitch) in headings {
            let mut camera = Camera::default();
            camera.look(yaw, pitch);
            sky.project(&camera, 3440, 1440, &mut visible);
            assert!(
                visible.len() > 300,
                "heading {yaw}, {pitch} has {} visible stars",
                visible.len()
            );
            for star in &visible {
                assert!(star.center.iter().all(|coordinate| coordinate.is_finite()));
                assert!(
                    star.radii
                        .iter()
                        .all(|radius| radius.is_finite() && *radius > 0.0)
                );
                assert!(star.color.iter().all(|value| (0.0..=1.0).contains(value)));
            }
        }
        sky.project(&Camera::default(), 0, 1440, &mut visible);
        assert!(visible.is_empty());
    }

    #[test]
    fn long_distance_travel_replaces_every_initial_visible_source() {
        let sky = Starfield::new(0);
        let collect = |center, local| {
            let mut visible = HashSet::new();
            sky.visit_sources(
                (center, local),
                |_| true,
                |star, relative| {
                    if StellarLight::observe(star, relative).is_some() {
                        visible.insert(star.local);
                    }
                },
            );
            visible
        };
        let origin = collect([0; 3], [0.0; 3]);
        let away = collect([6, 0, 0], [0.0; 3]);
        assert!(origin.len() > 4000 && away.len() > 4000);
        assert!(origin.is_disjoint(&away));
        assert_eq!(origin, collect([0; 3], [0.0; 3]));

        let mut camera = Camera::default();
        let mut initial = Vec::new();
        sky.project(&camera, 3440, 1440, &mut initial);
        camera.step([1.0, 0.0, 0.0], [0.0; 3], 10_000_000.0, 4.0);
        let mut travelled = Vec::new();
        sky.project(&camera, 3440, 1440, &mut travelled);
        assert!(initial.len() > 300 && travelled.len() > 300);
        let initial_positions: HashSet<_> = initial
            .iter()
            .map(|star| star.center.map(f32::to_bits))
            .collect();
        assert!(
            travelled
                .iter()
                .all(|star| !initial_positions.contains(&star.center.map(f32::to_bits)))
        );
        sky.project(&Camera::default(), 3440, 1440, &mut travelled);
        assert!(
            initial
                .iter()
                .zip(&travelled)
                .all(|(a, b)| a.center == b.center && a.color == b.color)
        );
        assert_eq!(initial.len(), travelled.len());
    }

    #[test]
    fn signed_cell_corner_preserves_projection() {
        let sky = Starfield::new(0);
        let view = Camera::default().view();
        let projection = StellarProjection::new([3440, 1440], &view);
        let collect = |center, local| {
            let mut stars = Vec::new();
            sky.visit_sources(
                (center, local),
                |corner| projection.cell_visible(corner),
                |star, relative| {
                    projection.append(star, relative, &mut stars);
                },
            );
            stars
        };
        let before = collect([-4, 9, -1], [1.0; 3]);
        let after = collect([-3, 10, 0], [0.0; 3]);
        assert!(before.len() > 300);
        assert_eq!(before.len(), after.len());
        assert!(
            before
                .iter()
                .zip(&after)
                .all(|(a, b)| a.center == b.center && a.radii == b.radii && a.color == b.color)
        );
    }

    #[test]
    fn stars_smoothly_fade_before_reaching_the_near_and_far_cutoffs() {
        let star = star_with_luminosity(2.0);
        let light =
            |distance| StellarLight::observe(&star, [0.0, 0.0, distance]).map_or(0.0, |l| l.flux);
        assert_eq!(light(0.0), 0.0);
        assert_eq!(light(INNER_CUTOFF), 0.0);
        assert_eq!(light(OUTER_CUTOFF), 0.0);
        assert!(light(0.75) < light(0.9));
        assert!(light(1.9) > light(2.3));
    }

    #[test]
    fn a_star_overlapping_the_viewport_edge_keeps_its_subpixel_center() {
        let view = Camera::default().view();
        let projection = StellarProjection::new([1920, 1080], &view);
        let star = star_with_luminosity(0.05);
        let mut pixels = Vec::new();
        projection.append(&star, [961.0 / projection.focal, 0.0, 1.0], &mut pixels);
        projection.append(&star, [963.0 / projection.focal, 0.0, 1.0], &mut pixels);
        assert_eq!(pixels.len(), 1);
        assert_eq!(pixels[0].center, [1921.0, 540.0]);
    }

    #[test]
    fn a_bright_distant_star_has_a_compact_core_and_short_diffraction_spikes() {
        let view = Camera::default().view();
        let projection = StellarProjection::new([1920, 1080], &view);
        let mut pixels = Vec::new();
        projection.append(&star_with_luminosity(40.0), [0.0, 0.0, 1.35], &mut pixels);
        assert_eq!(pixels.len(), 5);
        assert_eq!(pixels[0].radii, [MAX_SIGMA as f32; 2]);
        assert!(
            pixels
                .iter()
                .all(|particle| particle.center == [960.0, 540.0])
        );
        for spike in &pixels[1..] {
            assert_ne!(spike.radii[0], spike.radii[1]);
            assert!(spike.radii.iter().all(|radius| *radius < 10.0));
        }
    }
}
