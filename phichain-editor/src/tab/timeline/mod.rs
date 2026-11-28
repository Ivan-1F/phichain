#[cfg(test)]
mod tests;

use bevy::prelude::*;
use bevy_persistent::Persistent;
use egui::{Event, Id, MouseWheelUnit, TouchPhase, Ui};

use crate::settings::EditorSettings;
use crate::timeline::container::{laid_out_timelines, layout_timelines};
use crate::timeline::kind::timeline_ui;
use crate::timeline::pending_status::pending_status_ui;
use crate::timeline::settings::TimelineSettings;
use crate::timing::{Pause, Seek};
use crate::{timeline, waveform};
use phichain_chart::note::Note;
use phichain_game::Paused;

pub fn timeline_tab(In(mut ui): In<Ui>, world: &mut World) {
    let clip_rect = ui.clip_rect();
    ui.painter()
        .rect_filled(clip_rect, 0.0, egui::Color32::BLACK);
    let mut timeline_viewport = world.resource_mut::<TimelineViewport>();
    timeline_viewport.0 = Rect::from_corners(
        Vec2 {
            x: clip_rect.min.x,
            y: clip_rect.min.y,
        },
        Vec2 {
            x: clip_rect.max.x,
            y: clip_rect.max.y,
        },
    );
    layout_timelines(world);
    let timelines = laid_out_timelines(world);
    if timelines.is_empty() {
        timeline::common::empty_timeline_ui(&mut ui, world);
        return;
    }

    if ui.rect_contains_pointer(clip_rect) {
        scroll_timeline(&ui, world);
    }

    // background
    waveform::draw(&ui, world, clip_rect);
    timeline::common::beat_line_ui(&mut ui, world);
    timeline::common::bpm_change_ui(&mut ui, world);
    // TODO bevy-0.16: make timeline_tab return Result and handle error using ? operator when register_tab supports systems returning Result
    let _ = timeline::drag_selection::timeline_drag_selection(&mut ui, world);

    // content
    for item in &timelines {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(item.viewport)
                .id_salt(item.timeline),
        );
        child.set_clip_rect(item.viewport.intersect(ui.clip_rect()));
        timeline_ui(world, child, item.timeline);
    }

    // overlay
    timeline::common::indicator_ui(&mut ui, world);
    timeline::common::cursor_beat_ui(&mut ui, world);
    for item in &timelines {
        timeline::common::timeline_badge_ui(&mut ui, world, item.timeline, item.viewport);
    }
    pending_status_ui(&mut ui, world);
    timeline::common::separator_ui(&mut ui, world);
    timeline::drag_selection::drag_selection_marquee_ui(&mut ui, world);
}

/// Scroll seeks the chart and zoom scales the timeline
fn scroll_timeline(ui: &Ui, world: &mut World) {
    let (scroll, zoom) = timeline_scroll(ui);
    if zoom != 1.0 {
        let mut timeline_settings = world.resource_mut::<TimelineSettings>();
        timeline_settings.zoom = (timeline_settings.zoom * zoom).clamp(0.1, 5.0);
    }
    if scroll != 0.0 {
        let settings = world.resource::<Persistent<EditorSettings>>();
        world.write_message(Seek(
            scroll / 5000.0 * settings.general.timeline_scroll_sensitivity,
        ));
        let settings = world.resource::<Persistent<EditorSettings>>();
        if settings.general.pause_when_scroll && !world.resource::<Paused>().0 {
            world.trigger(Pause);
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
