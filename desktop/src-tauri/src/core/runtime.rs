//! Central thread-safe `EngineerRuntime` facade orchestrating configuration, pit-stop state,
//! simulator polling (`polling_worker`), voice/mic diagnostics (`voice_controller`), and analysis (`analysis_service`).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::JoinHandle;

use tauri::AppHandle;

use crate::ai::conversation_memory::ConversationMemory;
use crate::ai::dialogue_catalog::{DialogueCatalog, DialogueCatalogStatus};
use crate::ai::intent_parser::IntentType;
use crate::ai::llm_daemon::{LocalLlmDaemon, LocalLlmStatus};
use crate::ai::llm_installer::{LlmInstallProgress, LocalLlmInstaller};
use crate::config::store::{default_app_data_dir, ConfigStore};
use crate::core::diagnostics::DiagnosticHub;
use crate::core::errors::DomainError;
use crate::core::models::{
    AppSettings, CarProfile, ConnectionState, ControllerButtonBinding, DataQuality,
    EngineerStateSnapshot, FuelStrategySnapshot, MessageCategory, PaceAnalysis, PitConfirmResponse,
    PitExecutionMode, PitStopPlan, PitStopRequest, PitStopStatus, RaceRulesConfig,
    TrackPitProfile, TyreCompoundInfo, VoiceStatus,
};
use crate::core::shared_state::{
    build_snapshot_from_guard, emit_snapshot_static, PollWake, SharedState, MAX_RADIO_LOG,
};
use crate::pitstop::coordinator::PitStopCoordinator;
use crate::simulators::assetto_corsa::adapter::AssettoCorsaAdapter;
use crate::simulators::assetto_corsa::car_data::auto_detect_ac_install_dir;
use crate::simulators::assetto_corsa::pitstop_executor::{
    AcQuickPitsExecutor, AssistedPitStopExecutor, PitExecutionContext,
};
use crate::simulators::base::SimulatorAdapter;
use crate::storage::session_store::SessionStore;
use crate::telemetry::processor::TelemetryProcessor;
use crate::telemetry::trace_recorder::LapTraceRecorder;
use crate::voice::ptt_input::PttInputListener;
use crate::voice::stt::PushToTalkRecorder;
use crate::voice::tts::{resolve_tts_backend, SpeechPriority, VoicePriorityQueue};

pub struct EngineerRuntime {
    pub(crate) config_store: Arc<ConfigStore>,
    pub(crate) session_store: Arc<SessionStore>,
    pub(crate) diag: Arc<DiagnosticHub>,
    pub(crate) dialogue_catalog: Arc<DialogueCatalog>,
    pub(crate) llm_daemon: Arc<LocalLlmDaemon>,
    pub(crate) llm_installer: Arc<LocalLlmInstaller>,
    pub(crate) shared: Arc<RwLock<SharedState>>,
    pub(crate) tts_queue: Arc<VoicePriorityQueue>,
    pub(crate) ptt: Arc<PushToTalkRecorder>,
    pub(crate) ptt_input: Arc<PttInputListener>,
    pub(crate) quick_pits_executor: Arc<AcQuickPitsExecutor>,
    pub(crate) pitstop_auto_apply: Arc<AtomicBool>,
    pub(crate) app_handle: Arc<Mutex<Option<AppHandle>>>,
    pub(crate) wake: PollWake,
    pub(crate) stop_flag: Arc<AtomicBool>,
    pub(crate) poll_handle: Mutex<Option<JoinHandle<()>>>,
}

impl EngineerRuntime {
    pub fn initialize() -> Result<Arc<Self>, DomainError> {
        Self::initialize_in_dir(&default_app_data_dir())
    }

    pub fn initialize_in_dir(data_dir: &std::path::Path) -> Result<Arc<Self>, DomainError> {
        let diag = Arc::new(DiagnosticHub::new(data_dir.join("logs")));
        let config_store = Arc::new(ConfigStore::new(data_dir.join("config"))?);
        let dialogue_catalog = Arc::new(DialogueCatalog::load_or_create(config_store.config_dir()));
        let llm_daemon = Arc::new(LocalLlmDaemon::new());
        let llm_installer = Arc::new(LocalLlmInstaller::new());
        let session_store =
            Arc::new(SessionStore::open(data_dir.join("sessions").join("fda_sessions.db"))?);

        let mut settings = config_store.load_settings()?;
        settings.simulator_source = "assetto_corsa".to_string();
        if settings.ac_install_dir.trim().is_empty() {
            if let Some(detected) = auto_detect_ac_install_dir() {
                settings.ac_install_dir = detected.to_string_lossy().into_owned();
                if let Err(err) = config_store.save_settings(&settings) {
                    diag.warn(
                        "STORAGE",
                        "No se pudo guardar ruta auto-detectada de AC1",
                        Some(err.to_string()),
                    );
                }
            }
        }

        let mut ac = AssettoCorsaAdapter::new();
        ac.set_pitstop_auto_apply(settings.pitstop_auto_apply);
        let initial_caps = ac.capabilities();

        let mut radio_log = VecDeque::with_capacity(MAX_RADIO_LOG);
        for msg in session_store.list_recent_radio(30) {
            radio_log.push_back(msg);
        }

        let tts_backend = resolve_tts_backend(&settings.tts_backend, &settings.piper_model_path);
        let voice_status = VoiceStatus {
            stt_available: false,
            stt_backend: "unavailable".to_string(),
            stt_model: settings.stt_model.clone(),
            tts_available: tts_backend.is_available(),
            tts_backend: tts_backend.name().to_string(),
            is_listening: false,
            is_speaking: false,
            is_muted: settings.tts_muted,
            ptt_hotkey: settings.ptt_hotkey.clone(),
            ptt_controller_label: settings
                .ptt_controller_button
                .as_ref()
                .map(ControllerButtonBinding::display_label),
            input_level_pct: 0,
            active_input_device: settings.audio_input_device.clone(),
            radio_silence_label: None,
            llm_active: settings.llm_enabled,
            last_error: None,
        };

        let shared = Arc::new(RwLock::new(SharedState {
            settings: settings.clone(),
            connection_state: ConnectionState::Disconnected,
            capabilities: initial_caps,
            telemetry: None,
            pace: PaceAnalysis::default(),
            strategy: FuelStrategySnapshot::default(),
            pit_coordinator: PitStopCoordinator::new(Box::new(AssistedPitStopExecutor)),
            processor: TelemetryProcessor::default(),
            trace_recorder: LapTraceRecorder::default(),
            active_reference: None,
            explicit_reference_id: None,
            active_setup: None,
            last_completed_lap_id: None,
            live_corner_feedback: None,
            radio_log,
            available_compounds: Vec::new(),
            available_compound_entries: Vec::new(),
            compounds_source: DataQuality::Unavailable,
            last_discovered_car: String::new(),
            voice_status,
            conversation_memory: ConversationMemory::default(),
            active_race_rules: RaceRulesConfig::fda_sprint_default(),
            pinned_strategy_id: None,
            cached_compound_rows: Vec::new(),
            cached_pit_profile: TrackPitProfile::fallback("", ""),
        }));

        let app_handle: Arc<Mutex<Option<AppHandle>>> = Arc::new(Mutex::new(None));

        let shared_for_tts = Arc::clone(&shared);
        let handle_for_tts = Arc::clone(&app_handle);
        let tts_queue = Arc::new(VoicePriorityQueue::with_diagnostics(
            tts_backend,
            settings.tts_muted,
            Arc::clone(&diag),
            Arc::new(move |is_speaking| {
                if let Ok(mut guard) = shared_for_tts.write() {
                    guard.voice_status.is_speaking = is_speaking;
                }
                emit_snapshot_static(&handle_for_tts, &shared_for_tts);
            }),
        ));

        let quick_pits_executor = Arc::new(AcQuickPitsExecutor::new_win32());
        let pitstop_auto_apply = Arc::new(AtomicBool::new(settings.pitstop_auto_apply));

        let runtime = Arc::new_cyclic(|weak_rt: &std::sync::Weak<Self>| {
            let weak_for_transcript = weak_rt.clone();
            let shared_for_ptt = Arc::clone(&shared);
            let handle_for_ptt = Arc::clone(&app_handle);
            let ptt = Arc::new(PushToTalkRecorder::new(
                settings.stt_model.clone(),
                settings.audio_input_device.clone(),
                settings.mic_gain_boost_db,
                Arc::clone(&diag),
                Arc::new(move |transcript| {
                    if let Some(rt) = weak_for_transcript.upgrade() {
                        let _ = rt.handle_driver_message(&transcript, "VOICE");
                    }
                }),
                Arc::new(move |ev| {
                    if let Ok(mut guard) = shared_for_ptt.write() {
                        guard.voice_status.is_listening = ev.is_listening;
                        guard.voice_status.input_level_pct = ev.input_level_pct;
                        if ev.active_device.is_some() {
                            guard.voice_status.active_input_device = ev.active_device;
                        }
                        guard.voice_status.last_error = ev.last_error;
                    }
                    emit_snapshot_static(&handle_for_ptt, &shared_for_ptt);
                }),
            ));

            let weak_press = weak_rt.clone();
            let weak_release = weak_rt.clone();
            let ptt_input = Arc::new(PttInputListener::new(
                settings.ptt_hotkey.clone(),
                settings.ptt_controller_button.clone(),
                Arc::new(move || {
                    if let Some(rt) = weak_press.upgrade() {
                        let _ = rt.start_ptt();
                    }
                }),
                Arc::new(move || {
                    if let Some(rt) = weak_release.upgrade() {
                        let _ = rt.stop_ptt();
                    }
                }),
            ));

            Self {
                config_store,
                session_store,
                diag,
                dialogue_catalog,
                llm_daemon,
                llm_installer,
                shared,
                tts_queue,
                ptt,
                ptt_input,
                quick_pits_executor,
                pitstop_auto_apply,
                app_handle,
                wake: PollWake::new(),
                stop_flag: Arc::new(AtomicBool::new(false)),
                poll_handle: Mutex::new(None),
            }
        });

        runtime.llm_daemon.sync_enabled_state(
            settings.llm_enabled,
            &settings.llm_server_path,
            &settings.llm_model_path,
            &runtime.diag,
        );

        if let Ok(mut guard) = runtime.shared.write() {
            guard.voice_status.stt_available = runtime.ptt.is_stt_available();
            guard.voice_status.stt_backend = runtime.ptt.backend_name().to_string();
            guard.voice_status.stt_model = runtime.ptt.resolved_model_label();
        }
        runtime.diag.info(
            "VOICE_STT",
            format!(
                "Sistema de voz inicializado: backend={}, modelo={}",
                runtime.ptt.backend_name(),
                runtime.ptt.resolved_model_label()
            ),
            None,
        );

        Ok(runtime)
    }

    pub fn attach_app_handle(&self, handle: AppHandle) {
        if let Ok(mut slot) = self.app_handle.lock() {
            *slot = Some(handle);
        }
    }

    pub fn stop(&self) {
        self.ptt_input.stop();
        self.ptt.shutdown();
        self.llm_installer.cancel();
        self.llm_daemon.shutdown();
        self.tts_queue.shutdown();
        self.quick_pits_executor.cancel_active();
        self.stop_flag.store(true, Ordering::SeqCst);
        self.wake.notify();
        if let Ok(mut slot) = self.poll_handle.lock() {
            if let Some(handle) = slot.take() {
                let _ = handle.join();
            }
        }
        self.session_store.close_active_session();
    }

    pub fn get_snapshot(&self) -> EngineerStateSnapshot {
        let guard = self.shared.read().expect("shared state lock poisoned");
        build_snapshot_from_guard(&guard)
    }

    pub fn get_settings(&self) -> AppSettings {
        self.shared
            .read()
            .map(|g| g.settings.clone())
            .unwrap_or_default()
    }

    pub fn upsert_car_profile(&self, profile: CarProfile) -> Result<CarProfile, DomainError> {
        let saved = self.config_store.upsert_car_profile(profile)?;
        if let Ok(mut guard) = self.shared.write() {
            guard.last_discovered_car.clear();
            if let Some(frame) = guard.telemetry.clone() {
                self.refresh_compounds_locked(&mut guard, &frame);
                self.recalculate_strategy_locked(&mut guard);
            }
        }
        self.emit_snapshot();
        Ok(saved)
    }

    pub fn update_settings(&self, mut updated: AppSettings) -> Result<AppSettings, DomainError> {
        updated.simulator_source = "assetto_corsa".to_string();
        let saved = self.config_store.save_settings(&updated)?;

        self.ptt
            .set_audio_preferences(saved.audio_input_device.clone(), saved.mic_gain_boost_db);
        self.ptt.set_model_size(saved.stt_model.clone());
        self.ptt_input
            .update_bindings(saved.ptt_hotkey.clone(), saved.ptt_controller_button.clone());
        self.pitstop_auto_apply
            .store(saved.pitstop_auto_apply, Ordering::SeqCst);

        let new_tts = resolve_tts_backend(&saved.tts_backend, &saved.piper_model_path);
        self.tts_queue.set_muted(saved.tts_muted);
        let tts_name = new_tts.name().to_string();
        let tts_avail = new_tts.is_available();
        self.tts_queue.set_backend(new_tts);

        self.llm_daemon.sync_enabled_state(
            saved.llm_enabled,
            &saved.llm_server_path,
            &saved.llm_model_path,
            &self.diag,
        );

        if let Ok(mut guard) = self.shared.write() {
            guard.settings = saved.clone();
            guard.voice_status.stt_model = self.ptt.resolved_model_label();
            guard.voice_status.stt_available = self.ptt.is_stt_available();
            guard.voice_status.stt_backend = self.ptt.backend_name().to_string();
            guard.voice_status.tts_available = tts_avail;
            guard.voice_status.tts_backend = tts_name;
            guard.voice_status.is_muted = saved.tts_muted;
            guard.voice_status.llm_active = saved.llm_enabled;
            guard.voice_status.ptt_hotkey = saved.ptt_hotkey.clone();
            guard.voice_status.active_input_device = saved.audio_input_device.clone();
            guard.voice_status.ptt_controller_label = saved
                .ptt_controller_button
                .as_ref()
                .map(ControllerButtonBinding::display_label);

            let mut ac_adapter = AssettoCorsaAdapter::new();
            ac_adapter.set_pitstop_auto_apply(saved.pitstop_auto_apply);
            guard.capabilities = ac_adapter.capabilities();
            guard.last_discovered_car.clear();
            if let Some(frame) = guard.telemetry.clone() {
                self.refresh_compounds_locked(&mut guard, &frame);
            }
            self.recalculate_strategy_locked(&mut guard);
        }

        self.diag.info(
            "VOICE_MIC",
            format!(
                "Configuración actualizada (mic={}, ganancia=+{:.0} dB, STT={}, modelo={})",
                saved
                    .audio_input_device
                    .as_deref()
                    .unwrap_or("Predeterminado Windows"),
                saved.mic_gain_boost_db,
                self.ptt.backend_name(),
                self.ptt.resolved_model_label()
            ),
            None,
        );

        self.emit_snapshot();
        Ok(saved)
    }

    pub fn get_local_llm_status(&self) -> LocalLlmStatus {
        let s = self.get_settings();
        self.llm_daemon
            .status(s.llm_enabled, &s.llm_server_path, &s.llm_model_path)
    }

    pub fn start_local_llm_install(self: &Arc<Self>) -> LlmInstallProgress {
        let rt = Arc::clone(self);
        self.llm_installer
            .start_install(Arc::clone(&self.diag), move || {
                let _ = rt.set_local_llm_enabled(true);
            })
    }

    pub fn get_local_llm_install_progress(&self) -> LlmInstallProgress {
        self.llm_installer.progress()
    }

    pub fn cancel_local_llm_install(&self) {
        self.llm_installer.cancel();
    }

    pub fn set_local_llm_enabled(&self, enabled: bool) -> Result<LocalLlmStatus, DomainError> {
        let mut s = self.get_settings();
        s.llm_enabled = enabled;
        let saved = self.config_store.save_settings(&s)?;
        if let Ok(mut guard) = self.shared.write() {
            guard.settings = saved.clone();
            guard.voice_status.llm_active = saved.llm_enabled;
        }
        self.llm_daemon.sync_enabled_state(
            saved.llm_enabled,
            &saved.llm_server_path,
            &saved.llm_model_path,
            &self.diag,
        );
        self.emit_snapshot();
        Ok(self.get_local_llm_status())
    }

    pub fn get_dialogue_catalog_status(&self) -> DialogueCatalogStatus {
        self.dialogue_catalog.status()
    }

    pub fn reload_dialogue_catalog(&self) -> DialogueCatalogStatus {
        let status = self.dialogue_catalog.reload();
        if let Some(ref warn) = status.warning {
            self.diag
                .warn("DIALOGUES", warn.clone(), Some(status.file_path.clone()));
        } else {
            self.diag.info(
                "DIALOGUES",
                format!(
                    "Catálogo dialogues_es.json recargado ({} intenciones, {} variantes)",
                    status.loaded_keys, status.variant_count
                ),
                None,
            );
        }
        status
    }

    pub fn prepare_pit_stop(&self, request: &PitStopRequest) -> Result<PitStopPlan, DomainError> {
        let plan = {
            let mut guard = self
                .shared
                .write()
                .map_err(|_| DomainError::PitStopValidation("Estado ocupado.".into()))?;
            let frame_clone = guard.telemetry.clone();
            let strategy_clone = guard.strategy.clone();
            let pitstop_auto_apply = guard.settings.pitstop_auto_apply;
            let entries_clone = if !guard.available_compound_entries.is_empty() {
                guard.available_compound_entries.clone()
            } else {
                guard
                    .available_compounds
                    .iter()
                    .enumerate()
                    .map(|(index, name)| TyreCompoundInfo {
                        index,
                        name: name.clone(),
                        short_name: String::new(),
                    })
                    .collect()
            };
            let p = guard.pit_coordinator.prepare_plan_with_entries(
                request,
                frame_clone.as_ref(),
                &strategy_clone,
                &entries_clone,
                pitstop_auto_apply,
            )?;
            self.session_store.record_pit_stop(&p);
            p
        };

        self.diag.info(
            "PITSTOP",
            format!(
                "Parada preparada (origen={}, compuesto={:?}, +{:.1} L)",
                request.origin, plan.compound, plan.fuel_to_add_liters
            ),
            None,
        );

        if let Some(ref prompt) = plan.confirmation_prompt {
            self.append_radio_message(
                MessageCategory::EngineerReply,
                Some(IntentType::PreparePitStop.as_str()),
                prompt.clone(),
                "SYSTEM",
                true,
                SpeechPriority::Reply,
            );
        }
        self.emit_snapshot();
        Ok(plan)
    }

    pub fn confirm_pit_stop(&self) -> Result<PitConfirmResponse, DomainError> {
        let (pending, ctx) = {
            let guard = self
                .shared
                .read()
                .map_err(|_| DomainError::InvalidStateTransition("Estado ocupado.".into()))?;
            let pending = guard.pit_coordinator.begin_confirm()?;
            let total_compounds = guard
                .available_compound_entries
                .len()
                .max(guard.available_compounds.len())
                .max(1);
            let ctx = PitExecutionContext {
                car_model: guard
                    .telemetry
                    .as_ref()
                    .map(|f| f.car_model.clone())
                    .unwrap_or_default(),
                max_fuel_liters: guard
                    .telemetry
                    .as_ref()
                    .map(|f| f.max_fuel_liters)
                    .filter(|&v| v > 0.0)
                    .unwrap_or(100.0),
                total_compounds,
                ac_install_dir: guard.settings.ac_install_dir.clone(),
                sim_status: guard.telemetry.as_ref().map(|f| f.sim_status),
                is_in_pit: guard.telemetry.as_ref().is_some_and(|f| f.is_in_pit),
                pitstop_auto_apply: guard.settings.pitstop_auto_apply,
                documents_dir: None,
            };
            (pending, ctx)
        };

        let exec_result = self.quick_pits_executor.execute_with_context(&pending, &ctx);

        self.diag.info(
            "PITSTOP",
            format!(
                "Confirmación ejecutada (modo={:?}, éxito={}): {}",
                exec_result.mode, exec_result.succeeded, exec_result.message
            ),
            None,
        );

        let (plan, result) = {
            let mut guard = self
                .shared
                .write()
                .map_err(|_| DomainError::InvalidStateTransition("Estado ocupado.".into()))?;
            if guard.pit_coordinator.current_plan().status != PitStopStatus::AwaitingConfirmation {
                return Err(DomainError::InvalidStateTransition(
                    "La parada fue cancelada o modificada durante la confirmación.".to_string(),
                ));
            }
            let outcome = guard.pit_coordinator.finish_confirm(exec_result);
            self.session_store.record_pit_stop(&outcome.0);
            outcome
        };

        let lap_note = plan
            .target_lap
            .map_or_else(|| "próxima vuelta".to_string(), |l| format!("vuelta {l}"));
        let tyre_note = if plan.change_tyres {
            plan.compound.as_deref().map_or_else(
                || "cambio de neumáticos".to_string(),
                |c| format!("compuesto {c}"),
            )
        } else {
            "sin cambio de neumáticos".to_string()
        };
        let detail = if !result.message.trim().is_empty() {
            result.message.clone()
        } else if result.mode == PitExecutionMode::QuickPitsExperimental {
            "Quick Pits activo.".to_string()
        } else {
            "Modo Asistido Seguro.".to_string()
        };
        let reply = format!(
            "Confirmado. Box en {lap_note}, {tyre_note} y {:.1} litros. {detail}",
            plan.fuel_to_add_liters
        );
        self.append_radio_message(
            MessageCategory::EngineerReply,
            Some(IntentType::ConfirmPitStop.as_str()),
            reply,
            "SYSTEM",
            true,
            SpeechPriority::Critical,
        );
        self.emit_snapshot();
        Ok(PitConfirmResponse {
            pit_stop: plan,
            result,
        })
    }

    pub fn cancel_pit_stop(&self) -> PitStopPlan {
        self.quick_pits_executor.cancel_active();
        let plan = {
            let mut guard = self.shared.write().expect("shared state lock poisoned");
            let p = guard.pit_coordinator.cancel_plan();
            self.session_store.record_pit_stop(&p);
            p
        };
        self.diag.info("PITSTOP", "Parada cancelada por el piloto.", None);
        self.append_radio_message(
            MessageCategory::EngineerReply,
            Some(IntentType::CancelPitStop.as_str()),
            "Parada cancelada. Seguimos en pista.".to_string(),
            "SYSTEM",
            true,
            SpeechPriority::Reply,
        );
        self.emit_snapshot();
        plan
    }

    pub fn emit_snapshot(&self) {
        emit_snapshot_static(&self.app_handle, &self.shared);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use crate::core::models::{
        EnvironmentTelemetry, LapSummary, LiveCornerFeedback, RaceFlag, ReferenceLapRecord,
        SessionType, SimStatus, SourceMode, TelemetryFrame, TraceSample, TyreTelemetry, WheelQuad,
    };

    fn unique_temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_trace_with_corner(
        brake_start_m: f32,
        min_speed_kmh: f32,
        lap_time_ms: i32,
    ) -> Vec<TraceSample> {
        let track_len = 2000.0_f32;
        let step = 5.0_f32;
        let count = (track_len / step) as usize;
        let mut samples = Vec::with_capacity(count);
        let mut elapsed = 0.0_f32;
        for i in 0..count {
            let d = i as f32 * step;
            let in_corner = (350.0..=550.0).contains(&d);
            let corner_center = 450.0_f32;
            let speed = if in_corner {
                let frac = ((d - corner_center).abs() / 100.0).min(1.0);
                min_speed_kmh + (220.0 - min_speed_kmh) * frac
            } else {
                220.0
            };
            let brake = if d >= brake_start_m && d < 445.0 {
                0.9
            } else {
                0.0
            };
            let gas = if brake > 0.0 { 0.0 } else { 1.0 };
            let g_lat = if in_corner { 1.6 } else { 0.05 };
            let dt_ms = (step / (speed / 3.6).max(5.0)) * 1000.0;
            elapsed += dt_ms;
            samples.push(TraceSample {
                distance_m: d,
                normalized_pos: d / track_len,
                lap_time_ms: elapsed.round() as i32,
                speed_kmh: speed,
                gas,
                brake,
                steer_angle: if in_corner { 0.45 } else { 0.0 },
                acc_g_lat: g_lat,
                acc_g_lon: if brake > 0.0 { -1.2 } else { 0.1 },
                slip_front: 0.05,
                slip_rear: 0.04,
                pos_x: d,
                pos_y: 0.0,
                pos_z: if d > 450.0 { d - 450.0 } else { 0.0 },
                gear: if in_corner { 3 } else { 5 },
            });
        }
        if let Some(last) = samples.last_mut() {
            last.lap_time_ms = lap_time_ms;
        }
        samples
    }

    fn make_frame(car: &str, track: &str, completed_laps: i32) -> TelemetryFrame {
        TelemetryFrame {
            timestamp_ms: 1000,
            packet_id: completed_laps + 1,
            source_mode: SourceMode::Live,
            simulator_name: "Assetto Corsa (AC1)".into(),
            sim_status: SimStatus::Live,
            session_type: SessionType::Race,
            car_model: car.into(),
            track_name: track.into(),
            track_config: String::new(),
            driver_name: "Piloto FDA".into(),
            speed_kmh: 200.0,
            rpms: 7000,
            max_rpm: 8500,
            gear: 4,
            gas: 1.0,
            brake: 0.0,
            fuel_liters: 40.0,
            max_fuel_liters: 100.0,
            completed_laps,
            total_laps: 10,
            is_timed_race: false,
            has_extra_lap: false,
            session_time_left_s: 0.0,
            position: 2,
            current_lap_ms: 10_000,
            last_lap_ms: 90_000,
            best_lap_ms: 90_000,
            normalized_spline_pos: 0.1,
            is_in_pit: false,
            is_in_pit_lane: false,
            pit_window_start: 0,
            pit_window_end: 0,
            mandatory_pit_done: false,
            flag: RaceFlag::None,
            tyres: TyreTelemetry::default(),
            environment: EnvironmentTelemetry::default(),
            steer_angle: 0.0,
            acc_g_lat: 0.0,
            acc_g_lon: 0.0,
            wheel_slip: WheelQuad::default(),
            car_pos_x: 0.0,
            car_pos_y: 0.0,
            car_pos_z: 0.0,
            track_length_m: 2000.0,
        }
    }

    #[test]
    fn corner_time_loss_and_new_session_gap_voice_queries_work_end_to_end() {
        let dir = unique_temp_dir("fda_rt_mod");
        let rt = EngineerRuntime::initialize_in_dir(&dir).unwrap();

        let empty_reply = rt.handle_driver_message("¿En qué curva pierdo más tiempo?", "VOICE");
        assert_eq!(empty_reply.intent_type, "CORNER_TIME_LOSS");
        assert!(empty_reply.reply.contains("vuelta limpia"));

        let session_id = rt
            .session_store
            .start_session("Assetto Corsa (AC1)", "gt3", "monza", "", "RACE")
            .unwrap();

        let lap1_id = rt
            .session_store
            .record_lap(&LapSummary {
                lap_number: 1,
                lap_time_ms: 88_000,
                fuel_start_liters: 45.0,
                fuel_end_liters: 42.5,
                fuel_used_liters: Some(2.5),
                is_valid_for_fuel: true,
                is_valid_for_pace: true,
                is_in_lap: false,
                is_out_lap: false,
                tyre_compound: "Medium".into(),
                avg_wear_pct: None,
                recorded_at_ms: 1000,
                ..Default::default()
            })
            .unwrap();
        let best_trace = make_trace_with_corner(330.0, 102.0, 88_000);
        rt.session_store
            .record_lap_trace(lap1_id, session_id, 2000.0, &best_trace);

        {
            let mut g = rt.shared.write().unwrap();
            g.connection_state = ConnectionState::Connected;
            g.telemetry = Some(make_frame("gt3", "monza", 3));
            g.last_completed_lap_id = Some(lap1_id);
        }

        let rem_res =
            rt.handle_driver_message("¿Cuánto falta para el final de la carrera?", "VOICE");
        assert_eq!(rem_res.intent_type, "SESSION_REMAINING");
        assert!(rem_res.reply.contains("Faltan 7 vueltas"));

        let gap_res = rt.handle_driver_message("diferencia con el primero", "VOICE");
        assert_eq!(gap_res.intent_type, "GAP_STATUS");
        assert!(gap_res.reply.contains("P2"));

        let lap2_id = rt
            .session_store
            .record_lap(&LapSummary {
                lap_number: 2,
                lap_time_ms: 88_500,
                fuel_start_liters: 42.5,
                fuel_end_liters: 40.0,
                fuel_used_liters: Some(2.5),
                is_valid_for_fuel: true,
                is_valid_for_pace: true,
                is_in_lap: false,
                is_out_lap: false,
                tyre_compound: "Medium".into(),
                avg_wear_pct: None,
                recorded_at_ms: 2000,
                ..Default::default()
            })
            .unwrap();
        let slow_trace = make_trace_with_corner(345.0, 96.0, 88_500);
        rt.session_store
            .record_lap_trace(lap2_id, session_id, 2000.0, &slow_trace);
        {
            let mut g = rt.shared.write().unwrap();
            g.last_completed_lap_id = Some(lap2_id);
        }

        let res = rt.handle_driver_message("en que curba pierdo mas tiempo", "VOICE");
        assert_eq!(res.intent_type, "CORNER_TIME_LOSS");
        assert!(res.reply.contains("te pasaste 15 metros de frenada"));

        // Track benchmark voice query returns PB & Theoretical Best
        let bench_res = rt.handle_driver_message("¿Cuál es mi mejor teórico aquí?", "VOICE");
        assert_eq!(bench_res.intent_type, "TRACK_BENCHMARK_STATUS");
        assert!(bench_res.reply.contains("1:28.000"));

        let ext_ref = ReferenceLapRecord {
            id: "ext_pro_1".into(),
            driver_name: "Pro Driver".into(),
            car_model: "gt3".into(),
            track_name: "monza".into(),
            track_config: String::new(),
            lap_time_ms: 87_000,
            tyre_compound: "Medium".into(),
            road_temp_c: None,
            surface_grip: None,
            setup_name: "Qualy".into(),
            setup_hash: None,
            setup_trim_hash: None,
            track_length_m: 2000.0,
            imported_at_ms: 3000,
        };
        let ext_trace = make_trace_with_corner(320.0, 108.0, 87_000);
        rt.session_store
            .save_reference_lap(&ext_ref, &ext_trace)
            .unwrap();
        rt.set_active_reference_lap(Some("ext_pro_1")).unwrap();

        let ext_res = rt.handle_driver_message("¿Dónde estoy perdiendo tiempo?", "VOICE");
        assert!(ext_res.reply.contains("te pasaste 25 metros de frenada"));

        rt.stop();
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn handle_disconnect_and_pit_stop_confirmation_work_cleanly() {
        let dir = unique_temp_dir("fda_rt_pit_mod");
        let rt = EngineerRuntime::initialize_in_dir(&dir).unwrap();

        {
            let mut g = rt.shared.write().unwrap();
            g.connection_state = ConnectionState::Connected;
            g.telemetry = Some(make_frame("abarth500", "monza", 3));
            g.live_corner_feedback = Some(LiveCornerFeedback {
                next_corner_label: "Curva 1".into(),
                meters_to_apex: 120.0,
                delta_vs_ref_ms: Some(150),
                handling: crate::core::models::HandlingBalance::Neutral,
                severity_pct: 0,
                reference_label: "Mejor propia".into(),
            });
            assert!(rt.handle_disconnect_locked(&mut g));
            assert!(!rt.handle_disconnect_locked(&mut g));
        }

        assert_eq!(rt.get_snapshot().connection_state, ConnectionState::Disconnected);

        let mut settings = rt.get_settings();
        settings.pitstop_auto_apply = true;
        rt.update_settings(settings).unwrap();

        {
            let mut g = rt.shared.write().unwrap();
            g.available_compounds = vec!["Soft".into(), "Medium".into()];
            g.available_compound_entries = vec![
                TyreCompoundInfo {
                    index: 0,
                    name: "Soft".into(),
                    short_name: "S".into(),
                },
                TyreCompoundInfo {
                    index: 1,
                    name: "Medium".into(),
                    short_name: "M".into(),
                },
            ];
            g.compounds_source = DataQuality::Live;
        }

        let plan = rt
            .prepare_pit_stop(&PitStopRequest {
                compound: Some("M".into()),
                fuel_to_add_liters: Some(25.0),
                change_tyres: true,
                refuel: true,
                target_lap: Some(5),
                repair_bodywork: false,
                origin: "UI".into(),
            })
            .unwrap();
        assert_eq!(plan.compound.as_deref(), Some("Medium"));
        assert_eq!(plan.compound_index, Some(1));

        let confirmed = rt.confirm_pit_stop().unwrap();
        assert_eq!(confirmed.pit_stop.status, PitStopStatus::Confirmed);

        rt.stop();
        let _ = fs::remove_dir_all(dir);
    }
}
