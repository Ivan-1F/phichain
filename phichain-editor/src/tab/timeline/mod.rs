#[cfg(test)]
mod tests;

use bevy::prelude::*;
use bevy_persistent::Persistent;
use egui::{Event, Id, MouseWheelUnit, TouchPhase, Ui};

use crate::settings::EditorSettings;
use crate::timeline::common::{
    beat_line_ui, bpm_change_ui, cursor_beat_ui, empty_timeline_ui, indicator_ui, separator_ui,
    timeline_badge_ui,
};
use crate::timeline::container::{laid_out_timelines, layout_timelines};
use crate::timeline::drag_selection::{drag_selection_marquee_ui, timeline_drag_selection};
use crate::timeline::kind::{timeline_name, timeline_ui};
use crate::timeline::pending_status::pending_status_ui;
use crate::timeline::settings::TimelineSettings;
use crate::timing::{Pause, Seek};
use crate::ui::system::RunUiExt;
use crate::utils::convert::BevyEguiConvert;
use crate::waveform;
use phichain_chart::note::Note;
use phichain_game::Paused;

pub fn timeline_tab(InMut(ui): InMut<Ui>, world: &mut World) -> Result {
    let clip_rect = ui.clip_rect();
    ui.painter()
        .rect_filled(clip_rect, 0.0, egui::Color32::BLACK);
    world.resource_mut::<TimelineViewport>().0 = clip_rect.into_bevy();
    world.run_system_cached(layout_timelines)?;
    let timelines = laid_out_timelines(world)?;
    if timelines.is_empty() {
        return world.run_ui_cached(empty_timeline_ui, ui);
    }

    world.run_ui_cached(scroll_timeline, ui)?;

    // background
    world.run_ui_cached(waveform::draw, ui)?;
    world.run_ui_cached(beat_line_ui, ui)?;
    world.run_ui_cached(bpm_change_ui, ui)?;
    world.run_ui_cached(timeline_drag_selection, ui)?;

    // content
    for item in &timelines {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(item.viewport)
                .id_salt(item.timeline),
        );
        child.set_clip_rect(item.viewport.intersect(ui.clip_rect()));
        timeline_ui(world, &mut child, item.timeline)?;
    }

    // overlay
    world.run_ui_cached(indicator_ui, ui)?;
    world.run_ui_cached(cursor_beat_ui, ui)?;
    for item in timelines {
        let name = timeline_name(world, item.timeline);
        world.run_ui_cached(timeline_badge_ui, (ui, (item, name)))?;
    }
    world.run_ui_cached(pending_status_ui, ui)?;
    world.run_ui_cached(separator_ui, ui)?;
    world.run_ui_cached(drag_selection_marquee_ui, ui)
}

/// Scroll seeks the chart and zoom scales the timeline
fn scroll_timeline(
    InMut(ui): InMut<Ui>,
    mut timeline_settings: ResMut<TimelineSettings>,
    settings: Res<Persistent<EditorSettings>>,
    paused: Res<Paused>,
    mut seek: MessageWriter<Seek>,
    mut commands: Commands,
) {
    if !ui.rect_contains_pointer(ui.clip_rect()) {
        return;
    }
    let (scroll, zoom) = timeline_scroll(ui);
    if zoom != 1.0 {
        timeline_settings.zoom = (timeline_settings.zoom * zoom).clamp(0.1, 5.0);
    }
    if scroll != 0.0 {
        seek.write(Seek(
            scroll / 5000.0 * settings.general.timeline_scroll_sensitivity,
        ));
        if settings.general.pause_when_scroll && !paused.0 {
            commands.trigger(Pause);
        }
    }
}

/// A gap between wheel events longer than this starts a new scroll, the same threshold egui uses
const SCROLL_END_SECS: f64 = 0.15;

#[derive(Clone)]
struct ScrollState {
    zoom: bool,
    last_event: f64,
}

/// Returns the unsmoothed vertical scroll and the zoom factor of this frame.
///
/// A scroll keeps the mode it started with, so pressing Cmd during kinetic scrolling does not turn it into zoom.
fn timeline_scroll(ui: &Ui) -> (f32, f32) {
    let options = ui.ctx().options(|options| options.input_options);
    let id = Id::new("timeline_scroll");
    let mut state = ui
        .data(|data| data.get_temp::<ScrollState>(id))
        .unwrap_or(ScrollState {
            zoom: false,
            last_event: f64::NEG_INFINITY,
        });
    let result = ui.input(|input| {
        let mut scroll = 0.0;
        let mut zoom_scroll = 0.0;
        let mut zoom = 1.0;
        for event in &input.events {
            match event {
                Event::Zoom(factor) => zoom *= factor,
                Event::MouseWheel {
                    unit,
                    delta,
                    phase: TouchPhase::Move,
                    modifiers,
                } => {
                    if input.time - state.last_event > SCROLL_END_SECS {
                        state.zoom = modifiers.matches_any(options.zoom_modifier);
                    }
                    state.last_event = input.time;
                    let delta = delta.y
                        * match unit {
                            MouseWheelUnit::Point => 1.0,
                            MouseWheelUnit::Line => options.line_scroll_speed,
                            MouseWheelUnit::Page => input.viewport_rect().height(),
                        };
                    if state.zoom {
                        zoom_scroll += delta;
                    } else {
                        scroll += delta;
                    }
                }
                _ => {}
            }
        }
        (
            scroll,
            zoom * (options.scroll_zoom_speed * zoom_scroll).exp(),
        )
    });
    ui.data_mut(|data| data.insert_temp(id, state));
    result
}

#[derive(Resource, Debug)]
pub struct TimelineViewport(pub Rect);

pub trait TimelineFilter<T> {
    fn filter(&self, value: T) -> bool;
}

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum NoteSideFilter {
    #[default]
    All,
    Above,
    Below,
}

impl TimelineFilter<Note> for NoteSideFilter {
    fn filter(&self, note: Note) -> bool {
        match self {
            NoteSideFilter::All => true,
            NoteSideFilter::Above => note.above,
            NoteSideFilter::Below => !note.above,
        }
    }
}
