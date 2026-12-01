use crate::constants;
use crate::settings::EditorSettings;
use bevy::app::App;
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::ecs::entity::Entities;
use bevy::log::{debug, error, info};
use bevy::prelude::*;
use bevy::render::renderer::RenderAdapterInfo;
use bevy::time::common_conditions::on_timer;
use bevy_mod_reqwest::{BevyReqwest, ReqwestErrorEvent, ReqwestResponseEvent};
use bevy_persistent::Persistent;
use phichain_chart::event::LineEvent;
use phichain_chart::id::ProjectId;
use phichain_chart::line::Line;
use phichain_chart::note::Note;
use phichain_telemetry::adapter::Adapter;
use phichain_telemetry::hardware::Hardware;
use phichain_telemetry::payload::{PhichainMeta, TelemetryPayload};
use serde_json::{json, Value};
use std::process;
use std::time::Duration;
use sysinfo::Pid;
use uuid::Uuid;

const TELEMETRY_REPORT_TIMEOUT: Duration = Duration::from_secs(15);
const TELEMETRY_REPORT_INTERVAL: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Resource)]
pub struct TelemetryManager {
    uuid: Uuid,
    device_id: Option<String>,
    queue: Vec<Value>,
}

impl TelemetryManager {
    pub fn new() -> Self {
        Self {
            uuid: Uuid::new_v4(),
            device_id: phichain_telemetry::device::get_device_id(),
            queue: vec![],
        }
    }
}

pub struct TelemetryPlugin;

impl Plugin for TelemetryPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(TelemetryManager::new())
            .add_message::<PushTelemetry>()
            .add_systems(Update, handle_push_telemetry_event_system)
            .add_systems(
                Update,
                flush_telemetry_queue_system.run_if(on_timer(TELEMETRY_REPORT_INTERVAL)),
            )
            .add_systems(Startup, send_startup_event_system)
            .add_systems(Startup, log_telemetry_hint_system);
    }
}

#[derive(Debug, Clone, Message)]
pub struct PushTelemetry {
    event_type: &'static str,
    metadata: Value,
}

impl PushTelemetry {
    pub fn new(event_type: &'static str, metadata: Value) -> Self {
        Self {
            event_type,
            metadata,
        }
    }
}

fn handle_push_telemetry_event_system(
    mut events: MessageReader<PushTelemetry>,
    diagnostics: Res<DiagnosticsStore>,
    adapter_info: Res<RenderAdapterInfo>,
    entities: &Entities,
    time: Res<Time>,
    mut telemetry_manager: ResMut<TelemetryManager>,

    project: Option<Single<&ProjectId>>,
    note_query: Query<&Note>,
    line_query: Query<&Line>,
    event_query: Query<&LineEvent>,
) {
    for event in events.read() {
        let project_info = if let Some(ref project) = project {
            json!({
                "id": **project,
                "notes": note_query.iter().len(),
                "lines": line_query.iter().len(),
                "events": event_query.iter().len(),
            })
        } else {
            json!(null)
        };

        let diagnostic = diagnostics.get(&FrameTimeDiagnosticsPlugin::FPS);
        let fps_samples = diagnostic
            .map(|x| x.values().take(5).collect::<Vec<_>>())
            .unwrap_or_default();
        let average_fps = diagnostic.and_then(|x| x.average()).unwrap_or_default();

        // fetch process memory
        let mut system = sysinfo::System::new();
        let pid = process::id();
        system.refresh_processes(
            sysinfo::ProcessesToUpdate::Some(&[Pid::from_u32(pid)]),
            true,
        );
        let process_memory = system
            .process(Pid::from_u32(pid))
            .map(|p| p.memory())
            .unwrap_or(0);

        let mut phichain_meta =
            PhichainMeta::new(env!("CARGO_PKG_VERSION"), cfg!(debug_assertions));
        phichain_meta.beta = constants::IS_BETA;

        let payload = TelemetryPayload::builder()
            .reporter("phichain-editor")
            .event_type(event.event_type)
            .maybe_device_id(telemetry_manager.device_id.clone())
            .phichain(phichain_meta)
            .metadata(event.metadata.clone())
            .extra("session_id", telemetry_manager.uuid)
            .extra("hardware", Hardware::collect())
            .extra("adapter", Adapter::from(&**adapter_info))
            .extra("project", project_info)
            .extra(
                "performance",
                json!({
                    "fps_samples": fps_samples,
                    "fps": average_fps,
                    "entities": entities.len(),
                    "memory": process_memory,
                }),
            )
            .extra("uptime", time.elapsed().as_secs_f32())
            .build();

        if phichain_telemetry::env::telemetry_debug() {
            eprintln!(
                "[telemetry] {}",
                serde_json::to_string_pretty(&payload).unwrap()
            );
        } else {
            telemetry_manager
                .queue
                .push(serde_json::to_value(&payload).unwrap());
        }
    }
}

fn send_startup_event_system(mut events: MessageWriter<PushTelemetry>) {
    events.write(PushTelemetry::new("phichain.editor.started", json!({})));
}

fn log_telemetry_hint_system() {
    if phichain_telemetry::env::telemetry_disabled() {
        info!("Telemetry disabled by environment variable");
    } else {
        info!("Phichain now collects completely anonymous telemetry regarding usage.");
        info!("This information is used to shape the Phichain roadmap, prioritize features and improve performance.");
        info!("You can learn more, including how to opt-out if you'd not like to participate in this anonymous program, by visiting https://phicha.in/telemetry");
    }
}

fn flush_telemetry_queue_system(
    mut reqwest: BevyReqwest,
    settings: Res<Persistent<EditorSettings>>,
    mut telemetry_manager: ResMut<TelemetryManager>,
) {
    if phichain_telemetry::env::telemetry_disabled() || !settings.general.send_telemetry {
        debug!("Telemetry disabled, skipping...");
        return;
    }

    let data = std::mem::take(&mut telemetry_manager.queue);
    if data.is_empty() {
        return;
    }

    debug!("Flushing telemetry queue with {} entries", data.len());

    let request = reqwest
        .post(phichain_telemetry::TELEMETRY_URL)
        .timeout(TELEMETRY_REPORT_TIMEOUT)
        .json(&data)
        .build()
        .unwrap();

    reqwest
        .send(request)
        .on_response(move |event: On<ReqwestResponseEvent>| {
            let response = event.event();
            if response.status().is_success() {
                info!(
                    "Successfully sent telemetry event, response: {}",
                    response.as_str().unwrap_or("<unknown>")
                );
            } else {
                error!(
                    "Failed to send telemetry data, bad response, status code: {}",
                    response.status()
                );
            }
        })
        .on_error(|event: On<ReqwestErrorEvent>| {
            let e = &event.event().error;
            error!("Failed to send telemetry data, request failed: {:?}", e);
        });
}
