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
use phichain_game::{ChartTime, Paused};

/// While present, chart time runs on Bevy's clock alone, without syncing to the audio position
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

/// Half-life of the clock's error against the music position
const DRIFT_HALF_LIFE_SECS: f64 = 3.85;

/// A larger error means the music position is not following the clock, such as when the looped audio wraps around at the end, so it is ignored
const MAX_DRIFT_SECS: f64 = 0.1;

/// After a seek, a resume or a speed change, the audio still reports its old position for a while
const IGNORE_MUSIC_SECS: f64 = 0.1;

/// The editor's music clock
///
/// The audio reports its position once per audio buffer, which looks choppy when drawn every frame. The clock advances on the real clock instead and slowly follows the reported position.
///
/// Credits:
///
/// - https://mivik.moe/2023/research/sasa
/// - https://github.com/TeamFlos/phira/blob/main/prpr/src/time.rs
/// - https://github.com/ppy/osu-framework/blob/master/osu.Framework/Timing/InterpolatingFramedClock.cs
#[derive(Debug, Clone, Resource)]
pub struct Timing {
    /// Real time at which the music would be at zero
    start: f64,
    paused_at: Option<f64>,
    real_time: f64,
    speed: f64,
    ignore_music_until: f64,
}

impl Timing {
    pub fn new() -> Self {
        Self {
            start: 0.0,
            paused_at: Some(0.0),
            real_time: 0.0,
            speed: 1.0,
            ignore_music_until: f64::NEG_INFINITY,
        }
    }

    #[must_use]
    pub fn now(&self) -> f32 {
        self.position() as f32
    }

    fn position(&self) -> f64 {
        (self.paused_at.unwrap_or(self.real_time) - self.start) * self.speed
    }

    /// Advance to `real_time`, following `music_time` when given
    pub fn update(&mut self, real_time: f64, music_time: Option<f32>) {
        let delta = real_time - self.real_time;
        self.real_time = real_time;
        let Some(music_time) = music_time else {
            return;
        };
        if self.paused_at.is_some() || real_time < self.ignore_music_until {
            return;
        }
        let error = f64::from(music_time) - self.position();
        if error.abs() > MAX_DRIFT_SECS {
            return;
        }
        let correction = error * (1.0 - 0.5_f64.powf(delta / DRIFT_HALF_LIFE_SECS));
        self.start -= correction / self.speed;
    }

    pub fn pause(&mut self) {
        self.paused_at.get_or_insert(self.real_time);
    }

    pub fn resume(&mut self) {
        if let Some(paused_at) = self.paused_at.take() {
            self.start += self.real_time - paused_at;
            self.ignore_music();
        }
    }

    pub fn seek_to(&mut self, position: f32) {
        self.place_at(f64::from(position));
    }

    pub fn set_speed(&mut self, speed: f32) {
        let speed = f64::from(speed);
        if speed == self.speed {
            return;
        }
        let position = self.position();
        self.speed = speed;
        self.place_at(position);
    }

    fn place_at(&mut self, position: f64) {
        self.start = self.paused_at.unwrap_or(self.real_time) - position / self.speed;
        self.ignore_music();
    }

    fn ignore_music(&mut self) {
        self.ignore_music_until = self.real_time + IGNORE_MUSIC_SECS;
    }
}

/// Update [`ChartTime`] with [`Timing`]
///
/// This will run on [`PreUpdate`], before [`phichain_game::GameSet`]
pub fn update_time_system(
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

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f64 = 1.0 / 60.0;

    #[test]
    fn clock_runs_only_while_playing_and_keeps_its_position_across_speed_changes() {
        let mut timing = Timing::new();
        timing.update(1.0, None);
        assert_eq!(timing.now(), 0.0);
        timing.resume();
        timing.resume();
        timing.update(2.0, None);
        assert_eq!(timing.now(), 1.0);
        timing.set_speed(2.0);
        assert_eq!(timing.now(), 1.0);
        timing.update(3.0, None);
        assert_eq!(timing.now(), 3.0);
        timing.pause();
        timing.pause();
        timing.update(4.0, None);
        assert_eq!(timing.now(), 3.0);
    }

    /// Plays for `secs` at `fps` with the music `music_ahead` seconds ahead of the clock's own time, returning the remaining error
    fn drift_after(secs: f64, fps: f64, music_ahead: f64) -> f64 {
        let mut timing = Timing::new();
        timing.resume();
        let mut real_time = 1.0;
        timing.update(real_time, None);
        let start = timing.position() - real_time;
        while real_time < 1.0 + secs {
            real_time += 1.0 / fps;
            timing.update(real_time, Some((start + real_time + music_ahead) as f32));
        }
        start + real_time + music_ahead - timing.position()
    }

    #[test]
    fn clock_follows_the_music_at_the_same_pace_at_any_frame_rate() {
        let at_60 = drift_after(IGNORE_MUSIC_SECS + DRIFT_HALF_LIFE_SECS, 60.0, 0.05);
        let at_240 = drift_after(IGNORE_MUSIC_SECS + DRIFT_HALF_LIFE_SECS, 240.0, 0.05);
        assert!((at_60 - 0.025).abs() < 1e-3, "{at_60}");
        assert!((at_60 - at_240).abs() < 1e-3, "{at_60} {at_240}");
    }

    #[test]
    fn clock_ignores_the_music_right_after_a_seek_and_when_far_off() {
        let mut timing = Timing::new();
        timing.resume();
        timing.update(1.0, None);
        timing.seek_to(100.0);
        timing.update(1.0 + FRAME, Some(100.05));
        assert_eq!(timing.position(), 100.0 + FRAME);
        timing.update(2.0, Some(0.0));
        assert_eq!(timing.position(), 101.0);
    }
}
