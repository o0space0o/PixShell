use std::f64::consts::TAU;

use crate::astronomy::Random;
use crate::camera::{Camera, cross, dot};

const CRUISE_SPEED: f64 = 50_000_000.0;
const FIRST_NAMED_STEP: i32 = -5;
const SPEED_SCALES: [f64; 9] = [
    500_000.0,
    2_000_000.0,
    5_000_000.0,
    10_000_000.0,
    25_000_000.0,
    CRUISE_SPEED,
    75_000_000.0,
    100_000_000.0,
    150_000_000.0,
];
const SPEED_NAMES: [&str; 9] = [
    "Precision",
    "Drift",
    "Approach",
    "Survey",
    "Transit",
    "Cruise",
    "Rapid",
    "Fast",
    "Long range",
];
const LAST_NAMED_STEP: i32 = FIRST_NAMED_STEP + SPEED_SCALES.len() as i32 - 1;
// Keep exponent headroom for world scale, integration and speed labels. The
// camera's signed coordinates bound the distance it can actually travel.
const MIN_SPEED_STEP: i32 = f64::MIN_EXP + f64::MANTISSA_DIGITS as i32;
const MAX_SPEED_STEP: i32 = f64::MAX_EXP - 2 * f64::MANTISSA_DIGITS as i32;
const SPEED_RESPONSE: f64 = 0.95;
const ROUTE_RESPONSE: f64 = 0.85;
const STEERING_GAIN: f64 = 0.85;
const DRIFT_INTERVAL: f64 = 43.0;
const DRIFT_AMPLITUDE: [f64; 3] = [0.105, 0.081, 0.035];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum RouteStyle {
    #[default]
    Survey,
    Banked,
    Vertical,
    Diagonal,
    Straight,
}

impl RouteStyle {
    pub(crate) const ALL: [Self; 5] = [
        Self::Survey,
        Self::Banked,
        Self::Vertical,
        Self::Diagonal,
        Self::Straight,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Survey => "Survey curve",
            Self::Banked => "Banked turns",
            Self::Vertical => "Vertical arcs",
            Self::Diagonal => "Diagonal sweeps",
            Self::Straight => "Straight course",
        }
    }

    fn shape(self, [yaw, pitch, bank]: [f64; 3], survey: [f64; 3]) -> [f64; 3] {
        match self {
            Self::Survey => survey,
            Self::Banked => [1.50 * yaw, 0.36 * pitch, 2.45 * bank + 0.28 * yaw],
            Self::Vertical => [0.17 * yaw, 2.40 * pitch, 0.53 * bank],
            Self::Diagonal => [
                0.93 * yaw + 0.47 * pitch,
                0.87 * yaw + 0.96 * pitch,
                1.28 * bank,
            ],
            Self::Straight => [0.0; 3],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CameraAngle {
    #[default]
    Forward,
    Left,
    Right,
    Up,
    Down,
}

impl CameraAngle {
    pub(crate) const ALL: [Self; 5] =
        [Self::Forward, Self::Left, Self::Right, Self::Up, Self::Down];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Forward => "Forward",
            Self::Left => "Left 30°",
            Self::Right => "Right 30°",
            Self::Up => "Up 25°",
            Self::Down => "Down 25°",
        }
    }

    fn offset(self) -> [f64; 2] {
        match self {
            Self::Forward => [0.0; 2],
            Self::Left => [(-30.0_f64).to_radians(), 0.0],
            Self::Right => [30.0_f64.to_radians(), 0.0],
            Self::Up => [0.0, 25.0_f64.to_radians()],
            Self::Down => [0.0, (-25.0_f64).to_radians()],
        }
    }
}

#[derive(Clone)]
pub(crate) struct Journey {
    random: Random,
    speed_step: i32,
    style: RouteStyle,
    view_angle: CameraAngle,
    flight: Option<Flight>,
}

#[derive(Clone)]
struct Flight {
    frame: [[f64; 3]; 3],
    route: Route,
    elapsed: f64,
    speed: f64,
    styles: [f64; RouteStyle::ALL.len()],
    view_offset: [f64; 2],
}

impl Journey {
    pub(crate) fn new(seed: u64) -> Self {
        Self {
            random: Random(seed),
            speed_step: 0,
            style: RouteStyle::default(),
            view_angle: CameraAngle::default(),
            flight: None,
        }
    }

    pub(crate) fn is_active(&self) -> bool {
        self.flight.is_some()
    }

    #[cfg(any(test, target_arch = "wasm32"))]
    pub(crate) fn speed_step(&self) -> i32 {
        self.speed_step
    }

    pub(crate) fn speed_label(&self) -> String {
        let speed = self.target_speed() * 36.0;
        let formatted = if (1.0e9..1.0e12).contains(&speed) {
            format!("{} B ly/s", speed / 1.0e9)
        } else if (1.0e6..1.0e9).contains(&speed) {
            format!("{} M ly/s", speed / 1.0e6)
        } else if (0.01..1.0e6).contains(&speed) {
            format!("{speed:.2} ly/s")
        } else {
            format!("{speed:.3e} ly/s")
        };
        if let Some(name) = self.named_speed() {
            format!("{name} · {formatted}")
        } else {
            formatted
        }
    }

    pub(crate) fn relative_speed_label(&self) -> String {
        let ratio = self.manual_speed_ratio();
        if let Some(name) = self.named_speed() {
            format!("{name} · {:.0}% cruise", 100.0 * ratio)
        } else if (0.001..1.0e4).contains(&ratio) {
            format!("{ratio:.3}× cruise")
        } else {
            format!("{ratio:.3e}× cruise")
        }
    }

    pub(crate) fn manual_speed_ratio(&self) -> f64 {
        self.target_speed() / CRUISE_SPEED
    }

    fn named_speed(&self) -> Option<&'static str> {
        SPEED_NAMES
            .get((self.speed_step - FIRST_NAMED_STEP) as usize)
            .copied()
    }

    fn target_speed(&self) -> f64 {
        let boundary = self.speed_step.clamp(FIRST_NAMED_STEP, LAST_NAMED_STEP);
        SPEED_SCALES[(boundary - FIRST_NAMED_STEP) as usize]
            * 2.0_f64.powi(self.speed_step - boundary)
    }

    pub(crate) fn style(&self) -> RouteStyle {
        self.style
    }

    pub(crate) fn cycle_style(&mut self) {
        self.style = RouteStyle::ALL[(self.style as usize + 1) % RouteStyle::ALL.len()];
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn select_style(&mut self, index: usize) {
        if let Some(&style) = RouteStyle::ALL.get(index) {
            self.style = style;
        }
    }

    pub(crate) fn view_angle(&self) -> CameraAngle {
        self.view_angle
    }

    pub(crate) fn cycle_view_angle(&mut self) {
        self.view_angle = CameraAngle::ALL[(self.view_angle as usize + 1) % CameraAngle::ALL.len()];
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn select_view_angle(&mut self, index: usize) {
        if let Some(&view_angle) = CameraAngle::ALL.get(index) {
            self.view_angle = view_angle;
        }
    }

    pub(crate) fn reseed(&mut self, seed: u64) {
        self.random = Random(seed);
        self.stop();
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
                styles: std::array::from_fn(|index| {
                    f64::from(u8::from(index == self.style as usize))
                }),
                view_offset: [0.0; 2],
            });
        }
    }

    pub(crate) fn stop(&mut self) {
        self.flight = None;
    }

    pub(crate) fn slower(&mut self) {
        self.speed_step = (self.speed_step - 1).max(MIN_SPEED_STEP);
    }

    pub(crate) fn faster(&mut self) {
        self.speed_step = (self.speed_step + 1).min(MAX_SPEED_STEP);
    }

    /// Return the normalized local steering input and travel speed scale.
    #[cfg(any(test, target_arch = "wasm32"))]
    pub(crate) fn advance(&mut self, camera: &Camera, seconds: f64) -> ([f64; 3], f64) {
        let (_, rotation, speed) = self.advance_native(camera, seconds);
        (rotation, speed)
    }

    /// Return the world travel direction, independent local look input, and travel scale.
    pub(crate) fn advance_native(
        &mut self,
        camera: &Camera,
        seconds: f64,
    ) -> ([f64; 3], [f64; 3], f64) {
        let target_speed = self.target_speed();
        let Some(flight) = &mut self.flight else {
            return ([0.0; 3], [0.0; 3], 0.0);
        };
        let seconds = if seconds.is_finite() {
            seconds.max(0.0)
        } else {
            0.0
        };
        flight.elapsed += seconds;
        let ease = -seconds / SPEED_RESPONSE;
        flight.speed = flight.speed * ease.exp() - target_speed * ease.exp_m1();

        let response = -(-seconds / ROUTE_RESPONSE).exp_m1();
        let wave = flight.route.angles(flight.elapsed);
        let survey = flight.route.survey_angles(flight.elapsed, wave);
        let mut angles = [0.0; 3];
        for (index, (style, amount)) in RouteStyle::ALL
            .into_iter()
            .zip(&mut flight.styles)
            .enumerate()
        {
            let target = f64::from(u8::from(index == self.style as usize));
            *amount += (target - *amount) * response;
            for (current, shaped) in angles.iter_mut().zip(style.shape(wave, survey)) {
                *current += *amount * shaped;
            }
        }
        let route = basis(angles).map(|vector| transform(vector, flight.frame));
        for (offset, target) in flight.view_offset.iter_mut().zip(self.view_angle.offset()) {
            *offset += (target - *offset) * response;
        }
        let [yaw, pitch] = flight.view_offset;
        let desired = basis([yaw, pitch, 0.0]).map(|vector| transform(vector, route));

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
        (route[2], input, flight.speed)
    }
}

fn basis([yaw, pitch, bank]: [f64; 3]) -> [[f64; 3]; 3] {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let (sb, cb) = bank.sin_cos();
    let right = [cy, 0.0, -sy];
    let up = [-sy * sp, cp, -cy * sp];
    [
        std::array::from_fn(|index| cb * right[index] - sb * up[index]),
        std::array::from_fn(|index| sb * right[index] + cb * up[index]),
        [sy * cp, sp, cy * cp],
    ]
}

fn transform(vector: [f64; 3], frame: [[f64; 3]; 3]) -> [f64; 3] {
    std::array::from_fn(|index| {
        vector[0] * frame[0][index] + vector[1] * frame[1][index] + vector[2] * frame[2][index]
    })
}

#[derive(Clone)]
struct Route {
    phase: f64,
    period: f64,
    modulation_phase: f64,
    modulation_period: f64,
    amplitude: [f64; 3],
    drift_seed: u64,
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
            drift_seed: random.bits(),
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

    fn drift(&self, elapsed: f64) -> [f64; 3] {
        let progress = elapsed / DRIFT_INTERVAL;
        let segment = progress as u64;
        let position = progress.fract();
        // Absolute-time waypoints keep the same route at every render cadence.
        // Quintic interpolation gives adjacent segments matching first and
        // second derivatives while the continuous flight curve keeps moving.
        let blend = position.powi(3) * (10.0 + position * (-15.0 + 6.0 * position));
        let mut start = drift_random(self.drift_seed, segment);
        let mut end = drift_random(self.drift_seed, segment.wrapping_add(1));
        DRIFT_AMPLITUDE.map(|amplitude| {
            let first = start.unit();
            let last = end.unit();
            amplitude * (2.0 * (first + (last - first) * blend) - 1.0)
        })
    }

    fn angles(&self, elapsed: f64) -> [f64; 3] {
        let blend = (elapsed / 3.0).clamp(0.0, 1.0);
        let eased = blend * blend * (3.0 - 2.0 * blend);
        let wave = self.wave(elapsed);
        std::array::from_fn(|i| (wave[i] - self.start[i]) * eased)
    }

    fn survey_angles(&self, elapsed: f64, curve: [f64; 3]) -> [f64; 3] {
        let start = self.drift(0.0);
        let drift = self.drift(elapsed);
        std::array::from_fn(|axis| curve[axis] + (drift[axis] - start[axis]))
    }
}

fn drift_random(seed: u64, waypoint: u64) -> Random {
    // Reserve three successive draws for each waypoint's yaw, pitch, and roll.
    Random(seed.wrapping_add(waypoint.wrapping_mul(0xdaa6_6d2c_7ddf_743f)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::REGION_SIZE;

    #[test]
    fn speed_eases_and_extends_beyond_the_named_range_in_both_directions() {
        let camera = Camera::default();
        let mut journey = Journey::new(0);
        assert_eq!(journey.manual_speed_ratio(), 1.0);
        journey.toggle(&camera);
        let (_, first) = journey.advance(&camera, 1.0 / 60.0);
        assert!(first > 0.0 && first < 0.02 * CRUISE_SPEED);
        let (_, cruising) = journey.advance(&camera, 10.0);
        assert!((cruising - CRUISE_SPEED).abs() < 0.001 * CRUISE_SPEED);

        for _ in 0..=LAST_NAMED_STEP {
            journey.faster();
        }
        let (_, shifting) = journey.advance(&camera, 1.0 / 60.0);
        assert!(shifting > cruising && shifting < 1.10 * cruising);
        let (_, fast) = journey.advance(&camera, 10.0);
        let target = 2.0 * SPEED_SCALES.last().unwrap();
        assert!((fast - target).abs() < 0.001 * target);
        assert_eq!(journey.manual_speed_ratio(), 6.0);

        for _ in 0..LAST_NAMED_STEP - FIRST_NAMED_STEP + 2 {
            journey.slower();
        }
        assert_eq!(journey.speed_step(), FIRST_NAMED_STEP - 1);
        let (_, slow) = journey.advance(&camera, 20.0);
        let target = 0.5 * SPEED_SCALES[0];
        assert!((slow - target).abs() < 0.001 * target);
        journey.toggle(&camera);
        assert!(!journey.is_active());
        assert_eq!(journey.advance(&camera, 1.0), ([0.0; 3], 0.0));
    }

    #[test]
    fn extended_speed_labels_and_rates_stay_finite_at_numeric_limits() {
        let mut journey = Journey::new(0);
        let camera = Camera::default();
        journey.toggle(&camera);
        for _ in 0..2 * MAX_SPEED_STEP {
            journey.faster();
        }
        assert_eq!(journey.speed_step(), MAX_SPEED_STEP);
        assert!(journey.manual_speed_ratio().is_finite());
        assert!(!journey.speed_label().contains("inf"));
        assert!(journey.advance(&camera, 10.0).1.is_finite());
        for _ in MIN_SPEED_STEP..=MAX_SPEED_STEP {
            journey.slower();
        }
        assert_eq!(journey.speed_step(), MIN_SPEED_STEP);
        assert!(journey.manual_speed_ratio() > 0.0);
        assert!(journey.relative_speed_label().contains("e-"));
        assert_eq!(journey.advance(&camera, 2_000.0).1, journey.target_speed());
    }

    fn fly_frame(journey: &mut Journey, camera: &mut Camera) {
        let seconds = 1.0 / 60.0;
        let (direction, rotation, speed) = journey.advance_native(camera, seconds);
        camera.step_along(direction, rotation, speed / CRUISE_SPEED, seconds);
    }

    fn route_extents(style: RouteStyle) -> ([f64; 3], f64) {
        let mut camera = Camera::default();
        let mut journey = Journey::new(193);
        while journey.style() != style {
            journey.cycle_style();
        }
        journey.toggle(&camera);
        let mut max_extent = [0.0_f64; 3];
        let mut max_bank = 0.0_f64;
        for _ in 0..3_000 {
            fly_frame(&mut journey, &mut camera);
            let view = camera.view();
            let position = view.relative_to_camera([0.0; 3]);
            for (extent, axis) in max_extent.iter_mut().zip(position) {
                *extent = extent.max(axis.abs());
            }
            max_bank = max_bank.max(view.right[1].abs());
        }
        (max_extent, max_bank)
    }

    #[test]
    fn flight_styles_produce_lateral_vertical_and_diagonal_travel() {
        let ([bank_x, bank_y, bank_z], bank) = route_extents(RouteStyle::Banked);
        let ([climb_x, climb_y, climb_z], _) = route_extents(RouteStyle::Vertical);
        let ([diagonal_x, diagonal_y, diagonal_z], _) = route_extents(RouteStyle::Diagonal);
        let ([straight_x, straight_y, straight_z], _) = route_extents(RouteStyle::Straight);

        assert!(
            bank_x > 4.0 * bank_y && bank > 0.1,
            "{bank_x} {bank_y} {bank}"
        );
        assert!(
            climb_y > 4.0 * climb_x && climb_y > 50.0,
            "{climb_x} {climb_y}"
        );
        assert!(
            diagonal_x > 50.0 && diagonal_y > 50.0,
            "{diagonal_x} {diagonal_y}"
        );
        assert!(straight_x < 1e-9 && straight_y < 1e-9);
        assert!(
            [bank_z, climb_z, diagonal_z, straight_z]
                .into_iter()
                .all(|z| z > 1_000.0)
        );
    }

    #[test]
    fn changing_look_keeps_the_same_world_route_without_a_snap() {
        let mut forward_camera = Camera::default();
        let mut side_camera = Camera::default();
        let mut forward = Journey::new(52);
        let mut side = Journey::new(52);
        forward.toggle(&forward_camera);
        side.toggle(&side_camera);

        for frame in 0..600 {
            if frame == 60 {
                assert_eq!(side.view_angle(), CameraAngle::Forward);
                side.cycle_view_angle();
                assert_eq!(side.view_angle(), CameraAngle::Left);
            }
            let previous = side_camera.view().forward;
            fly_frame(&mut forward, &mut forward_camera);
            fly_frame(&mut side, &mut side_camera);
            let side_view = side_camera.view();
            assert!(dot(previous, side_view.forward) > 0.9999);
            let expected = forward_camera.view().relative_to_camera([0.0; 3]);
            let actual = side_view.relative_to_camera([0.0; 3]);
            assert!(
                expected
                    .into_iter()
                    .zip(actual)
                    .all(|(a, b)| (a - b).abs() < 1e-9)
            );
        }

        assert!(dot(forward_camera.view().forward, side_camera.view().forward) < 0.92);
    }

    #[test]
    fn changing_route_in_flight_gradually_changes_the_trajectory() {
        let mut original_camera = Camera::default();
        let mut banked_camera = Camera::default();
        let mut original = Journey::new(192);
        let mut banked = Journey::new(192);
        original.toggle(&original_camera);
        banked.toggle(&banked_camera);

        for frame in 0..720 {
            if frame == 180 {
                banked.cycle_style();
                assert_eq!(banked.style(), RouteStyle::Banked);
            }
            let previous_heading = banked_camera.view().forward;
            fly_frame(&mut original, &mut original_camera);
            fly_frame(&mut banked, &mut banked_camera);
            assert!(dot(previous_heading, banked_camera.view().forward) > 0.9999);
        }

        let original_position = original_camera.view().relative_to_camera([0.0; 3]);
        let banked_position = banked_camera.view().relative_to_camera([0.0; 3]);
        assert!((original_position[0] - banked_position[0]).abs() > 5.0);
    }

    #[test]
    fn reseeding_keeps_controls_and_resets_the_active_flight() {
        let camera = Camera::default();
        let mut journey = Journey::new(93);
        journey.cycle_style();
        journey.cycle_view_angle();
        journey.faster();
        journey.toggle(&camera);
        let first = journey.advance_native(&camera, 4.0);
        let ratio = journey.manual_speed_ratio();
        journey.reseed(93);
        assert!(!journey.is_active());
        assert_eq!(journey.style(), RouteStyle::Banked);
        assert_eq!(journey.view_angle(), CameraAngle::Left);
        assert_eq!(journey.manual_speed_ratio(), ratio);
        journey.toggle(&camera);
        assert_eq!(first, journey.advance_native(&camera, 4.0));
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

    #[test]
    fn long_routes_have_repeatable_independent_waypoints_and_no_seam() {
        let route = Route::new(&mut Random(13));
        let replay = Route::new(&mut Random(13));
        let other = Route::new(&mut Random(14));
        let mut visited = std::collections::HashSet::new();
        for segment in 0..=1_000 {
            let crossing = f64::from(segment) * DRIFT_INTERVAL;
            let sample = route.drift(crossing);
            assert_eq!(sample, replay.drift(crossing));
            assert_ne!(sample, other.drift(crossing));
            assert!(visited.insert(sample.map(f64::to_bits)));
            if segment > 0 {
                let angles = |time| route.survey_angles(time, route.angles(time));
                let before = angles(crossing - 0.001);
                let after = angles(crossing + 0.001);
                let middle = angles(crossing);
                for axis in 0..3 {
                    assert!((after[axis] - before[axis]).abs() < 0.001);
                    assert!((after[axis] - 2.0 * middle[axis] + before[axis]).abs() < 1e-7);
                }
            }
        }
    }
}
