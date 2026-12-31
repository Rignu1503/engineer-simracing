//! FDA Race Engineer library entry wiring Tauri v2 commands, Car/Track hub, setup validation, and voice.

pub mod ai;
pub mod analysis;
pub mod config;
pub mod core;
pub mod pitstop;
pub mod simulators;
pub mod storage;
pub mod strategy;
pub mod telemetry;
pub mod voice;

use std::sync::Arc;

use tauri::State;

use crate::ai::dialogue_catalog::DialogueCatalogStatus;
use crate::ai::llm_daemon::LocalLlmStatus;
use crate::ai::llm_installer::LlmInstallProgress;
use crate::core::diagnostics::{
    AudioInputDeviceInfo, MicTestResult, SystemDiagnosticsSnapshot,
};
use crate::core::models::{
    AcSetupFileInfo, AppSettings, CarProfile, CarTrackGroupSummary, CarTrackOverview,
    ControllerButtonBinding, DriverReplyPayload, EngineerStateSnapshot, FuelStrategySnapshot,
    LapComparisonResult, PitConfirmResponse, PitStopPlan, PitStopRequest, RaceRulesConfig,
    RaceRulesPresetRecord, ReferenceLapRecord, SessionRecord, SetupDiffReport,
    SimulateStrategyRequest, StoredLapRecord, StrategyWorkspacePayload, VoiceStatus,
};
use crate::core::runtime::EngineerRuntime;
use crate::simulators::assetto_corsa::car_data::auto_detect_ac_install_dir;
use crate::voice::ptt_input::parse_hotkey;

type RuntimeState<'a> = State<'a, Arc<EngineerRuntime>>;

#[tauri::command]
fn get_state(runtime: RuntimeState<'_>) -> EngineerStateSnapshot {
    runtime.get_snapshot()
}

#[tauri::command]
fn prepare_pit_stop(
    payload: PitStopRequest,
    runtime: RuntimeState<'_>,
) -> Result<PitStopPlan, String> {
    runtime.prepare_pit_stop(&payload).map_err(|e| e.to_string())
}

#[tauri::command]
async fn confirm_pit_stop(runtime: RuntimeState<'_>) -> Result<PitConfirmResponse, String> {
    let rt = Arc::clone(&*runtime);
    tauri::async_runtime::spawn_blocking(move || rt.confirm_pit_stop().map_err(|e| e.to_string()))
        .await
        .map_err(|e| format!("Error ejecutando confirmación de parada: {e}"))?
}

#[tauri::command]
fn cancel_pit_stop(runtime: RuntimeState<'_>) -> PitStopPlan {
    runtime.cancel_pit_stop()
}

#[tauri::command]
async fn send_driver_message(
    text: String,
    origin: Option<String>,
    runtime: RuntimeState<'_>,
) -> Result<DriverReplyPayload, String> {
    let rt = Arc::clone(&*runtime);
    let origin_str = origin.unwrap_or_else(|| "TEXT".to_string());
    tauri::async_runtime::spawn_blocking(move || rt.handle_driver_message(&text, &origin_str))
        .await
        .map_err(|e| format!("Error procesando mensaje del piloto: {e}"))
}

#[tauri::command]
fn start_ptt(runtime: RuntimeState<'_>) -> VoiceStatus {
    runtime.start_ptt()
}

#[tauri::command]
fn stop_ptt(runtime: RuntimeState<'_>) -> VoiceStatus {
    runtime.stop_ptt()
}

#[tauri::command]
fn get_config(runtime: RuntimeState<'_>) -> AppSettings {
    runtime.get_settings()
}

#[tauri::command]
fn update_config(
    settings: AppSettings,
    runtime: RuntimeState<'_>,
) -> Result<AppSettings, String> {
    let previous = runtime.get_settings();
    let mut settings = settings;
    settings.ptt_hotkey = settings.ptt_hotkey.trim().to_string();
    if settings.ptt_hotkey.is_empty() {
        settings.ptt_hotkey = previous.ptt_hotkey.clone();
    }

    parse_hotkey(&settings.ptt_hotkey)?;

    let saved = runtime.update_settings(settings).map_err(|e| e.to_string())?;
    runtime.update_ptt_bindings(saved.ptt_hotkey.clone(), saved.ptt_controller_button.clone());
    Ok(saved)
}

#[tauri::command]
async fn capture_controller_button(
    timeout_ms: Option<u64>,
    runtime: RuntimeState<'_>,
) -> Result<Option<ControllerButtonBinding>, String> {
    let rt = Arc::clone(&*runtime);
    let timeout = timeout_ms.unwrap_or(8000);
    tauri::async_runtime::spawn_blocking(move || rt.capture_controller_button(timeout))
        .await
        .map_err(|e| format!("Error capturando botón de volante/mando: {e}"))?
}

#[tauri::command]
fn cancel_controller_capture(runtime: RuntimeState<'_>) {
    runtime.cancel_controller_capture();
}

#[tauri::command]
fn set_ptt_capture_paused(paused: bool, runtime: RuntimeState<'_>) {
    runtime.set_ptt_capture_paused(paused);
}

#[tauri::command]
fn list_audio_input_devices(runtime: RuntimeState<'_>) -> Vec<AudioInputDeviceInfo> {
    runtime.list_input_microphones()
}

#[tauri::command]
async fn test_microphone(
    duration_ms: Option<u64>,
    runtime: RuntimeState<'_>,
) -> Result<MicTestResult, String> {
    let rt = Arc::clone(&*runtime);
    let duration = duration_ms.unwrap_or(3000);
    tauri::async_runtime::spawn_blocking(move || {
        rt.test_microphone(duration).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Error probando micrófono: {e}"))?
}

#[tauri::command]
fn get_diagnostics(runtime: RuntimeState<'_>) -> SystemDiagnosticsSnapshot {
    runtime.get_diagnostics()
}

#[tauri::command]
fn clear_diagnostics(runtime: RuntimeState<'_>) {
    runtime.clear_diagnostics();
}

#[tauri::command]
fn upsert_car_profile(
    profile: CarProfile,
    runtime: RuntimeState<'_>,
) -> Result<CarProfile, String> {
    runtime
        .upsert_car_profile(profile)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn detect_ac_install_dir() -> Option<String> {
    auto_detect_ac_install_dir().map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command]
fn list_sessions(limit: Option<usize>, runtime: RuntimeState<'_>) -> Vec<SessionRecord> {
    runtime.list_sessions(limit.unwrap_or(100))
}

#[tauri::command]
fn list_car_track_groups(runtime: RuntimeState<'_>) -> Vec<CarTrackGroupSummary> {
    runtime.list_car_track_groups()
}

#[tauri::command]
fn get_car_track_overview(
    car_model: String,
    track_name: String,
    track_config: Option<String>,
    session_kind_filter: Option<String>,
    runtime: RuntimeState<'_>,
) -> Result<CarTrackOverview, String> {
    runtime
        .get_car_track_overview(
            &car_model,
            &track_name,
            track_config.as_deref().unwrap_or(""),
            session_kind_filter.as_deref().unwrap_or("ALL"),
        )
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn pin_car_track_base_setup(
    car_model: String,
    track_name: String,
    track_config: Option<String>,
    chassis_hash: Option<String>,
    runtime: RuntimeState<'_>,
) -> Result<(), String> {
    runtime
        .pin_car_track_base_setup(
            &car_model,
            &track_name,
            track_config.as_deref().unwrap_or(""),
            chassis_hash.as_deref(),
        )
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn assign_session_setup(
    session_id: i64,
    car_model: String,
    track_name: String,
    setup_hash: Option<String>,
    custom_name: Option<String>,
    runtime: RuntimeState<'_>,
) -> Result<(), String> {
    runtime
        .assign_session_setup(
            session_id,
            &car_model,
            &track_name,
            setup_hash.as_deref(),
            custom_name.as_deref(),
        )
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn compare_setups_diff(
    car_model: String,
    track_name: String,
    left_chassis_hash: String,
    right_chassis_hash: String,
    runtime: RuntimeState<'_>,
) -> Result<SetupDiffReport, String> {
    runtime
        .compare_setups_diff(
            &car_model,
            &track_name,
            &left_chassis_hash,
            &right_chassis_hash,
        )
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_session_laps(session_id: i64, runtime: RuntimeState<'_>) -> Vec<StoredLapRecord> {
    runtime.list_session_laps(session_id)
}

#[tauri::command]
fn list_reference_laps(runtime: RuntimeState<'_>) -> Vec<ReferenceLapRecord> {
    runtime.list_reference_laps()
}

#[tauri::command]
fn compare_laps(
    target_lap_id: i64,
    ref_kind: String,
    ref_lap_id: Option<i64>,
    ref_external_id: Option<String>,
    target_setup_hash: Option<String>,
    runtime: RuntimeState<'_>,
) -> Result<LapComparisonResult, String> {
    runtime
        .compare_laps(
            target_lap_id,
            &ref_kind,
            ref_lap_id,
            ref_external_id.as_deref(),
            target_setup_hash.as_deref(),
        )
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn export_lap_fdalap(
    lap_id: i64,
    setup_name: String,
    setup_hash: Option<String>,
    runtime: RuntimeState<'_>,
) -> Result<String, String> {
    runtime
        .export_lap_fdalap(lap_id, &setup_name, setup_hash)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn import_reference_fdalap(
    json_text: String,
    runtime: RuntimeState<'_>,
) -> Result<ReferenceLapRecord, String> {
    runtime
        .import_reference_fdalap(&json_text)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_reference_lap(id: String, runtime: RuntimeState<'_>) -> Result<(), String> {
    runtime.delete_reference_lap(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn set_active_reference_lap(
    reference_id: Option<String>,
    runtime: RuntimeState<'_>,
) -> Result<(), String> {
    runtime
        .set_active_reference_lap(reference_id.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_ac_setups(
    car_model: String,
    track_name: String,
    runtime: RuntimeState<'_>,
) -> Vec<AcSetupFileInfo> {
    runtime.list_ac_setups(&car_model, &track_name)
}

#[tauri::command]
fn get_local_llm_status(runtime: RuntimeState<'_>) -> LocalLlmStatus {
    runtime.get_local_llm_status()
}

#[tauri::command]
fn set_local_llm_enabled(
    enabled: bool,
    runtime: RuntimeState<'_>,
) -> Result<LocalLlmStatus, String> {
    runtime
        .set_local_llm_enabled(enabled)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn start_local_llm_install(runtime: RuntimeState<'_>) -> LlmInstallProgress {
    runtime.start_local_llm_install()
}

#[tauri::command]
fn get_local_llm_install_progress(runtime: RuntimeState<'_>) -> LlmInstallProgress {
    runtime.get_local_llm_install_progress()
}

#[tauri::command]
fn cancel_local_llm_install(runtime: RuntimeState<'_>) {
    runtime.cancel_local_llm_install();
}

#[tauri::command]
fn get_dialogue_catalog_status(runtime: RuntimeState<'_>) -> DialogueCatalogStatus {
    runtime.get_dialogue_catalog_status()
}

#[tauri::command]
fn reload_dialogue_catalog(runtime: RuntimeState<'_>) -> DialogueCatalogStatus {
    runtime.reload_dialogue_catalog()
}

#[tauri::command]
fn get_strategy_workspace(
    car_model: Option<String>,
    track_name: Option<String>,
    track_config: Option<String>,
    runtime: RuntimeState<'_>,
) -> StrategyWorkspacePayload {
    runtime.get_strategy_workspace(
        car_model.as_deref(),
        track_name.as_deref(),
        track_config.as_deref(),
    )
}

#[tauri::command]
fn simulate_race_strategy(
    request: SimulateStrategyRequest,
    runtime: RuntimeState<'_>,
) -> Result<StrategyWorkspacePayload, String> {
    runtime
        .simulate_race_strategy(request)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn save_race_rules_preset(
    name: String,
    car_model: String,
    track_name: String,
    track_config: Option<String>,
    rules: RaceRulesConfig,
    runtime: RuntimeState<'_>,
) -> Result<RaceRulesPresetRecord, String> {
    runtime
        .save_race_rules_preset(
            &name,
            &car_model,
            &track_name,
            track_config.as_deref().unwrap_or(""),
            rules,
        )
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_race_rules_preset(preset_id: String, runtime: RuntimeState<'_>) -> Result<(), String> {
    runtime
        .delete_race_rules_preset(&preset_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn pin_active_strategy(
    plan_id: Option<String>,
    runtime: RuntimeState<'_>,
) -> FuelStrategySnapshot {
    runtime.pin_active_strategy(plan_id)
}

#[tauri::command]
fn apply_strategy_to_pit_stop(
    plan_id: Option<String>,
    runtime: RuntimeState<'_>,
) -> Result<PitStopPlan, String> {
    runtime
        .apply_strategy_to_pit_stop(plan_id.as_deref(), "UI_STRATEGY")
        .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let runtime =
        EngineerRuntime::initialize().expect("No se pudo inicializar FDA Race Engineer");
    let runtime_for_setup = Arc::clone(&runtime);
    let runtime_for_exit = Arc::clone(&runtime);

    let builder = tauri::Builder::default()
        .manage(Arc::clone(&runtime))
        .setup(move |app| {
            runtime_for_setup.attach_app_handle(app.handle().clone());
            runtime_for_setup.start_polling();
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            prepare_pit_stop,
            confirm_pit_stop,
            cancel_pit_stop,
            send_driver_message,
            start_ptt,
            stop_ptt,
            get_config,
            update_config,
            capture_controller_button,
            cancel_controller_capture,
            set_ptt_capture_paused,
            list_audio_input_devices,
            test_microphone,
            get_diagnostics,
            clear_diagnostics,
            upsert_car_profile,
            detect_ac_install_dir,
            list_sessions,
            list_car_track_groups,
            get_car_track_overview,
            pin_car_track_base_setup,
            assign_session_setup,
            compare_setups_diff,
            list_session_laps,
            list_reference_laps,
            compare_laps,
            export_lap_fdalap,
            import_reference_fdalap,
            delete_reference_lap,
            set_active_reference_lap,
            list_ac_setups,
            get_local_llm_status,
            set_local_llm_enabled,
            start_local_llm_install,
            get_local_llm_install_progress,
            cancel_local_llm_install,
            get_dialogue_catalog_status,
            reload_dialogue_catalog,
            get_strategy_workspace,
            simulate_race_strategy,
            save_race_rules_preset,
            delete_race_rules_preset,
            pin_active_strategy,
            apply_strategy_to_pit_stop
        ]);

    let app = builder
        .build(tauri::generate_context!())
        .expect("Error construyendo aplicación Tauri de FDA Race Engineer");

    app.run(move |_handle, event| {
        if let tauri::RunEvent::Exit = event {
            runtime_for_exit.stop();
        }
    });
}
