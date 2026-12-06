use windows::core::Result;

use super::{ACCENT, ControlDesign, Paint, SECONDARY, TEXT, UiAction, UiLayout, UiRect, UiStatus};

const BACK_WIDTH: f32 = 70.0;
const GAP: f32 = 7.0;
const BUTTON_HEIGHT: f32 = 34.0;
const OPTIMIZATION_STEPS: [u8; 11] = [0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100];
const OPTIMIZATION_TOP: f32 = 165.0;
const OPTIMIZATION_HEIGHT: f32 = 26.0;
const COORDINATE_LIMIT: &str = "Coordinate limit reached. Steer away from the boundary.";

pub(super) fn height(status: &UiStatus) -> f32 {
    if status.field_seed.is_some() {
        363.0
    } else {
        309.0
    }
}

pub(super) fn description(status: &UiStatus) -> String {
    let mut description = format!(
        "Navigation. Travel speed {}. Route style {}. Camera angle {}. Travel optimization {}%.",
        status.speed_label,
        status.route_label,
        status.camera_angle_label,
        status.travel_optimization
    );
    if let Some(seed) = &status.field_seed {
        description.push_str(&format!(" World seed {seed}."));
    }
    if status.travel_coordinate_limit {
        description.push(' ');
        description.push_str(COORDINATE_LIMIT);
    }
    if let Some(notice) = status.travel_settings_notice {
        description.push(' ');
        description.push_str(notice);
    }
    description
}

pub(super) fn flight_detail(status: &UiStatus) -> &str {
    if status.travel_coordinate_limit {
        COORDINATE_LIMIT
    } else {
        status.field_label.as_deref().unwrap_or_default()
    }
}

pub(super) fn layout(layout: &mut UiLayout, left: f32, top: f32, width: f32, status: &UiStatus) {
    let mut control = |action, label, x, y, w, height, design| {
        layout.change(action, label, UiRect::new(x, top + y, w, height), design);
    };
    control(
        UiAction::BackToFlight,
        "‹ Travel".to_owned(),
        left + width - BACK_WIDTH,
        11.0,
        BACK_WIDTH,
        BUTTON_HEIGHT,
        ControlDesign::Button,
    );
    let half = (width - GAP) * 0.5;
    for (action, label, x) in [
        (UiAction::Slower, "Slower", left),
        (UiAction::Faster, "Faster", left + half + GAP),
    ] {
        control(
            action,
            label.to_owned(),
            x,
            109.0,
            half,
            BUTTON_HEIGHT,
            ControlDesign::Button,
        );
    }
    let step_width = width / OPTIMIZATION_STEPS.len() as f32;
    for (index, level) in OPTIMIZATION_STEPS.into_iter().enumerate() {
        let label = if level == status.travel_optimization {
            format!("Travel optimization {level}%, current setting")
        } else {
            format!("Set travel optimization to {level}%")
        };
        control(
            UiAction::SetTravelOptimization(level),
            label,
            left + step_width * index as f32,
            OPTIMIZATION_TOP,
            step_width,
            OPTIMIZATION_HEIGHT,
            ControlDesign::OptimizationStep,
        );
    }
    for (action, y) in [
        (UiAction::CycleRoute, 196.0),
        (UiAction::CycleCameraAngle, 239.0),
    ] {
        let (heading, value) = choice(status, action);
        control(
            action,
            format!("Change {heading}. {value}."),
            left,
            y,
            width,
            BUTTON_HEIGHT,
            ControlDesign::Button,
        );
    }
}

pub(super) fn draw(
    paint: &mut Paint<'_>,
    left: f32,
    top: f32,
    width: f32,
    status: &UiStatus,
) -> Result<()> {
    let title_size = paint.label_height("Navigation", 27.0, width - BACK_WIDTH - GAP, true)?;
    paint.text(
        [left, top + 22.0],
        "Navigation",
        title_size,
        TEXT,
        true,
        false,
    )?;
    paint.text(
        [left, top + 62.0],
        "Travel speed",
        14.0,
        SECONDARY,
        false,
        false,
    )?;
    let speed_size = paint.label_height(&status.speed_label, 17.0, width, true)?;
    paint.text(
        [left, top + 81.0],
        &status.speed_label,
        speed_size,
        ACCENT,
        true,
        false,
    )?;
    let optimization = status
        .travel_optimization_preview
        .unwrap_or(status.travel_optimization);
    let optimization_title = "Travel optimization";
    let size = paint.label_height(optimization_title, 14.0, width - 63.0, false)?;
    paint.text(
        [left, top + 146.0],
        optimization_title,
        size,
        SECONDARY,
        false,
        false,
    )?;
    paint.text(
        [left + width - 29.0, top + 145.0],
        &format!("{optimization}%"),
        15.0,
        ACCENT,
        true,
        true,
    )?;
    let inset = width / (2.0 * OPTIMIZATION_STEPS.len() as f32);
    let y = top + OPTIMIZATION_TOP + OPTIMIZATION_HEIGHT * 0.5;
    let start = left + inset;
    let end = left + width - inset;
    let cursor = start + (end - start) * (f32::from(optimization) / 100.0);
    paint.line([start, y], [end, y], super::BORDER, 0.72);
    if cursor > start {
        paint.line([start, y], [cursor, y], ACCENT, 0.82);
    }
    paint.point([cursor, y], 2.5, ACCENT);
    let hint = status
        .travel_settings_notice
        .unwrap_or(if status.travel_coordinate_limit {
            COORDINATE_LIMIT
        } else {
            "Drag the slider to tune travel. Formations stay visible."
        });
    let hint_size = paint.label_height(hint, 13.0, width, false)?;
    paint.text(
        [left, top + 282.0],
        hint,
        hint_size,
        SECONDARY,
        false,
        false,
    )?;
    if let Some(seed) = &status.field_seed {
        paint.text(
            [left, top + 312.0],
            "World seed",
            14.0,
            SECONDARY,
            false,
            false,
        )?;
        let seed_size = paint.label_height(seed, 16.0, width, false)?;
        paint.text([left, top + 331.0], seed, seed_size, TEXT, false, false)?;
    }
    Ok(())
}

pub(super) fn draw_choice(
    paint: &mut Paint<'_>,
    rect: UiRect,
    status: &UiStatus,
    action: UiAction,
    ink: [f32; 3],
) -> Result<()> {
    let (heading, value) = choice(status, action);
    let split = rect.left + rect.width() * 0.44;
    let heading_size = paint.label_height(heading, 14.0, split - rect.left - 10.0, false)?;
    paint.text(
        [rect.left + 5.0, rect.top + 8.0],
        heading,
        heading_size,
        SECONDARY,
        false,
        false,
    )?;
    let value_size = paint.label_height(value, 16.0, rect.right - split - 22.0, true)?;
    paint.text([split, rect.top + 8.0], value, value_size, ink, true, false)?;
    let chevron = [rect.right - 10.0, rect.top + 15.0];
    paint.line([chevron[0] - 4.0, chevron[1] - 4.0], chevron, ink, 0.85);
    paint.line(chevron, [chevron[0] - 4.0, chevron[1] + 4.0], ink, 0.85);
    Ok(())
}

fn choice(status: &UiStatus, action: UiAction) -> (&str, &str) {
    match action {
        UiAction::CycleRoute => ("Route style", &status.route_label),
        UiAction::CycleCameraAngle => ("Camera angle", &status.camera_angle_label),
        _ => unreachable!("Navigation choice must cycle its current setting"),
    }
}

pub(super) fn draw_optimization_step(
    paint: &mut Paint<'_>,
    rect: UiRect,
    status: &UiStatus,
    level: u8,
    hot: bool,
) {
    let optimization = status
        .travel_optimization_preview
        .unwrap_or(status.travel_optimization);
    if level != optimization {
        paint.point(
            rect.center(),
            if hot { 1.65 } else { 1.02 },
            if hot {
                TEXT
            } else if level < optimization {
                ACCENT
            } else {
                SECONDARY
            },
        );
    } else if hot {
        let [x, y] = rect.center();
        paint.point([x, y - 6.0], 1.06, TEXT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interface::{Interface, InterfaceScale, UiCommand};

    fn status() -> UiStatus {
        UiStatus {
            speed_label: "Survey · 0.6×".into(),
            route_label: "Diagonal sweep".into(),
            camera_angle_label: "Look above".into(),
            field_seed: Some("049efd598761dee3".into()),
            ..UiStatus::default()
        }
    }

    #[test]
    fn options_fit_and_stay_accessible_in_compact_flight() {
        let mut interface = Interface::new();
        interface.set_motion_enabled(false);
        let mut status = status();
        for (width, height, dpi) in [(640, 480, 96), (480, 900, 192), (960, 720, 144)] {
            for scale in [InterfaceScale::Small, InterfaceScale::Largest] {
                status.interface_scale = scale;
                let expected_pages: [(UiAction, &[UiAction]); 2] = [
                    (
                        UiAction::Flight,
                        &[
                            UiAction::Slower,
                            UiAction::Faster,
                            UiAction::ToggleJourney,
                            UiAction::Reset,
                            UiAction::OpenNavigation,
                        ],
                    ),
                    (
                        UiAction::OpenNavigation,
                        &[
                            UiAction::BackToFlight,
                            UiAction::Slower,
                            UiAction::Faster,
                            UiAction::CycleRoute,
                            UiAction::CycleCameraAngle,
                            UiAction::SetTravelOptimization(0),
                            UiAction::SetTravelOptimization(50),
                            UiAction::SetTravelOptimization(100),
                        ],
                    ),
                ];
                for (page, actions) in expected_pages {
                    interface.activate(page);
                    let layout = interface.layout(width, height, dpi, &status);
                    let panel = layout.panel.unwrap();
                    if page == UiAction::OpenNavigation {
                        assert_eq!(
                            layout.travel_optimization_at(panel.left - 20.0),
                            Some(UiAction::SetTravelOptimization(0))
                        );
                        assert_eq!(
                            layout.travel_optimization_at(panel.right + 20.0),
                            Some(UiAction::SetTravelOptimization(100))
                        );
                    }
                    let controls: Vec<_> = actions
                        .iter()
                        .map(|&action| {
                            layout
                                .controls
                                .iter()
                                .find(|control| control.action == action)
                                .expect("flight control")
                        })
                        .collect();
                    assert!(panel.right <= width as f32 + 0.01);
                    assert!(panel.bottom <= height as f32 + 0.01);
                    for (index, control) in controls.iter().enumerate() {
                        assert!(interface.action_is_available(&layout, control.action));
                        let rect = control.rect;
                        assert_eq!(layout.action_at(rect.center()), Some(control.action));
                        if matches!(control.action, UiAction::SetTravelOptimization(_)) {
                            assert_eq!(
                                layout.travel_optimization_at(rect.center()[0]),
                                Some(control.action)
                            );
                        }
                        assert!(panel.contains(rect.center()));
                        assert!(controls[..index].iter().all(|other| {
                            rect.right <= other.rect.left
                                || other.rect.right <= rect.left
                                || rect.bottom <= other.rect.top
                                || other.rect.bottom <= rect.top
                        }));
                    }
                }
            }
        }
    }

    #[test]
    fn manual_flight_navigation_announces_options_and_restores_keyboard_focus() {
        let mut interface = Interface::new();
        interface.set_motion_enabled(false);
        interface.activate(UiAction::Flight);
        let status = status();
        assert!(!status.journey_active);
        let flight = interface.layout(640, 480, 96, &status);
        interface.focus_control(&flight, Some(UiAction::OpenNavigation));
        interface.activate(UiAction::OpenNavigation);
        let navigation = interface.layout(640, 480, 96, &status);
        assert_eq!(
            interface.focused_action(&navigation),
            Some(UiAction::BackToFlight)
        );
        assert!(navigation.description.contains("Survey · 0.6×"));
        assert!(navigation.description.contains("Diagonal sweep"));
        assert!(navigation.description.contains("Look above"));
        assert!(navigation.description.contains("049efd598761dee3"));
        assert!(navigation.description.contains("Travel optimization 0%"));
        for (action, command, value) in [
            (
                UiAction::CycleRoute,
                UiCommand::CycleRoute,
                "Diagonal sweep",
            ),
            (
                UiAction::CycleCameraAngle,
                UiCommand::CycleCameraAngle,
                "Look above",
            ),
            (
                UiAction::SetTravelOptimization(70),
                UiCommand::SetTravelOptimization(70),
                "70%",
            ),
        ] {
            assert!(
                navigation
                    .controls
                    .iter()
                    .any(|control| control.action == action && control.label.contains(value))
            );
            interface.focus_control(&navigation, Some(action));
            assert_eq!(interface.focused_action(&navigation), Some(action));
            assert_eq!(interface.activate(action), Some(command));
        }
        interface.focus_control(&navigation, Some(UiAction::BackToFlight));
        interface.activate(UiAction::BackToFlight);
        let flight = interface.layout(640, 480, 96, &status);
        assert_eq!(
            interface.focused_action(&flight),
            Some(UiAction::OpenNavigation)
        );
    }
}
