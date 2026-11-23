//! Phichain offscreen video renderer.
//!
//! Pipeline:
//!   1. Game logic runs headlessly with `ChartTime` stepped one video-frame
//!      at a time.
//!   2. A 2D camera renders each frame into an offscreen GPU texture.
//!   3. Bevy's built-in `Readback` component copies that texture back to the
//!      CPU each frame, firing `ReadbackComplete`.
//!   4. The observer in `encoder` feeds the bytes into an ffmpeg subprocess
//!      which encodes the mp4 on the side.

mod args;
mod audio;
mod encoder;
mod respack;
mod telemetry;
mod utils;

use crate::args::Args;
use crate::encoder::{ensure_ffmpeg_available, on_frame_ready, update_chart_time, Encoder};
use crate::respack::RespackPlugin;
use bevy::app::{AppExit, ScheduleRunnerPlugin};
use bevy::camera::RenderTarget;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::log::LogPlugin;
use bevy::prelude::*;
use bevy::render::gpu_readback::Readback;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::renderer::RenderAdapterInfo;
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use bevy_kira_audio::AudioPlugin;
use clap::Parser;
use phichain_assets::AssetsPlugin;
use phichain_chart::metrics::ChartMetrics;
use phichain_chart::project::Project;
use phichain_game::audio::AudioDuration;
use phichain_game::{GameConfig, GamePlugin, GameSet, GameViewport, Paused};
use phichain_i18n::locale;
use rust_i18n::t;
use std::time::{Duration, Instant};

rust_i18n::i18n!("locales", fallback = "en-US");

fn main() -> AppExit {
    if phichain_telemetry::handle_subcommand() {
        return AppExit::Success;
    }

    phichain_assets::setup_assets();
    rust_i18n::set_locale(&locale());

    let args = Args::parse();

    if let Err(err) = ensure_ffmpeg_available() {
        eprintln!("{}", t!("cli.error.ffmpeg_missing", error = err));
        std::process::exit(1);
    }

    let no_telemetry = args.no_telemetry;
    let telemetry = telemetry::Shared::new(&args);
    let started = Instant::now();

    let exit = App::new()
        .configure_sets(Update, GameSet)
        .insert_resource(ClearColor(Color::srgb_u8(0, 0, 0)))
        .insert_resource(args)
        .insert_resource(telemetry.clone())
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .set(LogPlugin {
                    filter: "warn,phichain_renderer=info,bevy_render::gpu_readback=error"
                        .to_string(),
                    level: bevy::log::Level::DEBUG,
                    ..default()
                })
                // WinitPlugin will panic in environments without a display server.
                .disable::<WinitPlugin>(),
        )
        // offline rendering: run the loop as fast as possible.
        .add_plugins(ScheduleRunnerPlugin::run_loop(Duration::ZERO))
        .add_plugins(AudioPlugin)
        .add_plugins(AssetsPlugin)
        .add_plugins(RespackPlugin)
        .add_plugins(GamePlugin)
        .add_systems(Update, update_chart_time.before(GameSet))
        .add_systems(Startup, setup)
        .run();

    if exit.is_success() {
        info!(
            "{}",
            t!(
                "cli.status.completed",
                elapsed = format!("{:.2}", started.elapsed().as_secs_f64())
            )
        );
    }

    if !no_telemetry {
        telemetry::report(&telemetry, exit.clone());
    }

    exit
}

fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut viewport: ResMut<GameViewport>,
    mut paused: ResMut<Paused>,
    mut game_config: ResMut<GameConfig>,
    args: Res<Args>,
    telemetry: Res<telemetry::Shared>,
    // RenderPlugin inserts this during `Plugin::build`, before Startup runs;
    // guard with `Option` in case that ever changes.
    adapter_info: Option<Res<RenderAdapterInfo>>,
) {
    let project = Project::open(args.path.clone().into()).expect("failed to open project");
    let meta = project.path.read_meta().expect("failed to read project meta");
    let music_duration = utils::audio_duration(
        project
            .path
            .music_path()
            .expect("project is missing its music file"),
    )
    .expect("failed to read audio duration");

    let chart = audio::read_chart(&project).expect("failed to read chart");
    telemetry.update(|m| {
        m.music_duration_sec = Some(music_duration);
        m.chart = Some(ChartMetrics::collect(&chart.lines));
    });
    telemetry.set_hardware(phichain_telemetry::hardware::Hardware::collect());
    if let Some(info) = adapter_info {
        telemetry.set_adapter(phichain_telemetry::adapter::Adapter::from(&**info));
    }

    // Offscreen GPU texture the camera renders into; Readback copies it out each frame.
    let mut target = Image::new_target_texture(
        args.video.width,
        args.video.height,
        TextureFormat::Rgba8UnormSrgb,
        None,
    );
    target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let target_handle = images.add(target);

    commands.spawn((
        Camera2d,
        RenderTarget::Image(target_handle.clone().into()),
        // The target is already sRGB; tonemapping would double-encode.
        Tonemapping::None,
        IsDefaultUiCamera,
        args.video.msaa.into_msaa(),
    ));

    commands
        .spawn(Readback::texture(target_handle))
        .observe(on_frame_ready);

    // Stand in for the main-window surrogate values the game code reads.
    viewport.0 = Rect::from_corners(
        Vec2::ZERO,
        Vec2::new(args.video.width as f32, args.video.height as f32),
    );
    paused.0 = false;
    *game_config = args
        .game
        .clone()
        .into_game_config(meta.name, meta.level);

    // Game UI reads [`AudioDuration`] to render the progress bar;
    // the renderer does not go through phichain_game::audio::load_audio, so insert it here manually.
    commands.insert_resource(AudioDuration(Duration::from_secs_f32(music_duration)));

    let from = args.from.unwrap_or(0.0);
    let to = args.to.unwrap_or(music_duration);

    // Prepare audio before spawning the encoder.
    // the encoder consumes the WAV as its second input, so it must exist on disk at spawn time.
    let audio = audio::render_audio_track(&project, &chart, args.respack.as_deref(), from, to)
        .expect("failed to render audio track");
    commands.insert_resource(Encoder::spawn(&args, from, to, audio));

    phichain_game::loader::load_project(&project, &mut commands).expect("failed to load project");
}
