use super::{
    ACCENT, BORDER, ControlDesign, PANEL_LEFT, Paint, SECONDARY, TEXT, UiAction, UiLayout, UiRect,
    shade, wrap,
};
use crate::formation_studio::{Action, ROWS_PER_PAGE, Status, Tab};
use windows::core::Result;

const CONTROL_HEIGHT: f32 = 29.0;
const GAP: f32 = 6.0;

pub(super) struct Layout {
    frame: UiRect,
    inspector: UiRect,
    pub(super) viewport: UiRect,
}

pub(super) fn keeps_dial(width: f32) -> bool {
    width >= 1000.0
}

pub(super) fn layout(layout: &mut UiLayout, width: f32, height: f32, status: &Status) {
    let left = if keeps_dial(width) { PANEL_LEFT } else { 14.0 };
    let frame = UiRect::new(left, 66.0, width - left - 14.0, height - 79.0);
    let content = frame.width() - 26.0;
    let x = frame.left + 13.0;
    let y = frame.top;
    let settings = (content * 0.41).clamp(196.0, 330.0);
    let inspector = UiRect::new(x, y + 106.0, settings, frame.bottom - y - 110.0);
    let preview_left = inspector.right + 14.0;
    let preview_width = x + content - preview_left;
    let viewport = UiRect::new(
        preview_left,
        y + 145.0,
        preview_width,
        frame.bottom - y - 240.0,
    );

    layout.panel = Some(frame.scaled(layout.scale));
    layout.studio = Some(Layout {
        frame,
        inspector,
        viewport,
    });
    layout.change(
        UiAction::BackToUniverse,
        "‹ Universe",
        UiRect::new(x + content - 90.0, y + 9.0, 90.0, CONTROL_HEIGHT),
        ControlDesign::Button,
    );

    let tab_width = (content - GAP * (Tab::ALL.len() - 1) as f32) / Tab::ALL.len() as f32;
    for (index, tab) in Tab::ALL.into_iter().enumerate() {
        control(
            layout,
            UiRect::new(
                x + index as f32 * (tab_width + GAP),
                y + 67.0,
                tab_width,
                CONTROL_HEIGHT,
            ),
            Action::Tab(tab),
            tab.label(),
            tab == status.tab,
        );
    }

    if status.editing.is_some() {
        row(
            layout,
            inspector.left,
            y + 258.0,
            inspector.width(),
            &[
                (Action::ApplyEdit, "Apply", true),
                (Action::CancelEdit, "Cancel", false),
            ],
        );
    } else if !status.busy {
        inspector_controls(layout, inspector, status);
    }

    let angle = if status.angle.is_empty() {
        "Angle"
    } else {
        status.angle
    };
    let layer = if status.layer.is_empty() {
        "Layer"
    } else {
        status.layer
    };
    row(
        layout,
        viewport.left,
        y + 106.0,
        viewport.width(),
        &[
            (Action::Angle, angle, false),
            (Action::Layer, layer, false),
            (Action::Bounds, "Bounds", status.bounds),
        ],
    );
    row(
        layout,
        viewport.left,
        frame.bottom - 72.0,
        viewport.width(),
        &[
            (Action::TimeBack, "−1 s", false),
            (
                Action::Play,
                if status.playing { "Pause" } else { "Play" },
                status.playing,
            ),
            (Action::TimeNext, "+1 s", false),
        ],
    );

    if !status.busy && status.editing.is_none() {
        let width = (viewport.width() - 2.0 * GAP) / 3.0;
        let row_y = frame.bottom - 35.0;
        if status.can_place {
            control(
                layout,
                UiRect::new(viewport.left, row_y, width, CONTROL_HEIGHT),
                Action::Place,
                "Place",
                true,
            );
        }
        if status.placed {
            control(
                layout,
                UiRect::new(viewport.left + width + GAP, row_y, width, CONTROL_HEIGHT),
                Action::ClearPlacement,
                "Clear",
                false,
            );
        }
        control(
            layout,
            UiRect::new(viewport.right - width, row_y, width, CONTROL_HEIGHT),
            Action::SaveBaseline,
            "Baseline",
            false,
        );
    }
}

fn inspector_controls(layout: &mut UiLayout, inspector: UiRect, status: &Status) {
    let x = inspector.left;
    let y = inspector.top;
    let w = inspector.width();
    let start = status.page.saturating_mul(ROWS_PER_PAGE);
    for (index, field) in status
        .rows
        .iter()
        .enumerate()
        .skip(start)
        .take(ROWS_PER_PAGE)
    {
        control(
            layout,
            UiRect::new(
                x,
                y + (index - start) as f32 * CONTROL_HEIGHT,
                w,
                CONTROL_HEIGHT - 1.0,
            ),
            Action::Edit(index),
            format!("{}. {}. Edit value", field.label, field.value),
            false,
        );
    }

    let pages = status.rows.len().div_ceil(ROWS_PER_PAGE);
    let page_actions = [
        (0.0, Action::PageBack, "‹ Page", status.page > 0),
        (
            w - 67.0,
            Action::PageNext,
            "Page ›",
            status.page + 1 < pages,
        ),
    ];
    for (position, action, label, enabled) in page_actions {
        if enabled {
            control(
                layout,
                UiRect::new(x + position, y + 122.0, 67.0, CONTROL_HEIGHT),
                action,
                label,
                false,
            );
        }
    }

    match status.tab {
        Tab::Library => {
            row(
                layout,
                x,
                y + 158.0,
                w,
                &[
                    (Action::Import, "Import", false),
                    (Action::LoadOffline, "Presets", false),
                    (Action::Export, "Export", status.dirty),
                ],
            );
            let remove_width = if status.can_undo_removal {
                w * 0.44
            } else {
                (w - 2.0 * GAP) / 3.0
            };
            let add_width = (w - remove_width - 2.0 * GAP) * 0.5;
            for (position, width, action, label) in [
                (x, add_width, Action::New, "New"),
                (
                    x + add_width + GAP,
                    add_width,
                    Action::Duplicate,
                    "Duplicate",
                ),
                (
                    x + w - remove_width,
                    remove_width,
                    Action::Remove,
                    if status.can_undo_removal {
                        "Undo removal"
                    } else {
                        "Remove"
                    },
                ),
            ] {
                control(
                    layout,
                    UiRect::new(position, y + 192.0, width, CONTROL_HEIGHT),
                    action,
                    label,
                    false,
                );
            }
            row(
                layout,
                x,
                y + 226.0,
                w,
                &[
                    (Action::Previous, "‹ Prev", false),
                    (Action::UseField, "Use field", true),
                    (Action::Next, "Next ›", false),
                ],
            );
        }
        Tab::Shape | Tab::Variants => {
            row(
                layout,
                x,
                y + 158.0,
                w,
                &[
                    (Action::SeedBack, "‹ Seed", false),
                    (Action::SeedNext, "Seed ›", false),
                ],
            );
            if status.tab == Tab::Variants {
                control(
                    layout,
                    UiRect::new(x, y + 192.0, w, CONTROL_HEIGHT),
                    Action::GenerateVariants,
                    "Generate variants",
                    true,
                );
                control(
                    layout,
                    UiRect::new(x, y + 226.0, w, CONTROL_HEIGHT),
                    Action::OpenPlan,
                    "Open plan",
                    false,
                );
            }
        }
        Tab::Catalog => {
            row(
                layout,
                x,
                y + 158.0,
                w,
                &[
                    (Action::CatalogBack, "‹ Type", false),
                    (Action::CatalogNext, "Type ›", false),
                ],
            );
            control(
                layout,
                UiRect::new(x, y + 192.0, w, CONTROL_HEIGHT),
                Action::AddCatalogType,
                "Add formation",
                true,
            );
            control(
                layout,
                UiRect::new(x, y + 226.0, w, CONTROL_HEIGHT),
                Action::LoadFirstFlight,
                "Load first 40",
                false,
            );
        }
        Tab::Universe => control(
            layout,
            UiRect::new(x, y + 158.0, w, CONTROL_HEIGHT),
            Action::GenerateUniverse,
            "New universe",
            true,
        ),
        Tab::Light | Tab::Motion | Tab::View => {}
    }
}

fn control(
    layout: &mut UiLayout,
    rect: UiRect,
    action: Action,
    label: impl Into<String>,
    active: bool,
) {
    layout.change(
        UiAction::FormationStudio(action),
        label,
        rect,
        if active {
            ControlDesign::Primary
        } else {
            ControlDesign::Button
        },
    );
}

fn row(layout: &mut UiLayout, left: f32, top: f32, width: f32, items: &[(Action, &str, bool)]) {
    let slot = (width - GAP * (items.len() - 1) as f32) / items.len() as f32;
    for (index, &(action, label, active)) in items.iter().enumerate() {
        control(
            layout,
            UiRect::new(
                left + (slot + GAP) * index as f32,
                top,
                slot,
                CONTROL_HEIGHT,
            ),
            action,
            label,
            active,
        );
    }
}

pub(super) fn description(status: &Status) -> String {
    let mut description = format!(
        "Formation studio. Travel paused. {}. {}. {} settings. {} view, {}. Timeline {}.",
        status.name,
        status.selection,
        status.tab.label(),
        status.angle,
        status.layer,
        status.time,
    );
    if status.tab == Tab::Universe {
        description
            .push_str(" New universe generates a space environment using the universe seed.");
    } else if status.tab == Tab::Library {
        description
            .push_str(" Use field replaces the current space environment with this library.");
        if status.can_undo_removal {
            description.push_str(" Select Undo removal to restore the removed formation.");
        }
    }
    if let Some(edit) = &status.editing {
        description.push_str(&format!(
            " Editing {}. {}. {}",
            edit.label, edit.text, edit.hint
        ));
    }
    if !status.notice.is_empty() {
        description.push(' ');
        description.push_str(&status.notice);
    }
    description
}

pub(super) fn draw(paint: &mut Paint<'_>, layout: &UiLayout, status: &Status) -> Result<()> {
    let studio = layout
        .studio
        .as_ref()
        .expect("Formation studio has an inspector and a preview");
    let frame = studio.frame;
    let inspector = studio.inspector;
    let viewport = studio.viewport;
    let left = inspector.left;
    let width = frame.width() - 26.0;
    paint.text(
        [left, frame.top + 10.0],
        "Formation studio",
        23.0,
        TEXT,
        true,
        false,
    )?;
    text(
        paint,
        [left, frame.top + 39.0],
        &status.name,
        width * 0.43,
        14.0,
        ACCENT,
        true,
        false,
    )?;
    text(
        paint,
        [left + width * 0.46, frame.top + 39.0],
        &status.selection,
        width * 0.54,
        14.0,
        SECONDARY,
        false,
        false,
    )?;

    paint.corners(viewport, 10.0, shade(BORDER, 0.85));
    text(
        paint,
        [viewport.center()[0], viewport.bottom + 5.0],
        &status.time,
        viewport.width(),
        13.0,
        SECONDARY,
        false,
        true,
    )?;

    if let Some(edit) = &status.editing {
        let field = UiRect::new(left, inspector.top + 29.0, inspector.width(), 37.0);
        paint.corners(field, 9.0, ACCENT);
        text(
            paint,
            [left, inspector.top + 3.0],
            edit.label,
            inspector.width(),
            15.0,
            ACCENT,
            true,
            false,
        )?;
        text(
            paint,
            [left + 9.0, field.top + 8.0],
            &format!("{} |", edit.text),
            field.width() - 18.0,
            17.0,
            TEXT,
            false,
            false,
        )?;
        block(
            paint,
            [left, field.bottom + 12.0],
            &edit.hint,
            inspector.width(),
            3,
            SECONDARY,
        )?;
    } else {
        let pages = status.rows.len().div_ceil(ROWS_PER_PAGE);
        if pages > 1 {
            text(
                paint,
                [inspector.center()[0], inspector.top + 130.0],
                &format!("{} / {pages}", status.page + 1),
                inspector.width() - 139.0,
                13.0,
                SECONDARY,
                true,
                true,
            )?;
        }
    }

    let notice_top = if status.editing.is_some() {
        frame.top + 308.0
    } else if status.tab == Tab::Library {
        inspector.top + 257.0
    } else {
        inspector.top + 233.0
    };
    let remaining_lines = ((frame.bottom - notice_top) / 18.0).floor() as usize;
    if !status.notice.is_empty() && remaining_lines > 0 {
        block(
            paint,
            [left, notice_top],
            &status.notice,
            inspector.width(),
            remaining_lines.min(3),
            ACCENT,
        )?;
    } else if status.tab == Tab::Universe && status.editing.is_none() && remaining_lines > 0 {
        block(
            paint,
            [left, notice_top],
            "Generate a universe from this seed.",
            inspector.width(),
            remaining_lines.min(2),
            SECONDARY,
        )?;
    }
    Ok(())
}

pub(super) fn draw_field(
    paint: &mut Paint<'_>,
    status: &Status,
    index: usize,
    rect: UiRect,
    ink: [f32; 3],
) -> Result<()> {
    if let Some(row) = status.rows.get(index) {
        let value_x = rect.left + rect.width() * 0.58;
        text(
            paint,
            [rect.left + 6.0, rect.top + 5.0],
            row.label,
            value_x - rect.left - 10.0,
            14.0,
            ink,
            true,
            false,
        )?;
        text(
            paint,
            [value_x, rect.top + 5.0],
            &row.value,
            rect.right - value_x - 4.0,
            14.0,
            SECONDARY,
            false,
            false,
        )?;
    }
    Ok(())
}

fn block(
    paint: &mut Paint<'_>,
    [x, y]: [f32; 2],
    value: &str,
    width: f32,
    lines: usize,
    ink: [f32; 3],
) -> Result<()> {
    let wrap = wrap(value, width, 13.0);
    for (index, line) in wrap.iter().take(lines).enumerate() {
        text(
            paint,
            [x, y + index as f32 * 15.0],
            line,
            width,
            13.0,
            ink,
            false,
            false,
        )?;
    }
    Ok(())
}

fn text(
    paint: &mut Paint<'_>,
    point: [f32; 2],
    value: &str,
    width: f32,
    em: f32,
    ink: [f32; 3],
    strong: bool,
    centered: bool,
) -> Result<()> {
    let min_em = em.min(12.0);
    let height = paint.label_height(value, em, width, strong)?;
    if height >= min_em {
        return paint.text(point, value, height, ink, strong, centered);
    }
    let boundaries: Vec<_> = value.char_indices().map(|(index, _)| index).collect();
    let mut best = None;
    let mut start = 0;
    let mut end = boundaries.len();
    while start < end {
        let candidate = (start + end) / 2;
        let shortened = format!("{}…", &value[..boundaries[candidate]]);
        if paint.label_height(&shortened, min_em, width, strong)? >= min_em {
            best = Some(shortened);
            start = candidate + 1;
        } else {
            end = candidate;
        }
    }
    if let Some(label) = best {
        paint.text(point, &label, min_em, ink, strong, centered)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formation_studio::{EditStatus, Row};
    use crate::interface::{Interface, InterfaceScale, UiCommand, UiStatus};

    fn status(tab: Tab) -> UiStatus {
        UiStatus {
            studio: Status {
                tab,
                rows: (0..10)
                    .map(|row| Row {
                        label: "Camera distance (radii)",
                        value: format!("editable-formation-{row}-with-a-long-identifier"),
                    })
                    .collect(),
                name: "Offline formation library".into(),
                selection: "Planetary spectrum 022e94be · 716 of 6144".into(),
                angle: "Oblique",
                layer: "Rendered",
                time: "164.1 / 240.0 s".into(),
                can_place: true,
                ..Status::default()
            },
            ..UiStatus::default()
        }
    }

    fn overlaps(a: UiRect, b: UiRect) -> bool {
        a.right.min(b.right) - a.left.max(b.left) > 0.01
            && a.bottom.min(b.bottom) - a.top.max(b.top) > 0.01
    }

    #[test]
    fn minimum_window_displays_four_native_studio_fields_and_an_unobstructed_viewport() {
        let mut interface = Interface::new();
        interface.set_motion_enabled(false);
        interface.activate(UiAction::OpenStudio);
        for (width, height, dpi) in [
            (640, 480, 96),
            (640, 1120, 192),
            (880, 580, 120),
            (3840, 2160, 192),
        ] {
            for tab in Tab::ALL {
                let mut status = status(tab);
                status.interface_scale = InterfaceScale::Largest;
                status.studio.page = 1;
                let layout = interface.layout(width, height, dpi, &status);
                let view = layout.formation_studio_viewport().unwrap();
                assert!(view.width() >= 128.0 && view.height() >= 128.0);
                let controls = &layout.controls;
                let edit_indices: Vec<_> = controls
                    .iter()
                    .filter_map(|control| match control.action {
                        UiAction::FormationStudio(Action::Edit(index)) => Some(index),
                        _ => None,
                    })
                    .collect();
                assert_eq!(edit_indices, [4, 5, 6, 7]);
                for (index, control) in controls.iter().enumerate() {
                    let rect = control.rect;
                    assert!(rect.left >= 0.0 && rect.top >= 0.0);
                    assert!(
                        rect.right <= width as f32 + 0.01 && rect.bottom <= height as f32 + 0.01
                    );
                    assert!(
                        !overlaps(rect, view),
                        "{:?} overlaps Studio viewport",
                        control.action
                    );
                    if control.design != ControlDesign::Radial {
                        for next in controls
                            .iter()
                            .skip(index + 1)
                            .filter(|item| item.design != ControlDesign::Radial)
                        {
                            assert!(
                                !overlaps(rect, next.rect),
                                "{:?} overlaps {:?}",
                                control.action,
                                next.action
                            );
                        }
                    }
                }
                if tab == Tab::Universe {
                    assert!(controls.iter().any(|control| control.action
                        == UiAction::FormationStudio(Action::GenerateUniverse)));
                }
            }
        }
    }

    #[test]
    fn edit_commit_and_cancel_stay_accessible_at_the_minimum() {
        let mut interface = Interface::new();
        interface.set_motion_enabled(false);
        interface.activate(UiAction::OpenStudio);
        let mut status = status(Tab::Shape);
        let value = UiAction::FormationStudio(Action::Edit(0));
        let fields = interface.layout(640, 480, 96, &status);
        interface.focus_control(&fields, Some(value));
        assert_eq!(
            interface.activate(value),
            Some(UiCommand::FormationStudio(Action::Edit(0)))
        );
        status.studio.editing = Some(EditStatus {
            label: "Effective temperature",
            text: "5772".into(),
            hint: "Enter a photosphere temperature between 2300 and 45000 kelvin.".into(),
        });
        let layout = interface.layout(640, 480, 96, &status);
        assert_eq!(
            interface.focused_action(&layout),
            Some(UiAction::FormationStudio(Action::ApplyEdit))
        );
        assert!(
            layout
                .description
                .contains("Editing Effective temperature. 5772")
        );
        for action in [Action::ApplyEdit, Action::CancelEdit] {
            let control = layout
                .controls
                .iter()
                .find(|control| control.action == UiAction::FormationStudio(action))
                .unwrap();
            assert_eq!(
                layout.action_at(control.rect.center()),
                Some(control.action)
            );
        }
        assert!(!layout.controls.iter().any(|control| matches!(
            control.action,
            UiAction::FormationStudio(Action::Edit(_) | Action::Place)
        )));
        status.studio.editing = None;
        let fields = interface.layout(640, 480, 96, &status);
        assert_eq!(interface.focused_action(&fields), Some(value));
    }

    #[test]
    fn workspace_entry_and_placement_follow_actual_particle_page_transitions() {
        let mut interface = Interface::new();
        interface.set_motion_enabled(false);
        interface.activate(UiAction::OpenUniverse);
        let status = status(Tab::Library);
        let layout = interface.layout(640, 480, 96, &status);
        let open = layout
            .controls
            .iter()
            .find(|item| item.action == UiAction::OpenStudio)
            .unwrap();
        assert_eq!(open.label, "Formation studio");
        interface.set_motion_enabled(true);
        interface.activate(open.action);
        assert!(
            interface
                .layout(640, 480, 96, &status)
                .formation_studio_viewport()
                .is_none()
        );
        for _ in 0..4 {
            interface.tick(0.20);
        }
        assert!(interface.inspecting_formation_studio());
        assert!(
            interface
                .layout(640, 480, 96, &status)
                .formation_studio_viewport()
                .is_some()
        );
        let layout = interface.layout(2560, 1440, 144, &status);
        interface.focus_control(&layout, Some(UiAction::FormationStudio(Action::Place)));
        assert_eq!(
            interface.activate(UiAction::FormationStudio(Action::Place)),
            None
        );
        assert!(
            interface
                .layout(640, 480, 96, &status)
                .formation_studio_viewport()
                .is_some()
        );
        for _ in 0..4 {
            interface.tick(0.20);
        }
        assert!(!interface.inspecting_formation_studio());
        assert_eq!(
            interface.take_command(),
            Some(UiCommand::FormationStudio(Action::Place))
        );
        let flight = interface.layout(2560, 1440, 144, &status);
        assert!(
            flight
                .controls
                .iter()
                .any(|control| control.action == UiAction::OpenNavigation)
        );
    }
}
