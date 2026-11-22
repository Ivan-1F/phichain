use crate::settings::EditorSettings;
use crate::timing::{SeekTo, Timing};
use crate::{
    project::project_loaded,
    timing::{Pause, Paused, Resume, Seek},
};
use bevy::prelude::*;
use bevy_kira_audio::prelude::*;
use bevy_persistent::prelude::*;
use phichain_game::audio::{AudioDuration, InstanceHandle};

/// Accumulated time delta (in seconds) for pending seek operations
///
/// When timeline_smooth_seeking is enabled, the delta is applied gradually;
/// when disabled, it's applied immediately.
#[derive(Resource)]
pub struct SeekDeltaTime(f32);

pub struct AudioPlugin;

impl Plugin for AudioPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(SeekDeltaTime(0.0))
            .add_plugins(bevy_kira_audio::AudioPlugin)
            .add_systems(
                Update,
                (
                    handle_seek_system,
                    handle_seek_to_system,
                    update_seek_system,
                    update_volume_system,
                    update_playback_rate_system,
                    auto_pause_at_end_system,
                )
                    .run_if(
                        project_loaded()
                            .and_then(resource_exists::<InstanceHandle>)
                            .and_then(resource_exists::<AudioDuration>),
                    ),
            )
            .add_systems(
                Last,
                sync_playback_state_system.run_if(
                    project_loaded()
                        .and_then(resource_exists::<InstanceHandle>)
                        .and_then(resource_exists::<AudioDuration>),
                ),
            )
            .add_observer(pause_observer)
            .add_observer(resume_observer);
    }
}

// TODO: move this to separate plugin
fn pause_observer(
    _: On<Pause>,

    mut paused: ResMut<Paused>,
    mut game_paused: ResMut<phichain_game::Paused>,
    mut timing: ResMut<Timing>,
) {
    paused.0 = true;
    game_paused.0 = true;
    timing.pause();
}

fn resume_observer(
    _: On<Resume>,

    mut paused: ResMut<Paused>,
    mut game_paused: ResMut<phichain_game::Paused>,
    mut timing: ResMut<Timing>,
) {
    paused.0 = false;
    game_paused.0 = false;
    timing.resume();
}

/// Drive the audio instance's playback state from [`Paused`]
///
/// kira keeps only the latest pause and resume command each and always applies pause before resume,
/// so a pause sent right after a resume can be undone on the audio thread.
/// Sending a command only when the reported state disagrees ensures the previous one has been applied.
fn sync_playback_state_system(
    handle: Res<InstanceHandle>,
    paused: Res<Paused>,
    mut audio_instances: ResMut<Assets<AudioInstance>>,
) {
    let Some(state) = audio_instances.get(&handle.0).map(|i| i.state()) else {
        return;
    };
    let should_pause = match (paused.0, state) {
        (true, PlaybackState::Playing { .. } | PlaybackState::Resuming { .. }) => true,
        (false, PlaybackState::Paused { .. } | PlaybackState::Pausing { .. }) => false,
        _ => return,
    };
    let Some(mut instance) = audio_instances.get_mut(&handle.0) else {
        return;
    };
    if should_pause {
        instance.pause(AudioTween::default());
    } else {
        instance.resume(AudioTween::default());
    }
}

/// Apply accumulated [`SeekDeltaTime`] to [`Timing`] and the audio instance
fn update_seek_system(
    handle: Res<InstanceHandle>,
    paused: Res<Paused>,
    time: Res<Time>,
    settings: Res<Persistent<EditorSettings>>,
    audio_duration: Res<AudioDuration>,

    mut audio_instances: ResMut<Assets<AudioInstance>>,
    mut seek_delta_time: ResMut<SeekDeltaTime>,
    mut timing: ResMut<Timing>,
) {
    let max_time = audio_duration.0.as_secs_f32();
    let delta = time.delta_secs();
    let now = timing.now();
    let seek_delta = seek_delta_time.0 * delta * 10.;
    let new_time = (now + seek_delta).clamp(0.0, max_time);
    timing.seek_to(new_time);
    seek_delta_time.0 -= seek_delta;

    // Directly seek the audio instance if not paused or if smooth seeking is disabled
    if (!paused.0 || !settings.general.timeline_smooth_seeking) && seek_delta_time.0.abs() > 0.0 {
        let final_time = (timing.now() + seek_delta_time.0).clamp(0.0, max_time);
        timing.seek_to(final_time);
        if let Some(mut instance) = audio_instances.get_mut(&handle.0) {
            instance.seek_to(final_time as f64);
        }
        seek_delta_time.0 = 0.0;
    }
}

/// Accumulates relative seek deltas to [`SeekDeltaTime`]
///
/// No immediate seeking occurs here - all timing changes are processed by [`update_seek_system`]
fn handle_seek_system(
    mut events: MessageReader<Seek>,
    mut seek_target_time: ResMut<SeekDeltaTime>,
) {
    for event in events.read() {
        seek_target_time.0 += event.0;
    }
}

/// Handles absolute timeline position changes with immediate synchronization
fn handle_seek_to_system(
    handle: Res<InstanceHandle>,
    mut audio_instances: ResMut<Assets<AudioInstance>>,
    mut events: MessageReader<SeekTo>,
    mut seek_delta_time: ResMut<SeekDeltaTime>,
    audio_duration: Res<AudioDuration>,

    mut timing: ResMut<Timing>,
) {
    let max_time = audio_duration.0.as_secs_f32();

    if let Some(mut instance) = audio_instances.get_mut(&handle.0) {
        for event in events.read() {
            let target = event.0.clamp(0.0, max_time);
            instance.seek_to(target.into());
            timing.seek_to(target);
            if seek_delta_time.0 > 0.0 {
                seek_delta_time.0 = 0.0;
            }
        }
    }
}

fn update_volume_system(
    handle: Res<InstanceHandle>,
    mut audio_instances: ResMut<Assets<AudioInstance>>,
    settings: Res<Persistent<EditorSettings>>,
) {
    if let Some(mut instance) = audio_instances.get_mut(&handle.0) {
        instance.set_decibels(
            crate::utils::audio::amplitude_to_db(settings.audio.music_volume),
            AudioTween::default(),
        );
    }
}

fn update_playback_rate_system(
    handle: Res<InstanceHandle>,
    mut audio_instances: ResMut<Assets<AudioInstance>>,
    settings: Res<Persistent<EditorSettings>>,
) {
    if let Some(mut instance) = audio_instances.get_mut(&handle.0) {
        instance.set_playback_rate(settings.audio.playback_rate as f64, AudioTween::default());
    }
}

/// Auto-pause audio when it reaches the end
///
/// Since audio is set to loop mode to prevent entering terminal Stopped state,
/// we need to pause it when it reaches the end to prevent looping.
fn auto_pause_at_end_system(
    mut commands: Commands,

    audio_duration: Res<AudioDuration>,
    paused: Res<Paused>,
    timing: Res<Timing>,
) {
    if paused.0 {
        return;
    }

    let max_time = audio_duration.0.as_secs_f32();

    if timing.now() >= max_time {
        commands.trigger(Pause);
    }
}
