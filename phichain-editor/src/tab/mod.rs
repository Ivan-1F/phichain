mod action_panel;
pub mod bpm_list;
pub mod chart_basic_setting;
pub mod game;
pub mod history;
pub mod inspector;
pub mod line_list;
pub mod quick_action;
pub mod settings;
pub mod timeline;
pub mod timeline_setting;

use crate::identifier::{Identifier, IntoIdentifier};
use crate::tab::action_panel::ActionPanelPlugin;
use crate::tab::bpm_list::bpm_list_tab;
use crate::tab::chart_basic_setting::chart_basic_setting_tab;
use crate::tab::game::game_tab;
use crate::tab::history::history_tab;
use crate::tab::inspector::{inspector_ui_system, InspectorPlugin};
use crate::tab::line_list::line_list_tab;
use crate::tab::settings::settings_tab;
use crate::tab::timeline::timeline_tab;
use crate::tab::timeline_setting::timeline_setting_tab;
use bevy::ecs::system::{RegisteredSystemError, SystemId};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use egui::Ui;

#[derive(Resource, Deref, Default)]
pub struct TabRegistry(HashMap<Identifier, SystemId<InMut<'static, Ui>>>);

/// Show a tab, or the error its system returned
pub fn tab_ui(ui: &mut Ui, world: &mut World, tab: &Identifier) {
    let Some(&system) = world.resource::<TabRegistry>().get(tab) else {
        ui.colored_label(ui.visuals().error_fg_color, "Tab does not exist.");
        return;
    };
    match world.run_system_with(system, ui) {
        Ok(()) | Err(RegisteredSystemError::Skipped(_)) => {}
        Err(error) => {
            error_once!("Failed to show tab {tab}: {error}");
            ui.colored_label(ui.visuals().error_fg_color, error.to_string());
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, Hash, PartialEq)]
pub enum EditorTab {
    Game,
    Timeline,
    Inspector,
    TimelineSetting,
    ChartBasicSetting,
    LineList,
    BpmList,
    History,
    Settings,
}

impl IntoIdentifier for EditorTab {
    fn into_identifier(self) -> Identifier {
        match self {
            EditorTab::Game => "game".into(),
            EditorTab::Timeline => "timeline".into(),
            EditorTab::Inspector => "inspector".into(),
            EditorTab::TimelineSetting => "timeline_setting".into(),
            EditorTab::ChartBasicSetting => "chart_basic_setting".into(),
            EditorTab::LineList => "line_list".into(),
            EditorTab::BpmList => "bpm_list".into(),
            EditorTab::History => "history".into(),
            EditorTab::Settings => "settings".into(),
        }
    }
}

pub struct TabPlugin;

impl Plugin for TabPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TabRegistry>()
            .register_tab(EditorTab::Timeline, timeline_tab)
            .register_tab(EditorTab::Game, game_tab)
            .register_tab(EditorTab::Inspector, inspector_ui_system)
            .register_tab(EditorTab::TimelineSetting, timeline_setting_tab)
            .register_tab(EditorTab::ChartBasicSetting, chart_basic_setting_tab)
            .register_tab(EditorTab::BpmList, bpm_list_tab)
            .register_tab(EditorTab::LineList, line_list_tab)
            .register_tab(EditorTab::History, history_tab)
            .register_tab(EditorTab::Settings, settings_tab)
            // TODO: move this upper
            .add_plugins(InspectorPlugin)
            .add_plugins(ActionPanelPlugin);
    }
}

pub trait TabRegistrationExt {
    fn register_tab<M>(
        &mut self,
        id: impl IntoIdentifier,
        system: impl IntoSystem<InMut<'static, Ui>, (), M> + 'static,
    ) -> &mut Self;
}

impl TabRegistrationExt for App {
    fn register_tab<M>(
        &mut self,
        id: impl IntoIdentifier,
        system: impl IntoSystem<InMut<'static, Ui>, (), M> + 'static,
    ) -> &mut Self {
        let system = self.world_mut().register_system(system);
        self.world_mut()
            .resource_mut::<TabRegistry>()
            .0
            .insert(id.into_identifier(), system);
        self
    }
}
