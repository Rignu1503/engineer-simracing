//! Shared runtime state container, wake condvar, and Tauri snapshot emitter.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::Duration;

use tauri::{AppHandle, Emitter};

use crate::ai::conversation_memory::ConversationMemory;
use crate::core::models::{
    AppSettings, ConnectionState, DataQuality, DetectedCorner, EngineerStateSnapshot,
    FuelStrategySnapshot, LiveCornerFeedback, PaceAnalysis, RaceRulesConfig, RadioMessage,
    ResolvedActiveSetup, SimulatorCapabilitiesSnapshot, SourceMode, TelemetryFrame,
    TrackPitProfile, TraceSample, TyreCompoundInfo, VoiceStatus,
};
use crate::pitstop::coordinator::PitStopCoordinator;
use crate::storage::strategy_repo::HistoricalCompoundLapRow;
use crate::telemetry::processor::TelemetryProcessor;
use crate::telemetry::trace_recorder::LapTraceRecorder;

pub const SNAPSHOT_EVENT: &str = "engineer:snapshot";
pub const MAX_RADIO_LOG: usize = 100;

pub(crate) struct ActiveReferenceTrace {
    pub label: String,
    pub car_model: String,
    pub track_name: String,
    pub track_config: String,
    pub samples: Vec<TraceSample>,
    pub corners: Vec<DetectedCorner>,
}

pub(crate) struct SharedState {
    pub settings: AppSettings,
    pub connection_state: ConnectionState,
    pub capabilities: SimulatorCapabilitiesSnapshot,
    pub telemetry: Option<TelemetryFrame>,
    pub pace: PaceAnalysis,
    pub strategy: FuelStrategySnapshot,
    pub pit_coordinator: PitStopCoordinator,
    pub processor: TelemetryProcessor,
    pub trace_recorder: LapTraceRecorder,
    pub active_reference: Option<ActiveReferenceTrace>,
    pub explicit_reference_id: Option<String>,
    pub active_setup: Option<ResolvedActiveSetup>,
    pub last_completed_lap_id: Option<i64>,
    pub live_corner_feedback: Option<LiveCornerFeedback>,
    pub radio_log: VecDeque<RadioMessage>,
    pub available_compounds: Vec<String>,
    pub available_compound_entries: Vec<TyreCompoundInfo>,
    pub compounds_source: DataQuality,
    pub last_discovered_car: String,
    pub voice_status: VoiceStatus,
    pub conversation_memory: ConversationMemory,
    pub active_race_rules: RaceRulesConfig,
    pub pinned_strategy_id: Option<String>,
    pub cached_compound_rows: Vec<HistoricalCompoundLapRow>,
    pub cached_pit_profile: TrackPitProfile,
}

#[derive(Clone)]
pub(crate) struct PollWake {
    pair: Arc<(Mutex<bool>, Condvar)>,
}

impl PollWake {
    pub fn new() -> Self {
        Self {
            pair: Arc::new((Mutex::new(false), Condvar::new())),
        }
    }

    pub fn notify(&self) {
        let (lock, cvar) = &*self.pair;
        if let Ok(mut woken) = lock.lock() {
            *woken = true;
            cvar.notify_all();
        }
    }

    pub fn wait_timeout(&self, duration: Duration) {
        let (lock, cvar) = &*self.pair;
        if let Ok(guard) = lock.lock() {
            let (mut guard, _) = cvar
                .wait_timeout_while(guard, duration, |woken| !*woken)
                .unwrap_or_else(|e| e.into_inner());
            *guard = false;
        }
    }
}

pub(crate) fn build_snapshot_from_guard(guard: &SharedState) -> EngineerStateSnapshot {
    let completed_laps = guard
        .telemetry
        .as_ref()
        .map(|t| t.completed_laps)
        .unwrap_or(0);
    let mut voice = guard.voice_status.clone();
    voice.radio_silence_label = guard.conversation_memory.silence_status_label(completed_laps);
    voice.llm_active = guard.settings.llm_enabled;

    EngineerStateSnapshot {
        connection_state: guard.connection_state,
        source_mode: SourceMode::Live,
        simulator_source: "assetto_corsa".to_string(),
        capabilities: guard.capabilities.clone(),
        telemetry: guard.telemetry.clone(),
        pace: guard.pace.clone(),
        strategy: guard.strategy.clone(),
        pit_stop: guard.pit_coordinator.current_plan(),
        voice,
        radio_log: guard.radio_log.iter().cloned().collect(),
        available_compounds: guard.available_compounds.clone(),
        compounds_source: guard.compounds_source,
        live_corner_feedback: guard.live_corner_feedback.clone(),
    }
}

pub(crate) fn emit_snapshot_static(
    app_handle: &Arc<Mutex<Option<AppHandle>>>,
    shared: &Arc<RwLock<SharedState>>,
) {
    let maybe_handle = app_handle.lock().ok().and_then(|g| g.clone());
    let Some(handle) = maybe_handle else {
        return;
    };
    if let Ok(guard) = shared.read() {
        let snapshot = build_snapshot_from_guard(&guard);
        let _ = handle.emit(SNAPSHOT_EVENT, snapshot);
    }
}
