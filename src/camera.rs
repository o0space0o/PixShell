pub(crate) const SECTOR_SIZE: f64 = 1024.0;
const REGION_SECTORS: i64 = 1 << 21;
pub(crate) const REGION_SIZE: f64 = SECTOR_SIZE * REGION_SECTORS as f64;
const HALF_SECTOR: f64 = SECTOR_SIZE / 2.0;
const MAX_SECTOR_OFFSET: f64 = HALF_SECTOR.next_down();
const TRAVEL_SPEED: f64 = 36.0;
const MAX_TRAVEL_SCALE: f64 = f64::MAX / (64.0 * TRAVEL_SPEED);
const TURN_SPEED: f64 = 1.65;
const TRAVEL_RESPONSE: f64 = 0.22;
const TURN_RESPONSE: f64 = 0.085;
const POINTER_RESPONSE: f64 = 0.045;
const MAX_TURN_STEP: f64 = 1.0 / 120.0;
const REST_SPEED: f64 = 0.0001;
const REST_ANGLE: f64 = 1e-8;

#[derive(Clone, Copy, Debug, Default)]
struct Position {
    sector: [i64; 3],
    offset: [f64; 3],
    rounding: [f64; 3],
}

impl Position {
    fn translate(&mut self, movement: [f64; 3]) {
        for (axis, distance) in movement.into_iter().enumerate() {
            if distance == 0.0 || distance.is_nan() {
                continue;
            }
            // Separate whole sectors before adding a wide jump so that the
            // camera's fractional offset survives. Track rounding error when
            // adding the remainder so small motion can accumulate at low speeds.
            let span = u64::MAX as f64;
            let whole = (distance / SECTOR_SIZE).trunc().clamp(-span, span) as i128;
            let remainder = if distance.is_finite() {
                distance % SECTOR_SIZE
            } else {
                0.0
            };
            let local = self.offset[axis];
            let delta = remainder - self.rounding[axis];
            let offset = local + delta;
            let carry = if offset >= HALF_SECTOR {
                1
            } else if offset < -HALF_SECTOR {
                -1
            } else {
                0
            };
            let sector = i128::from(self.sector[axis]) + whole + i128::from(carry);
            let bounded = sector.clamp(i128::from(i64::MIN), i128::from(i64::MAX));
            self.sector[axis] = bounded as i64;
            (self.offset[axis], self.rounding[axis]) = if sector > bounded {
                (MAX_SECTOR_OFFSET, 0.0)
            } else if sector < bounded {
                (-HALF_SECTOR, 0.0)
            } else {
                (
                    offset - f64::from(carry) * SECTOR_SIZE,
                    (offset - local) - delta,
                )
            };
        }
    }

    fn at_limit(&self, axis: usize, direction: f64) -> bool {
        (direction > 0.0 && self.sector[axis] == i64::MAX && self.offset[axis] == MAX_SECTOR_OFFSET)
            || (direction < 0.0
                && self.sector[axis] == i64::MIN
                && self.offset[axis] == -HALF_SECTOR)
    }

    fn origin(self) -> [f64; 3] {
        self.sector.map(|sector| sector as f64 * SECTOR_SIZE)
    }
}

/// Unit quaternion in world coordinates, with the vector part first.
#[derive(Clone, Copy, Debug)]
struct Orientation {
    vector: [f64; 3],
    scalar: f64,
}

impl Orientation {
    const IDENTITY: Self = Self {
        vector: [0.0; 3],
        scalar: 1.0,
    };

    fn rotation(vector: [f64; 3]) -> Self {
        let angle = dot(vector, vector).sqrt();
        if angle == 0.0 {
            return Self::IDENTITY;
        }
        let (sine, cosine) = (angle / 2.0).sin_cos();
        Self {
            vector: vector.map(|component| component * (sine / angle)),
            scalar: cosine,
        }
    }

    fn compose(self, local: Self) -> Self {
        let perpendicular = cross(self.vector, local.vector);
        let vector = std::array::from_fn(|axis| {
            self.scalar * local.vector[axis]
                + self.vector[axis] * local.scalar
                + perpendicular[axis]
        });
        let scalar = self.scalar * local.scalar - dot(self.vector, local.vector);
        let scale = (dot(vector, vector) + scalar * scalar).sqrt().recip();
        Self {
            vector: vector.map(|component| component * scale),
            scalar: scalar * scale,
        }
    }

    fn rotate(self, local: [f64; 3]) -> [f64; 3] {
        let tangent = cross(self.vector, local).map(|component| 2.0 * component);
        let normal = cross(self.vector, tangent);
        std::array::from_fn(|axis| local[axis] + self.scalar * tangent[axis] + normal[axis])
    }

    fn unrotate(self, world: [f64; 3]) -> [f64; 3] {
        Self {
            vector: self.vector.map(|component| -component),
            scalar: self.scalar,
        }
        .rotate(world)
    }
}

/// Six-degree-of-freedom flight camera. Positions and speeds use light-years.
#[derive(Clone, Debug)]
pub struct Camera {
    position: Position,
    orientation: Orientation,
    velocity: [f64; 3],
    turning: TurnSpring,
    pointer: TurnSpring,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: Position::default(),
            orientation: Orientation::IDENTITY,
            velocity: [0.0; 3],
            turning: TurnSpring::default(),
            pointer: TurnSpring::default(),
        }
    }
}

impl Camera {
    /// Local translation is right, up and forward. Positive rotation pitches up,
    /// yaws right and rolls clockwise when looking forward.
    pub fn step(
        &mut self,
        local_translation: [f64; 3],
        local_rotation: [f64; 3],
        speed_scale: f64,
        seconds: f64,
    ) {
        self.step_motion(
            local_translation,
            local_rotation,
            speed_scale,
            seconds,
            false,
        );
    }

    /// Move along the world route while the camera looks in its own direction.
    pub(crate) fn step_along(
        &mut self,
        world_direction: [f64; 3],
        local_rotation: [f64; 3],
        speed_scale: f64,
        seconds: f64,
    ) {
        self.step_motion(world_direction, local_rotation, speed_scale, seconds, true);
    }

    fn step_motion(
        &mut self,
        translation: [f64; 3],
        local_rotation: [f64; 3],
        speed_scale: f64,
        seconds: f64,
        world_translation: bool,
    ) {
        if seconds <= 0.0 || !seconds.is_finite() || speed_scale.is_nan() {
            return;
        }
        let travel_target = input_velocity(
            translation,
            TRAVEL_SPEED * speed_scale.clamp(0.0, MAX_TRAVEL_SCALE),
        );
        let turn_target = input_velocity(local_rotation, TURN_SPEED);
        let mut velocity = if world_translation {
            self.orientation.rotate(self.velocity)
        } else {
            self.velocity
        };
        if turn_target == [0.0; 3] && self.turning.at_rest() && self.pointer.at_rest() {
            let travel = advance(&mut velocity, travel_target, TRAVEL_RESPONSE, seconds);
            if travel != [0.0; 3] {
                self.position.translate(if world_translation {
                    travel
                } else {
                    self.orientation.rotate(travel)
                });
            }
        } else {
            // Integrate travel and turning across the frame. Manual input
            // follows the camera midpoint; journey translation is world-aligned.
            let steps = (seconds / MAX_TURN_STEP).ceil().min(1024.0) as u32;
            let interval = seconds / f64::from(steps);
            for _ in 0..steps {
                let travel = advance(&mut velocity, travel_target, TRAVEL_RESPONSE, interval);
                let turn = self.turning.advance(turn_target, TURN_RESPONSE, interval);
                let pending = self.pointer.value;
                self.pointer.advance([0.0; 3], POINTER_RESPONSE, interval);
                let [pitch, yaw, roll] = std::array::from_fn(|axis| {
                    turn[axis] + pending[axis] - self.pointer.value[axis]
                });
                let rotation = [-pitch, yaw, -roll];
                let half_turn = Orientation::rotation(rotation.map(|component| 0.5 * component));
                let midpoint = self.orientation.compose(half_turn);
                if travel != [0.0; 3] {
                    self.position.translate(if world_translation {
                        travel
                    } else {
                        midpoint.rotate(travel)
                    });
                }
                self.orientation = midpoint.compose(half_turn);
            }
        }
        let at_world_limit = self.coordinate_limit_reached();
        if at_world_limit && !world_translation {
            velocity = self.orientation.rotate(velocity);
        }
        if at_world_limit {
            for (axis, speed) in velocity.iter_mut().enumerate() {
                if self.position.at_limit(axis, *speed) {
                    *speed = 0.0;
                }
            }
        }
        self.velocity = if world_translation || at_world_limit {
            self.orientation.unrotate(velocity)
        } else {
            velocity
        };
    }

    /// Smoothly applies the full relative pointer rotation over subsequent frames.
    pub fn queue_look(&mut self, yaw: f64, pitch: f64) {
        self.pointer.value[0] += pitch;
        self.pointer.value[1] += yaw;
    }

    /// Applies an exact relative rotation when setting up a camera pose.
    #[cfg(test)]
    pub fn look(&mut self, yaw: f64, pitch: f64) {
        self.orientation = self
            .orientation
            .compose(Orientation::rotation([0.0, yaw, 0.0]))
            .compose(Orientation::rotation([-pitch, 0.0, 0.0]));
    }

    pub fn is_moving(&self) -> bool {
        self.velocity != [0.0; 3] || !self.turning.at_rest() || !self.pointer.at_rest()
    }

    pub(crate) fn travel_speed(&self) -> f64 {
        let [x, y, z] = self.velocity;
        x.hypot(y).hypot(z)
    }

    pub(crate) fn coordinate_limit_reached(&self) -> bool {
        (0..3).any(|axis| self.position.at_limit(axis, 1.0) || self.position.at_limit(axis, -1.0))
    }

    pub(crate) fn stop_motion(&mut self) {
        self.velocity = [0.0; 3];
        self.turning = TurnSpring::default();
        self.pointer = TurnSpring::default();
    }

    pub(crate) fn sector_position(&self) -> ([i64; 3], [f64; 3]) {
        (self.position.sector, self.position.offset)
    }

    /// Return the integer region and position relative to its lower corner.
    /// Compute from sectors so global positions never round away local motion.
    pub(crate) fn region(&self) -> ([i64; 3], [f64; 3]) {
        let mut region = [0; 3];
        let mut local = [0.0; 3];
        for axis in 0..3 {
            let sector = self.position.sector[axis];
            let offset = self.position.offset[axis];
            region[axis] = sector.div_euclid(REGION_SECTORS);
            local[axis] = sector.rem_euclid(REGION_SECTORS) as f64 * SECTOR_SIZE + offset;
            if local[axis] < 0.0 {
                region[axis] -= 1;
                local[axis] += REGION_SIZE;
            }
        }
        (region, local)
    }

    pub(crate) fn view(&self) -> View {
        View {
            origin: self.position.origin(),
            offset: self.position.offset,
            right: self.orientation.rotate([1.0, 0.0, 0.0]),
            up: self.orientation.rotate([0.0, 1.0, 0.0]),
            forward: self.orientation.rotate([0.0, 0.0, 1.0]),
        }
    }
}

pub(crate) struct View {
    origin: [f64; 3],
    offset: [f64; 3],
    pub(crate) right: [f64; 3],
    pub(crate) up: [f64; 3],
    pub(crate) forward: [f64; 3],
}

impl View {
    pub(crate) fn relative_to_camera(&self, position: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|axis| (position[axis] - self.origin[axis]) - self.offset[axis])
    }
}

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn input_velocity(input: [f64; 3], speed: f64) -> [f64; 3] {
    let scale = speed / dot(input, input).sqrt().max(1.0);
    input.map(|component| component * scale)
}

fn advance(velocity: &mut [f64; 3], target: [f64; 3], response: f64, seconds: f64) -> [f64; 3] {
    let settled = -(-seconds / response).exp_m1();
    let integrated_response = response * settled;
    std::array::from_fn(|axis| {
        let initial = velocity[axis];
        let difference = target[axis] - initial;
        velocity[axis] += difference * settled;
        if target[axis] == 0.0 && velocity[axis].abs() < REST_SPEED {
            velocity[axis] = 0.0;
        }
        target[axis] * seconds - difference * integrated_response
    })
}

/// Exact critically damped response to a constant target over one time step.
/// The returned integral turns a filtered angular velocity into a rotation.
#[derive(Clone, Debug, Default)]
struct TurnSpring {
    value: [f64; 3],
    rate: [f64; 3],
}

impl TurnSpring {
    fn at_rest(&self) -> bool {
        self.value == [0.0; 3] && self.rate == [0.0; 3]
    }

    fn advance(&mut self, target: [f64; 3], response: f64, seconds: f64) -> [f64; 3] {
        if target == [0.0; 3] && self.at_rest() {
            return [0.0; 3];
        }

        let time = seconds / response;
        let settled = -(-time).exp_m1();
        let decay = 1.0 - settled;
        let integrated_decay = response * settled;
        let integrated_tail = response * response * (settled - time * decay);
        std::array::from_fn(|axis| {
            let error = self.value[axis] - target[axis];
            let rate = self.rate[axis];
            let tail = rate + error / response;
            self.value[axis] = target[axis] + (error + seconds * tail) * decay;
            self.rate[axis] = (rate - time * tail) * decay;
            if target[axis] == 0.0
                && self.value[axis].abs() < REST_ANGLE
                && (self.rate[axis] * response).abs() < REST_ANGLE
            {
                self.value[axis] = 0.0;
                self.rate[axis] = 0.0;
            }
            target[axis] * seconds + error * integrated_decay + tail * integrated_tail
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, PI};

    #[test]
    fn region_coordinates_handle_signed_edges_at_large_distances() {
        let large_region = 1_i64 << 30;
        let mut camera = Camera {
            position: Position {
                sector: [large_region * REGION_SECTORS, -REGION_SECTORS, 0],
                offset: [-0.25, 0.5, -0.75],
                ..Position::default()
            },
            ..Camera::default()
        };
        assert_eq!(
            camera.region(),
            (
                [large_region - 1, -1, -1],
                [REGION_SIZE - 0.25, 0.5, REGION_SIZE - 0.75]
            )
        );
        camera.position.translate([0.75, -1.0, 1.0]);
        assert_eq!(
            camera.region(),
            ([large_region, -2, 0], [0.5, REGION_SIZE - 0.5, 0.25])
        );
    }

    fn close(actual: [f64; 3], expected: [f64; 3]) {
        for (a, b) in actual.into_iter().zip(expected) {
            assert!((a - b).abs() < 1e-10, "{actual:?} != {expected:?}");
        }
    }

    #[test]
    fn camera_points_through_vertical_poles_and_around_the_sphere() {
        let mut camera = Camera::default();
        camera.look(0.0, FRAC_PI_2);
        close(camera.view().forward, [0.0, 1.0, 0.0]);
        camera.look(0.0, FRAC_PI_2);
        close(camera.view().forward, [0.0, 0.0, -1.0]);
        camera.look(0.0, PI);
        close(camera.view().forward, [0.0, 0.0, 1.0]);
        camera.look(FRAC_PI_2, 0.0);
        close(camera.view().forward, [1.0, 0.0, 0.0]);
    }

    #[test]
    fn roll_preserves_the_flight_direction_and_rotates_the_view() {
        let mut camera = Camera::default();
        camera.step([0.0; 3], [0.0, 0.0, 1.0], 1.0, 1.0);
        let view = camera.view();
        close(view.forward, [0.0, 0.0, 1.0]);
        assert!(view.up[0] > 0.9);
        assert!(view.right[1] < -0.9);
    }

    #[test]
    fn smoothed_travel_is_independent_of_frame_partition_for_a_fixed_heading() {
        let mut single = Camera::default();
        let mut segmented = Camera::default();
        let translation = [1.0, 1.0, 1.0];
        single.step(translation, [0.0; 3], 1.0, 1.0);
        for _ in 0..100 {
            segmented.step(translation, [0.0; 3], 1.0, 0.01);
        }
        close(
            segmented.view().relative_to_camera([0.0; 3]),
            single.view().relative_to_camera([0.0; 3]),
        );
        assert!(
            single
                .position
                .offset
                .iter()
                .all(|distance| *distance > 10.0)
        );
    }

    #[test]
    fn sector_crossing_preserves_small_motion_far_from_the_origin() {
        let mut position = Position {
            sector: [8_000_000_000, -8_000_000_000, 0],
            offset: [511.999_999, -511.999_999, 0.0],
            ..Position::default()
        };
        position.translate([0.000_002, -0.000_002, 0.000_002]);
        assert_eq!(position.sector, [8_000_000_001, -8_000_000_001, 0]);
        close(position.offset, [-511.999_999, 511.999_999, 0.000_002]);
        let camera = Camera {
            position,
            ..Camera::default()
        };
        close(
            camera.view().relative_to_camera(position.origin()),
            [511.999_999, -511.999_999, -0.000_002],
        );
    }

    #[test]
    fn very_wide_jumps_and_tiny_steps_preserve_local_position() {
        let mut position = Position {
            offset: [4.0, -0.75, 0.0],
            ..Position::default()
        };
        let sectors = 1_i64 << 55;
        let distance = sectors as f64 * SECTOR_SIZE;
        position.translate([distance, -distance, 0.0]);
        assert_eq!(position.sector, [sectors, -sectors, 0]);
        assert_eq!(position.offset, [4.0, -0.75, 0.0]);
        for _ in 0..1_000 {
            position.translate([1e-16, 0.0, 0.0]);
        }
        assert!((position.offset[0] - 4.0 - 1e-13).abs() < 1e-15);
    }

    #[test]
    fn camera_stops_at_signed_coordinate_limits_and_can_travel_back() {
        for sign in [1.0, -1.0] {
            let mut camera = Camera::default();
            camera.step([0.0, 0.0, sign], [0.0; 3], f64::MAX, 1.0);
            let boundary = if sign > 0.0 { i64::MAX } else { i64::MIN };
            assert_eq!(camera.sector_position().0, [0, 0, boundary]);
            assert!(camera.coordinate_limit_reached());
            assert_eq!(camera.travel_speed(), 0.0);
            camera.step([0.0, 0.0, -sign], [0.0; 3], 1.0, 1.0);
            assert!(!camera.coordinate_limit_reached());
            assert!(camera.travel_speed() > 0.0);
        }
    }

    #[test]
    fn camera_remains_active_during_inertia_and_settles_at_rest() {
        let mut camera = Camera::default();
        assert!(!camera.is_moving());
        camera.step([1.0, 0.0, 0.0], [1.0, 0.0, 0.0], 1.0, 1.0);
        camera.step([0.0; 3], [0.0; 3], 1.0, 0.1);
        assert!(camera.is_moving());
        camera.step([0.0; 3], [0.0; 3], 1.0, 3.0);
        assert!(!camera.is_moving());
    }

    #[test]
    fn relative_pointer_turn_eases_in_and_recovers_all_input() {
        let mut camera = Camera::default();
        camera.queue_look(FRAC_PI_2, 0.0);
        assert!(camera.is_moving());
        close(camera.view().forward, [0.0, 0.0, 1.0]);

        let dt = 1.0 / 60.0;
        camera.step([0.0; 3], [0.0; 3], 1.0, dt);
        let initial_turn = camera.view().forward[0].asin();
        assert!((0.05..0.11).contains(&initial_turn));
        camera.step([0.0; 3], [0.0; 3], 1.0, dt);
        let next_turn = camera.view().forward[0].asin() - initial_turn;
        assert!(next_turn > initial_turn);

        for _ in 0..100 {
            camera.step([0.0; 3], [0.0; 3], 1.0, dt);
        }
        close(camera.view().forward, [1.0, 0.0, 0.0]);
        assert!(!camera.is_moving());
    }

    #[test]
    fn smooth_turning_moves_along_a_curve_at_high_speed() {
        let mut split = Camera::default();
        let mut contiguous = Camera::default();
        let travel = [0.0, 0.0, 1.0];
        let turn = [0.0, 0.65, 0.0];
        let scale = 200_000_000.0;
        contiguous.step(travel, turn, scale, 1.0);

        for _ in 0..24 {
            split.step(travel, turn, scale, 1.0 / 60.0);
        }
        let first = split.view().relative_to_camera([0.0; 3]).map(|axis| -axis);
        for _ in 24..60 {
            split.step(travel, turn, scale, 1.0 / 60.0);
        }
        let last = split.view().relative_to_camera([0.0; 3]).map(|axis| -axis);
        let from_single = contiguous
            .view()
            .relative_to_camera([0.0; 3])
            .map(|axis| -axis);
        let curved = cross(first, last);
        assert!(curved[1].abs() > 0.14 * dot(first, first).sqrt() * dot(last, last).sqrt());
        assert!(
            last.into_iter()
                .zip(from_single)
                .all(|(split, one)| (split - one).abs() < 0.00001)
        );
        close(split.view().forward, contiguous.view().forward);
    }
}
