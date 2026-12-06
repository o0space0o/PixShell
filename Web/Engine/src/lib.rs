// This adapter uses the production scene modules without the desktop exports.
#![allow(dead_code)]

#[path = "../../../src/astronomy.rs"]
mod astronomy;
#[path = "../../../src/camera.rs"]
mod camera;
#[path = "../../../src/cosmos.rs"]
mod cosmos;
#[path = "../../../src/deep_sky.rs"]
mod deep_sky;
#[path = "../../../src/encounter.rs"]
mod encounter;
#[path = "../../../src/formation.rs"]
mod formation;
#[path = "../../../src/formation_field.rs"]
mod formation_field;
#[path = "../../../src/formation_projection.rs"]
mod formation_projection;
#[path = "../../../src/galaxy_profile.rs"]
mod galaxy_profile;
#[path = "../../../src/galaxy_texture.rs"]
mod galaxy_texture;
#[path = "../../../src/galaxy_volume.rs"]
mod galaxy_volume;
#[path = "../../../src/journey.rs"]
mod journey;
#[path = "../../../src/lensing.rs"]
mod lensing;
#[path = "../../../src/motion.rs"]
mod motion;
#[path = "../../../src/optics.rs"]
mod optics;
#[path = "../../../src/render.rs"]
mod render;
#[path = "../../../src/shortcuts.rs"]
mod shortcuts;
#[path = "../../../src/sky.rs"]
mod sky;
mod studio;

use std::cell::RefCell;
use std::sync::Arc;

use camera::Camera;
use formation_field::FormationField;
use formation_projection::{Placement, field_layers};
use journey::Journey;
use motion::Motion;
use pixshell_formation::DeepField;
use render::{ProjectedStar, SoftwareRaster, StudioSky};
use shortcuts::Action;
use sky::Sky;

const MAX_AXIS: u32 = 5120;
const MAX_PIXELS: u32 = 3840 * 2160;
const INTERGALACTIC_SPEED: f64 = 100_000.0;
const LONG_RANGE_SPEED: f64 = 10_000_000.0;
const FIELD_JOURNEY_SPEED_SCALE: f64 = 200_000_000.0;

struct Engine {
    sky: Option<Arc<Sky>>,
    field: Option<FormationField>,
    placement: Option<Placement>,
    seed: u64,
    journey: Journey,
    camera: Camera,
    raster: SoftwareRaster,
    backdrop: Option<StudioSky>,
    parked: bool,
    travel_optimization: u8,
    elapsed: f64,
    distant: Vec<ProjectedStar>,
    particles: Vec<ProjectedStar>,
    pixels: Vec<u32>,
    size: [u32; 2],
    presented: [u32; 2],
    down: u32,
    pressed: u32,
    look: [f64; 2],
}

thread_local! {
    static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) };
}

impl Engine {
    fn new(seed: u64, library: Option<DeepField>) -> Self {
        let camera = Camera::default();
        let mut journey = Journey::new(seed);
        journey.toggle(&camera);
        let field = library.map(|library| FormationField::seeded(Arc::new(library), &camera, seed));
        Self {
            sky: field.is_none().then(|| Arc::new(Sky::seeded(seed))),
            field,
            placement: None,
            seed,
            journey,
            camera,
            raster: SoftwareRaster::default(),
            backdrop: None,
            parked: false,
            travel_optimization: 0,
            elapsed: 0.0,
            distant: Vec::new(),
            particles: Vec::new(),
            pixels: Vec::new(),
            size: [0; 2],
            presented: [0; 2],
            down: 0,
            pressed: 0,
            look: [0.0; 2],
        }
    }

    fn resize(&mut self, width: u32, height: u32) -> bool {
        if width == 0 || height == 0 || width > MAX_AXIS || height > MAX_AXIS {
            return false;
        }
        let count = width * height;
        if count > MAX_PIXELS {
            return false;
        }
        let count = count as usize;
        if self
            .pixels
            .try_reserve_exact(count.saturating_sub(self.pixels.len()))
            .is_err()
        {
            return false;
        }
        self.pixels.resize(count, 0);
        self.size = [width, height];
        true
    }

    fn clear_keys(&mut self) {
        self.down = 0;
        self.pressed = 0;
        self.look = [0.0; 2];
    }

    fn park(&mut self, parked: bool) {
        if self.parked != parked {
            self.parked = parked;
            self.backdrop = None;
            if parked {
                self.camera.stop_motion();
            }
            self.clear_keys();
        }
    }

    fn use_field(&mut self, library: DeepField, seed: u64) {
        self.restart(seed, false);
        let mut field = FormationField::seeded(Arc::new(library), &self.camera, seed);
        field.set_travel_optimization(self.travel_optimization);
        self.field = Some(field);
        self.sky = None;
    }

    fn set_travel_optimization(&mut self, level: u8) {
        self.travel_optimization = level;
        if let Some(field) = &mut self.field {
            field.set_travel_optimization(level);
        }
    }

    fn use_built_in(&mut self, seed: u64) {
        let traveling = self.journey.is_active();
        self.restart(seed, traveling);
        self.field = None;
        self.sky = Some(Arc::new(Sky::seeded(seed)));
    }

    fn restart(&mut self, seed: u64, traveling: bool) {
        self.seed = seed;
        self.camera = Camera::default();
        self.journey.reseed(seed);
        if traveling {
            self.journey.toggle(&self.camera);
        }
        self.clear_keys();
        self.elapsed = 0.0;
        self.backdrop = None;
        self.placement = None;
    }

    fn capture_copy(&self, size: [u32; 2]) -> Result<Self, String> {
        let mut capture = Self {
            sky: self.sky.clone(),
            field: self.field.as_ref().map(FormationField::capture_copy),
            placement: self.placement.clone(),
            seed: self.seed,
            journey: self.journey.clone(),
            camera: self.camera.clone(),
            raster: SoftwareRaster::default(),
            backdrop: None,
            parked: self.parked,
            travel_optimization: self.travel_optimization,
            elapsed: self.elapsed,
            distant: Vec::new(),
            particles: Vec::new(),
            pixels: Vec::new(),
            size: [0; 2],
            presented: [0; 2],
            down: 0,
            pressed: 0,
            look: [0.0; 2],
        };
        if !capture.resize(size[0], size[1]) {
            return Err("The requested capture resolution is unsupported.".into());
        }
        if !capture.parked && !capture.journey.is_active() {
            capture.journey.toggle(&capture.camera);
        }
        Ok(capture)
    }

    fn step(&mut self, seconds: f64) {
        let keys = self.down | std::mem::take(&mut self.pressed);
        let down = |action: Action| f64::from(u8::from(keys & action.bit() != 0));
        let travel = [
            down(Action::Right) - down(Action::Left),
            down(Action::Up) - down(Action::Down),
            down(Action::Forward) - down(Action::Backward),
        ];
        let turn = [
            down(Action::PitchUp) - down(Action::PitchDown),
            down(Action::YawRight) - down(Action::YawLeft),
            down(Action::RollClockwise) - down(Action::RollCounterclockwise),
        ];
        let [yaw, pitch] = std::mem::take(&mut self.look);
        if travel != [0.0; 3] || turn != [0.0; 3] || yaw != 0.0 || pitch != 0.0 {
            self.journey.stop();
            self.camera.queue_look(yaw, pitch);
        }
        let field_speed = self.field.as_ref().map(FormationField::speed_scale);
        if self.journey.is_active() {
            let (heading, turn, speed) = self.journey.advance_native(&self.camera, seconds);
            let speed =
                field_speed.map_or(speed, |scale| speed * scale / FIELD_JOURNEY_SPEED_SCALE);
            self.camera.step_along(heading, turn, speed, seconds);
        } else {
            let speed = match (down(Action::Cruise) != 0.0, down(Action::Boost) != 0.0) {
                (true, true) => LONG_RANGE_SPEED,
                (true, false) => INTERGALACTIC_SPEED,
                (false, true) => 8.0,
                (false, false) => 1.0,
            };
            let speed = field_speed.map_or(speed, |scale| speed.min(256.0) * scale);
            self.camera.step(
                travel,
                turn,
                speed * self.journey.manual_speed_ratio(),
                seconds,
            );
        }
    }

    fn draw(&mut self, seconds: f64) -> Result<(), String> {
        let size = self.size;
        if size.contains(&0) || !(0.0..=1.0).contains(&seconds) {
            return Err("The requested frame size or interval is unsupported.".into());
        }
        let can_step = !self.parked && self.field.as_ref().is_none_or(FormationField::ready);
        if seconds > 0.0 && can_step {
            let steps = (seconds * 120.0).ceil() as u32;
            let interval = seconds / f64::from(steps);
            for _ in 0..steps {
                self.step(interval);
            }
            self.elapsed += seconds;
            if let Some(placement) = &mut self.placement {
                placement.seconds += seconds;
            }
        }
        if self.parked
            && let Some(backdrop) = &mut self.backdrop
        {
            self.raster
                .draw_with_studio_sky(size, backdrop, &[], None, [0; 4], &mut self.pixels)
                .map_err(|error| error.to_string())?;
            self.presented = size;
            return Ok(());
        }
        let sample = if self.parked {
            size.map(|edge| edge.div_ceil(2))
        } else {
            size
        };
        self.particles.clear();
        let placed = self
            .placement
            .as_ref()
            .filter(|_| !self.parked)
            .and_then(|placement| placement.project(&self.camera, size, placement.seconds));
        if let Some(field) = &mut self.field {
            let delta = if can_step { seconds } else { 0.0 };
            field.update(&self.camera, sample, delta);
            if let Some(error) = field.error() {
                return Err(error.into());
            }
            self.distant.clear();
            field.append_distant(&self.camera, sample, &mut self.distant);
            let mut previews = field.previews(&self.camera, sample);
            previews.extend(placed);
            let layers = field_layers(previews, &self.distant, &mut self.particles);
            if self.parked {
                self.backdrop = Some(
                    StudioSky::from_field(sample, &self.particles, &layers)
                        .map_err(|error| error.to_string())?,
                );
            } else {
                self.raster
                    .draw_with_field(size, &self.particles, &layers, &mut self.pixels)
                    .map_err(|error| error.to_string())?;
            }
        } else if let Some(sky) = &self.sky {
            sky.project_at(
                &self.camera,
                sample[0],
                sample[1],
                &mut self.particles,
                Motion::for_travel(self.elapsed, &self.camera, self.travel_optimization),
            );
            if self.parked {
                self.backdrop = Some(
                    StudioSky::new(sample, &self.particles).map_err(|error| error.to_string())?,
                );
            } else if let Some((preview, depth)) = placed {
                self.particles
                    .sort_by(|first, second| second.depth.total_cmp(&first.depth));
                let sky_count = self
                    .particles
                    .partition_point(|object| object.depth >= depth);
                preview.append_stars(&mut self.particles);
                self.raster
                    .draw_with_formation(
                        size,
                        &self.particles,
                        sky_count,
                        Some(&preview),
                        &mut self.pixels,
                    )
                    .map_err(|error| error.to_string())?;
            } else {
                self.raster
                    .draw(size[0], size[1], &self.particles, &mut self.pixels)
                    .map_err(|error| error.to_string())?;
            }
        }
        if let Some(backdrop) = &mut self.backdrop {
            self.raster
                .draw_with_studio_sky(size, backdrop, &[], None, [0; 4], &mut self.pixels)
                .map_err(|error| error.to_string())?;
        }
        self.presented = size;
        Ok(())
    }
}

fn with_engine<T: Default>(operation: impl FnOnce(&mut Engine) -> T) -> T {
    ENGINE.with_borrow_mut(|engine| engine.as_mut().map_or_else(T::default, operation))
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_init(seed_low: u32, seed_high: u32) -> u32 {
    let seed = u64::from(seed_low) | (u64::from(seed_high) << 32);
    ENGINE.with_borrow_mut(|engine| *engine = Some(Engine::new(seed, None)));
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_field_ready() -> u32 {
    u32::from(with_engine(|engine| {
        engine.field.as_ref().is_none_or(FormationField::ready)
    }))
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_resize(width: u32, height: u32) -> u32 {
    u32::from(with_engine(|engine| engine.resize(width, height)))
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_draw(seconds: f64) -> u32 {
    u32::from(with_engine(|engine| engine.draw(seconds).is_ok()))
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_pixels() -> usize {
    with_engine(|engine| {
        if engine.pixels.is_empty() {
            0
        } else {
            engine.pixels.as_ptr() as usize
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_key(action: u32, pressed: u32) {
    let Some(action) = Action::ALL
        .get(action as usize)
        .copied()
        .filter(|action| action.is_flight())
    else {
        return;
    };
    with_engine(|engine| {
        let bit = action.bit();
        if pressed == 0 {
            engine.down &= !bit;
        } else if engine.down & bit == 0 {
            engine.down |= bit;
            if !matches!(action, Action::Boost | Action::Cruise) {
                engine.pressed |= bit;
            }
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_look(yaw: f64, pitch: f64) {
    if yaw.is_finite() && pitch.is_finite() {
        with_engine(|engine| {
            for (pending, delta) in engine.look.iter_mut().zip([yaw, pitch]) {
                *pending = (*pending + delta).clamp(-std::f64::consts::TAU, std::f64::consts::TAU);
            }
        });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_command(command: u32) {
    with_engine(|engine| match command {
        0 => engine.journey.toggle(&engine.camera),
        1 => engine.journey.slower(),
        2 => engine.journey.faster(),
        3 => {
            engine.clear_keys();
            engine.camera = Camera::default();
            engine.journey.stop();
            engine.elapsed = 0.0;
            engine.backdrop = None;
            if let Some(field) = &mut engine.field {
                field.reset(&engine.camera);
            }
        }
        4 => engine.clear_keys(),
        _ => {}
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_journey_active() -> u32 {
    u32::from(with_engine(|engine| engine.journey.is_active()))
}

#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn pixshell_speed_step() -> i32 {
    with_engine(|engine| engine.journey.speed_step())
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_coordinate_limit_reached() -> u32 {
    u32::from(with_engine(|engine| {
        engine.camera.coordinate_limit_reached()
    }))
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_travel_optimization(level: u32) {
    with_engine(|engine| engine.set_travel_optimization(level.min(100) as u8));
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_park(parked: u32) {
    with_engine(|engine| engine.park(parked != 0));
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_travel_profile(profile: u32, index: u32) {
    with_engine(|engine| match profile {
        0 => engine.journey.select_style(index as usize),
        1 => engine.journey.select_view_angle(index as usize),
        _ => {}
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_route() -> u32 {
    with_engine(|engine| engine.journey.style() as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_angle() -> u32 {
    with_engine(|engine| engine.journey.view_angle() as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_seed_low() -> u32 {
    with_engine(|engine| engine.seed as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_seed_high() -> u32 {
    with_engine(|engine| (engine.seed >> 32) as u32)
}
