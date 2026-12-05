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

use std::cell::RefCell;

use camera::Camera;
use journey::Journey;
use motion::Motion;
use render::{ProjectedStar, SoftwareRaster};
use shortcuts::Action;
use sky::Sky;

const MAX_AXIS: u32 = 5120;
const MAX_PIXELS: u32 = 3840 * 2160;
const INTERGALACTIC_SPEED: f64 = 100_000.0;
const LONG_RANGE_SPEED: f64 = 10_000_000.0;

struct Engine {
    sky: Sky,
    journey: Journey,
    camera: Camera,
    raster: SoftwareRaster,
    particles: Vec<ProjectedStar>,
    pixels: Vec<u32>,
    size: [u32; 2],
    down: u32,
    pressed: u32,
    look: [f64; 2],
}

thread_local! {
    static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) };
}

impl Engine {
    fn new(seed: u64) -> Self {
        let camera = Camera::default();
        let mut journey = Journey::new(seed);
        journey.toggle(&camera);
        Self {
            sky: Sky::seeded(seed),
            journey,
            camera,
            raster: SoftwareRaster::default(),
            particles: Vec::new(),
            pixels: Vec::new(),
            size: [0; 2],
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
        if self.journey.is_active() {
            let (turn, speed) = self.journey.advance(&self.camera, seconds);
            self.camera.step([0.0, 0.0, 1.0], turn, speed, seconds);
        } else {
            let speed = match (down(Action::Cruise) != 0.0, down(Action::Boost) != 0.0) {
                (true, true) => LONG_RANGE_SPEED,
                (true, false) => INTERGALACTIC_SPEED,
                (false, true) => 8.0,
                (false, false) => 1.0,
            };
            self.camera.step(travel, turn, speed, seconds);
        }
    }
}

fn with_engine<T: Default>(operation: impl FnOnce(&mut Engine) -> T) -> T {
    ENGINE.with_borrow_mut(|engine| engine.as_mut().map_or_else(T::default, operation))
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_init(seed_low: u32, seed_high: u32) -> u32 {
    let seed = u64::from(seed_low) | (u64::from(seed_high) << 32);
    ENGINE.with_borrow_mut(|engine| *engine = Some(Engine::new(seed)));
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_resize(width: u32, height: u32) -> u32 {
    u32::from(with_engine(|engine| engine.resize(width, height)))
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_draw(seconds: f64, elapsed: f64) -> u32 {
    if !(0.0..=1.0).contains(&seconds) || !elapsed.is_finite() || elapsed < 0.0 {
        return 0;
    }
    u32::from(with_engine(|engine| {
        let [width, height] = engine.size;
        if width == 0 {
            return false;
        }
        if seconds > 0.0 {
            let steps = (seconds * 120.0).ceil() as u32;
            let interval = seconds / f64::from(steps);
            for _ in 0..steps {
                engine.step(interval);
            }
        }
        engine.sky.project_at(
            &engine.camera,
            width,
            height,
            &mut engine.particles,
            Motion::new(elapsed),
        );
        if engine
            .raster
            .draw(width, height, &engine.particles, &mut engine.pixels)
            .is_err()
        {
            return false;
        }
        true
    }))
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
pub extern "C" fn pixshell_speed_gear() -> u32 {
    with_engine(|engine| engine.journey.gear())
}
