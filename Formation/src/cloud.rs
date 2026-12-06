//! Normalized analytic gas and dust fields inspired by observed nebular morphologies.
//!
//! The geometry places the large structures first. Seeded continuous displacement
//! introduces asymmetry, then a smaller density field varies the gas and dust.
//! Samples are emission and absorption coefficients for the shared ray integrator.

use std::f32::consts::TAU;

use crate::random::{mix_seed, signed_unit, unit};
use crate::{CloudShape, Recipe, Sample};

const CLOUD_SEED: u64 = 0x9fe0_a419_f2b6_c61d;

/// Independent coefficients distinguish ionized fronts from cold molecular gas.
#[derive(Clone, Copy, Debug, Default)]
struct Medium {
    emitting: f32,
    interface: f32,
    absorbing: f32,
}

impl Medium {
    fn from_density(density: f32) -> Self {
        let ionization = smooth(0.04, 0.26, density) * (1.0 - smooth(0.30, 0.98, density));
        Self {
            emitting: density,
            interface: density * ionization,
            absorbing: density * density.sqrt(),
        }
    }

    fn scaled(self, boundary: f32) -> Self {
        Self {
            emitting: self.emitting * boundary,
            interface: self.interface * boundary,
            absorbing: self.absorbing * boundary,
        }
    }

    fn blend(self, next: Self, amount: f32) -> Self {
        let mix = |old, new| old * (1.0 - amount) + new * amount;
        Self {
            emitting: mix(self.emitting, next.emitting),
            interface: mix(self.interface, next.interface),
            absorbing: mix(self.absorbing, next.absorbing),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Column {
    base: [f32; 2],
    top: f32,
    width: f32,
    bend: [f32; 2],
    flank: f32,
    stream: u64,
}

impl Column {
    fn new(seed: u64, index: u64, base: [f32; 2], top: f32, width: f32) -> Self {
        let sample = |lane| signed_unit(seed, CLOUD_SEED ^ 0x7566_45b8, index * 6 + lane);
        Self {
            base: [base[0] + 0.055 * sample(0), base[1] + 0.093 * sample(1)],
            top: top + 0.10 * sample(2),
            width: width * (1.0 + 0.20 * sample(3)),
            bend: [0.18 + 0.13 * sample(4), 0.23 * sample(5)],
            flank: sample(2) * 0.32,
            stream: mix_seed(seed ^ index),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Wave {
    vector: [f32; 3],
    phase: f32,
}

impl Wave {
    fn new(seed: u64, index: u64, frequency: f32) -> Self {
        let stream = index * 4;
        let azimuth = unit(seed, CLOUD_SEED, stream) * TAU;
        let vertical = signed_unit(seed, CLOUD_SEED, stream + 1);
        let plane = (1.0 - vertical * vertical).sqrt();
        let (north, east) = azimuth.sin_cos();
        let scale = frequency * (0.86 + unit(seed, CLOUD_SEED, stream + 2) * 0.28);
        Self {
            vector: [
                east * plane * scale,
                north * plane * scale,
                vertical * scale,
            ],
            phase: unit(seed, CLOUD_SEED, stream + 3) * TAU,
        }
    }

    fn at(self, [x, y, z]: [f32; 3]) -> f32 {
        let [a, b, c] = self.vector;
        (a * x + b * y + c * z + self.phase).sin()
    }
}

#[derive(Clone, Debug)]
pub(super) struct Cloud {
    shape: CloudShape,
    axis_ratio: f32,
    cavity: f32,
    thickness: f32,
    structure: f32,
    displacement: [Wave; 3],
    detail_seed: u64,
    columns: [Column; 3],
    outflow: [[f32; 3]; 2],
    ionized: [f32; 3],
    excited: [f32; 3],
    dust: f32,
}

impl Cloud {
    pub(super) fn new(
        recipe: &Recipe,
        shape: CloudShape,
        axis_ratio: f32,
        cavity: f32,
        thickness: f32,
        structure: f32,
    ) -> Self {
        let seeded_wave = |index, frequency| Wave::new(recipe.seed, index, frequency);
        let appearance = &recipe.appearance;
        Self {
            shape,
            axis_ratio,
            cavity,
            thickness,
            structure,
            displacement: [
                seeded_wave(0, 3.8),
                seeded_wave(1, 4.7),
                seeded_wave(2, 5.9),
            ],
            detail_seed: mix_seed(recipe.seed ^ CLOUD_SEED),
            columns: [
                Column::new(recipe.seed, 0, [-0.38, 0.03], 0.68, 0.255),
                Column::new(recipe.seed, 1, [0.01, -0.22], 0.44, 0.169),
                Column::new(recipe.seed, 2, [0.37, 0.19], 0.24, 0.145),
            ],
            outflow: std::array::from_fn(|index| {
                std::array::from_fn(|axis| {
                    signed_unit(
                        recipe.seed,
                        CLOUD_SEED ^ 0x49f3_756b,
                        (index * 3 + axis) as u64,
                    )
                })
            }),
            ionized: appearance
                .gas_color
                .map(|color| color * appearance.gas_light),
            excited: appearance
                .young_color
                .map(|color| color * appearance.arm_light),
            dust: appearance.dust_density,
        }
    }

    pub(super) fn sample(&self, local: [f32; 3]) -> Sample {
        let radius_squared = squared_length(local);
        if radius_squared >= 1.0 {
            return Sample::default();
        }
        let boundary = 1.0 - smooth(0.89 * 0.89, 1.0, radius_squared);
        let mut warped = local;
        if self.structure > 0.0 {
            let displacement = (0.054 + self.thickness * 0.55) * self.structure;
            for (coordinate, wave) in warped.iter_mut().zip(self.displacement) {
                *coordinate += displacement * wave.at(local);
            }
        }
        let medium = self.medium(warped, boundary);
        if medium.emitting == 0.0 && medium.interface == 0.0 && medium.absorbing == 0.0 {
            return Sample::default();
        }

        let [coarse, strands, fine] = if self.structure > 0.0 {
            let [x, y, z] = warped;
            let seed = self.detail_seed;
            [
                noise([5.6 * x, 6.8 * y, 5.0 * z], seed),
                noise([16.0 * x, 29.0 * y, 21.0 * z], seed.rotate_left(21)),
                noise([51.0 * y, 45.0 * z, 42.0 * x], seed.rotate_left(43)),
            ]
        } else {
            [0.0; 3]
        };
        let turbulence = 0.60 * coarse + 0.28 * strands + 0.12 * fine;
        let contrast = (1.0 + self.structure * 2.3 * turbulence).max(0.10);
        let grain = 1.0 + self.structure * (0.58 * coarse - 0.33 * strands + 0.09 * fine);
        let glow = (medium.emitting * contrast).powi(2) * (0.63 + 0.37 * boundary);
        let front =
            medium.interface * contrast * (1.0 + self.structure * (0.55 * strands - 0.35 * coarse));
        Sample {
            gas: std::array::from_fn(|channel| {
                self.ionized[channel] * glow + self.excited[channel] * front
            }),
            dust: self.dust * medium.absorbing * grain,
            ..Sample::default()
        }
    }

    fn medium(&self, [x, y, z]: [f32; 3], boundary: f32) -> Medium {
        let depth = z / self.axis_ratio;
        let radius_squared = squared_length([x, y, depth]);
        let width = self.thickness;
        // The major axis controls flattening. Thin filaments and jets retain
        // a transverse core instead of being compressed to a second thin sheet.
        let tubular_depth = z / (0.62 + self.axis_ratio * 0.38);
        let density = match self.shape {
            CloudShape::Diffuse => {
                let broad = fill(
                    radius_squared,
                    0.15 + self.cavity * 0.20,
                    0.82 + width * 0.36,
                );
                let shoulder = fill(
                    squared_length([x + 0.33, y - 0.15, depth + 0.18]),
                    0.10,
                    0.43 + width,
                );
                let counter = fill(
                    squared_length([x - 0.28, y + 0.24, depth - 0.10]),
                    0.12,
                    0.36 + width,
                );
                let diffuse = 0.54 * broad + 0.31 * shoulder + 0.21 * counter;
                let aperture = smooth(0.66, 0.83, self.cavity);
                if aperture > 0.0 {
                    let across = 0.8192 * x - 0.5736 * z;
                    let rotated_depth = 0.5736 * x + 0.8192 * z;
                    let along = 0.9397 * y - 0.3420 * rotated_depth;
                    let normal = 0.3420 * y + 0.9397 * rotated_depth;
                    let sheet = self
                        .punctured_sheet([across, along, normal])
                        .scaled(boundary);
                    return Medium::from_density(diffuse * boundary).blend(sheet, aperture);
                }
                diffuse
            }
            CloudShape::Shell => {
                let radius = 0.44 + 0.40 * self.cavity;
                self.ejecta_band([x, y, depth], radius, width, 11, 0.72)
            }
            CloudShape::NestedShell => return self.layered_ejecta([x, y, depth]).scaled(boundary),
            CloudShape::Bipolar | CloudShape::Quadrupolar => {
                let [mut body, mut lane] = self.lobes([x, y, depth], 0);
                if self.shape == CloudShape::Quadrupolar {
                    let tilted = [0.50 * x - 0.866 * y, 0.866 * x + 0.50 * y, depth + 0.24 * x];
                    let [second, secondary_lane] = self.lobes(tilted, 9);
                    body = 0.79 * body + 0.59 * second;
                    lane = 0.76 * lane + 0.52 * secondary_lane;
                }
                let equatorial = radial_length(x, depth);
                let waist =
                    0.72 * band(equatorial - (0.11 + 0.08 * self.cavity), 0.13) * band(y, 0.13);
                let mut medium = Medium::from_density(body * boundary);
                medium.interface += lane * boundary;
                medium.absorbing = 0.57 * medium.absorbing + waist * boundary;
                return medium;
            }
            CloudShape::Torus => {
                let radial = radial_length(x, y);
                let major_radius = 0.22 + 0.48 * self.cavity;
                let ring_distance = radial_length(radial - major_radius, tubular_depth);
                band(ring_distance, 0.020 + width * 0.88)
            }
            CloudShape::Barrel => {
                let axial = y.abs();
                let barrel_radius = 0.23 + self.cavity * 0.24 + 0.15 * y * y;
                let wall = band(radial_length(x, depth) - barrel_radius, width);
                let opening = 1.0 - smooth(0.58, 0.88, axial);
                wall * opening * (0.68 + 0.32 * band(axial - 0.57, 0.21))
            }
            CloudShape::BowShock => {
                let radius_squared = x * x + depth * depth;
                let curvature = 1.06 + 0.95 * self.cavity;
                let front = 0.28 + 0.28 * self.cavity - curvature * radius_squared;
                let surface_normal = (1.0 + 4.0 * curvature * curvature * radius_squared).sqrt();
                let shock = band((y - front) / surface_normal, width * 0.64);
                shock * smooth(-0.88, -0.30, y) * (1.0 - smooth(0.24, 0.75, radius_squared))
            }
            CloudShape::Filaments => {
                let local = [x, y, tubular_depth];
                let compression = smooth(0.24, 0.43, self.cavity);
                if compression == 0.0 {
                    return self.filament_sheets(local).scaled(boundary);
                }
                let strands = Medium::from_density(self.filament_strands(local) * boundary);
                if compression == 1.0 {
                    return strands;
                }
                let sheet = self.filament_sheets(local).scaled(boundary);
                return sheet.blend(strands, compression);
            }
            CloudShape::Pillars => return self.pillars([x, y, tubular_depth]).scaled(boundary),
            CloudShape::Jets => {
                let axial = y.abs();
                let bend = 0.08 + 0.17 * self.cavity;
                let shifted_x = x - bend * y * axial;
                let shifted_z = tubular_depth - 0.15 * y * y;
                let jet_width = 0.036 + width * 0.36 + axial * 0.052;
                let radial = radial_length(shifted_x, shifted_z);
                let core = band(radial, jet_width);
                let axial_light =
                    (0.41 + 0.53 * band(axial - 0.60, 0.11)) * (1.0 - smooth(0.77, 0.95, axial));
                let terminal_shock = band(axial + 0.85 * radial - 0.78, 0.031 + width * 0.14)
                    * (1.0 - smooth(jet_width * 0.70, jet_width * 1.58, radial));
                core * axial_light + 0.52 * terminal_shock
            }
            CloudShape::FilledCenter => {
                let compact = fill(radius_squared, 0.04, 0.38 + width * 0.6);
                let halo = fill(
                    squared_length([x * 0.92, y, depth * 1.14]),
                    0.15,
                    0.62 + 0.31 * self.cavity,
                );
                0.77 * compact + 0.27 * halo
            }
        };
        Medium::from_density(density * boundary)
    }

    fn lobes(&self, [x, y, depth]: [f32; 3], stream: u32) -> [f32; 2] {
        let waist = 0.25
            * band(
                radial_length(radial_length(x, depth), 2.4 * y),
                0.24 + self.thickness * 0.29,
            );
        let side = usize::from(y < 0.0);
        let [length_bias, flare_bias, turn_bias] = self.outflow[side];
        let length = 0.84 + 0.11 * self.structure * length_bias;
        let axial = y.abs() / length;
        if axial >= 1.17 {
            return [waist, 0.0];
        }
        let turn = y * axial * (0.15 + 0.12 * self.structure * turn_bias);
        let across_x = x - turn;
        let across_z = depth - 0.07 * y * (0.4 + axial);
        let radial = radial_length(across_x, across_z * (1.04 + 0.21 * self.cavity));
        let spread =
            0.27 + 0.15 * self.cavity + 0.15 * self.thickness + 0.066 * self.structure * flare_bias;
        let width = 0.035 + spread * axial.sqrt();
        let populated = smooth(0.01, 0.24, axial) * (1.0 - smooth(0.71, 1.13, axial));
        if radial >= width + 0.29 || populated == 0.0 {
            return [waist, 0.0];
        }
        let seed = self
            .detail_seed
            .rotate_left(stream + if side == 0 { 14 } else { 39 });
        let turbulence = self.structure * noise([9.2 * across_x, 5.3 * y, 13.1 * across_z], seed);
        let web = self.structure
            * noise(
                [19.0 * across_x, 13.0 * y, 24.0 * across_z],
                seed.rotate_left(21),
            );
        let skin = 0.037 + self.thickness * 0.28;
        let swept = band(
            radial - width - 0.095 * turbulence,
            skin * (1.0 + 0.26 * web),
        );
        let inside_wall = width * (0.66 + 0.15 * axial) + 0.043 * turbulence;
        let younger =
            band(radial - inside_wall, 0.044 + 0.54 * skin) * (1.0 - smooth(0.56, 1.02, axial));
        let pocket = fill(radial * radial, 0.0, width * 0.94)
            * (0.17 + 0.13 * self.cavity + 0.12 * turbulence);
        // A recently shocked stream leaves the dense waist and bends through
        // the wider outflow. Its line emission traces a different path than the gas walls.
        let direction = if y >= 0.0 { 1.0 } else { -1.0 };
        let stream_x = across_x - direction * width * (0.68 * axial - 0.14);
        let stream_z = across_z - direction * width * (0.20 - 0.47 * axial);
        let stream_width = 0.046 + 0.06 * axial + 0.18 * self.thickness;
        let spine = band(radial_length(stream_x, stream_z), stream_width)
            * (0.58 + 0.42 * smooth(-0.2, 0.5, 0.61 * turbulence + web));
        let compression = 0.50 + 0.50 * smooth(-0.52, 0.43, turbulence + 0.44 * web);
        let body = waist + populated * (0.58 * swept * compression + 0.57 * younger + pocket);
        let line = populated * (1.12 * spine + 0.21 * younger * compression);
        [body, line]
    }

    fn layered_ejecta(&self, [x, y, depth]: [f32; 3]) -> Medium {
        let outer = 0.49 + 0.40 * self.cavity;
        let width = (0.61 * self.thickness).min(0.083);
        let sweep = smooth(0.52, 0.69, self.cavity);
        let halo = self.ejecta_band([x, y, depth], outer, width, 23, 0.90);
        let middle = [x + 0.052, y - 0.022, depth - 0.072];
        let outer_ejecta = self.ejecta_band(middle, outer * 0.70, width * 1.05, 37, 0.83);
        let inner = [x - 0.071, y + 0.061, depth + 0.035];
        let sphere = self.ejecta_band(inner, outer * 0.40, width * 1.19, 51, 0.73);
        let core = fill(
            squared_length([1.44 * x + 0.022, 0.85 * y, 1.22 * depth]),
            outer * 0.05,
            outer * 0.27,
        );
        if sweep == 1.0 {
            return Medium::from_density(
                0.33 * halo + 0.53 * outer_ejecta + 0.75 * sphere + 0.46 * core,
            );
        }
        // Two younger, tilted bubbles cross through the wind cavity inside the
        // older halo. Their off-axis tips separate in projection as the view rotates.
        let tilted_x = 0.42 * x - 0.91 * y;
        let tilted_y = 0.91 * x + 0.42 * y;
        let bubble_radius = outer * 0.167;
        let approaching = [
            1.32 * tilted_x,
            0.74 * (tilted_y - outer * 0.18),
            1.26 * (depth + outer * 0.10),
        ];
        let receding = [
            1.18 * (tilted_x + outer * 0.015),
            0.77 * (tilted_y + outer * 0.16),
            1.12 * (depth - outer * 0.07),
        ];
        let younger = 0.57 * self.ejecta_band(approaching, bubble_radius, width * 1.48, 7, 0.69)
            + 0.71 * self.ejecta_band(receding, bubble_radius * 1.12, width * 1.41, 47, 0.74);
        let north = fill(
            squared_length([x - outer * 0.15, y - outer * 0.074, depth + outer * 0.052]),
            0.018,
            outer * 0.11,
        );
        let south = fill(
            squared_length([x + outer * 0.16, y + outer * 0.091, depth - outer * 0.066]),
            0.015,
            outer * 0.09,
        );
        let older = halo * (0.18 + 0.15 * sweep) + outer_ejecta * (0.18 + 0.35 * sweep);
        let inner_material = sweep * (0.75 * sphere + 0.46 * core)
            + (1.0 - sweep) * (younger + 0.31 * (north + south) + 0.11 * core);
        let mut medium = Medium::from_density(older + inner_material);
        medium.interface += (1.0 - sweep) * (0.64 * younger + 0.45 * (north + south));
        medium.absorbing *= 0.54 + 0.46 * sweep;
        medium
    }

    fn ejecta_band(
        &self,
        local: [f32; 3],
        radius: f32,
        width: f32,
        stream: u32,
        porosity: f32,
    ) -> f32 {
        let distance = squared_length(local).sqrt();
        let offset = distance - radius;
        if self.structure == 0.0 {
            return band(offset, width);
        }
        if offset.abs() > width * 3.3 {
            return 0.0;
        }
        let source = self.detail_seed.rotate_left(stream);
        let [x, y, z] = local.map(|value| value / distance.max(0.06));
        let fold = noise([2.4 * x + 0.4, 2.7 * y, 2.2 * z], source);
        let knots = noise([9.7 * x, 10.1 * y + 0.9, 8.6 * z], source.rotate_left(31));
        let corrugation = width * self.structure * (0.87 * fold + 0.47 * knots);
        let offset = offset - corrugation;
        let thickness = width * (1.0 + self.structure * (0.31 * fold - 0.21 * knots));
        // A compressed forward lip and a wider, diffuse trailing layer in the
        // direction from which the shock has come.
        let compression = if offset > 0.0 { -0.21 } else { 0.23 };
        let lip = band(offset, thickness * (1.0 + self.structure * compression));
        let trailing = band(offset + thickness * 0.73, thickness * 1.38);
        let exposed = smooth(-0.37, 0.44, 0.56 * fold + 0.44 * knots);
        let coverage = 1.0 - porosity * self.structure.sqrt() * (1.0 - exposed);
        coverage * (lip * (1.0 - 0.17 * self.structure) + trailing * 0.23 * self.structure)
    }

    fn filament_sheets(&self, [x, y, depth]: [f32; 3]) -> Medium {
        let spread = 0.15 + 0.26 * self.cavity;
        let thickness = 0.039 + 0.42 * self.thickness;
        let mut dust = 0.0;
        let mut reflected = 0.0;
        let mut crests = 0.0;
        // The dust occupies folded sheets. The illuminated strata are densest
        // along parallel folds, where an edge-on view passes through more material.
        for (index, [offset, height, tilt, strength]) in [
            [-spread, -0.18, 0.58, 1.0],
            [0.02, 0.06, -0.39, 0.77],
            [spread * 0.79, 0.22, 0.72, 0.64],
        ]
        .into_iter()
        .enumerate()
        {
            let along = y + offset * 0.64;
            let edge = offset + 0.39 * along + (0.17 - index as f32 * 0.11) * along * along;
            let across = x - edge;
            let width = (0.23 + self.thickness) * (1.0 - 0.16 * index as f32);
            let footprint = (1.0 - smooth(width * 0.17, width, across.abs()))
                * (1.0 - smooth(0.28, 0.80, (along + 0.16 * across).abs()));
            if footprint == 0.0 {
                continue;
            }
            let seed = self.detail_seed.rotate_left(11 + index as u32 * 17);
            let fold = self.structure * noise([12.7 * across, 3.2 * along, 1.3 + height], seed);
            let striae = self.structure
                * noise(
                    [37.0 * across + 2.6 * along, 4.7 * along, height],
                    seed.rotate_left(19),
                );
            let plane = height + tilt * across + 0.13 * along + 0.11 * fold;
            let normal = depth - plane;
            let body = footprint
                * (1.0 - smooth(0.13 * thickness, 2.0 * thickness, normal.abs()))
                * strength
                * (0.88 + 0.27 * fold + 0.19 * striae);
            let lit_skin = footprint
                * band(normal - 0.32 * thickness, thickness * 1.18)
                * strength
                * (0.53 + 0.47 * smooth(-0.37, 0.46, 0.62 * fold + striae));
            let incident = 0.30 + 0.70 * smooth(-0.61, 0.78, -0.69 * x + 0.58 * y - 0.22 * depth);
            dust += body;
            reflected += incident * (0.48 * body + 0.37 * lit_skin);
            crests += incident * lit_skin;
        }
        Medium {
            emitting: 0.45 * crests + 0.18 * dust,
            interface: 0.81 * reflected,
            absorbing: 0.39 * dust,
        }
    }

    fn filament_strands(&self, [x, y, depth]: [f32; 3]) -> f32 {
        let width = 0.023 + self.thickness * 0.40;
        let spread = 0.12 + 0.28 * self.cavity;
        let thread = |offset: f32, height, bend, incoming| {
            let wave = y * 4.2 + offset;
            let track =
                offset + 0.34 * y + bend * y * y + self.structure * 0.11 * (1.72 * wave).sin();
            let local_x = x - track;
            let local_depth = depth - height - incoming * wave.sin();
            let radius = radial_length(local_x, local_depth);
            let branch = smooth(-0.49, 0.55, y + offset);
            let split = radial_length(local_x - 2.1 * branch * width, local_depth + 0.08 * branch);
            0.85 * band(radius, width)
                + 0.14 * band(radius, 1.82 * width)
                + 0.40 * branch * band(split, 0.74 * width)
        };
        (1.0 - smooth(0.53, 0.90, y.abs()))
            * (0.82 * thread(-spread, -0.13, 0.38, 0.11)
                + thread(0.0, 0.01, -0.32, 0.19)
                + 0.77 * thread(spread, 0.16, -0.41, -0.16))
    }

    fn punctured_sheet(&self, [u, v, depth]: [f32; 3]) -> Medium {
        let radius = 0.15 + 0.36 * (self.cavity - 0.66);
        let [across, along] = [u - 0.13, v - 0.09];
        let upper = radial_length((across + 0.22 * along) / radius, along / (1.06 * radius));
        let lower = radial_length(
            (u - 0.26 - 0.30 * (v + 0.12)) / (0.73 * radius),
            (v + 0.12) / (0.84 * radius),
        );
        let hole = rounded_union(upper, lower, 0.26);
        if hole < 0.78 {
            // Jet excavation removes the medium all the way through the dust.
            return Medium::default();
        }
        let irregular = self.structure * noise([9.7 * u, 10.1 * v, 2.8], self.detail_seed);
        let aperture = smooth(0.78, 1.08, hole) * smooth(0.72, 1.12, hole + 0.12 * irregular);
        let strata =
            self.structure * noise([2.4 * u, 5.2 * v, 0.46], self.detail_seed.rotate_left(27));
        let surface = 0.07 + 0.16 * u - 0.10 * v + 0.15 * strata;
        let width = self.axis_ratio * (0.090 + self.thickness * 0.62);
        let sheet = band(depth - surface, width * (1.0 + 0.26 * strata));
        let bank = fill(
            squared_length([0.89 * (u + 0.10), 1.10 * (v - 0.13), 0.0]),
            0.18,
            0.72,
        );
        let starlight = 0.23
            + 0.77
                * fill(
                    squared_length([u + 0.27, v - 0.12, (depth - surface) * 0.46]),
                    0.08,
                    0.79,
                );
        let body = aperture * sheet * bank;
        Medium {
            emitting: 0.50 * body * starlight,
            interface: (0.62 + 0.28 * irregular) * body * starlight,
            absorbing: 0.34 * body,
        }
    }

    fn pillars(&self, [x, y, depth]: [f32; 3]) -> Medium {
        let ridge_fold = self.structure * noise([3.2 * x, 0.32, 4.5 * depth], self.detail_seed);
        let crest = -0.61 - 0.10 * x + 0.23 * ridge_fold;
        let apron_width = fill(
            squared_length([0.87 * x, 0.0, 1.38 * (depth - 0.05)]),
            0.20,
            0.79,
        );
        let apron =
            apron_width * (1.0 - smooth(crest - 0.09, crest + 0.072, y)) * smooth(-1.0, -0.79, y);
        let mut nearest = f32::INFINITY;
        let mut exposed_face = 0.0;
        let mut core = 0.80 * apron;
        let mut globules = 0.0_f32;
        let separation = 0.76 + 0.46 * self.cavity;
        for column in self.columns {
            let progress = ((y + 0.81) / (column.top + 0.81)).clamp(0.0, 1.0);
            let x_center = column.base[0] * separation
                + column.bend[0] * (0.42 * progress + 0.58 * progress * progress);
            let depth_center =
                column.base[1] + column.bend[1] * (progress - 0.46 * progress * progress);
            let local_x = x - x_center;
            let local_depth = (depth - depth_center) * (1.10 + column.flank);
            let radial = radial_length(local_x, local_depth);
            if radial > 1.37 * column.width + 0.17 || y > column.top + 0.23 {
                continue;
            }
            let striation = self.structure
                * noise(
                    [9.4 * local_x + progress * 0.31, 3.3 * y, 11.6 * local_depth],
                    column.stream,
                );
            let neck = band(progress - 0.65, 0.29);
            let base_width = column.width * (0.90 + 0.69 * self.thickness);
            let shoulder = band(progress - 0.29 - 0.53 * column.flank, 0.32);
            let tube_width = base_width
                * (1.0 - 0.52 * progress - 0.14 * neck + 0.23 * shoulder + 0.22 * striation);
            let stalk = rounded_intersection(radial - tube_width, y - column.top + 0.044, 0.045);
            let cap_width = base_width * (0.48 + 0.31 * striation);
            let cap_y = y - column.top + column.flank * local_x;
            let crown =
                squared_length([0.86 * local_x, 1.63 * cap_y, local_depth]).sqrt() - cap_width;
            let surface = rounded_union(stalk, crown, 0.041);
            if surface < nearest {
                nearest = surface;
                let cross = radial.max(0.012);
                let side_light = (-0.38 * local_x + 0.34 * local_depth) / cross;
                let upper = smooth(-0.10, 0.065, cap_y);
                exposed_face = smooth(-0.21, 0.79, 0.14 + 0.69 * upper + side_light);
            }
            let material = (1.0 - smooth(-0.12, -0.011, surface)) * (0.95 + 0.37 * striation);
            core = core.max(material);
            // Dense evaporating gaseous globules survive at eroded heads and
            // along the upwind shoulder. They have finite 3D support.
            let fragment = squared_length([
                local_x + 0.38 * cap_width,
                1.43 * (cap_y - 0.67 * cap_width),
                local_depth - 0.22 * cap_width,
            ]);
            let globule_radius = (0.74 * cap_width).max(0.035);
            globules = globules.max(fill(fragment, 0.32 * globule_radius, globule_radius));
        }
        let emerging = smooth(-0.86, -0.61 + 0.12 * ridge_fold, y);
        let thin_skin = band(nearest - 0.020, 0.055) * emerging;
        let evaporated = band(nearest - 0.077, 0.074) * (0.4 + 0.60 * smooth(-0.52, 0.42, y));
        let backing = fill(
            squared_length([x, 1.56 * (y + 0.28), 1.13 * (depth + 0.33)]),
            0.20,
            0.80,
        );
        Medium {
            emitting: 0.79 * thin_skin * (0.25 + 0.75 * exposed_face)
                + 0.22 * evaporated * exposed_face
                + 0.10 * backing,
            interface: 0.27 * thin_skin * exposed_face
                + 0.39 * evaporated * exposed_face
                + 0.15 * backing
                + 0.16 * globules
                + 0.28 * apron_width * band(y - crest, 0.13),
            absorbing: 1.24 * core + 0.46 * globules + 0.14 * thin_skin + 0.10 * backing,
        }
    }
}

fn rounded_union(a: f32, b: f32, radius: f32) -> f32 {
    let blend = (radius - (a - b).abs()).max(0.0) / radius;
    a.min(b) - 0.25 * radius * blend * blend
}

fn rounded_intersection(a: f32, b: f32, radius: f32) -> f32 {
    -rounded_union(-a, -b, radius)
}

fn radial_length(a: f32, b: f32) -> f32 {
    (a * a + b * b).sqrt()
}

fn squared_length([x, y, z]: [f32; 3]) -> f32 {
    x * x + y * y + z * z
}

fn smooth(start: f32, end: f32, value: f32) -> f32 {
    let t = ((value - start) / (end - start)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn band(distance: f32, width: f32) -> f32 {
    1.0 - smooth(0.0, width, distance.abs())
}

fn fill(radius_squared: f32, start: f32, end: f32) -> f32 {
    1.0 - smooth(start * start, end * end, radius_squared)
}

fn noise(position: [f32; 3], seed: u64) -> f32 {
    let floors = position.map(f32::floor);
    let [x, y, z] = floors.map(|value| value as i32);
    let [u, v, w] = std::array::from_fn(|axis| {
        let t = position[axis] - floors[axis];
        t * t * (3.0 - 2.0 * t)
    });
    let cell_x = |x: i32| (x as u64).wrapping_mul(0xda94_2042_e4dd_58b5);
    let cell_y = |y: i32| (y as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let cell_z = |z: i32| (z as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let [left, right] = [cell_x(x), cell_x(x + 1)];
    let [upper, lower] = [cell_y(y), cell_y(y + 1)];
    let linear = |a, b, t| a + (b - a) * t;
    let layer = |z| {
        let site = seed ^ cell_z(z);
        let value = |x, y| ((mix_seed(site ^ x ^ y) >> 40) as f32) * (2.0 / 16_777_216.0) - 1.0;
        let top = linear(value(left, upper), value(right, upper), u);
        let bottom = linear(value(left, lower), value(right, lower), u);
        linear(top, bottom, v)
    };
    linear(layer(z), layer(z + 1), w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflection_striae_extend_across_a_broad_depth_ordered_sheet() {
        let recipe = Recipe::cloud("reflection-test", 37);
        let cloud = Cloud::new(&recipe, CloudShape::Filaments, 0.49, 0.18, 0.071, 0.79);
        let mut bright_columns = 0;
        let mut depths = [0; 3];
        for i in -28..=28 {
            let x = i as f32 * 0.02;
            let mut reflected = 0.0_f32;
            for j in -21..=21 {
                let z = j as f32 * 0.02;
                let point = cloud.filament_sheets([x, 0.12, z]);
                reflected = reflected.max(point.interface);
                if point.interface > 0.14 {
                    depths[((j + 21) / 15) as usize] += 1;
                }
            }
            bright_columns += usize::from(reflected > 0.14);
        }
        assert!(bright_columns >= 22);
        assert!(depths.iter().all(|count| *count > 5));
    }

    #[test]
    fn dust_sheet_cavity_transmits_light_through_the_entire_aperture() {
        let recipe = Recipe::cloud("cavity-test", 37);
        let cloud = Cloud::new(&recipe, CloudShape::Diffuse, 0.72, 0.86, 0.125, 0.61);
        let mut scatter = 0.0_f32;
        for i in -16..=16 {
            let depth = i as f32 * 0.02;
            for [u, v] in [[0.13, 0.09], [0.26, -0.12]] {
                let aperture = cloud.punctured_sheet([u, v, depth]);
                assert_eq!(
                    [aperture.emitting, aperture.interface, aperture.absorbing],
                    [0.0; 3]
                );
            }
            let lit_dust = cloud.punctured_sheet([-0.27, 0.12, depth]);
            scatter = scatter.max(lit_dust.interface);
        }
        assert!(scatter > 0.25);
    }

    #[test]
    fn molecular_pillars_have_cold_cores_and_an_illuminated_skin() {
        let recipe = Recipe::cloud("column-test", 37);
        let cloud = Cloud::new(&recipe, CloudShape::Pillars, 0.74, 0.47, 0.14, 0.0);
        let column = cloud.columns[0];
        let y = 0.37;
        let progress = (y + 0.81) / (column.top + 0.81);
        let x = column.base[0] * (0.76 + 0.46 * cloud.cavity)
            + column.bend[0] * (0.42 * progress + 0.58 * progress * progress);
        let z = column.base[1] + column.bend[1] * (progress - 0.46 * progress * progress);
        let core = cloud.pillars([x, y, z]);
        assert!(core.absorbing > 0.90 && core.emitting < 0.24);
        let exposed_skin = (1..=34)
            .map(|step| cloud.pillars([x - step as f32 * 0.009, y, z]))
            .any(|sample| sample.emitting > 0.44 && sample.absorbing < 0.38);
        assert!(exposed_skin);
    }

    #[test]
    fn a_recent_outflow_traces_opposite_internal_curves_in_its_two_wings() {
        let recipe = Recipe::cloud("outflow-test", 17);
        let cloud = Cloud::new(&recipe, CloudShape::Bipolar, 0.62, 0.61, 0.11, 0.0);
        let lane_center = |y| {
            let [moment, weight] = (-33..=33)
                .flat_map(|x| (-29..=29).map(move |z| (x, z)))
                .fold([0.0, 0.0], |[moment, total], (x, z)| {
                    let x = x as f32 * 0.017;
                    let lane = cloud.lobes([x, y, z as f32 * 0.017], 0)[1];
                    [moment + x * lane, total + lane]
                });
            moment / weight
        };
        assert!(lane_center(0.57) > 0.08);
        assert!(lane_center(-0.57) < -0.08);
        assert_eq!(cloud.lobes([0.0, 0.0, 0.0], 0)[1], 0.0);
    }
}
