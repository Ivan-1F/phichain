use crate::selection::Select;
use crate::timeline::container::TimelineLayout;
use crate::timeline::kind::timeline_selection;
use crate::timeline::TimelineContext;
use crate::utils::convert::BevyEguiConvert;
use bevy::app::App;
use bevy::prelude::*;
use egui::{Color32, Sense, Stroke, StrokeKind, Ui};

/// Fill opacity of the drag-selection marquee on timelines
const DRAG_SELECTION_OPACITY: f32 = 0.2;

/// Represents the drag-selection on the timeline
#[derive(Resource, Debug, Default)]
pub struct TimelineDragSelection(pub Option<(egui::Vec2, egui::Vec2)>);

pub struct TimelineDragSelectionPlugin;

impl Plugin for TimelineDragSelectionPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(TimelineDragSelection::default());
    }
}

pub fn timeline_drag_selection(
    InMut(ui): InMut<Ui>,
    ctx: TimelineContext,
    layout: TimelineLayout,
    mut selection: ResMut<TimelineDragSelection>,
    window_query: Query<&Window>,
    mut commands: Commands,
) -> Result {
    let viewport = ctx.viewport.0;
    let window = window_query.single()?;
    let Some(cursor_position) = window.cursor_position() else {
        return Ok(());
    };

    let response = ui.allocate_rect(viewport.into_egui(), Sense::drag());

    let calculate_x = || cursor_position.x - viewport.min.x;
    let calculate_time = || ctx.y_to_time(cursor_position.y);

    if response.drag_started() {
        let (x, time) = (calculate_x(), calculate_time());
        selection.0 = Some((egui::Vec2::new(x, time), egui::Vec2::new(x, time)));
    }

    if response.dragged() {
        let (x, time) = (calculate_x(), calculate_time());
        selection.0 = Some((selection.0.unwrap().0, egui::Vec2::new(x, time)));
    }

    if response.drag_stopped() {
        if let Some((from, to)) = selection.0.take() {
            let selection_rect = egui::Rect::from_two_pos(from.to_pos2(), to.to_pos2())
                .translate(egui::Vec2::new(ctx.viewport.0.min.x, 0.0));
            // ignore too small selections. e.g. click on a note
            if selection_rect.area() >= 0.001 {
                let parts: Vec<_> = layout
                    .timelines()
                    .map(|item| {
                        let rect = selection_rect
                            .with_min_x(selection_rect.min.x.max(item.viewport.left()));
                        let rect = rect.with_max_x(rect.max.x.min(item.viewport.right()));
                        (
                            item.timeline,
                            rect.translate(egui::Vec2::new(-item.viewport.left(), 0.0)),
                        )
                    })
                    .collect();
                commands.queue(move |world: &mut World| {
                    let selected = parts
                        .into_iter()
                        .flat_map(|(timeline, rect)| timeline_selection(world, timeline, rect))
                        .collect();
                    world.write_message(Select(selected));
                });
            }
        }
    }

    Ok(())
}

/// Draw the drag-selection marquee, above the timelines
pub fn drag_selection_marquee_ui(
    InMut(ui): InMut<Ui>,
    ctx: TimelineContext,
    selection: Res<TimelineDragSelection>,
) {
    let viewport = ctx.viewport.0;

    if let Some((start, now)) = selection.0 {
        let start_x = viewport.min.x + start.x;
        let start_y = ctx.time_to_y(start.y);
        let now_x = viewport.min.x + now.x;
        let now_y = ctx.time_to_y(now.y);
        ui.painter().rect(
            egui::Rect::from_two_pos(
                egui::Pos2::new(start_x, start_y),
                egui::Pos2::new(now_x, now_y),
            ),
            0.0,
            Color32::WHITE.gamma_multiply(DRAG_SELECTION_OPACITY),
            Stroke::NONE,
            StrokeKind::Middle,
        );
    }
}
