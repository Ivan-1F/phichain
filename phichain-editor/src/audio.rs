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

/// How fast a smoothed seek closes the distance to its target, 16.7% per frame at 60 fps
const SMOOTH_SEEK_DECAY_RATE: f32 = 11.0;

/// A smoothed seek closer than this to its target arrives
const SMOOTH_SEEK_ARRIVAL_SECS: f32 = 1e-4;

/// The relative seek in progress
///
/// While paused with timeline smooth seeking enabled, the shown time moves towards the target over a few frames and the audio seeks once it arrives. Otherwise it arrives in the frame it is requested.
#[derive(Resource, Default)]
struct PendingSeek(Option<SmoothSeek>);

struct SmoothSeek {
    target: f32,
    /// Smoothed instead of the shown time, so it keeps its precision as it approaches zero
    remaining: f32,
}

pub struct AudioPlugin;

impl Plugin for AudioPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PendingSeek>()
            .add_plugins(bevy_kira_audio::AudioPlugin)
            .add_systems(
                Update,
                (
                    (
                        handle_seek_system,
                        handle_seek_to_system,
                        update_seek_system,
                    )
                        .chain(),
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

/// Accumulates relative seeks into [`PendingSeek`], clamped to the audio
fn handle_seek_system(
    mut events: MessageReader<Seek>,
    timing: Res<Timing>,
    audio_duration: Res<AudioDuration>,
    mut pending: ResMut<PendingSeek>,
) {
    let max_time = audio_duration.0.as_secs_f32();
    for Seek(delta) in events.read() {
        let seek = pending.0.get_or_insert(SmoothSeek {
            target: timing.now(),
            remaining: 0.0,
        });
        let target = (seek.target + delta).clamp(0.0, max_time);
        seek.remaining += target - seek.target;
        seek.target = target;
    }
}

/// Seeks immediately, dropping any pending relative seek
fn handle_seek_to_system(
    handle: Res<InstanceHandle>,
    mut audio_instances: ResMut<Assets<AudioInstance>>,
    mut events: MessageReader<SeekTo>,
    mut pending: ResMut<PendingSeek>,
    audio_duration: Res<AudioDuration>,

    mut timing: ResMut<Timing>,
) {
    let max_time = audio_duration.0.as_secs_f32();
    for event in events.read() {
        let target = event.0.clamp(0.0, max_time);
        timing.seek_to(target);
        if let Some(mut instance) = audio_instances.get_mut(&handle.0) {
            instance.seek_to(target.into());
        }
        pending.0 = None;
    }
}

/// Moves [`Timing`] towards the [`PendingSeek`] target, and seeks the audio when it arrives
fn update_seek_system(
    handle: Res<InstanceHandle>,
    paused: Res<Paused>,
    time: Res<Time>,
    settings: Res<Persistent<EditorSettings>>,

    mut audio_instances: ResMut<Assets<AudioInstance>>,
    mut pending: ResMut<PendingSeek>,
    mut timing: ResMut<Timing>,
) {
    let Some(seek) = &mut pending.0 else {
        return;
    };
    if paused.0 && settings.general.timeline_smooth_seeking {
        seek.remaining
            .smooth_nudge(&0.0, SMOOTH_SEEK_DECAY_RATE, time.delta_secs());
        if seek.remaining.abs() > SMOOTH_SEEK_ARRIVAL_SECS {
            timing.seek_to(seek.target - seek.remaining);
            return;
        }
    }
    timing.seek_to(seek.target);
    if let Some(mut instance) = audio_instances.get_mut(&handle.0) {
        instance.seek_to(seek.target.into());
    }
    pending.0 = None;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn seek_schedule() -> Schedule {
        let mut schedule = Schedule::default();
        schedule.add_systems(
            (
                handle_seek_system,
                handle_seek_to_system,
                update_seek_system,
            )
                .chain(),
        );
        schedule
    }

    fn world(settings_dir: &std::path::Path) -> World {
        let mut world = World::new();
        world.insert_resource(
            Persistent::<EditorSettings>::builder()
                .name("Editor Settings")
                .format(StorageFormat::Yaml)
                .path(settings_dir.join("settings.yml"))
                .default(EditorSettings::default())
                .build()
                .unwrap(),
        );
        world.insert_resource(Time::<()>::default());
        world.insert_resource(Paused(true));
        world.insert_resource(Timing::new());
        world.insert_resource(AudioDuration(Duration::from_secs(60)));
        world.insert_resource(InstanceHandle(Handle::default()));
        world.init_resource::<Assets<AudioInstance>>();
        world.init_resource::<PendingSeek>();
        world.init_resource::<Messages<Seek>>();
        world.init_resource::<Messages<SeekTo>>();
        world
    }

    fn frame(world: &mut World, schedule: &mut Schedule) -> f32 {
        world
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(1.0 / 60.0));
        schedule.run(world);
        world.resource_mut::<Messages<Seek>>().update();
        world.resource_mut::<Messages<SeekTo>>().update();
        world.resource::<Timing>().now()
    }

    fn settle(world: &mut World, schedule: &mut Schedule) -> f32 {
        for _ in 0..120 {
            frame(world, schedule);
        }
        assert!(world.resource::<PendingSeek>().0.is_none());
        world.resource::<Timing>().now()
    }

    #[test]
    fn smoothed_seek_moves_gradually_and_arrives() {
        let dir = tempfile::tempdir().unwrap();
        let mut world = world(dir.path());
        let mut schedule = seek_schedule();
        world.write_message(Seek(1.0));
        let first = frame(&mut world, &mut schedule);
        assert!(0.0 < first && first < 1.0);
        assert_eq!(settle(&mut world, &mut schedule), 1.0);
    }

    #[test]
    fn seeking_back_after_overshooting_the_end_responds_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut world = world(dir.path());
        let mut schedule = seek_schedule();
        world.write_message(Seek(100.0));
        world.write_message(Seek(-1.0));
        assert_eq!(settle(&mut world, &mut schedule), 59.0);
    }

    #[test]
    fn seek_to_drops_the_pending_seek() {
        let dir = tempfile::tempdir().unwrap();
        let mut world = world(dir.path());
        let mut schedule = seek_schedule();
        world.write_message(SeekTo(10.0));
        frame(&mut world, &mut schedule);
        world.write_message(Seek(-1.0));
        frame(&mut world, &mut schedule);
        world.write_message(SeekTo(5.0));
        assert_eq!(settle(&mut world, &mut schedule), 5.0);
    }
}
