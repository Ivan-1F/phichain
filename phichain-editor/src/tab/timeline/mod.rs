#[cfg(test)]
mod tests;

use bevy::prelude::*;
use bevy_persistent::Persistent;
use egui::{Event, MouseWheelUnit, TouchPhase, Ui};

use crate::settings::EditorSettings;
use crate::timeline::container::{laid_out_timelines, layout_timelines};
use crate::timeline::kind::timeline_ui;
use crate::timeline::pending_status::pending_status_ui;
use crate::timeline::settings::TimelineSettings;
use crate::timing::{Pause, Paused, Seek};
use crate::{timeline, waveform};
use phichain_chart::note::Note;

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

    let is_hovering = ui.rect_contains_pointer(clip_rect);
    if is_hovering {
        let (scroll_delta, is_command_pressed) = take_timeline_scroll(&ui);

        if scroll_delta != 0.0 {
            if is_command_pressed {
                // Ctrl/Command + scroll: adjust timeline zoom
                let mut timeline_settings = world.resource_mut::<TimelineSettings>();
                let zoom_factor = if scroll_delta > 0.0 { 1.02 } else { 1.0 / 1.02 };
                timeline_settings.zoom = (timeline_settings.zoom * zoom_factor).clamp(0.1, 5.0);
            } else {
                // normal scroll: seek
                let settings = world.resource::<Persistent<EditorSettings>>();
                world.write_message(Seek(
                    scroll_delta / 5000.0 * settings.general.timeline_scroll_sensitivity,
                ));

                let settings = world.resource::<Persistent<EditorSettings>>();
                if settings.general.pause_when_scroll && !world.resource::<Paused>().0 {
                    world.trigger(Pause);
                }
            }
        }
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

fn take_timeline_scroll(ui: &Ui) -> (f32, bool) {
    let options = ui.ctx().options(|options| options.input_options);
    ui.input_mut(|input| {
        let page_height = input.viewport_rect().height();
        let mut vertical_scroll = 0.0;
        // Use unsmoothed wheel input. Playback and timeline zoom handle their own pacing.
        input.events.retain_mut(|event| {
            let Event::MouseWheel {
                unit,
                delta,
                phase: TouchPhase::Move,
                modifiers,
            } = event
            else {
                return true;
            };
            let horizontal = modifiers.matches_any(options.horizontal_scroll_modifier);
            let vertical = modifiers.matches_any(options.vertical_scroll_modifier);
            if horizontal && !vertical {
                return true;
            }
            let multiplier = match unit {
                MouseWheelUnit::Point => 1.0,
                MouseWheelUnit::Line => options.line_scroll_speed,
                MouseWheelUnit::Page => page_height,
            };
            vertical_scroll += multiplier * delta.y;
            delta.y = 0.0;
            if vertical && !horizontal {
                vertical_scroll += multiplier * delta.x;
                delta.x = 0.0;
            }
            delta.x != 0.0
        });
        input.smooth_scroll_delta.y = 0.0;
        (vertical_scroll, input.modifiers.command)
    })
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
