use std::f64::consts::TAU;

use crate::astronomy::Random;
use crate::camera::{Camera, cross, dot};

const SPEED_SCALES: [f64; 3] = [10_000_000.0, 50_000_000.0, 100_000_000.0];
const SPEED_RESPONSE: f64 = 0.95;
const STEERING_GAIN: f64 = 0.85;

pub(crate) struct Journey {
    random: Random,
    gear: usize,
    flight: Option<Flight>,
}

struct Flight {
    frame: [[f64; 3]; 3],
    route: Route,
    elapsed: f64,
    speed: f64,
}

impl Journey {
    pub(crate) fn new(seed: u64) -> Self {
        Self {
            random: Random(seed),
            gear: 1,
            flight: None,
        }
    }

    pub(crate) fn is_active(&self) -> bool {
        self.flight.is_some()
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn gear(&self) -> u32 {
        self.gear as u32
    }

    pub(crate) fn speed_label(&self) -> String {
        [
            "Survey · 360 M ly/s",
            "Cruise · 1.8 B ly/s",
            "Fast · 3.6 B ly/s",
        ][self.gear]
            .into()
    }

    pub(crate) fn toggle(&mut self, camera: &Camera) {
        if self.is_active() {
            self.stop();
        } else {
            let view = camera.view();
            self.flight = Some(Flight {
                frame: [view.right, view.up, view.forward],
                route: Route::new(&mut self.random),
                elapsed: 0.0,
                speed: 0.0,
            });
        }
    }

    pub(crate) fn stop(&mut self) {
        self.flight = None;
    }

    pub(crate) fn slower(&mut self) {
        self.gear = self.gear.saturating_sub(1);
    }

    pub(crate) fn faster(&mut self) {
        self.gear = (self.gear + 1).min(SPEED_SCALES.len() - 1);
    }

    /// Return the normalized local steering input and travel speed scale.
    pub(crate) fn advance(&mut self, camera: &Camera, seconds: f64) -> ([f64; 3], f64) {
        let Some(flight) = &mut self.flight else {
            return ([0.0; 3], 0.0);
        };
        flight.elapsed += seconds;
        let response = -(-seconds / SPEED_RESPONSE).exp_m1();
        flight.speed += (SPEED_SCALES[self.gear] - flight.speed) * response;

        let [yaw, pitch, bank] = flight.route.angles(flight.elapsed);
        let (sy, cy) = yaw.sin_cos();
        let (sp, cp) = pitch.sin_cos();
        let (sb, cb) = bank.sin_cos();
        let right = [cy, 0.0, -sy];
        let up = [-sy * sp, cp, -cy * sp];
        let forward = [sy * cp, sp, cy * cp];
        let desired = [
            std::array::from_fn(|i| cb * right[i] - sb * up[i]),
            std::array::from_fn(|i| sb * right[i] + cb * up[i]),
            forward,
        ]
        .map(|vector| {
            std::array::from_fn(|i| {
                vector[0] * flight.frame[0][i]
                    + vector[1] * flight.frame[1][i]
                    + vector[2] * flight.frame[2][i]
            })
        });

        // The rotation error is the sum of the three basis-vector errors.
        // Resolve it in the current camera frame before applying turn inertia.
        let view = camera.view();
        let right_error = cross(view.right, desired[0]);
        let up_error = cross(view.up, desired[1]);
        let forward_error = cross(view.forward, desired[2]);
        let error =
            std::array::from_fn(|i| 0.5 * (right_error[i] + up_error[i] + forward_error[i]));
        let input = [
            -dot(error, view.right),
            dot(error, view.up),
            -dot(error, view.forward),
        ]
        .map(|axis| axis * STEERING_GAIN);
        (input, flight.speed)
    }
}

struct Route {
    phase: f64,
    period: f64,
    modulation_phase: f64,
    modulation_period: f64,
    amplitude: [f64; 3],
    start: [f64; 3],
}

impl Route {
    fn new(random: &mut Random) -> Self {
        let mut route = Self {
            phase: TAU * random.unit(),
            period: 29.0 + 13.0 * random.unit(),
            modulation_phase: TAU * random.unit(),
            modulation_period: 69.0 + 47.0 * random.unit(),
            amplitude: [
                0.28 + 0.05 * random.unit(),
                0.15 + 0.035 * random.unit(),
                0.07 + 0.025 * random.unit(),
            ],
            start: [0.0; 3],
        };
        route.start = route.wave(0.0);
        route
    }

    fn wave(&self, elapsed: f64) -> [f64; 3] {
        let slow_phase = self.modulation_phase
            + TAU * (elapsed % self.modulation_period) / self.modulation_period;
        let phase =
            self.phase + TAU * (elapsed % self.period) / self.period + 0.20 * slow_phase.sin();
        let (sine, cosine) = phase.sin_cos();
        let aperture = 1.0 + 0.14 * slow_phase.cos();
        let [yaw, pitch, bank] = self.amplitude;
        [
            yaw * aperture * sine,
            pitch * cosine / aperture,
            bank * cosine,
        ]
    }

    fn angles(&self, elapsed: f64) -> [f64; 3] {
        let blend = (elapsed / 3.0).clamp(0.0, 1.0);
        let eased = blend * blend * (3.0 - 2.0 * blend);
        let wave = self.wave(elapsed);
        std::array::from_fn(|i| (wave[i] - self.start[i]) * eased)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::REGION_SIZE;

    #[test]
    fn speed_gears_ease_between_targets_and_stay_within_limits() {
        let camera = Camera::default();
        let mut journey = Journey::new(0);
        journey.toggle(&camera);
        let (_, first) = journey.advance(&camera, 1.0 / 60.0);
        assert!(first > 0.0 && first < 0.02 * SPEED_SCALES[1]);
        let (_, cruising) = journey.advance(&camera, 10.0);
        assert!((cruising - SPEED_SCALES[1]).abs() < 0.001 * SPEED_SCALES[1]);

        journey.faster();
        journey.faster();
        let (_, shifting) = journey.advance(&camera, 1.0 / 60.0);
        assert!(shifting > cruising && shifting < 1.02 * cruising);
        let (_, fast) = journey.advance(&camera, 10.0);
        assert!((fast - SPEED_SCALES[2]).abs() < 0.001 * SPEED_SCALES[2]);

        for _ in 0..3 {
            journey.slower();
        }
        let (_, slow) = journey.advance(&camera, 10.0);
        assert!((slow - SPEED_SCALES[0]).abs() < 0.001 * SPEED_SCALES[0]);
        journey.toggle(&camera);
        assert!(!journey.is_active());
        assert_eq!(journey.advance(&camera, 1.0), ([0.0; 3], 0.0));
    }

    #[test]
    fn curved_routes_cross_the_starting_catalog_and_keep_travelling() {
        for seed in [0, 193, u64::MAX] {
            let mut camera = Camera::default();
            let mut journey = Journey::new(seed);
            journey.toggle(&camera);
            let mut previous = camera.view().forward;
            let mut crossed = None;
            for frame in 1..=12_000 {
                let seconds = 0.025;
                let (steering, speed) = journey.advance(&camera, seconds);
                camera.step([0.0, 0.0, 1.0], steering, speed, seconds);
                if frame % 4 != 0 {
                    continue;
                }
                let heading = camera.view().forward;
                let change = cross(previous, heading);
                let angular_change = dot(change, change).sqrt();
                assert!(angular_change < 0.014);
                if frame > 240 {
                    assert!(angular_change > 0.0004);
                }
                assert!(heading[2] > 0.62);
                previous = heading;
                let distance = -camera.view().relative_to_camera([0.0; 3])[2];
                if distance > 32.0 * REGION_SIZE {
                    crossed.get_or_insert(f64::from(frame) * seconds);
                }
            }
            assert!((38.0..55.0).contains(&crossed.unwrap()));
            let distance = -camera.view().relative_to_camera([0.0; 3])[2];
            assert!(distance > 4.0e11);
        }
    }
}
