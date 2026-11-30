use crate::action::ActionRegistrationExt;
use crate::hotkey::{Hotkey, HotkeyContext, HotkeyExt};
use crate::identifier::{Identifier, IntoIdentifier};
use crate::settings::EditorSettings;
use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use bevy_kira_audio::AudioInstance;
use bevy_persistent::Persistent;
use phichain_chart::offset::Offset;
use phichain_chart::project::Project;
use phichain_game::audio::{AudioDuration, InstanceHandle};
use phichain_game::{ChartTime, Paused};

mod clock;
mod seek;

pub use clock::Timing;
use seek::{handle_seek_system, handle_seek_to_system, update_seek_system, PendingSeek};

/// While present, chart time runs on the real clock alone, without following the audio position
#[derive(Resource)]
pub struct NoAudioSync;

/// Pause the chart
#[derive(Event, Default)]
pub struct Pause;

/// Resume the chart
#[derive(Event, Default)]
pub struct Resume;

/// Seek the chart by certain delta
#[derive(Message, Default)]
pub struct Seek(pub f32);

/// Seek the chart to certain point
#[derive(Message, Default)]
pub struct SeekTo(pub f32);

pub enum TimingHotkeys {
    Forward,
    Backward,
}

impl IntoIdentifier for TimingHotkeys {
    fn into_identifier(self) -> Identifier {
        match self {
            TimingHotkeys::Forward => "phichain.forward".into(),
            TimingHotkeys::Backward => "phichain.backward".into(),
        }
    }
}

pub struct TimingPlugin;

impl Plugin for TimingPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Seek>()
            .add_message::<SeekTo>()
            .add_hotkey(
                TimingHotkeys::Backward,
                Hotkey::new(KeyCode::BracketLeft, vec![]),
            )
            .add_hotkey(
                TimingHotkeys::Forward,
                Hotkey::new(KeyCode::BracketRight, vec![]),
            )
            .add_systems(
                Update,
                progress_control_system.run_if(resource_exists::<Project>),
            )
            .add_systems(
                Update,
                forward_seek_request_system.run_if(resource_exists::<Project>),
            )
            .add_systems(
                Update,
                forward_pause_toggle_request_system.run_if(resource_exists::<Project>),
            )
            .insert_resource(Timing::new())
            .init_resource::<PendingSeek>()
            .add_systems(
                PreUpdate,
                (
                    handle_seek_system,
                    handle_seek_to_system,
                    update_seek_system,
                    update_time_system,
                    auto_pause_at_end_system,
                )
                    .chain()
                    .distributive_run_if(resource_exists::<Project>)
                    .distributive_run_if(resource_exists::<InstanceHandle>)
                    .distributive_run_if(resource_exists::<AudioDuration>),
            )
            .add_observer(pause_observer)
            .add_observer(resume_observer)
            .add_action(
                "phichain.pause_resume",
                toggle_system,
                Some(Hotkey::new(KeyCode::Space, vec![])),
            );
    }
}

fn toggle_system(mut commands: Commands, paused: Res<Paused>) -> Result {
    if paused.0 {
        commands.trigger(Resume);
    } else {
        commands.trigger(Pause);
    }

    Ok(())
}

/// Returns true when a floating egui window (rather than a background panel) is under
/// the cursor, so in-game UI interactions can be ignored.
///
/// We can't use [`bevy_egui::input::EguiWantsInput::wants_pointer_input`] here because
/// panels like the game tab are also egui areas; hovering them would wrongly return true.
fn pointer_over_floating_egui(contexts: &mut EguiContexts) -> bool {
    contexts
        .ctx_mut()
        .ok()
        .and_then(|ctx| {
            let pos = ctx.input(|i| i.pointer.hover_pos())?;
            ctx.layer_id_at(pos)
                .map(|layer| layer.order >= egui::Order::Middle)
        })
        .unwrap_or(false)
}

/// Bridge in-game UI seek requests (e.g. from the progress bar) to the editor's [`SeekTo`].
fn forward_seek_request_system(
    mut incoming: MessageReader<phichain_game::SeekRequest>,
    mut seek_to: MessageWriter<SeekTo>,
    mut contexts: EguiContexts,
) {
    if pointer_over_floating_egui(&mut contexts) {
        incoming.clear();
        return;
    }
    for event in incoming.read() {
        seek_to.write(SeekTo(event.0));
    }
}

/// Bridge in-game UI pause toggle requests (e.g. from the pause button) to [`Pause`]/[`Resume`].
fn forward_pause_toggle_request_system(
    mut incoming: MessageReader<phichain_game::PauseToggleRequest>,
    paused: Res<Paused>,
    mut commands: Commands,
    mut contexts: EguiContexts,
) {
    if pointer_over_floating_egui(&mut contexts) {
        incoming.clear();
        return;
    }
    let has_request = incoming.read().next().is_some();
    incoming.clear();
    if !has_request {
        return;
    }
    if paused.0 {
        commands.trigger(Resume);
    } else {
        commands.trigger(Pause);
    }
}

/// Seconds of chart time per second of holding the forward or backward hotkey
const HOTKEY_SEEK_SPEED: f32 = 1.2;

/// Hold the forward or backward hotkey to move the progress
fn progress_control_system(
    hotkey: HotkeyContext,
    time: Res<Time>,
    mut events: MessageWriter<Seek>,
) {
    let delta = HOTKEY_SEEK_SPEED * time.delta_secs();
    if hotkey.pressed(TimingHotkeys::Backward) {
        events.write(Seek(-delta));
    }
    if hotkey.pressed(TimingHotkeys::Forward) {
        events.write(Seek(delta));
    }
}

/// Update [`ChartTime`] with [`Timing`]
fn update_time_system(
    mut timing: ResMut<Timing>,
    time: Res<Time<Real>>,
    settings: Res<Persistent<EditorSettings>>,
    mut audio_instances: ResMut<Assets<AudioInstance>>,
    handle: Res<InstanceHandle>,
    offset: Single<&Offset>,

    mut chart_time: ResMut<ChartTime>,
    no_audio_sync: Option<Res<NoAudioSync>>,
) {
    timing.set_speed(settings.audio.playback_rate);

    if let Some(instance) = audio_instances.get_mut(&handle.0) {
        let music_time = no_audio_sync
            .is_none()
            .then(|| instance.state().position().unwrap_or_default() as f32);
        timing.update(time.elapsed_secs_f64(), music_time);

        let now = timing.now() - offset.0 / 1000.0;

        chart_time.0 = now;
    }
}

fn pause_observer(_: On<Pause>, mut paused: ResMut<Paused>, mut timing: ResMut<Timing>) {
    paused.0 = true;
    timing.pause();
}

fn resume_observer(_: On<Resume>, mut paused: ResMut<Paused>, mut timing: ResMut<Timing>) {
    paused.0 = false;
    timing.resume();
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

/// Puts the time state back to how it is before any project is opened
pub fn reset(world: &mut World) {
    world.insert_resource(Timing::new());
    world.insert_resource(PendingSeek::default());
    world.insert_resource(Paused(true));
    world.insert_resource(ChartTime(0.0));
}
