pub mod core;

use self::core::CoreGamePlugin;
use crate::settings::{AspectRatio, EditorSettings};
use crate::utils;
use crate::utils::convert::BevyEguiConvert;
use bevy::camera::Viewport;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::{EguiContext, PrimaryEguiContext};
use bevy_persistent::Persistent;
use egui::Ui;
use phichain_chart::project::Project;

pub fn game_tab(
    InMut(ui): InMut<Ui>,
    settings: Res<Persistent<EditorSettings>>,
    mut game_viewport: ResMut<GameViewport>,
    mut shared_game_viewport: ResMut<phichain_game::GameViewport>,
) {
    let clip_rect = ui.clip_rect();
    let viewport = match settings.game.aspect_ratio {
        AspectRatio::Free => clip_rect,
        AspectRatio::Fixed { width, height } => {
            utils::misc::keep_aspect_ratio(clip_rect, width / height)
        }
    };

    game_viewport.0 = viewport.into_bevy();
    shared_game_viewport.0 = viewport.into_bevy();
}

pub struct GameTabPlugin;

impl Plugin for GameTabPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(GameViewport(Rect::from_corners(Vec2::ZERO, Vec2::ZERO)))
            .add_systems(
                PostUpdate,
                update_game_camera_viewport_system.run_if(resource_exists::<Project>),
            )
            .add_plugins(CoreGamePlugin);
    }
}

#[derive(Resource, Debug)]
pub struct GameViewport(pub Rect);

#[derive(Component)]
pub struct GameCamera;

pub fn update_game_camera_viewport_system(
    mut query: Query<&mut Camera, With<GameCamera>>,
    window_query: Query<&Window, With<PrimaryWindow>>,
    egui_context: Query<&EguiContext, With<PrimaryEguiContext>>,
    game_viewport: Res<GameViewport>,
) -> Result {
    let mut game_camera = query.single_mut()?;
    let Ok(window) = window_query.single() else {
        return Ok(());
    };

    let scale_factor = egui_context.single()?.get().pixels_per_point();
    let viewport_pos = game_viewport.0.min * scale_factor;
    let viewport_size = game_viewport.0.size() * scale_factor;

    if viewport_pos.x < 0.0
        || viewport_pos.y < 0.0
        || viewport_size.x <= 0.0
        || viewport_size.y <= 0.0
        || viewport_pos.x + viewport_size.x > window.physical_width() as f32
        || viewport_pos.y + viewport_size.y > window.physical_height() as f32
    {
        game_camera.viewport = None;
        return Ok(());
    }

    game_camera.viewport = Some(Viewport {
        physical_position: viewport_pos.as_uvec2(),
        physical_size: viewport_size.as_uvec2(),
        depth: 0.0..1.0,
    });

    Ok(())
}
