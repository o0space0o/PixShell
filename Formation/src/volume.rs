//! Ray integration shared by the formation inspector and PixShell.

use std::fmt;

use crate::{Family, Formation, Photosphere, Sample, StarPoint, point_spread};

const MAX_RESOLUTION: usize = 160;
const MAX_PREVIEW_PIXELS: usize = 7680 * 4320;
const EXTINCTION: [f32; 3] = [0.73, 1.0, 1.29];
const HALF_VERTICAL_FOV_TANGENT: f32 = 0.364_029_23;
const DETECTOR_SIGMA: f32 = 0.47;
const POINT_EXTENT: f32 = point_spread::SUPPORT * DETECTOR_SIGMA + 0.5;
const TILE_SIDE: usize = 16;
const DISK_GRID_CORE: f32 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Channels {
    #[default]
    Composite,
    Stars,
    Gas,
    Dust,
}

#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub origin: [f32; 3],
    pub direction: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub radiance: [f32; 3],
    pub transmission: [f32; 3],
}

impl Light {
    const CLEAR: Self = Self {
        radiance: [0.0; 3],
        transmission: [1.0; 3],
    };
}

#[derive(Clone, Copy, Debug)]
pub struct View {
    pub azimuth_radians: f32,
    pub elevation_radians: f32,
    pub distance: f32,
    /// A translation in formation radii, alongside camera orbit and axial spin.
    pub center_offset: [f32; 3],
    /// A multiplicative exposure in linear light.
    pub exposure: f32,
    pub channels: Channels,
}

impl Default for View {
    fn default() -> Self {
        Self {
            azimuth_radians: 0.0,
            elevation_radians: std::f32::consts::FRAC_PI_2,
            distance: 3.2,
            center_offset: [0.0; 3],
            exposure: 1.0,
            channels: Channels::Composite,
        }
    }
}

impl View {
    fn basis(self) -> Option<Basis> {
        if !self.azimuth_radians.is_finite()
            || !self.elevation_radians.is_finite()
            || !self.distance.is_finite()
            || self.distance <= 0.0
            || self.center_offset.iter().any(|value| !value.is_finite())
        {
            return None;
        }
        let (azimuth_sin, azimuth_cos) = self.azimuth_radians.sin_cos();
        let (elevation_sin, elevation_cos) = self.elevation_radians.sin_cos();
        let outward = [
            elevation_cos * azimuth_cos,
            elevation_cos * azimuth_sin,
            elevation_sin,
        ];
        Some(Basis {
            eye: std::array::from_fn(|axis| {
                outward[axis] * self.distance - self.center_offset[axis]
            }),
            forward: outward.map(|value| -value),
            right: [-azimuth_sin, azimuth_cos, 0.0],
            up: [
                -elevation_sin * azimuth_cos,
                -elevation_sin * azimuth_sin,
                elevation_cos,
            ],
        })
    }

    /// Apply the same perspective used to render the volume to diagnostic points.
    pub fn project(self, point: [f32; 3], [width, height]: [u32; 2]) -> Option<[f32; 2]> {
        if width == 0 || height == 0 {
            return None;
        }
        let basis = self.basis()?;
        let relative = std::array::from_fn(|axis| point[axis] - basis.eye[axis]);
        let depth = dot(relative, basis.forward);
        if depth <= 0.0 || !depth.is_finite() {
            return None;
        }
        let focal = height as f32 * 0.5 / HALF_VERTICAL_FOV_TANGENT;
        Some([
            width as f32 * 0.5 + focal * dot(relative, basis.right) / depth,
            height as f32 * 0.5 - focal * dot(relative, basis.up) / depth,
        ])
    }

    /// Camera in formation space for a centered viewport with square pixels.
    pub fn projection(self, center: [f32; 2], height: f32) -> Option<Projection> {
        if height <= 0.0 || !height.is_finite() || center.iter().any(|value| !value.is_finite()) {
            return None;
        }
        let basis = self.basis()?;
        let radians_per_pixel = HALF_VERTICAL_FOV_TANGENT * 2.0 / height;
        Some(Projection {
            eye: basis.eye,
            forward: basis.forward,
            right_per_pixel: basis.right.map(|value| value * radians_per_pixel),
            up_per_pixel: basis.up.map(|value| -value * radians_per_pixel),
            center,
        })
    }
}

#[derive(Clone, Copy)]
struct Basis {
    eye: [f32; 3],
    forward: [f32; 3],
    right: [f32; 3],
    up: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct Projection {
    pub eye: [f32; 3],
    pub forward: [f32; 3],
    pub right_per_pixel: [f32; 3],
    pub up_per_pixel: [f32; 3],
    pub center: [f32; 2],
}

impl Projection {
    pub fn ray(self, pixel: [f32; 2]) -> Ray {
        let x = pixel[0] - self.center[0];
        let y = pixel[1] - self.center[1];
        Ray {
            origin: self.eye,
            direction: std::array::from_fn(|axis| {
                self.forward[axis] + x * self.right_per_pixel[axis] + y * self.up_per_pixel[axis]
            }),
        }
    }

    fn project(self, point: StellarKernel, squared_basis: [f32; 2]) -> Option<ProjectedPoint> {
        let relative = std::array::from_fn(|axis| point.position[axis] - self.eye[axis]);
        let depth = dot(relative, self.forward);
        if depth <= 1e-5 || !depth.is_finite() {
            return None;
        }
        let [right_squared, up_squared] = squared_basis;
        let center = [
            self.center[0] + dot(relative, self.right_per_pixel) / (depth * right_squared),
            self.center[1] + dot(relative, self.up_per_pixel) / (depth * up_squared),
        ];
        let projected_flux = (depth * depth * right_squared).recip();
        if !projected_flux.is_finite() || center.iter().any(|value| !value.is_finite()) {
            return None;
        }
        let peak = projected_flux / (std::f32::consts::TAU * DETECTOR_SIGMA.powi(2));
        Some(ProjectedPoint {
            center,
            sigma: DETECTOR_SIGMA,
            color: point.flux.map(|value| (value * peak).min(65_000.0)),
        })
    }
}

#[derive(Clone, Copy)]
struct StellarKernel {
    position: [f32; 3],
    flux: [f32; 3],
}

impl From<StarPoint> for StellarKernel {
    fn from(point: StarPoint) -> Self {
        Self {
            position: point.position,
            flux: point.flux(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ProjectedPoint {
    pub center: [f32; 2],
    pub sigma: f32,
    pub color: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VolumeError {
    Resolution,
    Dimensions,
    View,
    Allocation,
}

impl fmt::Display for VolumeError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Resolution => "Volume resolution must be between 24 and 160 samples per axis.",
            Self::Dimensions => "The preview dimensions or pixel buffer length are invalid.",
            Self::View => "The preview camera or exposure is invalid.",
            Self::Allocation => "There is not enough memory to build the formation volume.",
        })
    }
}

impl std::error::Error for VolumeError {}

/// A sampled local-space volume. Its coefficients depend on the recipe and the
/// requested spatial resolution. View, viewport and time are separate inputs.
pub struct Volume {
    resolution: usize,
    disk_half_height: f32,
    samples: Vec<Sample>,
    points: Vec<StellarKernel>,
    surface: Option<SurfaceMap>,
}

impl Volume {
    pub fn build(formation: &Formation, resolution: usize) -> Result<Self, VolumeError> {
        Self::build_channel(formation, resolution, Channels::Composite)
    }

    pub fn build_channel(
        formation: &Formation,
        resolution: usize,
        channels: Channels,
    ) -> Result<Self, VolumeError> {
        if !(24..=MAX_RESOLUTION).contains(&resolution) {
            return Err(VolumeError::Resolution);
        }
        if let Some(photosphere) = formation.photosphere()
            && matches!(channels, Channels::Composite | Channels::Stars)
        {
            return Ok(Self {
                resolution,
                disk_half_height: 0.0,
                samples: Vec::new(),
                points: Vec::new(),
                surface: Some(SurfaceMap::build(photosphere, resolution)?),
            });
        }
        let recipe = formation.recipe();
        let disk_half_height = if matches!(recipe.family, Family::Spiral | Family::BarredSpiral) {
            (2.1 * recipe.shape.disk_height + recipe.shape.warp).clamp(0.085, DISK_GRID_CORE)
        } else {
            0.0
        };
        let count = resolution.pow(3);
        let mut samples = Vec::new();
        samples
            .try_reserve_exact(count)
            .map_err(|_| VolumeError::Allocation)?;
        samples.resize_with(count, Sample::default);
        let side = resolution * resolution;
        let spacing = 2.0 / (resolution - 1) as f32;
        let generate = |slabs: &mut [Sample], z_start: usize| {
            for (layer, slab) in slabs.chunks_exact_mut(side).enumerate() {
                let coordinate = (z_start + layer) as f32 * spacing - 1.0;
                let z = if disk_half_height > 0.0 {
                    remap_axis(coordinate, DISK_GRID_CORE, disk_half_height)
                } else {
                    coordinate
                };
                for (y, row) in slab.chunks_exact_mut(resolution).enumerate() {
                    let y = y as f32 * spacing - 1.0;
                    for (x, sample) in row.iter_mut().enumerate() {
                        let source = formation.diffuse_sample([x as f32 * spacing - 1.0, y, z]);
                        *sample = match channels {
                            Channels::Composite => source,
                            Channels::Stars => Sample {
                                stars: source.stars,
                                ..Sample::default()
                            },
                            Channels::Gas => Sample {
                                gas: source.gas,
                                ..Sample::default()
                            },
                            Channels::Dust => Sample {
                                stars: EXTINCTION.map(|coefficient| coefficient * source.dust),
                                dust: source.dust,
                                ..Sample::default()
                            },
                        };
                    }
                }
            }
        };
        parallel_rows(&mut samples, side, resolution, generate);
        let mut points = Vec::new();
        if matches!(channels, Channels::Composite | Channels::Stars) {
            points
                .try_reserve_exact(formation.stars().len())
                .map_err(|_| VolumeError::Allocation)?;
            points.extend(formation.stars().iter().copied().map(StellarKernel::from));
        }
        Ok(Self {
            resolution,
            disk_half_height,
            samples,
            points,
            surface: None,
        })
    }

    pub fn resolution(&self) -> usize {
        self.resolution
    }

    /// Physical half-height covered by the central half of the Z texture.
    /// Zero indicates the uniform grid used for other formation families.
    pub fn disk_sampling_half_height(&self) -> f32 {
        self.disk_half_height
    }

    /// Coefficients in x-major order for a matching device volume texture.
    pub fn samples(&self) -> &[Sample] {
        &self.samples
    }

    pub fn surface(&self) -> Option<&SurfaceMap> {
        self.surface.as_ref()
    }

    pub fn project_points(
        &self,
        projection: Projection,
    ) -> impl Iterator<Item = ProjectedPoint> + '_ {
        let squared_basis =
            [projection.right_per_pixel, projection.up_per_pixel].map(|axis| dot(axis, axis));
        self.points
            .iter()
            .filter_map(move |&point| projection.project(point, squared_basis))
    }

    pub fn trace(&self, ray: Ray, channels: Channels) -> [f32; 3] {
        let light = self.transport(ray, channels);
        if channels == Channels::Dust {
            return [1.0 - light.transmission[1]; 3];
        }
        light.radiance
    }

    /// Integrate emitted light and background transmission independently.
    pub fn transport(&self, ray: Ray, channels: Channels) -> Light {
        let magnitude = dot(ray.direction, ray.direction).sqrt();
        if magnitude <= 0.0 || !magnitude.is_finite() || ray.origin.iter().any(|v| !v.is_finite()) {
            return Light::CLEAR;
        }
        let direction = ray.direction.map(|value| value / magnitude);
        if let Some(surface) = &self.surface {
            return if matches!(channels, Channels::Composite | Channels::Stars) {
                surface.transport(ray.origin, direction)
            } else {
                Light::CLEAR
            };
        }
        let Some((near, far)) = intersect_box(ray.origin, direction) else {
            return Light::CLEAR;
        };
        let half_height = self.disk_half_height;
        let mut breaks = [near, far, far, far];
        if half_height > 0.0 && direction[2].abs() >= 1e-8 {
            let first = (-half_height - ray.origin[2]) / direction[2];
            let second = (half_height - ray.origin[2]) / direction[2];
            breaks[1] = first.min(second).clamp(near, far);
            breaks[2] = first.max(second).clamp(near, far);
        }
        let mut light = Light::CLEAR;
        for segment in breaks.windows(2) {
            let [entry, exit] = [segment[0], segment[1]];
            if entry >= exit {
                continue;
            }
            let distance = exit - entry;
            let midpoint_z = ray.origin[2] + direction[2] * (entry + 0.5 * distance);
            // Count samples along the actual ray through the finer Z cells.
            // The optical step remains a world distance, including at the split.
            let vertical = if half_height > 0.0 {
                if midpoint_z.abs() <= half_height {
                    DISK_GRID_CORE / half_height
                } else {
                    (1.0 - DISK_GRID_CORE) / (1.0 - half_height)
                }
            } else {
                1.0
            };
            let density = (1.0 + (vertical * vertical - 1.0) * direction[2] * direction[2]).sqrt();
            let steps = ((self.resolution - 1) as f32 * distance * 0.68 * density).ceil() as usize;
            let step = distance / steps.max(1) as f32;
            let mut stride = direction.map(|value| value * step);
            let first = entry + 0.5 * step;
            let mut position =
                std::array::from_fn(|axis| ray.origin[axis] + direction[axis] * first);
            if half_height > 0.0 {
                position[2] = remap_axis(position[2], half_height, DISK_GRID_CORE);
                stride[2] *= vertical;
            }
            for _ in 0..steps {
                let sample = self.interpolate(position);
                for axis in 0..3 {
                    let emitted = match channels {
                        Channels::Composite => sample.stars[axis] + sample.gas[axis],
                        Channels::Stars => sample.stars[axis],
                        Channels::Gas => sample.gas[axis],
                        Channels::Dust => 0.0,
                    };
                    if matches!(channels, Channels::Composite | Channels::Dust) && sample.dust > 0.0
                    {
                        let optical_depth = step * sample.dust * EXTINCTION[axis];
                        let lost = -(-optical_depth).exp_m1();
                        let escape = if optical_depth > 1e-5 {
                            lost / optical_depth
                        } else {
                            1.0 - 0.5 * optical_depth
                        };
                        light.radiance[axis] += light.transmission[axis] * emitted * step * escape;
                        light.transmission[axis] *= 1.0 - lost;
                    } else {
                        light.radiance[axis] += light.transmission[axis] * emitted * step;
                    }
                    position[axis] += stride[axis];
                }
            }
        }
        light
    }

    pub fn transport_pixel(
        &self,
        projection: Projection,
        pixel: [f32; 2],
        channels: Channels,
    ) -> Light {
        if self.surface.is_none() {
            return self.transport(projection.ray(pixel), channels);
        }
        let mut light = Light {
            radiance: [0.0; 3],
            transmission: [0.0; 3],
        };
        for offset in [[-0.25, -0.25], [0.25, -0.25], [-0.25, 0.25], [0.25, 0.25]] {
            let sample = self.transport(
                projection.ray([pixel[0] + offset[0], pixel[1] + offset[1]]),
                channels,
            );
            for axis in 0..3 {
                light.radiance[axis] += sample.radiance[axis] * 0.25;
                light.transmission[axis] += sample.transmission[axis] * 0.25;
            }
        }
        light
    }

    /// Write opaque sRGB diagnostics from linear radiance.
    pub fn render(&self, view: View, size: [u32; 2], rgba: &mut [u8]) -> Result<(), VolumeError> {
        self.render_image(view, size, rgba, false)
    }

    /// Encode radiance and extinction for a formation over an existing sky.
    pub fn render_transparent(
        &self,
        view: View,
        size: [u32; 2],
        rgba: &mut [u8],
    ) -> Result<(), VolumeError> {
        self.render_image(view, size, rgba, true)
    }

    fn render_image(
        &self,
        view: View,
        [width, height]: [u32; 2],
        rgba: &mut [u8],
        transparent: bool,
    ) -> Result<(), VolumeError> {
        let width = width as usize;
        let height = height as usize;
        let pixels = width
            .checked_mul(height)
            .filter(|&count| count > 0 && count <= MAX_PREVIEW_PIXELS)
            .ok_or(VolumeError::Dimensions)?;
        if rgba.len() != pixels * 4 {
            return Err(VolumeError::Dimensions);
        }
        if !view.exposure.is_finite() || view.exposure <= 0.0 {
            return Err(VolumeError::View);
        }
        let projection = view
            .projection([width as f32 * 0.5, height as f32 * 0.5], height as f32)
            .ok_or(VolumeError::View)?;
        let points = (!self.points.is_empty()
            && matches!(view.channels, Channels::Composite | Channels::Stars))
        .then(|| PointTiles::new(self.project_points(projection), [width, height]))
        .transpose()?;
        let render_rows = |rows: &mut [u8], y_start| {
            for (offset, row) in rows.chunks_exact_mut(width * 4).enumerate() {
                let y = y_start + offset;
                for (x, rgba) in row.chunks_exact_mut(4).enumerate() {
                    let pixel = [x as f32 + 0.5, y as f32 + 0.5];
                    let light = self.transport_pixel(projection, pixel, view.channels);
                    let mut color = if view.channels == Channels::Dust {
                        [1.0 - light.transmission[1]; 3]
                    } else {
                        light.radiance
                    };
                    if let Some(points) = &points {
                        points.accumulate([x, y], pixel, &mut color);
                    }
                    let color = color.map(|channel| display_byte(channel, view.exposure));
                    if transparent {
                        let opacity = 1.0 - light.transmission.iter().sum::<f32>() / 3.0;
                        let extinction = (255.0 * opacity.clamp(0.0, 1.0)).round() as u8;
                        let alpha = extinction.max(color.into_iter().max().unwrap_or(0));
                        for (target, channel) in rgba[..3].iter_mut().zip(color) {
                            *target = if alpha == 0 {
                                0
                            } else {
                                ((255 * u32::from(channel) + u32::from(alpha) / 2)
                                    / u32::from(alpha)) as u8
                            };
                        }
                        rgba[3] = alpha;
                    } else {
                        rgba[..3].copy_from_slice(&color);
                        rgba[3] = 255;
                    }
                }
            }
        };
        parallel_rows(rgba, width * 4, height, render_rows);
        Ok(())
    }

    fn interpolate(&self, position: [f32; 3]) -> Sample {
        let limit = self.resolution - 1;
        let coordinates = position.map(|value| (value * 0.5 + 0.5) * limit as f32);
        let lower = coordinates.map(|value| (value as usize).min(limit - 1));
        let fraction: [f32; 3] =
            std::array::from_fn(|axis| (coordinates[axis] - lower[axis] as f32).clamp(0.0, 1.0));
        let at = |x, y, z| {
            &self.samples
                [((lower[2] + z) * self.resolution + lower[1] + y) * self.resolution + lower[0] + x]
        };
        let mut sample = Sample::default();
        for z in 0..2 {
            for y in 0..2 {
                for x in 0..2 {
                    let weight = select_weight(fraction[0], x)
                        * select_weight(fraction[1], y)
                        * select_weight(fraction[2], z);
                    let voxel = at(x, y, z);
                    for axis in 0..3 {
                        sample.stars[axis] += weight * voxel.stars[axis];
                        sample.gas[axis] += weight * voxel.gas[axis];
                    }
                    sample.dust += weight * voxel.dust;
                }
            }
        }
        sample
    }
}

// An invertible piecewise-linear map between the dense disk slab and texture Z.
fn remap_axis(position: f32, source_core: f32, target_core: f32) -> f32 {
    let distance = position.abs();
    let mapped = if distance <= source_core {
        distance * target_core / source_core
    } else {
        target_core + (distance - source_core) * (1.0 - target_core) / (1.0 - source_core)
    };
    mapped.copysign(position)
}

const SURFACE_COLUMNS: usize = 3;
const SURFACE_ROWS: usize = 2;
const SURFACE_BORDER: usize = 2;

/// Six overlapping cube charts of the photosphere's disk-center emission.
/// Each face has directional samples beyond its edge for continuous filtering.
pub struct SurfaceMap {
    face_size: usize,
    pixels: Vec<[f32; 4]>,
    model: Photosphere,
}

impl SurfaceMap {
    fn build(model: &Photosphere, grid: usize) -> Result<Self, VolumeError> {
        // Keep both tiers within the previous directional texture budgets.
        // Odd face sizes place the principal axes at texel centers.
        let face_size = if grid >= 144 { 587 } else { 291 };
        let pitch = face_size + 2 * SURFACE_BORDER;
        let width = SURFACE_COLUMNS * pitch;
        let height = SURFACE_ROWS * pitch;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(width * height)
            .map_err(|_| VolumeError::Allocation)?;
        pixels.resize(width * height, [0.0; 4]);
        parallel_rows(&mut pixels, width, height, |rows, y_start| {
            for (row, line) in rows.chunks_exact_mut(width).enumerate() {
                let row = row + y_start;
                let face_row = row / pitch;
                let v = face_coordinate(row % pitch, face_size);
                for (column, pixel) in line.iter_mut().enumerate() {
                    let face = face_row * SURFACE_COLUMNS + column / pitch;
                    let u = face_coordinate(column % pitch, face_size);
                    let normal = face_direction(face, u, v);
                    let [red, green, blue] = model.surface(normal, 1.0);
                    *pixel = [red, green, blue, 1.0];
                }
            }
        });
        Ok(Self {
            face_size,
            pixels,
            model: model.clone(),
        })
    }

    pub fn extent(&self) -> [u32; 2] {
        let pitch = self.face_pitch();
        [
            (SURFACE_COLUMNS * pitch) as u32,
            (SURFACE_ROWS * pitch) as u32,
        ]
    }

    pub fn face_size(&self) -> u32 {
        self.face_size as u32
    }

    pub fn pixels(&self) -> &[[f32; 4]] {
        &self.pixels
    }

    pub fn limb_darkening(&self) -> f32 {
        self.model.limb_darkening()
    }

    fn transport(&self, origin: [f32; 3], direction: [f32; 3]) -> Light {
        let along = dot(origin, direction);
        let determinant = along * along - (dot(origin, origin) - 1.0);
        if determinant <= 0.0 {
            return Light::CLEAR;
        }
        let distance = -along - determinant.sqrt();
        if distance <= 0.0 {
            return Light::CLEAR;
        }
        let normal: [f32; 3] =
            std::array::from_fn(|axis| origin[axis] + direction[axis] * distance);
        let limb = self.model.limb_response(determinant.sqrt().min(1.0));
        Light {
            radiance: self
                .directional_sample(normal)
                .map(|channel| channel * limb),
            transmission: [0.0; 3],
        }
    }

    fn face_pitch(&self) -> usize {
        self.face_size + 2 * SURFACE_BORDER
    }

    fn directional_sample(&self, normal: [f32; 3]) -> [f32; 3] {
        let magnitude = normal.map(f32::abs);
        let dominant = magnitude.into_iter().fold(0.0, f32::max);
        let overlap = 2.0 / self.face_size as f32;
        let mut radiance = [0.0; 3];
        let mut total_weight = 0.0;
        for axis in 0..3 {
            let blend = ((magnitude[axis] / dominant - (1.0 - overlap)) / overlap).clamp(0.0, 1.0);
            if blend > 0.0 {
                let weight = blend * blend * (3.0 - 2.0 * blend);
                let face = 2 * axis + usize::from(normal[axis] < 0.0);
                let uv = face_uv(face, normal).map(|axis| axis / magnitude[face / 2]);
                let sample = self.sample_face(face, uv);
                for (value, coefficient) in radiance.iter_mut().zip(sample) {
                    *value += coefficient * weight;
                }
                total_weight += weight;
            }
        }
        radiance.map(|value| value / total_weight)
    }

    fn sample_face(&self, face: usize, [u, v]: [f32; 2]) -> [f32; 3] {
        let pitch = self.face_pitch();
        let offset = |coordinate: f32, face: usize| {
            (face * pitch + SURFACE_BORDER) as f32
                + (coordinate * 0.5 + 0.5) * self.face_size as f32
                - 0.5
        };
        let [x, y] = [
            offset(u, face % SURFACE_COLUMNS),
            offset(v, face / SURFACE_COLUMNS),
        ];
        let [left, top] = [x.floor() as usize, y.floor() as usize];
        let offsets = [x - left as f32, y - top as f32];
        let width = SURFACE_COLUMNS * pitch;
        let [a, b, c, d] = [
            self.pixels[top * width + left],
            self.pixels[top * width + left + 1],
            self.pixels[(top + 1) * width + left],
            self.pixels[(top + 1) * width + left + 1],
        ];
        std::array::from_fn(|axis| {
            let upper = a[axis] + (b[axis] - a[axis]) * offsets[0];
            let lower = c[axis] + (d[axis] - c[axis]) * offsets[0];
            upper + (lower - upper) * offsets[1]
        })
    }
}

fn face_coordinate(index: usize, face_size: usize) -> f32 {
    ((index as f32 + 0.5 - SURFACE_BORDER as f32) / face_size as f32) * 2.0 - 1.0
}

fn face_direction(face: usize, u: f32, v: f32) -> [f32; 3] {
    match face {
        0 => [1.0, -v, -u],
        1 => [-1.0, -v, u],
        2 => [u, 1.0, v],
        3 => [u, -1.0, -v],
        4 => [u, -v, 1.0],
        _ => [-u, -v, -1.0],
    }
}

// Inverse of face_direction, before dividing by the face's normal component.
fn face_uv(face: usize, [x, y, z]: [f32; 3]) -> [f32; 2] {
    match face {
        0 => [-z, -y],
        1 => [z, -y],
        2 => [x, z],
        3 => [x, -z],
        4 => [x, -y],
        _ => [-x, -y],
    }
}

struct PointTiles {
    columns: usize,
    bins: Vec<Vec<ProjectedPoint>>,
}

impl PointTiles {
    fn new(
        points: impl Iterator<Item = ProjectedPoint>,
        [width, height]: [usize; 2],
    ) -> Result<Self, VolumeError> {
        let columns = width.div_ceil(TILE_SIDE);
        let rows = height.div_ceil(TILE_SIDE);
        let mut bins = Vec::new();
        bins.try_reserve_exact(columns * rows)
            .map_err(|_| VolumeError::Allocation)?;
        bins.resize_with(columns * rows, Vec::new);
        for point in points {
            let [x, y] = point.center;
            if x + POINT_EXTENT < 0.0
                || x - POINT_EXTENT >= width as f32
                || y + POINT_EXTENT < 0.0
                || y - POINT_EXTENT >= height as f32
            {
                continue;
            }
            let left = (x - POINT_EXTENT) as usize / TILE_SIDE;
            let top = (y - POINT_EXTENT) as usize / TILE_SIDE;
            let right = (((x + POINT_EXTENT) as usize) / TILE_SIDE).min(columns - 1);
            let bottom = (((y + POINT_EXTENT) as usize) / TILE_SIDE).min(rows - 1);
            for row in top..=bottom {
                for column in left..=right {
                    bins[row * columns + column].push(point);
                }
            }
        }
        Ok(Self { columns, bins })
    }

    fn accumulate(&self, [x, y]: [usize; 2], pixel: [f32; 2], color: &mut [f32; 3]) {
        let bin = &self.bins[(y / TILE_SIDE) * self.columns + x / TILE_SIDE];
        for point in bin {
            let dx = pixel[0] - point.center[0];
            let dy = pixel[1] - point.center[1];
            if dx.abs() <= POINT_EXTENT && dy.abs() <= POINT_EXTENT {
                let weight = point_spread::weight(dx, point.sigma, 1.0)
                    * point_spread::weight(dy, point.sigma, 1.0);
                for (destination, source) in color.iter_mut().zip(point.color) {
                    *destination += weight * source;
                }
            }
        }
    }
}

fn select_weight(fraction: f32, indices: usize) -> f32 {
    if indices == 0 {
        1.0 - fraction
    } else {
        fraction
    }
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn intersect_box(origin: [f32; 3], direction: [f32; 3]) -> Option<(f32, f32)> {
    let mut near: f32 = 0.0;
    let mut far = f32::INFINITY;
    for axis in 0..3 {
        if direction[axis].abs() < 1e-8 {
            if origin[axis].abs() > 1.0 {
                return None;
            }
            continue;
        }
        let first = (-1.0 - origin[axis]) / direction[axis];
        let second = (1.0 - origin[axis]) / direction[axis];
        near = near.max(first.min(second));
        far = far.min(first.max(second));
        if near >= far {
            return None;
        }
    }
    Some((near, far))
}

fn display_byte(linear: f32, exposure: f32) -> u8 {
    let mapped = 1.0 - (-linear * exposure).exp();
    let srgb = if mapped <= 0.003_130_8 {
        12.92 * mapped
    } else {
        1.055 * mapped.powf(1.0 / 2.4) - 0.055
    };
    (srgb * 255.0).round() as u8
}

fn parallel_rows<T: Send>(
    buffer: &mut [T],
    stride: usize,
    rows: usize,
    operation: impl Fn(&mut [T], usize) + Sync,
) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        let group = rows.div_ceil(threads).max(4);
        if group < rows {
            std::thread::scope(|scope| {
                for (index, slab) in buffer.chunks_mut(stride * group).enumerate() {
                    let operation = &operation;
                    scope.spawn(move || operation(slab, index * group));
                }
            });
            return;
        }
    }
    debug_assert_eq!(buffer.len(), stride * rows);
    operation(buffer, 0);
}

pub fn formation_guides(
    model: &Formation,
    skeleton: bool,
    bounds: bool,
    mut point: impl FnMut([f32; 3], [f32; 3]),
) {
    if skeleton {
        for arm in 0..model.arm_count() {
            for step in 0..=96 {
                if let Some(position) = model.arm_point(arm, step as f32 / 96.0) {
                    point(position, [0.72, 0.54, 0.28]);
                }
            }
        }
        for star in model.stars() {
            point(star.position, [0.48, 0.62, 0.78]);
        }
    }
    if bounds || (skeleton && model.arm_count() == 0 && model.star_count() == 0) {
        for axis in 0..3 {
            for first in [-1.0, 1.0] {
                for second in [-1.0, 1.0] {
                    for step in 0..=24 {
                        let mut position = [0.0; 3];
                        position[axis] = -1.0 + step as f32 / 12.0;
                        position[(axis + 1) % 3] = first;
                        position[(axis + 2) % 3] = second;
                        point(position, [0.17, 0.30, 0.44]);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_integrates_emission_and_absorption_through_a_homogeneous_medium() {
        let resolution: usize = 24;
        let volume = Volume {
            resolution,
            disk_half_height: 0.0,
            samples: (0..resolution.pow(3))
                .map(|_| Sample {
                    stars: [1.0; 3],
                    gas: [0.0; 3],
                    dust: 1.0,
                })
                .collect(),
            points: Vec::new(),
            surface: None,
        };
        let ray = Ray {
            origin: [0.0, 0.0, 3.0],
            direction: [0.0, 0.0, -2.0],
        };
        let output = volume.transport(ray, Channels::Composite);
        for (axis, extinction) in EXTINCTION.into_iter().enumerate() {
            let transmission = (-2.0 * extinction).exp();
            assert!((output.transmission[axis] - transmission).abs() < 0.000_01);
            assert!((output.radiance[axis] - (1.0 - transmission) / extinction).abs() < 0.000_01);
        }
        assert_eq!(
            volume.trace(
                Ray {
                    origin: [2.0, 0.0, 3.0],
                    ..ray
                },
                Channels::Stars
            ),
            [0.0; 3]
        );
    }

    #[test]
    fn concentrated_disk_grid_preserves_thin_dust_optical_depth() {
        let resolution: usize = 48;
        let horizontal_samples = resolution * resolution;
        let sigma = 0.005_f32;
        let peak = 35.0;
        let ray = Ray {
            origin: [0.0, 0.0, 3.0],
            direction: [0.0, 0.0, -1.0],
        };
        let integrate = |disk_half_height: f32| {
            let samples = (0..resolution)
                .flat_map(|layer| {
                    let coordinate = 2.0 * layer as f32 / (resolution - 1) as f32 - 1.0;
                    let z = if disk_half_height > 0.0 {
                        remap_axis(coordinate, DISK_GRID_CORE, disk_half_height)
                    } else {
                        coordinate
                    };
                    std::iter::repeat_n(
                        Sample {
                            dust: peak * (-0.5 * (z / sigma).powi(2)).exp(),
                            ..Sample::default()
                        },
                        horizontal_samples,
                    )
                })
                .collect();
            let volume = Volume {
                resolution,
                disk_half_height,
                samples,
                points: Vec::new(),
                surface: None,
            };
            -volume.transport(ray, Channels::Dust).transmission[1].ln()
        };
        let analytic_depth = peak * sigma * std::f32::consts::TAU.sqrt();
        let uniform = integrate(0.0);
        let concentrated = integrate(0.10);
        assert!((uniform - analytic_depth).abs() > 0.70 * analytic_depth);
        assert!((concentrated - analytic_depth).abs() < 0.10 * analytic_depth);
    }

    #[test]
    fn the_inspection_projection_uses_the_same_camera_for_every_crop() {
        let view = View::default();
        assert_eq!(view.project([0.0; 3], [1000, 500]), Some([500.0, 250.0]));
        let point = [0.3, 0.5, 0.1];
        let first = view.project(point, [1000, 500]).unwrap();
        let second = view.project(point, [2000, 1000]).unwrap();
        assert_eq!(first.map(|pixel| pixel * 2.0), second);
    }

    #[test]
    fn globular_stars_use_optical_cores_independent_of_the_volume_grid() {
        let recipe = crate::Recipe::globular_cluster("optical-cores", 71);
        let formation = crate::compile(&recipe).unwrap();
        let low = Volume::build(&formation, 24).unwrap();
        let high = Volume::build(&formation, 48).unwrap();
        let projection = View::default().projection([480.0, 360.0], 720.0).unwrap();
        let low: Vec<_> = low.project_points(projection).collect();
        let high: Vec<_> = high.project_points(projection).collect();
        assert_eq!(low.len(), formation.star_count());
        for (first, second) in low.iter().zip(high) {
            assert_eq!(first.center, second.center);
            assert_eq!(first.color, second.color);
            assert_eq!(first.sigma, DETECTOR_SIGMA);
        }
    }

    #[test]
    fn photosphere_atlas_preserves_poles_and_blends_edges_and_corners() {
        let recipe = crate::Recipe::star("surface-continuity", 77);
        let model = crate::compile(&recipe).unwrap();
        let reference = model.photosphere().unwrap();
        for (resolution, texel_budget) in [(48, 1024 * 512), (144, 2048 * 1024)] {
            let volume = Volume::build(&model, resolution).unwrap();
            let surface = volume.surface().unwrap();
            assert!(surface.pixels().len() <= texel_budget);
            assert_eq!(
                surface.extent().into_iter().product::<u32>() as usize,
                surface.pixels().len()
            );
            assert!(surface.pixels().iter().all(|pixel| pixel[3] == 1.0));

            for pole in [[0.0, 0.0, 1.0], [0.0, 0.0, -1.0]] {
                let center = surface.directional_sample(pole);
                let source = reference.surface(pole, 1.0);
                assert!(difference(center, source) < 1e-5);
                let texel = 2.0 / surface.face_size() as f32;
                let step = 0.000_03;
                for [x, y] in [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]] {
                    let near_pole = surface.directional_sample([x * step, y * step, pole[2]]);
                    let neighbor = reference.surface([x * texel, y * texel, pole[2]], 1.0);
                    let expected = std::array::from_fn(|axis| {
                        center[axis] + (neighbor[axis] - center[axis]) * (step / texel)
                    });
                    assert!(difference(expected, near_pole) < 0.000_03);
                }
            }

            for direction in [[1.0, 1.0, 0.31], [-1.0, 0.36, 1.0], [1.0, -1.0, 1.0]] {
                let boundary = surface.directional_sample(direction);
                for axis in 0..3 {
                    let mut across = direction;
                    across[axis] *= 1.000_005;
                    assert!(difference(surface.directional_sample(across), boundary) < 0.0006);
                }
            }
        }
    }

    fn difference(first: [f32; 3], second: [f32; 3]) -> f32 {
        first
            .into_iter()
            .zip(second)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max)
    }
}
