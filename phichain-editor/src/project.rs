use bevy::log::warn;
use bevy::prelude::{
    resource_exists, App, Assets, Commands, Entity, IntoScheduleConfigs, IntoSystem, KeyCode,
    Message, MessageReader, MessageWriter, Mut, On, Plugin, PreUpdate, Query, Res, ResMut, Result,
    Single, SystemCondition, Update, With, World,
};

use crate::action::ActionRegistrationExt;
use crate::editing::history::EditorHistory;
use crate::hotkey::modifier::Modifier;
use crate::hotkey::Hotkey;
use crate::notification::{ToastsExt, ToastsStorage};
use crate::recent_projects::{PersistentRecentProjectsExt, RecentProject, RecentProjects};
use crate::telemetry::PushTelemetry;
use crate::waveform;
use bevy::ecs::system::SystemState;
use bevy_kira_audio::AudioSource;
use bevy_persistent::Persistent;
use phichain_chart::line::Line;
use phichain_chart::project::OpenProjectError;
pub use phichain_chart::project::{Project, ProjectMeta};
use phichain_game::audio::LoadAudioError;
use phichain_game::loader::nonblocking::{LoadProjectError, ProjectLoadingResult};
use phichain_game::serialization::{serialize_chart, SerializeChartParam, SerializeLineParam};
use serde_json::json;
use std::path::PathBuf;

/// A [SystemCondition] represents the project is loaded
pub fn project_loaded() -> impl SystemCondition<()> {
    IntoSystem::into_system(resource_exists::<Project>)
}

/// A [SystemCondition] represents the project is not loaded
pub fn project_not_loaded() -> impl SystemCondition<()> {
    IntoSystem::into_system(resource_exists::<Project>.map(|x| !x))
}

pub struct ProjectPlugin;

impl Plugin for ProjectPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<LoadProject>()
            .add_systems(Update, load_project_system.run_if(project_not_loaded()))
            .add_systems(Update, waveform::poll_waveform_system)
            .add_message::<UnloadProject>()
            .add_systems(PreUpdate, unload_project_system.run_if(project_loaded()))
            .add_observer(project_loading_result_observer)
            .add_action(
                "phichain.save_project",
                save_project_system,
                Some(Hotkey::new(KeyCode::KeyS, vec![Modifier::Control])),
            )
            .add_action(
                "phichain.close_project",
                |mut events: MessageWriter<UnloadProject>| {
                    events.write(UnloadProject);

                    Ok(())
                },
                Some(Hotkey::new(KeyCode::KeyW, vec![Modifier::Control])),
            )
            .add_heavy_action(
                "phichain.open_in_file_manager",
                |project: Res<Project>| {
                    let _ = open::that(project.root());

                    Ok(())
                },
                None,
            );
    }
}

fn save_project_system(world: &mut World) -> Result {
    use bevy::ecs::system::RunSystemOnce;
    world.resource_scope(|world, mut history: Mut<EditorHistory>| history.finish_gesture(world));
    world
        .run_system_once::<_, Result, _>(write_project_system)
        .expect("save system parameters must be available")?;
    Ok(())
}

fn write_project_system(
    project: Res<Project>,
    meta: Single<&ProjectMeta>,
    mut toasts: ResMut<ToastsStorage>,
    mut history: ResMut<EditorHistory>,

    chart_params: SerializeChartParam,
    line_params: SerializeLineParam,
) -> Result {
    let result = (|| -> anyhow::Result<()> {
        let chart = serialize_chart(chart_params, line_params);
        let chart_string = serde_json::to_string(&chart)?;
        let meta_string = serde_json::to_string(*meta)?;
        std::fs::write(project.chart_path(), chart_string)?;
        std::fs::write(project.meta_path(), meta_string)?;
        Ok(())
    })();

    match result {
        Ok(_) => {
            toasts.success(t!("project.save.succeed"));
            history.set_saved();
        }
        Err(error) => {
            toasts.error(t!("project.save.failed", error = error));
        }
    }

    Ok(())
}

#[derive(Message, Debug)]
pub struct LoadProject(pub PathBuf);

/// Load a project into the editor
///
/// This function will use [`phichain_game::load_project`] to load core game components and resources to the world
///
/// After [`phichain_game::load_project`] is executed successfully, this function will load editor-specific resources:
///
/// - [crate::selection::SelectedLine] will be inserted into the world
/// - Audio playback resources ([phichain_game::audio::InstanceHandle], [phichain_game::audio::AudioDuration] and [phichain_game::audio::AudioAssetId]) will be inserted into the world
/// - After all resources and entities above are added, [Project] will be inserted into the world,
///   indicating the editor is now in editing mode: all systems with run condition [`project_loaded`] will start working
fn load_project_system(
    mut commands: Commands,
    mut events: MessageReader<LoadProject>,
    mut toasts: ResMut<ToastsStorage>,
) {
    if events.len() > 1 {
        warn!("Multiple projects are requested, ignoring previous ones");
    }

    if let Some(event) = events.read().last() {
        commands.insert_resource(crate::bench::ProjectLoadStart(std::time::Instant::now()));

        match Project::open(event.0.clone()) {
            Ok(project) => {
                phichain_game::loader::nonblocking::load_project(&project, &mut commands);
                // results will be handled in `handle_project_loading_result_system`
            }
            Err(error) => {
                let message = match error {
                    OpenProjectError::MissingFile(file) => {
                        t!("error.open_project.missing_file", file = file)
                    }
                };
                toasts.error(format!("{}: {}", t!("error.open_project.label"), message));
            }
        }
    }

    events.clear();
}

fn project_loading_result_observer(
    event: On<ProjectLoadingResult>,

    mut commands: Commands,
    meta: Query<&ProjectMeta>,
    mut recent_projects: ResMut<Persistent<RecentProjects>>,
    mut telemetry: MessageWriter<PushTelemetry>,
    mut toasts: ResMut<ToastsStorage>,
) {
    let data = event.event();

    match &data.0 {
        Ok(data) => {
            telemetry.write(PushTelemetry::new(
                "phichain.editor.project.loaded",
                json!({ "duration": data.duration.as_millis() }),
            ));
            let meta = meta
                .single()
                .expect("the loader spawns the project entity before triggering the result");
            recent_projects.push(RecentProject::new(
                meta.name.clone(),
                data.project.root().to_path_buf(),
            ));

            commands.queue(|world: &mut World| {
                let mut query = world.query_filtered::<Entity, With<Line>>();
                if let Some(first) = query.iter(world).next() {
                    world.insert_resource(crate::selection::SelectedLine(first));
                }

                // Generate the waveform without blocking the editor.
                let audio_asset_id = world.resource::<phichain_game::audio::AudioAssetId>().0;
                let audio_assets = world.resource::<Assets<AudioSource>>();
                let source = audio_assets
                    .get(audio_asset_id)
                    .expect("Expected audio loaded in Assets<AudioSource>");
                let sound = source.sound.clone();
                waveform::start_generation(world, sound);
            });

            commands.insert_resource(data.project.clone());
            commands.queue(crate::editing::history::open_document);
        }
        Err(error) => {
            let message = match error {
                LoadProjectError::CannotOpenChart(error) => {
                    t!("error.load_project.cannot_open_chart", error = error)
                }
                LoadProjectError::InvalidChart(error) => {
                    t!("error.load_project.invalid_chart", error = error)
                }
                LoadProjectError::CannotOpenMeta(error) => {
                    t!("error.load_project.cannot_open_meta", error = error)
                }
                LoadProjectError::InvalidMeta(error) => {
                    t!("error.load_project.invalid_meta", error = error)
                }
                LoadProjectError::DuplicateId(id) => {
                    t!("error.load_project.duplicate_id", id = id)
                }
                LoadProjectError::MigrationFailed(error) => {
                    t!("error.load_project.migration_failed", error = error)
                }
                LoadProjectError::CannotLoadAudio(error) => {
                    let reason = match error {
                        LoadAudioError::UnknownFormat => t!("error.load_audio.unknown_format"),
                        LoadAudioError::UnsupportedFormat(format) => {
                            t!("error.load_audio.unsupported_format", format = format)
                        }
                        LoadAudioError::Io(io_error) => {
                            t!("error.load_audio.io", error = io_error)
                        }
                        LoadAudioError::Load(load_error) => {
                            t!("error.load_audio.load", error = load_error)
                        }
                    };

                    t!("error.load_project.cannot_load_audio", error = reason)
                }
            };

            toasts.error(message);
            telemetry.write(PushTelemetry::new(
                "phichain.editor.project.load.failed",
                json!({}),
            ));
        }
    }
}

#[derive(Message, Debug)]
pub struct UnloadProject;

/// Unload a project from the editor
fn unload_project_system(
    world: &mut World,
    params: &mut SystemState<MessageReader<UnloadProject>>,
) -> Result {
    let mut events = params.get_mut(world)?;
    if !events.is_empty() {
        events.clear();

        crate::editing::history::close_document(world);

        // remove the project first to stop all systems
        world.remove_resource::<Project>();

        phichain_game::audio::unload_audio(world);
        waveform::clear(world);
        phichain_game::loader::unload(world);
        world.remove_resource::<crate::selection::SelectedLine>();

        // reset editor timing
        use crate::timing::Timing;
        world.resource_mut::<phichain_game::ChartTime>().0 = 0.0;
        world.resource_mut::<Timing>().seek_to(0.0);
    }
    Ok(())
}
