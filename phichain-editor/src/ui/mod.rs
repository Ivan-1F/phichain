use crate::ui::compat::mute_keyboard_for_bevy_when_egui_wants_system;
use bevy::prelude::*;
use bevy_egui::EguiPreUpdateSet;

pub mod accessibility;
mod compat;
pub mod edit;
pub mod latch;
pub mod sides;
pub mod system;
pub mod widgets;

pub fn viewport_ui(ctx: &egui::Context, id: &'static str) -> egui::Ui {
    egui::Ui::new(
        ctx.clone(),
        egui::Id::new((ctx.viewport_id(), id)),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    )
}

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PreUpdate,
            (
                edit::interrupt_gesture_system,
                mute_keyboard_for_bevy_when_egui_wants_system,
            )
                .chain()
                .after(EguiPreUpdateSet::ProcessInput),
        );
    }
}
