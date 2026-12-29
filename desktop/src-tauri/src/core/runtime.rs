//! Central thread-safe EngineerRuntime orchestrating AC1/Replay polling, strategy, pit stops, and voice.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter};
use uuid::Uuid;

use crate::ai::intent_parser::{parse_driver_message, IntentType};
use crate::ai::response_builder::{build_corner_time_loss_reply, build_query_reply};
use crate::analysis::comparator::{compare_traces, evaluate_live_corner, CompareLapMeta};
use crate::analysis::corner_detector::detect_corners;
use crate::analysis::reference_io::{
    check_compatibility, list_ac_setup_files, parse_fdalap, serialize_fdalap,
    ReferenceLapCompatibility, TargetLapCompatibility, FDALAP_FORMAT_VERSION,
};
use crate::analysis::theoretical_best::{
    build_theoretical_summary, synthesize_theoretical_best,
};
use crate::analysis::track_geometry::resolve_track_ribbon_and_backfill_elevation;
use crate::config::store::{default_app_data_dir, ConfigStore};
use crate::core::errors::DomainError;
use crate::core::models::{
    now_ms, AcSetupFileInfo, AppSettings, CarProfile, CompatibilityReport, ConnectionState,
    ControllerButtonBinding, DataQuality, DetectedCorner, DriverReplyPayload,
    EngineerStateSnapshot, FdaLapFile, FuelStrategySnapshot, LapComparisonResult,
    LiveCornerFeedback, MessageCategory, PaceAnalysis, PitConfirmResponse, PitExecutionMode,
    PitStopPlan, PitStopRequest, PitStopStatus, RadioMessage, ReferenceLapRecord, SessionRecord,
    SetupCompatibility, SimulatorCapabilitiesSnapshot, SourceMode, StoredLapRecord,
    TelemetryFrame, TraceSample, TyreCompoundInfo, VoiceStatus,
};
use crate::pitstop::coordinator::PitStopCoordinator;
use crate::simulators::assetto_corsa::adapter::AssettoCorsaAdapter;
use crate::simulators::assetto_corsa::car_data::{
    auto_detect_ac_install_dir, discover_car_compound_entries,
};
use crate::simulators::assetto_corsa::pitstop_executor::{
    AcQuickPitsExecutor, AssistedPitStopExecutor, PitExecutionContext,
};
use crate::simulators::base::{PitStopExecutor, SimulatorAdapter};
use crate::simulators::replay::adapter::TelemetryReplayAdapter;
use crate::storage::session_store::SessionStore;
use crate::strategy::calculator::calculate_fuel_strategy;
use crate::telemetry::processor::TelemetryProcessor;
use crate::telemetry::trace_recorder::LapTraceRecorder;
use crate::voice::ptt_input::PttInputListener;
use crate::voice::stt::PushToTalkRecorder;
use crate::voice::tts::{resolve_tts_backend, SpeechPriority, VoicePriorityQueue};

pub const SNAPSHOT_EVENT: &str = "engineer:snapshot";
const MAX_RADIO_LOG: usize = 100;
const AC1_POLL_INTERVAL: Duration = Duration::from_millis(20); // 50 Hz
const REPLAY_POLL_INTERVAL: Duration = Duration::from_millis(100); // 10 Hz
const UI_EMIT_MIN_INTERVAL: Duration = Duration::from_millis(100); // 10 Hz throttled

struct ActiveReferenceTrace {
    label: String,
    car_model: String,
    track_name: String,
    track_config: String,
    samples: Vec<TraceSample>,
    corners: Vec<DetectedCorner>,
}

struct SharedState {
    settings: AppSettings,
    active_source: String,
    connection_state: ConnectionState,
    source_mode: SourceMode,
    capabilities: SimulatorCapabilitiesSnapshot,
    telemetry: Option<TelemetryFrame>,
    pace: PaceAnalysis,
    strategy: FuelStrategySnapshot,
    pit_coordinator: PitStopCoordinator,
    processor: TelemetryProcessor,
    trace_recorder: LapTraceRecorder,
    active_reference: Option<ActiveReferenceTrace>,
    explicit_reference_id: Option<String>,
    last_completed_lap_id: Option<i64>,
    live_corner_feedback: Option<LiveCornerFeedback>,
    radio_log: VecDeque<RadioMessage>,
    available_compounds: Vec<String>,
    available_compound_entries: Vec<TyreCompoundInfo>,
    compounds_source: DataQuality,
    last_discovered_car: String,
    voice_status: VoiceStatus,
}

#[derive(Clone)]
struct PollWake {
    pair: Arc<(Mutex<bool>, Condvar)>,
}

impl PollWake {
    fn new() -> Self {
        Self {
            pair: Arc::new((Mutex::new(false), Condvar::new())),
        }
    }

    fn notify(&self) {
        let (lock, cvar) = &*self.pair;
        if let Ok(mut woken) = lock.lock() {
            *woken = true;
            cvar.notify_all();
        }
    }

    fn wait_timeout(&self, duration: Duration) {
        let (lock, cvar) = &*self.pair;
        if let Ok(guard) = lock.lock() {
            let (mut guard, _) = cvar
                .wait_timeout_while(guard, duration, |woken| !*woken)
                .unwrap_or_else(|e| e.into_inner());
            *guard = false;
        }
    }
}

enum AdapterCommand {
    Switch {
        source: String,
        reset_replay: bool,
    },
}

pub struct EngineerRuntime {
    config_store: Arc<ConfigStore>,
    session_store: Arc<SessionStore>,
    shared: Arc<RwLock<SharedState>>,
    tts_queue: Arc<VoicePriorityQueue>,
    ptt: Arc<PushToTalkRecorder>,
    ptt_input: Arc<PttInputListener>,
    quick_pits_executor: Arc<AcQuickPitsExecutor>,
    pitstop_auto_apply: Arc<AtomicBool>,
    app_handle: Arc<Mutex<Option<AppHandle>>>,
    pending_cmd: Arc<Mutex<Option<AdapterCommand>>>,
    wake: PollWake,
    stop_flag: Arc<AtomicBool>,
    poll_handle: Mutex<Option<JoinHandle<()>>>,
}

impl EngineerRuntime {
    pub fn initialize() -> Result<Arc<Self>, DomainError> {
        Self::initialize_in_dir(&default_app_data_dir())
    }

    pub fn initialize_in_dir(data_dir: &std::path::Path) -> Result<Arc<Self>, DomainError> {
        let config_store = Arc::new(ConfigStore::new(data_dir.join("config"))?);
        let session_store = Arc::new(SessionStore::open(data_dir.join("sessions").join("fda_sessions.db"))?);

        let mut settings = config_store.load_settings()?;
        // Auto-detect AC1 across internal AND external drives when not configured yet
        if settings.ac_install_dir.trim().is_empty() {
            if let Some(detected) = auto_detect_ac_install_dir() {
                settings.ac_install_dir = detected.to_string_lossy().into_owned();
                let _ = config_store.save_settings(&settings);
            }
        }

        let initial_source = if settings.simulator_source == "replay" {
            "replay".to_string()
        } else {
            "assetto_corsa".to_string()
        };
        let initial_caps = if initial_source == "replay" {
            TelemetryReplayAdapter::default().capabilities()
        } else {
            let mut ac = AssettoCorsaAdapter::new();
            ac.set_pitstop_auto_apply(settings.pitstop_auto_apply);
            ac.capabilities()
        };
        let initial_mode = if initial_source == "replay" {
            SourceMode::Replay
        } else {
            SourceMode::Live
        };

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
            last_error: None,
        };

        let shared = Arc::new(RwLock::new(SharedState {
            settings: settings.clone(),
            active_source: initial_source,
            connection_state: ConnectionState::Disconnected,
            source_mode: initial_mode,
            capabilities: initial_caps,
            telemetry: None,
            pace: PaceAnalysis::default(),
            strategy: FuelStrategySnapshot::default(),
            pit_coordinator: PitStopCoordinator::new(Box::new(AssistedPitStopExecutor)),
            processor: TelemetryProcessor::default(),
            trace_recorder: LapTraceRecorder::default(),
            active_reference: None,
            explicit_reference_id: None,
            last_completed_lap_id: None,
            live_corner_feedback: None,
            radio_log,
            available_compounds: Vec::new(),
            available_compound_entries: Vec::new(),
            compounds_source: DataQuality::Unavailable,
            last_discovered_car: String::new(),
            voice_status,
        }));

        let app_handle: Arc<Mutex<Option<AppHandle>>> = Arc::new(Mutex::new(None));

        let shared_for_tts = Arc::clone(&shared);
        let handle_for_tts = Arc::clone(&app_handle);
        let tts_queue = Arc::new(VoicePriorityQueue::new(
            tts_backend,
            settings.tts_muted,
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
                Arc::new(move |transcript| {
                    if let Some(rt) = weak_for_transcript.upgrade() {
                        let _ = rt.handle_driver_message(&transcript, "VOICE");
                    }
                }),
                Arc::new(move |is_listening, error| {
                    if let Ok(mut guard) = shared_for_ptt.write() {
                        guard.voice_status.is_listening = is_listening;
                        guard.voice_status.last_error = error;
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
                shared,
                tts_queue,
                ptt,
                ptt_input,
                quick_pits_executor,
                pitstop_auto_apply,
                app_handle,
                pending_cmd: Arc::new(Mutex::new(None)),
                wake: PollWake::new(),
                stop_flag: Arc::new(AtomicBool::new(false)),
                poll_handle: Mutex::new(None),
            }
        });

        // Update initial STT availability after PushToTalkRecorder is wired
        if let Ok(mut guard) = runtime.shared.write() {
            guard.voice_status.stt_available = runtime.ptt.is_stt_available();
            guard.voice_status.stt_backend = runtime.ptt.backend_name().to_string();
        }

        Ok(runtime)
    }

    pub fn attach_app_handle(&self, handle: AppHandle) {
        if let Ok(mut slot) = self.app_handle.lock() {
            *slot = Some(handle);
        }
    }

    pub fn start_polling(self: &Arc<Self>) {
        let Ok(mut slot) = self.poll_handle.lock() else {
            return;
        };
        if slot.is_some() {
            return;
        }
        self.stop_flag.store(false, Ordering::SeqCst);
        let rt = Arc::clone(self);
        let handle = thread::Builder::new()
            .name("fda-sim-poller".into())
            .spawn(move || rt.poll_loop())
            .ok();
        *slot = handle;
    }

    pub fn stop(&self) {
        self.ptt_input.stop();
        self.quick_pits_executor.cancel_active();
        self.stop_flag.store(true, Ordering::SeqCst);
        self.wake.notify();
        if let Ok(mut slot) = self.poll_handle.lock() {
            if let Some(handle) = slot.take() {
                let _ = handle.join();
            }
        }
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

    pub fn update_settings(&self, updated: AppSettings) -> Result<AppSettings, DomainError> {
        let previous_source = self.get_settings().simulator_source;
        let saved = self.config_store.save_settings(&updated)?;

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

        if let Ok(mut guard) = self.shared.write() {
            guard.settings = saved.clone();
            guard.voice_status.stt_model = saved.stt_model.clone();
            guard.voice_status.stt_available = self.ptt.is_stt_available();
            guard.voice_status.stt_backend = self.ptt.backend_name().to_string();
            guard.voice_status.tts_available = tts_avail;
            guard.voice_status.tts_backend = tts_name;
            guard.voice_status.is_muted = saved.tts_muted;
            guard.voice_status.ptt_hotkey = saved.ptt_hotkey.clone();
            guard.voice_status.ptt_controller_label = saved
                .ptt_controller_button
                .as_ref()
                .map(ControllerButtonBinding::display_label);
            if guard.active_source != "replay" {
                let mut ac_adapter = AssettoCorsaAdapter::new();
                ac_adapter.set_pitstop_auto_apply(saved.pitstop_auto_apply);
                guard.capabilities = ac_adapter.capabilities();
            }
            guard.last_discovered_car.clear();
            if let Some(frame) = guard.telemetry.clone() {
                self.refresh_compounds_locked(&mut guard, &frame);
            }
            self.recalculate_strategy_locked(&mut guard);
        }

        if saved.simulator_source != previous_source {
            let _ = self.switch_simulator_source(&saved.simulator_source, false);
        } else {
            self.emit_snapshot();
        }
        Ok(saved)
    }

    pub fn switch_simulator_source(
        &self,
        source: &str,
        reset_replay: bool,
    ) -> EngineerStateSnapshot {
        let normalized = if source == "replay" {
            "replay"
        } else {
            "assetto_corsa"
        };

        if let Ok(mut guard) = self.shared.write() {
            guard.active_source = normalized.to_string();
            guard.source_mode = if normalized == "replay" {
                SourceMode::Replay
            } else {
                SourceMode::Live
            };
            guard.connection_state = ConnectionState::Disconnected;
            guard.capabilities = if normalized == "replay" {
                TelemetryReplayAdapter::default().capabilities()
            } else {
                let mut ac = AssettoCorsaAdapter::new();
                ac.set_pitstop_auto_apply(guard.settings.pitstop_auto_apply);
                ac.capabilities()
            };
            guard.telemetry = None;
            guard.pace = PaceAnalysis::default();
            guard.strategy = FuelStrategySnapshot::default();
            guard.processor.reset();
            guard.trace_recorder.reset();
            guard.active_reference = None;
            guard.explicit_reference_id = None;
            guard.last_completed_lap_id = None;
            guard.live_corner_feedback = None;
            guard.available_compounds.clear();
            guard.available_compound_entries.clear();
            guard.compounds_source = DataQuality::Unavailable;
            guard.last_discovered_car.clear();
            guard.settings.simulator_source = normalized.to_string();
            let _ = self.config_store.save_settings(&guard.settings);
        }

        if let Ok(mut cmd) = self.pending_cmd.lock() {
            *cmd = Some(AdapterCommand::Switch {
                source: normalized.to_string(),
                reset_replay,
            });
        }
        self.wake.notify();

        let label = if normalized == "replay" {
            "FDA Replay (Grabado)"
        } else {
            "Assetto Corsa (AC1)"
        };
        self.append_radio_message(
            MessageCategory::System,
            None,
            format!("Fuente cambiada a {label}."),
            "SYSTEM",
            false,
            SpeechPriority::Info,
        );
        self.emit_snapshot();
        self.get_snapshot()
    }

    pub fn prepare_pit_stop(&self, request: &PitStopRequest) -> Result<PitStopPlan, DomainError> {
        let plan = {
            let mut guard = self
                .shared
                .write()
                .map_err(|_| DomainError::PitStopValidation("Estado ocupado.".into()))?;
            let frame_clone = guard.telemetry.clone();
            let strategy_clone = guard.strategy.clone();
            let pitstop_auto_apply =
                guard.settings.pitstop_auto_apply && guard.source_mode == SourceMode::Live;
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
        let (pending, ctx, is_live_source) = {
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
            (pending, ctx, guard.source_mode == SourceMode::Live)
        };

        // Run outside SharedState RwLock so 50 Hz telemetry polling is never blocked during SendInput.
        let exec_result = if is_live_source {
            self.quick_pits_executor.execute_with_context(&pending, &ctx)
        } else {
            AssistedPitStopExecutor.execute_confirmed_plan(&pending)
        };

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
            plan.compound
                .as_deref()
                .map_or_else(|| "cambio de neumáticos".to_string(), |c| format!("compuesto {c}"))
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

    pub fn handle_driver_message(&self, text: &str, origin: &str) -> DriverReplyPayload {
        let parsed = parse_driver_message(text);
        self.append_radio_message(
            parsed.category,
            Some(parsed.intent_type.as_str()),
            parsed.raw_text.clone(),
            origin,
            false,
            SpeechPriority::Info,
        );

        match parsed.intent_type {
            IntentType::PreparePitStop => {
                let req = PitStopRequest {
                    compound: parsed.pit_params.compound,
                    fuel_to_add_liters: parsed.pit_params.fuel_to_add_liters,
                    change_tyres: parsed.pit_params.change_tyres.unwrap_or(true),
                    refuel: parsed.pit_params.refuel.unwrap_or(true),
                    target_lap: parsed.pit_params.target_lap,
                    repair_bodywork: parsed.pit_params.repair_bodywork,
                    origin: origin.to_string(),
                };
                match self.prepare_pit_stop(&req) {
                    Ok(plan) => DriverReplyPayload {
                        category: parsed.category,
                        intent_type: parsed.intent_type.as_str().to_string(),
                        reply: plan
                            .confirmation_prompt
                            .clone()
                            .unwrap_or_else(|| "Parada preparada.".to_string()),
                        pit_stop: Some(plan),
                    },
                    Err(err) => {
                        let msg = err.to_string();
                        self.append_radio_message(
                            MessageCategory::Alert,
                            Some(parsed.intent_type.as_str()),
                            msg.clone(),
                            "SYSTEM",
                            true,
                            SpeechPriority::Critical,
                        );
                        self.emit_snapshot();
                        DriverReplyPayload {
                            category: parsed.category,
                            intent_type: parsed.intent_type.as_str().to_string(),
                            reply: msg,
                            pit_stop: None,
                        }
                    }
                }
            }
            IntentType::ConfirmPitStop => match self.confirm_pit_stop() {
                Ok(resp) => DriverReplyPayload {
                    category: parsed.category,
                    intent_type: parsed.intent_type.as_str().to_string(),
                    reply: resp.result.message,
                    pit_stop: Some(resp.pit_stop),
                },
                Err(err) => {
                    let msg = err.to_string();
                    self.append_radio_message(
                        MessageCategory::EngineerReply,
                        Some(parsed.intent_type.as_str()),
                        msg.clone(),
                        "SYSTEM",
                        true,
                        SpeechPriority::Reply,
                    );
                    self.emit_snapshot();
                    DriverReplyPayload {
                        category: parsed.category,
                        intent_type: parsed.intent_type.as_str().to_string(),
                        reply: msg,
                        pit_stop: None,
                    }
                }
            },
            IntentType::CancelPitStop => {
                let plan = self.cancel_pit_stop();
                DriverReplyPayload {
                    category: parsed.category,
                    intent_type: parsed.intent_type.as_str().to_string(),
                    reply: "Parada cancelada.".to_string(),
                    pit_stop: Some(plan),
                }
            }
            IntentType::CornerTimeLoss => {
                let reply = self.build_corner_time_loss_voice_reply();
                self.append_radio_message(
                    MessageCategory::EngineerReply,
                    Some(parsed.intent_type.as_str()),
                    reply.clone(),
                    "SYSTEM",
                    true,
                    SpeechPriority::Reply,
                );
                self.emit_snapshot();
                DriverReplyPayload {
                    category: parsed.category,
                    intent_type: parsed.intent_type.as_str().to_string(),
                    reply,
                    pit_stop: None,
                }
            }
            _ => {
                let snapshot = self.get_snapshot();
                let reply = build_query_reply(parsed.intent_type, &snapshot);
                self.append_radio_message(
                    MessageCategory::EngineerReply,
                    Some(parsed.intent_type.as_str()),
                    reply.clone(),
                    "SYSTEM",
                    true,
                    SpeechPriority::Reply,
                );
                self.emit_snapshot();
                DriverReplyPayload {
                    category: parsed.category,
                    intent_type: parsed.intent_type.as_str().to_string(),
                    reply,
                    pit_stop: None,
                }
            }
        }
    }

    fn build_corner_time_loss_voice_reply(&self) -> String {
        let (driver, source_mode_str, last_lap_id, explicit_ref_id, active_car_track) = {
            let Ok(guard) = self.shared.read() else {
                return "Estado ocupado para analizar curvas.".to_string();
            };
            let mode = if guard.source_mode == SourceMode::Replay {
                "REPLAY"
            } else {
                "LIVE"
            };
            let car_track = guard.telemetry.as_ref().map(|f| {
                (
                    f.car_model.clone(),
                    f.track_name.clone(),
                    f.track_config.clone(),
                )
            });
            (
                guard.settings.driver_name.clone(),
                mode,
                guard.last_completed_lap_id,
                guard.explicit_reference_id.clone(),
                car_track,
            )
        };

        let target_opt = last_lap_id
            .and_then(|id| self.session_store.get_lap_with_trace(id, &driver).ok())
            .or_else(|| {
                let (car, track, cfg) = active_car_track.as_ref()?;
                self.session_store.get_latest_lap_with_trace(
                    car,
                    track,
                    cfg,
                    Some(source_mode_str),
                    &driver,
                    true,
                )
            });

        let Some((target_rec, target_trace)) = target_opt else {
            return "Aún no tengo una vuelta limpia completada con trazada para comparar curvas."
                .to_string();
        };

        let explicit_match = explicit_ref_id.as_deref().and_then(|ref_id| {
            let (rec, trace) = self
                .session_store
                .get_reference_lap_with_trace(ref_id)
                .ok()?;
            if rec.car_model.eq_ignore_ascii_case(&target_rec.car_model)
                && rec.track_name.eq_ignore_ascii_case(&target_rec.track_name)
                && rec.track_config.eq_ignore_ascii_case(&target_rec.track_config)
            {
                Some((rec, trace))
            } else {
                None
            }
        });

        let (is_explicit_ref, ref_label, ref_lap_ms, ref_track_len, ref_trace, compat) =
            if let Some((rec, trace)) = explicit_match {
                let compat = check_compatibility(
                    &TargetLapCompatibility {
                        car_model: &target_rec.car_model,
                        track_name: &target_rec.track_name,
                        track_config: &target_rec.track_config,
                        compound: &target_rec.tyre_compound,
                        setup_hash: None,
                        road_temp_c: None,
                    },
                    &ReferenceLapCompatibility {
                        car_model: &rec.car_model,
                        track_name: &rec.track_name,
                        track_config: &rec.track_config,
                        compound: &rec.tyre_compound,
                        setup_name: &rec.setup_name,
                        setup_hash: rec.setup_hash.as_deref(),
                        road_temp_c: rec.road_temp_c,
                    },
                );
                (
                    true,
                    format!("{} ({})", rec.driver_name, rec.setup_name),
                    rec.lap_time_ms,
                    rec.track_length_m,
                    trace,
                    compat,
                )
            } else {
                let Some((best_rec, best_trace)) =
                    self.session_store.get_best_lap_for_car_track_in_mode(
                        &target_rec.car_model,
                        &target_rec.track_name,
                        &target_rec.track_config,
                        Some(source_mode_str),
                        &driver,
                    )
                else {
                    return "Aún no tengo una vuelta de referencia válida con trazada para comparar curvas.".to_string();
                };

                if best_rec.id == target_rec.id {
                    return "Tu última vuelta es tu mejor vuelta propia hasta ahora; completa otra vuelta para comparar curvas.".to_string();
                }

                let compat = CompatibilityReport {
                    status: SetupCompatibility::ExactSetupMatch,
                    headline: "Mejor vuelta propia".to_string(),
                    notices: Vec::new(),
                };
                (
                    false,
                    format!("Mejor propia (Vta {})", best_rec.lap_number),
                    best_rec.lap_time_ms,
                    best_rec.track_length_m,
                    best_trace,
                    compat,
                )
            };

        match compare_traces(
            &CompareLapMeta {
                label: format!("Vuelta {}", target_rec.lap_number),
                lap_time_ms: target_rec.lap_time_ms,
                track_length_m: target_rec.track_length_m,
            },
            &target_trace,
            &CompareLapMeta {
                label: ref_label,
                lap_time_ms: ref_lap_ms,
                track_length_m: ref_track_len,
            },
            &ref_trace,
            compat,
        ) {
            Ok(cmp) => build_corner_time_loss_reply(&cmp, is_explicit_ref),
            Err(_) => {
                "No pude alinear la trazada de la última vuelta para analizar las curvas."
                    .to_string()
            }
        }
    }

    pub fn start_ptt(&self) -> VoiceStatus {
        self.ptt.start_recording();
        self.get_snapshot().voice
    }

    pub fn stop_ptt(&self) -> VoiceStatus {
        self.ptt.stop_recording();
        self.get_snapshot().voice
    }

    pub fn update_ptt_bindings(
        &self,
        hotkey: String,
        controller: Option<ControllerButtonBinding>,
    ) {
        self.ptt_input
            .update_bindings(hotkey.clone(), controller.clone());
        if let Ok(mut guard) = self.shared.write() {
            guard.voice_status.ptt_hotkey = hotkey;
            guard.voice_status.ptt_controller_label = controller
                .as_ref()
                .map(ControllerButtonBinding::display_label);
        }
        self.emit_snapshot();
    }

    pub fn capture_controller_button(
        &self,
        timeout_ms: u64,
    ) -> Result<Option<ControllerButtonBinding>, String> {
        let clamped_ms = timeout_ms.clamp(500, 30_000);
        self.ptt_input
            .capture_controller_button(Duration::from_millis(clamped_ms))
    }

    pub fn cancel_controller_capture(&self) {
        self.ptt_input.cancel_controller_capture();
    }

    pub fn set_ptt_capture_paused(&self, paused: bool) {
        self.ptt_input.set_capture_paused(paused);
    }

    pub fn list_radio_history(&self, limit: usize) -> Vec<RadioMessage> {
        self.session_store.list_recent_radio(limit.clamp(1, 200))
    }

    pub fn list_sessions(&self, limit: usize) -> Vec<SessionRecord> {
        self.session_store.list_sessions(limit.clamp(1, 100))
    }

    pub fn list_session_laps(&self, session_id: i64) -> Vec<StoredLapRecord> {
        let driver = self.get_settings().driver_name;
        self.session_store.list_session_laps(session_id, &driver)
    }

    pub fn list_reference_laps(&self) -> Vec<ReferenceLapRecord> {
        self.session_store.list_reference_laps()
    }

    pub fn list_ac_setups(&self, car_model: &str, track_name: &str) -> Vec<AcSetupFileInfo> {
        list_ac_setup_files(car_model, track_name)
    }

    pub fn export_lap_fdalap(
        &self,
        lap_id: i64,
        setup_name: &str,
        setup_hash: Option<String>,
    ) -> Result<String, DomainError> {
        let driver = self.get_settings().driver_name;
        let (record, trace) = self.session_store.get_lap_with_trace(lap_id, &driver)?;
        let (road_temp_c, surface_grip) = self
            .shared
            .read()
            .ok()
            .and_then(|g| g.telemetry.as_ref().map(|t| (t.environment.road_temp_c, t.environment.surface_grip)))
            .unwrap_or((None, None));
        let clean_setup_name = if setup_name.trim().is_empty() {
            "Setup sin etiqueta".to_string()
        } else {
            setup_name.trim().to_string()
        };
        let file = FdaLapFile {
            format_version: FDALAP_FORMAT_VERSION,
            driver_name: driver,
            car_model: record.car_model,
            track_name: record.track_name,
            track_config: record.track_config,
            lap_time_ms: record.lap_time_ms,
            tyre_compound: record.tyre_compound,
            road_temp_c,
            surface_grip,
            setup_name: clean_setup_name,
            setup_hash,
            track_length_m: record.track_length_m,
            exported_at_ms: now_ms(),
            trace,
        };
        serialize_fdalap(&file)
    }

    pub fn import_reference_fdalap(&self, json_text: &str) -> Result<ReferenceLapRecord, DomainError> {
        let parsed = parse_fdalap(json_text)?;
        let record = ReferenceLapRecord {
            id: Uuid::new_v4().to_string()[..12].to_string(),
            driver_name: parsed.driver_name,
            car_model: parsed.car_model,
            track_name: parsed.track_name,
            track_config: parsed.track_config,
            lap_time_ms: parsed.lap_time_ms,
            tyre_compound: parsed.tyre_compound,
            road_temp_c: parsed.road_temp_c,
            surface_grip: parsed.surface_grip,
            setup_name: parsed.setup_name,
            setup_hash: parsed.setup_hash,
            track_length_m: parsed.track_length_m,
            imported_at_ms: now_ms(),
        };
        self.session_store.save_reference_lap(&record, &parsed.trace)?;
        Ok(record)
    }

    pub fn delete_reference_lap(&self, id: &str) -> Result<(), DomainError> {
        self.session_store.delete_reference_lap(id)
    }

    pub fn set_active_reference_lap(&self, reference_id: Option<&str>) -> Result<(), DomainError> {
        let (next_id, next_ref) = match reference_id {
            Some(id) if !id.trim().is_empty() => {
                let trimmed = id.trim().to_string();
                let (rec, trace) = self.session_store.get_reference_lap_with_trace(&trimmed)?;
                let corners = detect_corners(&trace);
                (
                    Some(trimmed),
                    Some(ActiveReferenceTrace {
                        label: format!("{} ({})", rec.driver_name, rec.setup_name),
                        car_model: rec.car_model,
                        track_name: rec.track_name,
                        track_config: rec.track_config,
                        samples: trace,
                        corners,
                    }),
                )
            }
            _ => (None, None),
        };
        if let Ok(mut guard) = self.shared.write() {
            guard.explicit_reference_id = next_id;
            guard.active_reference = next_ref;
        }
        self.emit_snapshot();
        Ok(())
    }

    pub fn compare_laps(
        &self,
        target_lap_id: i64,
        ref_kind: &str,
        ref_lap_id: Option<i64>,
        ref_external_id: Option<&str>,
        target_setup_hash: Option<&str>,
    ) -> Result<LapComparisonResult, DomainError> {
        let driver = self.get_settings().driver_name;
        let (target_rec, target_trace) = self
            .session_store
            .get_lap_with_trace(target_lap_id, &driver)?;

        let session_source_mode = self
            .session_store
            .get_session_source_mode(target_rec.session_id);

        // Compute Theoretical Best from active session clean laps (if >= 2), falling back to historical clean laps for same car/track/mode
        let session_candidates = self.session_store.list_valid_laps_with_traces_for_session(
            target_rec.session_id,
            &driver,
            30,
        );
        let (theo_scope_label, theo_synthesized) = if session_candidates.len() >= 2 {
            let count = session_candidates.len();
            (
                format!("{count} vueltas limpias · Sesión actual"),
                synthesize_theoretical_best(&session_candidates),
            )
        } else {
            let hist_candidates =
                self.session_store.list_valid_laps_with_traces_for_car_track(
                    &target_rec.car_model,
                    &target_rec.track_name,
                    &target_rec.track_config,
                    session_source_mode.as_deref(),
                    &driver,
                    30,
                );
            let count = hist_candidates.len();
            let label = if count >= 2 {
                format!("{count} vueltas limpias · Histórico coche/circuito")
            } else {
                "1 vuelta limpia registrada".to_string()
            };
            (label, synthesize_theoretical_best(&hist_candidates))
        };

        let (ref_label, ref_lap_ms, ref_track_len, ref_trace, compatibility) = match ref_kind {
            "theoretical" => {
                let theo = theo_synthesized.as_ref().ok_or_else(|| {
                    DomainError::Storage(
                        "Se necesita al menos 1 vuelta limpia con trazada para calcular el Mejor Teórico.".into(),
                    )
                })?;
                let compat = CompatibilityReport {
                    status: SetupCompatibility::ExactSetupMatch,
                    headline: format!("Mejor Teórico por segmentos ({theo_scope_label})"),
                    notices: Vec::new(),
                };
                (
                    "Mejor Teórico (Óptimo)".to_string(),
                    theo.theoretical_lap_ms,
                    theo.track_length_m,
                    theo.composite_trace.clone(),
                    compat,
                )
            }
            "external" => {
                let ext_id = ref_external_id.ok_or_else(|| {
                    DomainError::Storage("Selecciona una vuelta de referencia .fdalap.".into())
                })?;
                let (rec, trace) = self.session_store.get_reference_lap_with_trace(ext_id)?;
                let compat = check_compatibility(
                    &TargetLapCompatibility {
                        car_model: &target_rec.car_model,
                        track_name: &target_rec.track_name,
                        track_config: &target_rec.track_config,
                        compound: &target_rec.tyre_compound,
                        setup_hash: target_setup_hash,
                        road_temp_c: None,
                    },
                    &ReferenceLapCompatibility {
                        car_model: &rec.car_model,
                        track_name: &rec.track_name,
                        track_config: &rec.track_config,
                        compound: &rec.tyre_compound,
                        setup_name: &rec.setup_name,
                        setup_hash: rec.setup_hash.as_deref(),
                        road_temp_c: rec.road_temp_c,
                    },
                );
                (
                    format!("Ref: {} ({})", rec.driver_name, rec.setup_name),
                    rec.lap_time_ms,
                    rec.track_length_m,
                    trace,
                    compat,
                )
            }
            "lap" => {
                let id = ref_lap_id.ok_or_else(|| {
                    DomainError::Storage("Selecciona una vuelta para comparar.".into())
                })?;
                let (rec, trace) = self.session_store.get_lap_with_trace(id, &driver)?;
                let compat = CompatibilityReport {
                    status: SetupCompatibility::SameCarTrackSetupUnverified,
                    headline: format!("Comparación interna · Vuelta {}", rec.lap_number),
                    notices: Vec::new(),
                };
                (
                    format!("Vuelta {} (local)", rec.lap_number),
                    rec.lap_time_ms,
                    rec.track_length_m,
                    trace,
                    compat,
                )
            }
            _ => {
                let best = self
                    .session_store
                    .get_best_lap_for_car_track_in_mode(
                        &target_rec.car_model,
                        &target_rec.track_name,
                        &target_rec.track_config,
                        session_source_mode.as_deref(),
                        &driver,
                    )
                    .or_else(|| {
                        self.session_store.get_best_lap_for_car_track(
                            &target_rec.car_model,
                            &target_rec.track_name,
                            &target_rec.track_config,
                            &driver,
                        )
                    })
                    .ok_or_else(|| {
                        DomainError::Storage(
                            "No hay una vuelta rápida con trazada guardada para este coche y circuito.".into(),
                        )
                    })?;
                let compat = CompatibilityReport {
                    status: SetupCompatibility::ExactSetupMatch,
                    headline: "Mejor vuelta histórica propia".to_string(),
                    notices: Vec::new(),
                };
                (
                    format!("Récord personal (Vta {})", best.0.lap_number),
                    best.0.lap_time_ms,
                    best.0.track_length_m,
                    best.1,
                    compat,
                )
            }
        };

        let mut comparison = compare_traces(
            &CompareLapMeta {
                label: format!("Vuelta {}", target_rec.lap_number),
                lap_time_ms: target_rec.lap_time_ms,
                track_length_m: target_rec.track_length_m,
            },
            &target_trace,
            &CompareLapMeta {
                label: ref_label,
                lap_time_ms: ref_lap_ms,
                track_length_m: ref_track_len,
            },
            &ref_trace,
            compatibility,
        )?;

        if let Some(theo) = theo_synthesized.as_ref() {
            if comparison.segments.len() == theo.segment_winner_laps.len() {
                for (seg, winner_lap) in comparison
                    .segments
                    .iter_mut()
                    .zip(theo.segment_winner_laps.iter())
                {
                    seg.best_lap_number = *winner_lap;
                }
            }
        }
        comparison.theoretical_best = build_theoretical_summary(
            theo_synthesized.as_ref(),
            target_rec.lap_time_ms,
            &theo_scope_label,
        );

        let ac_dir = self.get_settings().ac_install_dir;
        comparison.track_ribbon = resolve_track_ribbon_and_backfill_elevation(
            &ac_dir,
            &target_rec.track_name,
            &target_rec.track_config,
            &mut comparison.bins,
        );
        Ok(comparison)
    }

    pub fn emit_snapshot(&self) {
        emit_snapshot_static(&self.app_handle, &self.shared);
    }

    fn poll_loop(&self) {
        let mut ac_adapter = AssettoCorsaAdapter::new();
        let mut replay_adapter = TelemetryReplayAdapter::default();
        let mut use_replay = self
            .shared
            .read()
            .is_ok_and(|g| g.active_source == "replay");
        let mut last_emit = Instant::now() - UI_EMIT_MIN_INTERVAL;

        while !self.stop_flag.load(Ordering::Relaxed) {
            if let Ok(mut cmd_slot) = self.pending_cmd.lock() {
                if let Some(AdapterCommand::Switch {
                    source,
                    reset_replay,
                }) = cmd_slot.take()
                {
                    ac_adapter.disconnect();
                    replay_adapter.disconnect();
                    use_replay = source == "replay";
                    if use_replay && reset_replay {
                        replay_adapter.reset();
                    }
                }
            }

            ac_adapter.set_pitstop_auto_apply(self.pitstop_auto_apply.load(Ordering::Relaxed));

            let interval = if use_replay {
                REPLAY_POLL_INTERVAL
            } else {
                AC1_POLL_INTERVAL
            };
            let adapter: &mut dyn SimulatorAdapter = if use_replay {
                &mut replay_adapter
            } else {
                &mut ac_adapter
            };

            if !adapter.is_connected() && !adapter.connect() {
                if self.handle_disconnect() {
                    self.emit_snapshot();
                }
                self.wake.wait_timeout(Duration::from_secs(1));
                continue;
            }

            match adapter.read_frame() {
                Some(frame) => {
                    let completed_lap = self.process_frame(&frame);
                    if completed_lap || last_emit.elapsed() >= UI_EMIT_MIN_INTERVAL {
                        self.emit_snapshot();
                        last_emit = Instant::now();
                    }
                }
                None => {
                    if !adapter.is_connected() && self.handle_disconnect() {
                        self.emit_snapshot();
                    }
                }
            }

            self.wake.wait_timeout(interval);
        }

        ac_adapter.disconnect();
        replay_adapter.disconnect();
    }

    fn process_frame(&self, frame: &TelemetryFrame) -> bool {
        let mut completed = false;
        let Ok(mut guard) = self.shared.write() else {
            return false;
        };

        let target_state = if frame.source_mode == SourceMode::Replay {
            ConnectionState::Replay
        } else {
            ConnectionState::Connected
        };
        guard.connection_state = target_state;

        let baseline = self
            .config_store
            .get_car_profile(&frame.car_model)
            .and_then(|p| p.baseline_fuel_per_lap_liters);

        let processed = guard.processor.process_frame(frame, baseline);

        if processed.session_changed {
            let source_mode_str = if frame.source_mode == SourceMode::Replay {
                "REPLAY"
            } else {
                "LIVE"
            };
            self.session_store.start_session(
                &frame.simulator_name,
                source_mode_str,
                &frame.car_model,
                &frame.track_name,
                &frame.track_config,
                frame.session_type.as_str(),
            );
            guard.trace_recorder.reset();
            guard.last_completed_lap_id = None;

            if let Some(ref active) = guard.active_reference {
                let same_scope = active.car_model.eq_ignore_ascii_case(&frame.car_model)
                    && active.track_name.eq_ignore_ascii_case(&frame.track_name)
                    && active.track_config.eq_ignore_ascii_case(&frame.track_config);
                if !same_scope {
                    guard.active_reference = None;
                    guard.explicit_reference_id = None;
                }
            }

            self.refresh_compounds_locked(&mut guard, frame);
            if guard.active_reference.is_none() {
                if let Some((best_rec, best_trace)) =
                    self.session_store.get_best_lap_for_car_track_in_mode(
                        &frame.car_model,
                        &frame.track_name,
                        &frame.track_config,
                        Some(source_mode_str),
                        &guard.settings.driver_name,
                    )
                {
                    let corners = detect_corners(&best_trace);
                    guard.active_reference = Some(ActiveReferenceTrace {
                        label: format!("Mejor propia (Vta {})", best_rec.lap_number),
                        car_model: best_rec.car_model,
                        track_name: best_rec.track_name,
                        track_config: best_rec.track_config,
                        samples: best_trace,
                        corners,
                    });
                }
            }
        }

        if let Some(ref lap) = processed.completed_lap {
            let finalized_trace = guard.trace_recorder.finalize_lap();
            if let Some(lap_id) = self.session_store.record_lap(lap) {
                if let (Some(trace), Some(session_id)) =
                    (finalized_trace, self.session_store.active_session_id())
                {
                    if !trace.samples.is_empty() {
                        self.session_store.record_lap_trace(
                            lap_id,
                            session_id,
                            trace.track_length_m,
                            &trace.samples,
                        );
                        if lap.is_valid_for_pace {
                            guard.last_completed_lap_id = Some(lap_id);
                        }
                        let replace_auto = guard.active_reference.is_none()
                            || (guard.active_reference.as_ref().is_some_and(|r| {
                                r.label.starts_with("Mejor propia")
                                    && r.car_model.eq_ignore_ascii_case(&frame.car_model)
                                    && r.track_name.eq_ignore_ascii_case(&frame.track_name)
                            }) && lap.is_valid_for_pace
                                && Some(lap.lap_time_ms) == processed.pace.best_lap_ms);
                        if replace_auto && lap.is_valid_for_pace {
                            let corners = detect_corners(&trace.samples);
                            guard.active_reference = Some(ActiveReferenceTrace {
                                label: format!("Mejor propia (Vta {})", lap.lap_number),
                                car_model: frame.car_model.clone(),
                                track_name: frame.track_name.clone(),
                                track_config: frame.track_config.clone(),
                                samples: trace.samples,
                                corners,
                            });
                        }
                    }
                }
            }
            completed = true;
        }

        if !frame.is_in_pit {
            guard.trace_recorder.record_tick(frame);
        }

        guard.live_corner_feedback = guard.active_reference.as_ref().and_then(|active_ref| {
            if !active_ref.car_model.eq_ignore_ascii_case(&frame.car_model)
                || !active_ref.track_name.eq_ignore_ascii_case(&frame.track_name)
            {
                return None;
            }
            evaluate_live_corner(frame, &active_ref.samples, &active_ref.corners, &active_ref.label)
        });

        guard.pace = processed.pace;
        let margin = guard.settings.safety_margin_laps;
        guard.strategy = calculate_fuel_strategy(
            Some(frame),
            &processed.fuel_metrics,
            processed.reference_lap_ms,
            margin,
        );
        guard.telemetry = Some(frame.clone());
        completed
    }

    fn refresh_compounds_locked(&self, guard: &mut SharedState, frame: &TelemetryFrame) {
        if !guard.last_discovered_car.is_empty() && guard.last_discovered_car == frame.car_model {
            return;
        }
        guard.last_discovered_car = frame.car_model.clone();

        if !frame.tyres.available_compounds.is_empty() {
            guard.available_compounds = frame.tyres.available_compounds.clone();
            guard.available_compound_entries = frame
                .tyres
                .available_compounds
                .iter()
                .enumerate()
                .map(|(index, name)| TyreCompoundInfo {
                    index,
                    name: name.clone(),
                    short_name: String::new(),
                })
                .collect();
            guard.compounds_source = frame.tyres.available_compounds_quality;
            return;
        }

        let discovered =
            discover_car_compound_entries(&guard.settings.ac_install_dir, &frame.car_model);
        if !discovered.compounds.is_empty() {
            guard.available_compounds = discovered.compounds;
            guard.available_compound_entries = discovered.entries;
            guard.compounds_source = discovered.quality;
            return;
        }

        if let Some(profile) = self.config_store.get_car_profile(&frame.car_model) {
            if !profile.available_compounds.is_empty() {
                guard.available_compound_entries = profile
                    .available_compounds
                    .iter()
                    .enumerate()
                    .map(|(index, name)| TyreCompoundInfo {
                        index,
                        name: name.clone(),
                        short_name: String::new(),
                    })
                    .collect();
                guard.available_compounds = profile.available_compounds;
                guard.compounds_source = DataQuality::ManualProfile;
                return;
            }
        }

        guard.available_compounds.clear();
        guard.available_compound_entries.clear();
        guard.compounds_source = DataQuality::Unavailable;
    }

    fn recalculate_strategy_locked(&self, guard: &mut SharedState) {
        let Some(frame) = guard.telemetry.clone() else {
            return;
        };
        let baseline = self
            .config_store
            .get_car_profile(&frame.car_model)
            .and_then(|p| p.baseline_fuel_per_lap_liters);
        let processed = guard.processor.process_frame(&frame, baseline);
        guard.pace = processed.pace;
        guard.strategy = calculate_fuel_strategy(
            Some(&frame),
            &processed.fuel_metrics,
            processed.reference_lap_ms,
            guard.settings.safety_margin_laps,
        );
    }

    fn handle_disconnect(&self) -> bool {
        if let Ok(mut guard) = self.shared.write() {
            return self.handle_disconnect_locked(&mut guard);
        }
        false
    }

    fn handle_disconnect_locked(&self, guard: &mut SharedState) -> bool {
        if guard.connection_state == ConnectionState::Disconnected {
            return false;
        }
        guard.connection_state = ConnectionState::Disconnected;
        guard.telemetry = None;
        guard.live_corner_feedback = None;
        guard.last_completed_lap_id = None;
        guard.pace = PaceAnalysis::default();
        guard.strategy = FuelStrategySnapshot::default();
        guard.processor.reset();
        guard.trace_recorder.reset();
        guard.available_compounds.clear();
        guard.available_compound_entries.clear();
        guard.compounds_source = DataQuality::Unavailable;
        guard.last_discovered_car.clear();
        true
    }

    fn append_radio_message(
        &self,
        category: MessageCategory,
        intent_type: Option<&str>,
        text: String,
        origin: &str,
        speak: bool,
        priority: SpeechPriority,
    ) {
        let msg = RadioMessage {
            id: Uuid::new_v4().to_string()[..10].to_string(),
            timestamp_ms: now_ms(),
            category,
            intent_type: intent_type.map(ToOwned::to_owned),
            text: text.clone(),
            origin: origin.to_string(),
        };
        if let Ok(mut guard) = self.shared.write() {
            if guard.radio_log.len() >= MAX_RADIO_LOG {
                guard.radio_log.pop_front();
            }
            guard.radio_log.push_back(msg.clone());
        }
        self.session_store.record_radio_message(&msg);
        if speak {
            self.tts_queue.enqueue(text, priority);
        }
    }
}

fn build_snapshot_from_guard(guard: &SharedState) -> EngineerStateSnapshot {
    EngineerStateSnapshot {
        connection_state: guard.connection_state,
        source_mode: guard.source_mode,
        simulator_source: guard.active_source.clone(),
        capabilities: guard.capabilities.clone(),
        telemetry: guard.telemetry.clone(),
        pace: guard.pace.clone(),
        strategy: guard.strategy.clone(),
        pit_stop: guard.pit_coordinator.current_plan(),
        voice: guard.voice_status.clone(),
        radio_log: guard.radio_log.iter().cloned().collect(),
        available_compounds: guard.available_compounds.clone(),
        compounds_source: guard.compounds_source,
        live_corner_feedback: guard.live_corner_feedback.clone(),
    }
}

fn emit_snapshot_static(app_handle: &Arc<Mutex<Option<AppHandle>>>, shared: &Arc<RwLock<SharedState>>) {
    let maybe_handle = app_handle.lock().ok().and_then(|g| g.clone());
    let Some(handle) = maybe_handle else {
        return;
    };
    if let Ok(guard) = shared.read() {
        let snapshot = build_snapshot_from_guard(&guard);
        let _ = handle.emit(SNAPSHOT_EVENT, snapshot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use crate::core::models::{
        EnvironmentTelemetry, LapSummary, RaceFlag, SessionType, SimStatus, TyreTelemetry,
        WheelQuad,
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

    fn make_trace_with_corner(brake_start_m: f32, min_speed_kmh: f32, lap_time_ms: i32) -> Vec<TraceSample> {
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
            position: 1,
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
    fn corner_time_loss_voice_query_compares_against_best_lap_and_explicit_ref() {
        let dir = unique_temp_dir("fda_rt_r2");
        let rt = EngineerRuntime::initialize_in_dir(&dir).unwrap();

        // No lap yet -> helpful Spanish message
        let empty_reply = rt.handle_driver_message("¿En qué curva pierdo más tiempo?", "VOICE");
        assert_eq!(empty_reply.intent_type, "CORNER_TIME_LOSS");
        assert!(empty_reply.reply.contains("vuelta limpia"));

        // Seed active session + telemetry + best lap (brakes at 330m) + slower lap (brakes at 345m => 15m later)
        let session_id = rt
            .session_store
            .start_session("Assetto Corsa (AC1)", "LIVE", "gt3", "monza", "", "RACE")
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
            })
            .unwrap();
        let best_trace = make_trace_with_corner(330.0, 102.0, 88_000);
        rt.session_store
            .record_lap_trace(lap1_id, session_id, 2000.0, &best_trace);

        {
            let mut g = rt.shared.write().unwrap();
            g.connection_state = ConnectionState::Connected;
            g.telemetry = Some(make_frame("gt3", "monza", 1));
            g.last_completed_lap_id = Some(lap1_id);
        }

        // When latest lap == own best lap
        let same_reply = rt.handle_driver_message("¿Dónde estoy perdiendo tiempo?", "VOICE");
        assert!(same_reply.reply.contains("mejor vuelta propia"));

        // Add slower lap 2 braking 15m later (345m vs 330m -> brake_diff_m = -15)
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
            })
            .unwrap();
        let slow_trace = make_trace_with_corner(345.0, 96.0, 88_500);
        rt.session_store
            .record_lap_trace(lap2_id, session_id, 2000.0, &slow_trace);

        {
            let mut g = rt.shared.write().unwrap();
            g.last_completed_lap_id = Some(lap2_id);
        }

        let res = rt.handle_driver_message("¿En qué curva pierdo más tiempo?", "VOICE");
        assert_eq!(res.intent_type, "CORNER_TIME_LOSS");
        assert!(res.reply.contains("Curva 1"), "reply was: {}", res.reply);
        assert!(
            res.reply.contains("te pasaste 15 metros de frenada"),
            "reply was: {}",
            res.reply
        );

        // Now test explicit .fdalap reference override (braking at 320m -> 25m earlier than lap 2)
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
            track_length_m: 2000.0,
            imported_at_ms: 3000,
        };
        let ext_trace = make_trace_with_corner(320.0, 108.0, 87_000);
        rt.session_store.save_reference_lap(&ext_ref, &ext_trace).unwrap();
        rt.set_active_reference_lap(Some("ext_pro_1")).unwrap();

        let ext_res = rt.handle_driver_message("¿Dónde estoy perdiendo tiempo?", "VOICE");
        assert!(
            ext_res.reply.contains("te pasaste 25 metros de frenada"),
            "reply was: {}",
            ext_res.reply
        );

        rt.stop();
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn handle_disconnect_locked_resets_session_and_telemetry_state() {
        let dir = unique_temp_dir("fda_rt_r4");
        let rt = EngineerRuntime::initialize_in_dir(&dir).unwrap();

        {
            let mut g = rt.shared.write().unwrap();
            g.connection_state = ConnectionState::Connected;
            g.telemetry = Some(make_frame("abarth500", "monza", 3));
            g.last_completed_lap_id = Some(42);
            g.available_compounds = vec!["Dry".into(), "Wet".into()];
            g.available_compound_entries = vec![TyreCompoundInfo {
                index: 0,
                name: "Dry".into(),
                short_name: "D".into(),
            }];
            g.compounds_source = DataQuality::Live;
            g.last_discovered_car = "abarth500".into();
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

        let snap = rt.get_snapshot();
        assert_eq!(snap.connection_state, ConnectionState::Disconnected);
        assert!(snap.telemetry.is_none());
        assert!(snap.live_corner_feedback.is_none());
        assert!(snap.available_compounds.is_empty());
        assert_eq!(snap.compounds_source, DataQuality::Unavailable);

        rt.stop();
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn prepare_and_confirm_pit_stop_respects_auto_apply_and_dynamic_reply() {
        let dir = unique_temp_dir("fda_rt_r1");
        let rt = EngineerRuntime::initialize_in_dir(&dir).unwrap();

        // Update settings to Assisted Safe (pitstop_auto_apply = false)
        let mut settings = rt.get_settings();
        settings.pitstop_auto_apply = false;
        rt.update_settings(settings).unwrap();
        assert!(!rt.get_snapshot().capabilities.supports_pitstop_write);

        // Update settings to Quick Pits auto-apply = true
        let mut settings = rt.get_settings();
        settings.pitstop_auto_apply = true;
        rt.update_settings(settings).unwrap();
        assert!(rt.get_snapshot().capabilities.supports_pitstop_write);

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
        assert_eq!(plan.execution_mode, PitExecutionMode::QuickPitsExperimental);

        let confirmed = rt.confirm_pit_stop().unwrap();
        assert_eq!(confirmed.pit_stop.status, PitStopStatus::Confirmed);
        let radio = rt.list_radio_history(5);
        let last_msg = radio.last().unwrap();
        assert!(!last_msg.text.contains("Modo Asistido Seguro."));

        rt.stop();
        let _ = fs::remove_dir_all(dir);
    }
}
