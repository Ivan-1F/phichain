use crate::constants::PENDING_OPACITY;
use crate::selection::{Selected, SelectedLine};
use crate::settings::{EditorSettings, ShowLineAnchorOption};
use bevy::prelude::*;
use bevy_persistent::Persistent;
use bevy_prototype_lyon::prelude::*;
use phichain_chart::line::Line;
use phichain_chart::note::Note;
use phichain_chart::project::{Project, ProjectMeta};
use phichain_game::core::HoldComponent;
use phichain_game::curve_note_track::CurveNote;
use phichain_game::GameConfig;
use phichain_game::Pending;

pub struct CoreGamePlugin;

impl Plugin for CoreGamePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            sync_game_config_system.run_if(resource_exists::<Project>),
        )
        .add_systems(
            Update,
            update_note_tint_system.run_if(resource_exists::<Project>),
        )
        .add_systems(
            Update,
            sync_hold_components_tint_system
                .after(update_note_tint_system)
                .run_if(resource_exists::<Project>),
        )
        .add_systems(
            Update,
            update_line_tint_system
                .after(phichain_game::core::update_line_system)
                .run_if(resource_exists::<Project>),
        )
        .add_systems(
            Update,
            update_anchor_marker_system.run_if(resource_exists::<Project>),
        )
        .add_observer(create_anchor_marker_observer);
    }
}

fn update_note_tint_system(
    mut query: Query<
        (
            &mut Sprite,
            Option<&CurveNote>,
            Option<&Selected>,
            Option<&Pending>,
        ),
        With<Note>,
    >,
) {
    for (mut sprite, curve_note, selected, pending) in &mut query {
        let tint = if selected.is_some() {
            bevy::color::palettes::css::LIMEGREEN
        } else {
            bevy::color::palettes::css::WHITE
        };
        // The timelines apply opacity in gamma space through egui; sprite blending is
        // linear, so decode the perceptual value with the sRGB transfer function
        let alpha = if pending.is_some() {
            Srgba::gamma_function(PENDING_OPACITY)
        } else if curve_note.is_some() {
            Srgba::gamma_function(100.0 / 255.0)
        } else {
            1.0
        };
        let color = tint.with_alpha(alpha).into();
        if sprite.color != color {
            sprite.color = color;
        }
    }
}

fn sync_hold_components_tint_system(
    mut component_query: Query<(&mut Sprite, &ChildOf), With<HoldComponent>>,
    parent_query: Query<&Sprite, Without<HoldComponent>>,
) {
    for (mut sprite, child_of) in &mut component_query {
        if let Ok(parent_sprite) = parent_query.get(child_of.parent()) {
            if sprite.color != parent_sprite.color {
                sprite.color = parent_sprite.color;
            }
        }
    }
}

fn sync_game_config_system(
    editor_settings: Res<Persistent<EditorSettings>>,
    meta: Single<&ProjectMeta>,
    mut game_config: ResMut<GameConfig>,
) {
    // only write on actual changes so systems can rely on change detection of the config
    game_config.set_if_neq(GameConfig {
        note_scale: editor_settings.game.note_scale,
        fc_ap_indicator: editor_settings.game.fc_ap_indicator,
        multi_highlight: editor_settings.game.multi_highlight,
        hide_hit_effect: editor_settings.game.hide_hit_effect,
        hit_effect_follow_game_time: editor_settings.game.hit_effect_follow_game_time,
        name: meta.name.clone(),
        level: meta.level.clone(),
    });
}

fn update_line_tint_system(
    mut query: Query<(&mut Sprite, Entity), With<Line>>,
    selected_line: Res<SelectedLine>,
    editor_settings: Res<Persistent<EditorSettings>>,
) {
    if !editor_settings.general.highlight_selected_line {
        return;
    }
    for (mut sprite, entity) in &mut query {
        if entity == selected_line.0 {
            sprite.color = bevy::color::palettes::css::LIMEGREEN
                .with_alpha(sprite.color.alpha())
                .into();
        }
    }
}

#[derive(Debug, Component)]
struct AnchorMarker;

fn create_anchor_marker_observer(add: On<Add<Line>>, mut commands: Commands) {
    let shape = shapes::Circle {
        radius: 4.0,
        ..default()
    };

    commands.entity(add.entity).with_children(|p| {
        p.spawn((
            AnchorMarker,
            ShapeBuilder::with(&shape)
                .fill(Color::WHITE)
                .stroke(Stroke::color(bevy::color::palettes::css::LIMEGREEN))
                .build(),
        ));
    });
}

fn update_anchor_marker_system(
    mut query: Query<(&mut Visibility, &ChildOf), With<AnchorMarker>>,
    line_query: Query<&Sprite>,
    editor_settings: Res<Persistent<EditorSettings>>,
) {
    for (mut visibility, child_of) in &mut query {
        if let Ok(sprite) = line_query.get(child_of.parent()) {
            *visibility = match editor_settings.general.show_line_anchor {
                ShowLineAnchorOption::Never => Visibility::Hidden,
                ShowLineAnchorOption::Always => Visibility::Inherited,
                ShowLineAnchorOption::Visible => {
                    if sprite.color.alpha() > 0.0 {
                        Visibility::Visible
                    } else {
                        Visibility::Hidden
                    }
                }
            };
        }
    }
}
