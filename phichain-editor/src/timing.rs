use crate::action::ActionRegistrationExt;
use crate::hotkey::{Hotkey, HotkeyContext, HotkeyExt};
use crate::identifier::{Identifier, IntoIdentifier};
use crate::project::project_loaded;
use crate::settings::EditorSettings;
use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use bevy_kira_audio::AudioInstance;
use bevy_persistent::Persistent;
use phichain_chart::offset::Offset;
use phichain_game::audio::InstanceHandle;

/// Represents the current time in seconds
#[derive(Resource)]
pub struct ChartTime(pub f32);

/// While present, chart time runs on Bevy's clock alone, without syncing to the audio position
#[derive(Resource)]
pub struct NoAudioSync;

/// Represents if the editor is paused
#[derive(Resource)]
pub struct Paused(pub bool);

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
        app.insert_resource(ChartTime(0.0))
            .insert_resource(Paused(true))
            .add_message::<Seek>()
            .add_message::<SeekTo>()
            .add_hotkey(
                TimingHotkeys::Backward,
                Hotkey::new(KeyCode::BracketLeft, vec![]),
            )
            .add_hotkey(
                TimingHotkeys::Forward,
                Hotkey::new(KeyCode::BracketRight, vec![]),
            )
            .add_systems(Update, progress_control_system.run_if(project_loaded()))
            .add_systems(Update, forward_seek_request_system.run_if(project_loaded()))
            .add_systems(
                Update,
                forward_pause_toggle_request_system.run_if(project_loaded()),
            )
            .insert_resource(Timing::new())
            .add_systems(
                PreUpdate,
                update_time_system
                    .run_if(project_loaded().and_then(resource_exists::<InstanceHandle>)),
            )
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

/// Controls global editor timing
///
/// Credits:
///
/// - https://mivik.moe/2023/research/sasa
/// - https://github.com/TeamFlos/phira/blob/main/prpr/src/time.rs
#[derive(Debug, Clone, Resource)]
pub struct Timing {
    start_time: f32,
    pause_time: Option<f32>,

    real_time: f32,

    speed: f32,
    wait: f32,
}

impl Timing {
    pub fn new() -> Self {
        Self {
            start_time: 0.0,
            pause_time: Some(0.0),

            real_time: 0.0,

            speed: 1.0,
            wait: f32::NEG_INFINITY,
        }
    }

    pub fn wait(&mut self) {
        self.wait = self.real_time + 0.1;
    }

    #[allow(dead_code)]
    pub fn dont_wait(&mut self) {
        self.wait = f32::NEG_INFINITY;
    }

    #[must_use]
    pub fn now(&self) -> f32 {
        (self.pause_time.unwrap_or(self.real_time) - self.start_time) * self.speed
    }

    /// Advance to `real_time`, drifting towards `music_time` when given
    pub fn update(&mut self, real_time: f32, music_time: Option<f32>) {
        self.real_time = real_time;
        let Some(music_time) = music_time else {
            return;
        };
        if self.real_time > self.wait && self.pause_time.is_none() {
            self.start_time -= (music_time - self.now()) * 3e-3;
        }
    }

    #[allow(dead_code)]
    #[must_use]
    pub fn paused(&self) -> bool {
        self.pause_time.is_some()
    }

    pub fn pause(&mut self) {
        self.pause_time = Some(self.real_time);
    }

    pub fn resume(&mut self) {
        self.start_time += self.real_time - self.pause_time.take().unwrap();
        self.wait();
    }

    pub fn seek_to(&mut self, pos: f32) {
        self.start_time = self.pause_time.unwrap_or(self.real_time) - pos / self.speed;
        self.wait();
    }

    pub fn set_speed(&mut self, new_speed: f32) {
        let old_speed = self.speed;

        let t = self.pause_time.unwrap_or(self.real_time);

        self.start_time = t - (t - self.start_time) * old_speed / new_speed;

        self.speed = new_speed;

        self.wait();
    }
}

/// Update [`phichain_game::ChartTime`] (for `phichain-game`) and [`ChartTime`] (for `phichain-editor`) with [`Timing`]
///
/// This will run on [`PreUpdate`], before [`phichain_game::GameSet`]
pub fn update_time_system(
    mut timing: ResMut<Timing>,
    time: Res<Time>,
    settings: Res<Persistent<EditorSettings>>,
    mut audio_instances: ResMut<Assets<AudioInstance>>,
    handle: Res<InstanceHandle>,
    offset: Single<&Offset>,

    mut chart_time: ResMut<ChartTime>,
    mut game_time: ResMut<phichain_game::ChartTime>,
    no_audio_sync: Option<Res<NoAudioSync>>,
) {
    timing.set_speed(settings.audio.playback_rate);

    if let Some(instance) = audio_instances.get_mut(&handle.0) {
        let music_time = no_audio_sync
            .is_none()
            .then(|| instance.state().position().unwrap_or_default() as f32);
        timing.update(time.elapsed_secs(), music_time);

        let now = timing.now() - offset.0 / 1000.0;

        chart_time.0 = now;
        game_time.0 = now;
    }
}
