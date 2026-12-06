use windows::core::Result;

use super::{ACCENT, ControlDesign, Paint, SECONDARY, TEXT, UiAction, UiLayout, UiRect, UiStatus};

const BACK_WIDTH: f32 = 70.0;
const GAP: f32 = 7.0;
const BUTTON_HEIGHT: f32 = 34.0;

pub(super) fn height(status: &UiStatus) -> f32 {
    if status.field_seed.is_some() {
        320.0
    } else {
        266.0
    }
}

pub(super) fn description(status: &UiStatus) -> String {
    let mut description = format!(
        "Navigation. Travel speed {}. Route style {}. Camera angle {}.",
        status.speed_label, status.route_label, status.camera_angle_label
    );
    if let Some(seed) = &status.field_seed {
        description.push_str(&format!(" World seed {seed}."));
    }
    description
}

pub(super) fn layout(layout: &mut UiLayout, left: f32, top: f32, width: f32, status: &UiStatus) {
    let mut button = |action, label, x, y, w| {
        layout.change(
            action,
            label,
            UiRect::new(x, top + y, w, BUTTON_HEIGHT),
            ControlDesign::Button,
        );
    };
    button(
        UiAction::BackToFlight,
        "‹ Travel".to_owned(),
        left + width - BACK_WIDTH,
        11.0,
        BACK_WIDTH,
    );
    let half = (width - GAP) * 0.5;
    for (action, label, x) in [
        (UiAction::Slower, "Slower", left),
        (UiAction::Faster, "Faster", left + half + GAP),
    ] {
        button(action, label.to_owned(), x, 109.0, half);
    }
    for (action, y) in [
        (UiAction::CycleRoute, 153.0),
        (UiAction::CycleCameraAngle, 196.0),
    ] {
        let (heading, value) = choice(status, action);
        button(
            action,
            format!("Change {heading}. {value}."),
            left,
            y,
            width,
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
    let hint = "Route and angle apply to automatic travel.";
    let hint_size = paint.label_height(hint, 13.0, width, false)?;
    paint.text(
        [left, top + 239.0],
        hint,
        hint_size,
        SECONDARY,
        false,
        false,
    )?;
    if let Some(seed) = &status.field_seed {
        paint.text(
            [left, top + 269.0],
            "World seed",
            14.0,
            SECONDARY,
            false,
            false,
        )?;
        let seed_size = paint.label_height(seed, 16.0, width, false)?;
        paint.text([left, top + 288.0], seed, seed_size, TEXT, false, false)?;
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
                        ],
                    ),
                ];
                for (page, actions) in expected_pages {
                    interface.activate(page);
                    let layout = interface.layout(width, height, dpi, &status);
                    let panel = layout.panel.unwrap();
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
