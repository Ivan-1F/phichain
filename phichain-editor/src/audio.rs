use crate::settings::EditorSettings;
use bevy::prelude::*;
use bevy_kira_audio::prelude::*;
use bevy_persistent::prelude::*;
use phichain_chart::project::Project;
use phichain_game::audio::{AudioDuration, InstanceHandle};
use phichain_game::Paused;

pub struct AudioPlugin;

impl Plugin for AudioPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(bevy_kira_audio::AudioPlugin)
            .add_systems(
                Update,
                (update_volume_system, update_playback_rate_system).run_if(
                    resource_exists::<Project>
                        .and_then(resource_exists::<InstanceHandle>)
                        .and_then(resource_exists::<AudioDuration>),
                ),
            )
            .add_systems(
                Last,
                sync_playback_state_system.run_if(
                    resource_exists::<Project>
                        .and_then(resource_exists::<InstanceHandle>)
                        .and_then(resource_exists::<AudioDuration>),
                ),
            );
    }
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
