use windows::core::Result;

use super::{ACCENT, BORDER, ControlDesign, Paint, SECONDARY, TEXT, UiAction, UiLayout, UiRect};
use crate::capture::{Action, Status};

const BACK_WIDTH: f32 = 65.0;
const BUTTON_HEIGHT: f32 = 36.0;
const GAP: f32 = 9.0;
const CONTROLS_TOP: f32 = 59.0;
const VIDEO_TOP: f32 = 127.0;
const SETTING_STEP: f32 = 40.0;
const EXPORT_TOP: f32 = 294.0;
const SETTINGS: [Action; 5] = [
    Action::ToggleControls,
    Action::CycleResolution,
    Action::CycleDuration,
    Action::CycleFrameRate,
    Action::CycleQuality,
];

pub(super) fn height(status: &Status) -> f32 {
    if status.busy { 223.0 } else { 405.0 }
}

pub(super) fn description(status: &Status) -> String {
    let mut description = "Capture. ".to_owned();
    for action in SETTINGS {
        let (heading, value) = setting(status, action);
        let scope = if action == Action::ToggleControls {
            ""
        } else {
            "Video "
        };
        description.push_str(&format!("{scope}{heading} {value}. "));
    }
    description.push_str("Ctrl+F8 captures a screenshot. Ctrl+F9 records from the current view. Screenshots use the window size. ");
    if status.busy {
        if let Some(percent) = percentage(status) {
            description.push_str(&format!("Export progress {percent} percent. "));
        }
        description.push_str("Select Cancel to stop the capture. ");
    }
    description.push_str(&status.notice);
    description
}

pub(super) fn layout(layout: &mut UiLayout, left: f32, top: f32, width: f32, status: &Status) {
    let mut button = |action, label, x, y, w, design| {
        layout.change(
            action,
            label,
            UiRect::new(x, top + y, w, BUTTON_HEIGHT),
            design,
        );
    };
    button(
        UiAction::BackToFlight,
        "‹ Travel".to_owned(),
        left + width - BACK_WIDTH,
        11.0,
        BACK_WIDTH,
        ControlDesign::Button,
    );
    if status.busy {
        button(
            UiAction::Capture(Action::Cancel),
            "Cancel".to_owned(),
            left,
            167.0,
            width,
            ControlDesign::Button,
        );
        return;
    }
    for (row, action) in SETTINGS.into_iter().enumerate() {
        let (heading, value) = setting(status, action);
        let (scope, y) = if row == 0 {
            ("", CONTROLS_TOP)
        } else {
            ("video ", VIDEO_TOP + SETTING_STEP * (row - 1) as f32)
        };
        button(
            UiAction::Capture(action),
            format!("Change {scope}{heading} · {value}"),
            left,
            y,
            width,
            ControlDesign::Button,
        );
    }
    let half = (width - GAP) * 0.5;
    for (column, action, label) in [
        (0.0, Action::Screenshot, "Screenshot"),
        (1.0, Action::Video, "Export MP4"),
    ] {
        button(
            UiAction::Capture(action),
            label.to_owned(),
            left + column * (half + GAP),
            EXPORT_TOP,
            half,
            ControlDesign::Primary,
        );
    }
}

pub(super) fn draw(
    paint: &mut Paint<'_>,
    left: f32,
    top: f32,
    width: f32,
    status: &Status,
) -> Result<()> {
    let title_size = paint.label_height("Capture", 28.0, width - BACK_WIDTH - GAP, true)?;
    paint.text([left, top + 20.0], "Capture", title_size, TEXT, true, false)?;
    if status.busy {
        if let Some(percent) = percentage(status) {
            paint.text(
                [left, top + 62.0],
                &format!("Exporting MP4 · {percent}%"),
                16.0,
                ACCENT,
                true,
                false,
            )?;
            let line = top + 92.0;
            paint.line([left, line], [left + width, line], BORDER, 1.65);
            if percent > 0 {
                let end = left + width * percent as f32 / 100.0;
                paint.line([left, line], [end, line], ACCENT, 1.75);
            }
        } else {
            paint.text(
                [left, top + 62.0],
                "Preparing capture",
                16.0,
                ACCENT,
                true,
                false,
            )?;
        }
    } else {
        paint.text(
            [left, top + 105.0],
            "Video settings",
            13.0,
            SECONDARY,
            true,
            false,
        )?;
    }
    let notice_top = if status.busy { 109.0 } else { 347.0 };
    let notice = if status.notice.is_empty() && !status.busy {
        "Ctrl+F8 captures a screenshot. Ctrl+F9 records from the current view."
    } else {
        &status.notice
    };
    if !notice.is_empty() {
        let lines = super::wrap(notice, width, 13.0);
        for (row, line) in lines.iter().take(3).enumerate() {
            let line = if row == 2 && lines.len() > 3 {
                format!("{line}…")
            } else {
                line.clone()
            };
            let size = paint.label_height(&line, 13.0, width, false)?;
            paint.text(
                [left, top + notice_top + 15.0 * row as f32],
                &line,
                size,
                SECONDARY,
                false,
                false,
            )?;
        }
    }
    Ok(())
}

pub(super) fn draw_setting(
    paint: &mut Paint<'_>,
    rect: UiRect,
    status: &Status,
    action: Action,
    ink: [f32; 3],
) -> Result<bool> {
    if !SETTINGS.contains(&action) {
        return Ok(false);
    }
    let (heading, value) = setting(status, action);
    let split = rect.left + rect.width() * 0.40;
    let label_size = paint.label_height(heading, 14.0, split - rect.left - 10.0, false)?;
    let value_size = paint.label_height(value, 16.0, rect.right - split - 22.0, true)?;
    paint.text(
        [rect.left + 5.0, rect.top + 9.0],
        heading,
        label_size,
        SECONDARY,
        false,
        false,
    )?;
    paint.text([split, rect.top + 8.0], value, value_size, ink, true, false)?;
    let [x, y] = [rect.right - 10.0, rect.top + 16.0];
    paint.line([x - 4.0, y - 4.0], [x, y], ink, 0.85);
    paint.line([x, y], [x - 4.0, y + 4.0], ink, 0.85);
    Ok(true)
}

fn setting(status: &Status, action: Action) -> (&str, &str) {
    match action {
        Action::CycleResolution => ("Resolution", &status.resolution_label),
        Action::ToggleControls if status.controls => ("Controls", "Included"),
        Action::ToggleControls => ("Controls", "Space only"),
        Action::CycleDuration => ("Duration", &status.duration_label),
        Action::CycleFrameRate => ("Frame rate", &status.frame_rate_label),
        Action::CycleQuality => ("Quality", &status.quality_label),
        _ => unreachable!("Capture commands have no setting label"),
    }
}

pub(super) fn percentage(status: &Status) -> Option<u8> {
    status
        .progress
        .filter(|value| value.is_finite())
        .map(|value| (100.0 * value.clamp(0.0, 1.0)).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interface::{Interface, InterfaceScale, UiCommand, UiStatus};

    fn status() -> UiStatus {
        UiStatus {
            capture: Status {
                resolution_label: "3840 × 2160".into(),
                frame_rate_label: "30 FPS".into(),
                duration_label: "30 seconds".into(),
                quality_label: "High".into(),
                controls: true,
                ..Status::default()
            },
            ..UiStatus::default()
        }
    }

    #[test]
    fn capture_controls_fit_the_page_and_expose_each_setting() {
        let mut interface = Interface::new();
        interface.set_motion_enabled(false);
        let mut status = status();
        for (width, height, dpi) in [
            (640, 480, 96),
            (480, 900, 192),
            (960, 720, 144),
            (3440, 1440, 120),
        ] {
            for scale in [InterfaceScale::Small, InterfaceScale::Largest] {
                status.interface_scale = scale;
                let expected = [
                    (UiAction::Flight, vec![UiAction::OpenNavigation]),
                    (UiAction::OpenCapture, {
                        let mut actions = SETTINGS.map(UiAction::Capture).to_vec();
                        actions.extend([
                            UiAction::Capture(Action::Screenshot),
                            UiAction::Capture(Action::Video),
                            UiAction::BackToFlight,
                        ]);
                        actions
                    }),
                ];
                for (page, actions) in expected {
                    interface.activate(page);
                    let layout = interface.layout(width, height, dpi, &status);
                    let panel = layout.panel.unwrap();
                    assert!(interface.action_is_available(&layout, UiAction::OpenCapture));
                    assert!(
                        panel.right <= width as f32 + 0.01 && panel.bottom <= height as f32 + 0.01
                    );
                    for action in actions {
                        let control = layout
                            .controls
                            .iter()
                            .find(|control| control.action == action)
                            .unwrap();
                        assert_eq!(layout.action_at(control.rect.center()), Some(action));
                        assert!(interface.action_is_available(&layout, action));
                        assert!(panel.contains(control.rect.center()));
                    }
                    for (left, first) in layout.controls.iter().enumerate() {
                        for second in layout.controls.iter().skip(left + 1) {
                            let a = first.rect;
                            let b = second.rect;
                            let overlap_width = a.right.min(b.right) - a.left.max(b.left);
                            let overlap_height = a.bottom.min(b.bottom) - a.top.max(b.top);
                            assert!(
                                overlap_width <= 0.01 || overlap_height <= 0.01,
                                "{:?} and {:?} overlap in {page:?} at {width}×{height}, {dpi} DPI, {scale:?}: {a:?} and {b:?}",
                                first.action,
                                second.action,
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn progress_replaces_settings_and_keeps_cancellation_focused() {
        let mut interface = Interface::new();
        interface.set_motion_enabled(false);
        let mut status = status();
        interface.activate(UiAction::Flight);
        let flight = interface.layout(640, 480, 96, &status);
        interface.focus_control(&flight, Some(UiAction::OpenCapture));
        interface.activate(UiAction::OpenCapture);
        let capture = interface.layout(640, 480, 96, &status);
        assert_eq!(
            interface.focused_action(&capture),
            Some(UiAction::BackToFlight)
        );
        let export = UiAction::Capture(Action::Video);
        interface.focus_control(&capture, Some(export));
        assert_eq!(
            interface.activate(export),
            Some(UiCommand::Capture(Action::Video))
        );
        status.capture.busy = true;
        status.capture.progress = Some(0.42);
        status.capture.notice = "Generating clip".into();
        let busy = interface.layout(640, 480, 96, &status);
        assert!(busy.description.contains("Export progress 42 percent"));
        assert!(busy.description.contains("Generating clip"));
        assert!(!interface.action_is_available(&busy, export));
        let cancel = UiAction::Capture(Action::Cancel);
        assert_eq!(interface.focused_action(&busy), Some(cancel));
        assert_eq!(
            interface.activate(cancel),
            Some(UiCommand::Capture(Action::Cancel))
        );
        status.capture.busy = false;
        status.capture.progress = None;
        let saved = interface.layout(640, 480, 96, &status);
        assert_eq!(interface.focused_action(&saved), Some(export));
        interface.focus_control(&saved, Some(UiAction::BackToFlight));
        interface.activate(UiAction::BackToFlight);
        let returned = interface.layout(640, 480, 96, &status);
        assert_eq!(
            interface.focused_action(&returned),
            Some(UiAction::OpenCapture)
        );
    }

    #[test]
    fn reversing_capture_navigation_restores_the_original_controls() {
        let mut interface = Interface::new();
        interface.set_motion_enabled(false);
        interface.activate(UiAction::Flight);
        interface.set_motion_enabled(true);
        let status = status();
        let export = UiAction::Capture(Action::Video);
        interface.activate(UiAction::OpenCapture);
        interface.tick(0.10);
        let closing = interface.layout(640, 480, 96, &status);
        assert!(!interface.action_is_available(&closing, export));
        interface.activate(UiAction::Flight);
        for _ in 0..3 {
            interface.tick(0.2);
        }
        let returned = interface.layout(640, 480, 96, &status);
        assert!(interface.action_is_available(&returned, UiAction::OpenCapture));
        assert!(!interface.action_is_available(&returned, export));

        interface.activate(UiAction::OpenCapture);
        for _ in 0..3 {
            interface.tick(0.2);
        }
        let capture = interface.layout(640, 480, 96, &status);
        assert!(interface.action_is_available(&capture, export));
    }
}
