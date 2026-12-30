//! Canonical, simulator-independent domain models serialized to the FDA desktop UI.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use crate::core::benchmark_models::*;
pub use crate::strategy::models::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConnectionState {
    Disconnected,
    Connected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SourceMode {
    Live,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DataQuality {
    Live,
    Derived,
    ManualProfile,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SessionType {
    Unknown,
    Practice,
    Qualify,
    Race,
    Hotlap,
    TimeAttack,
    Drift,
    Drag,
}

impl SessionType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Unknown => "UNKNOWN",
            Self::Practice => "PRACTICE",
            Self::Qualify => "QUALIFY",
            Self::Race => "RACE",
            Self::Hotlap => "HOTLAP",
            Self::TimeAttack => "TIME_ATTACK",
            Self::Drift => "DRIFT",
            Self::Drag => "DRAG",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SimStatus {
    Off,
    Replay,
    Live,
    Pause,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RaceFlag {
    None,
    Blue,
    Yellow,
    Black,
    White,
    Checkered,
    Penalty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PitStopStatus {
    Idle,
    Draft,
    AwaitingConfirmation,
    Confirmed,
    Cancelled,
}

impl PitStopStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Idle => "IDLE",
            Self::Draft => "DRAFT",
            Self::AwaitingConfirmation => "AWAITING_CONFIRMATION",
            Self::Confirmed => "CONFIRMED",
            Self::Cancelled => "CANCELLED",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PitExecutionMode {
    AssistedSafe,
    QuickPitsExperimental,
}

impl PitExecutionMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::AssistedSafe => "ASSISTED_SAFE",
            Self::QuickPitsExperimental => "QUICK_PITS_EXPERIMENTAL",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MessageCategory {
    Query,
    Command,
    EngineerReply,
    Alert,
    System,
}

impl MessageCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Query => "QUERY",
            Self::Command => "COMMAND",
            Self::EngineerReply => "ENGINEER_REPLY",
            Self::Alert => "ALERT",
            Self::System => "SYSTEM",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "QUERY" => Self::Query,
            "COMMAND" => Self::Command,
            "ENGINEER_REPLY" => Self::EngineerReply,
            "ALERT" => Self::Alert,
            _ => Self::System,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaceTrend {
    Improving,
    Stable,
    Degrading,
    InsufficientData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StrategyStatus {
    Ok,
    InsufficientData,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WheelQuad {
    pub fl: Option<f32>,
    pub fr: Option<f32>,
    pub rl: Option<f32>,
    pub rr: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TyreTelemetry {
    pub compound: String,
    pub compound_quality: DataQuality,
    pub available_compounds: Vec<String>,
    pub available_compounds_quality: DataQuality,
    pub core_temp_c: WheelQuad,
    pub temp_inner_c: WheelQuad,
    pub temp_middle_c: WheelQuad,
    pub temp_outer_c: WheelQuad,
    pub pressure_psi: WheelQuad,
    pub wear_pct: WheelQuad,
    pub temp_quality: DataQuality,
    pub wear_quality: DataQuality,
}

impl Default for TyreTelemetry {
    fn default() -> Self {
        Self {
            compound: String::new(),
            compound_quality: DataQuality::Unavailable,
            available_compounds: Vec::new(),
            available_compounds_quality: DataQuality::Unavailable,
            core_temp_c: WheelQuad::default(),
            temp_inner_c: WheelQuad::default(),
            temp_middle_c: WheelQuad::default(),
            temp_outer_c: WheelQuad::default(),
            pressure_psi: WheelQuad::default(),
            wear_pct: WheelQuad::default(),
            temp_quality: DataQuality::Unavailable,
            wear_quality: DataQuality::Unavailable,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EnvironmentTelemetry {
    pub air_temp_c: Option<f32>,
    pub road_temp_c: Option<f32>,
    pub surface_grip: Option<f32>,
    pub wind_speed_kmh: Option<f32>,
    pub wind_direction_deg: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryFrame {
    pub timestamp_ms: i64,
    pub packet_id: i32,
    pub source_mode: SourceMode,
    pub simulator_name: String,
    pub sim_status: SimStatus,
    pub session_type: SessionType,
    pub car_model: String,
    pub track_name: String,
    pub track_config: String,
    pub driver_name: String,
    pub speed_kmh: f32,
    pub rpms: i32,
    pub max_rpm: i32,
    pub gear: i32,
    pub gas: f32,
    pub brake: f32,
    pub fuel_liters: f32,
    pub max_fuel_liters: f32,
    pub completed_laps: i32,
    pub total_laps: i32,
    pub is_timed_race: bool,
    pub has_extra_lap: bool,
    pub session_time_left_s: f32,
    pub position: i32,
    pub current_lap_ms: i32,
    pub last_lap_ms: i32,
    pub best_lap_ms: i32,
    pub normalized_spline_pos: f32,
    pub is_in_pit: bool,
    pub is_in_pit_lane: bool,
    pub pit_window_start: i32,
    pub pit_window_end: i32,
    pub mandatory_pit_done: bool,
    pub flag: RaceFlag,
    pub tyres: TyreTelemetry,
    pub environment: EnvironmentTelemetry,
    #[serde(default)]
    pub steer_angle: f32,
    #[serde(default)]
    pub acc_g_lat: f32,
    #[serde(default)]
    pub acc_g_lon: f32,
    #[serde(default)]
    pub wheel_slip: WheelQuad,
    #[serde(default)]
    pub car_pos_x: f32,
    #[serde(default)]
    pub car_pos_y: f32,
    #[serde(default)]
    pub car_pos_z: f32,
    #[serde(default)]
    pub track_length_m: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LapSummary {
    pub lap_number: i32,
    pub lap_time_ms: i32,
    pub fuel_start_liters: f32,
    pub fuel_end_liters: f32,
    pub fuel_used_liters: Option<f32>,
    pub is_valid_for_fuel: bool,
    pub is_valid_for_pace: bool,
    pub is_in_lap: bool,
    pub is_out_lap: bool,
    pub tyre_compound: String,
    pub avg_wear_pct: Option<f32>,
    #[serde(default)]
    pub min_wear_pct: Option<f32>,
    #[serde(default)]
    pub limiting_wheel: Option<String>,
    #[serde(default)]
    pub wear_delta_pct: Option<f32>,
    #[serde(default)]
    pub stint_lap_index: i32,
    #[serde(default)]
    pub had_yellow_flag: bool,
    pub recorded_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaceAnalysis {
    pub last_lap_ms: Option<i32>,
    pub best_lap_ms: Option<i32>,
    pub rolling_avg_ms: Option<f64>,
    pub delta_vs_rolling_ms: Option<f64>,
    pub delta_vs_best_ms: Option<f64>,
    pub sample_laps_count: usize,
    pub trend: PaceTrend,
}

impl Default for PaceAnalysis {
    fn default() -> Self {
        Self {
            last_lap_ms: None,
            best_lap_ms: None,
            rolling_avg_ms: None,
            delta_vs_rolling_ms: None,
            delta_vs_best_ms: None,
            sample_laps_count: 0,
            trend: PaceTrend::InsufficientData,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FuelMetrics {
    pub current_fuel_liters: Option<f32>,
    pub max_fuel_liters: Option<f32>,
    pub avg_per_lap_liters: Option<f32>,
    pub recent_per_lap_liters: Option<f32>,
    pub conservative_per_lap_liters: Option<f32>,
    pub sample_laps_count: usize,
    pub quality: DataQuality,
}

impl Default for FuelMetrics {
    fn default() -> Self {
        Self {
            current_fuel_liters: None,
            max_fuel_liters: None,
            avg_per_lap_liters: None,
            recent_per_lap_liters: None,
            conservative_per_lap_liters: None,
            sample_laps_count: 0,
            quality: DataQuality::Unavailable,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategyOption {
    pub stops: u8,
    pub label: String,
    pub is_feasible: bool,
    pub pit_laps: Vec<i32>,
    pub fuel_to_add_per_stop_liters: Vec<f32>,
    pub total_fuel_needed_liters: f32,
    pub rationale: String,
    #[serde(default)]
    pub plan_id: Option<String>,
    #[serde(default)]
    pub compounds_sequence: Vec<String>,
    #[serde(default)]
    pub estimated_total_time_ms: Option<i64>,
    #[serde(default)]
    pub delta_vs_best_ms: Option<i64>,
    #[serde(default)]
    pub starting_fuel_liters: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FuelStrategySnapshot {
    pub status: StrategyStatus,
    pub status_reason: String,
    pub safety_margin_laps: f32,
    pub laps_remaining_est: Option<f32>,
    pub laps_of_fuel_raw: Option<f32>,
    pub laps_of_fuel_safe: Option<f32>,
    pub fuel_needed_to_finish_liters: Option<f32>,
    pub fuel_delta_liters: Option<f32>,
    pub recommended_fuel_to_add_liters: Option<f32>,
    pub recommended_pit_lap: Option<i32>,
    pub pit_window_start: Option<i32>,
    pub pit_window_end: Option<i32>,
    pub strategy_options: Vec<StrategyOption>,
    pub fuel_metrics: FuelMetrics,
    #[serde(default)]
    pub optimized_plans: Vec<OptimizedStrategyPlan>,
    #[serde(default)]
    pub tactical_advice: Option<TacticalLiveAdvice>,
    #[serde(default)]
    pub compound_profiles: Vec<CompoundStintProfile>,
    #[serde(default)]
    pub pit_transit_loss_s: Option<f32>,
}

impl Default for FuelStrategySnapshot {
    fn default() -> Self {
        Self {
            status: StrategyStatus::InsufficientData,
            status_reason: "Esperando telemetría del simulador.".to_string(),
            safety_margin_laps: 1.0,
            laps_remaining_est: None,
            laps_of_fuel_raw: None,
            laps_of_fuel_safe: None,
            fuel_needed_to_finish_liters: None,
            fuel_delta_liters: None,
            recommended_fuel_to_add_liters: None,
            recommended_pit_lap: None,
            pit_window_start: None,
            pit_window_end: None,
            strategy_options: Vec::new(),
            fuel_metrics: FuelMetrics::default(),
            optimized_plans: Vec::new(),
            tactical_advice: None,
            compound_profiles: Vec::new(),
            pit_transit_loss_s: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PitStopRequest {
    #[serde(default)]
    pub compound: Option<String>,
    #[serde(default)]
    pub fuel_to_add_liters: Option<f32>,
    #[serde(default = "default_true")]
    pub change_tyres: bool,
    #[serde(default = "default_true")]
    pub refuel: bool,
    #[serde(default)]
    pub target_lap: Option<i32>,
    #[serde(default)]
    pub repair_bodywork: bool,
    #[serde(default = "default_origin_ui")]
    pub origin: String,
}

fn default_true() -> bool {
    true
}

fn default_origin_ui() -> String {
    "UI".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControllerButtonBinding {
    pub device_id: String,
    pub device_name: String,
    pub joy_id: u32,
    pub button_index: u32,
    #[serde(default)]
    pub is_pov: bool,
    #[serde(default)]
    pub pov_value: Option<u32>,
}

impl ControllerButtonBinding {
    pub fn short_device_name(&self) -> String {
        let collapsed = self
            .device_name
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        collapsed
            .chars()
            .take(16)
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    pub fn display_label(&self) -> String {
        let short = self.short_device_name();
        let prefix = if short.is_empty() {
            "Mando"
        } else {
            short.as_str()
        };
        let btn_label = if self.is_pov {
            match self.pov_value {
                Some(0) => "POV Arriba".to_string(),
                Some(9000) => "POV Derecha".to_string(),
                Some(18000) => "POV Abajo".to_string(),
                Some(27000) => "POV Izquierda".to_string(),
                Some(v) => format!("POV {}°", v / 100),
                None => "POV".to_string(),
            }
        } else {
            format!("Botón {}", self.button_index)
        };
        format!("{prefix} · {btn_label}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControllerDeviceInfo {
    pub device_id: String,
    pub device_name: String,
    pub joy_id: u32,
    pub button_count: u32,
    pub has_pov: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TyreCompoundInfo {
    pub index: usize,
    pub name: String,
    #[serde(default)]
    pub short_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PitStopPlan {
    pub plan_id: Option<String>,
    pub status: PitStopStatus,
    pub execution_mode: PitExecutionMode,
    pub compound: Option<String>,
    #[serde(default)]
    pub compound_index: Option<usize>,
    pub is_compound_verified: bool,
    pub fuel_to_add_liters: f32,
    pub projected_fuel_after_stop_liters: Option<f32>,
    pub change_tyres: bool,
    pub refuel: bool,
    pub repair_bodywork: bool,
    pub target_lap: Option<i32>,
    pub checklist: Vec<String>,
    pub warnings: Vec<String>,
    pub confirmation_prompt: Option<String>,
    pub execution_note: Option<String>,
    pub updated_at_ms: i64,
}

impl Default for PitStopPlan {
    fn default() -> Self {
        Self {
            plan_id: None,
            status: PitStopStatus::Idle,
            execution_mode: PitExecutionMode::AssistedSafe,
            compound: None,
            compound_index: None,
            is_compound_verified: false,
            fuel_to_add_liters: 0.0,
            projected_fuel_after_stop_liters: None,
            change_tyres: true,
            refuel: true,
            repair_bodywork: false,
            target_lap: None,
            checklist: Vec::new(),
            warnings: Vec::new(),
            confirmation_prompt: None,
            execution_note: None,
            updated_at_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadioMessage {
    pub id: String,
    pub timestamp_ms: i64,
    pub category: MessageCategory,
    pub intent_type: Option<String>,
    pub text: String,
    pub origin: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VoiceStatus {
    pub stt_available: bool,
    pub stt_backend: String,
    pub stt_model: String,
    pub tts_available: bool,
    pub tts_backend: String,
    pub is_listening: bool,
    pub is_speaking: bool,
    pub is_muted: bool,
    pub ptt_hotkey: String,
    #[serde(default)]
    pub ptt_controller_label: Option<String>,
    #[serde(default)]
    pub input_level_pct: u8,
    #[serde(default)]
    pub active_input_device: Option<String>,
    #[serde(default)]
    pub radio_silence_label: Option<String>,
    #[serde(default)]
    pub llm_active: bool,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimulatorCapabilitiesSnapshot {
    pub simulator_name: String,
    pub supports_live_telemetry: bool,
    pub supports_tyre_temps: bool,
    pub supports_tyre_wear: bool,
    pub supports_compound_list: bool,
    pub supports_pitstop_write: bool,
    pub pitstop_limitation_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineerStateSnapshot {
    pub connection_state: ConnectionState,
    pub source_mode: SourceMode,
    pub simulator_source: String,
    pub capabilities: SimulatorCapabilitiesSnapshot,
    pub telemetry: Option<TelemetryFrame>,
    pub pace: PaceAnalysis,
    pub strategy: FuelStrategySnapshot,
    pub pit_stop: PitStopPlan,
    pub voice: VoiceStatus,
    pub radio_log: Vec<RadioMessage>,
    pub available_compounds: Vec<String>,
    pub compounds_source: DataQuality,
    #[serde(default)]
    pub live_corner_feedback: Option<LiveCornerFeedback>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HandlingBalance {
    Neutral,
    Understeer,
    Oversteer,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceSample {
    pub distance_m: f32,
    pub normalized_pos: f32,
    pub lap_time_ms: i32,
    pub speed_kmh: f32,
    pub gas: f32,
    pub brake: f32,
    pub steer_angle: f32,
    pub acc_g_lat: f32,
    pub acc_g_lon: f32,
    pub slip_front: f32,
    pub slip_rear: f32,
    pub pos_x: f32,
    #[serde(default)]
    pub pos_y: f32,
    pub pos_z: f32,
    pub gear: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: i64,
    pub started_at_ms: i64,
    #[serde(default)]
    pub ended_at_ms: Option<i64>,
    pub simulator_name: String,
    pub source_mode: String,
    pub car_model: String,
    pub track_name: String,
    pub track_config: String,
    pub session_type: String,
    pub lap_count: usize,
    #[serde(default)]
    pub valid_lap_count: usize,
    pub best_lap_ms: Option<i32>,
    #[serde(default)]
    pub road_temp_c: Option<f32>,
    #[serde(default)]
    pub setup_name: Option<String>,
    #[serde(default)]
    pub setup_chassis_hash: Option<String>,
    #[serde(default)]
    pub setup_source: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredLapRecord {
    pub id: i64,
    pub session_id: i64,
    pub lap_number: i32,
    pub lap_time_ms: i32,
    pub tyre_compound: String,
    pub is_valid_for_pace: bool,
    pub fuel_used_liters: Option<f32>,
    pub track_length_m: f32,
    pub has_trace: bool,
    pub recorded_at_ms: i64,
    pub driver_name: String,
    pub car_model: String,
    pub track_name: String,
    pub track_config: String,
    #[serde(default)]
    pub session_type: String,
    #[serde(default)]
    pub road_temp_c: Option<f32>,
    #[serde(default)]
    pub setup_name: Option<String>,
    #[serde(default)]
    pub setup_chassis_hash: Option<String>,
    #[serde(default)]
    pub setup_trim_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReferenceLapRecord {
    pub id: String,
    pub driver_name: String,
    pub car_model: String,
    pub track_name: String,
    pub track_config: String,
    pub lap_time_ms: i32,
    pub tyre_compound: String,
    pub road_temp_c: Option<f32>,
    pub surface_grip: Option<f32>,
    pub setup_name: String,
    pub setup_hash: Option<String>,
    #[serde(default)]
    pub setup_trim_hash: Option<String>,
    pub track_length_m: f32,
    pub imported_at_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SetupCompatibility {
    ExactSetupMatch,
    SameChassisTrimModified,
    SameCarTrackSetupUnverified,
    DifferentSetup,
    CarOrTrackMismatch,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompatibilityReport {
    pub status: SetupCompatibility,
    pub headline: String,
    pub notices: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedCorner {
    pub corner_index: usize,
    pub label: String,
    pub direction: String,
    pub start_m: f32,
    pub apex_m: f32,
    pub end_m: f32,
    pub peak_g_lat: f32,
    pub brake_point_m: Option<f32>,
    pub throttle_point_m: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CornerLossInsight {
    pub corner_index: usize,
    pub label: String,
    pub direction: String,
    pub start_m: f32,
    pub apex_m: f32,
    pub end_m: f32,
    pub time_loss_ms: f32,
    pub brake_before_apex_target_m: Option<f32>,
    pub brake_before_apex_ref_m: Option<f32>,
    pub brake_diff_m: Option<f32>,
    pub min_speed_target_kmh: f32,
    pub min_speed_ref_kmh: f32,
    pub min_speed_diff_kmh: f32,
    pub throttle_diff_m: Option<f32>,
    pub handling_issue: HandlingBalance,
    pub handling_severity_pct: u8,
    pub diagnosis: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackRibbonPoint {
    pub distance_m: f32,
    pub left_x: f32,
    pub left_y: f32,
    pub left_z: f32,
    pub right_x: f32,
    pub right_y: f32,
    pub right_z: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub center_z: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlignedTraceBin {
    pub distance_m: f32,
    pub delta_ms: f32,
    #[serde(default)]
    pub target_lap_time_ms: i32,
    #[serde(default)]
    pub ref_lap_time_ms: i32,
    pub target_speed_kmh: f32,
    pub ref_speed_kmh: f32,
    pub target_gas: f32,
    pub ref_gas: f32,
    pub target_brake: f32,
    pub ref_brake: f32,
    pub target_steer: f32,
    pub ref_steer: f32,
    pub target_g_lat: f32,
    pub target_g_lon: f32,
    pub target_x: f32,
    #[serde(default)]
    pub target_y: f32,
    pub target_z: f32,
    pub ref_x: f32,
    #[serde(default)]
    pub ref_y: f32,
    pub ref_z: f32,
    pub handling: HandlingBalance,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackSegmentAnalysis {
    pub segment_index: usize,
    pub label: String,
    #[serde(default)]
    pub corner_index: Option<usize>,
    #[serde(default)]
    pub corner_label: Option<String>,
    #[serde(default)]
    pub direction: Option<String>,
    pub start_m: f32,
    pub end_m: f32,
    pub anchor_m: f32,
    pub target_time_ms: i32,
    pub ref_time_ms: i32,
    pub delta_ms: f32,
    pub target_entry_speed_kmh: f32,
    pub ref_entry_speed_kmh: f32,
    pub target_min_speed_kmh: f32,
    pub ref_min_speed_kmh: f32,
    pub target_exit_speed_kmh: f32,
    pub ref_exit_speed_kmh: f32,
    #[serde(default)]
    pub best_lap_number: Option<i32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TheoreticalBestSummary {
    pub available: bool,
    pub theoretical_lap_ms: Option<i32>,
    pub personal_best_lap_ms: Option<i32>,
    pub potential_gain_vs_target_ms: Option<i32>,
    pub potential_gain_vs_pb_ms: Option<i32>,
    pub source_lap_count: usize,
    pub scope_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LapComparisonResult {
    pub target_label: String,
    pub ref_label: String,
    pub target_lap_ms: i32,
    pub ref_lap_ms: i32,
    pub total_delta_ms: i32,
    pub track_length_m: f32,
    pub compatibility: CompatibilityReport,
    pub bins: Vec<AlignedTraceBin>,
    #[serde(default)]
    pub track_ribbon: Vec<TrackRibbonPoint>,
    pub corners: Vec<CornerLossInsight>,
    #[serde(default)]
    pub segments: Vec<TrackSegmentAnalysis>,
    #[serde(default)]
    pub theoretical_best: TheoreticalBestSummary,
    pub understeer_pct: f32,
    pub oversteer_pct: f32,
    pub neutral_pct: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveCornerFeedback {
    pub next_corner_label: String,
    pub meters_to_apex: f32,
    pub delta_vs_ref_ms: Option<i32>,
    pub handling: HandlingBalance,
    pub severity_pct: u8,
    pub reference_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcSetupFileInfo {
    pub name: String,
    pub path: String,
    pub sha256_hash: String,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub chassis_hash: String,
    #[serde(default)]
    pub trim_hash: String,
    #[serde(default)]
    pub parameter_count: usize,
    #[serde(default)]
    pub modified_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FdaLapFile {
    pub format_version: u32,
    pub driver_name: String,
    pub car_model: String,
    pub track_name: String,
    pub track_config: String,
    pub lap_time_ms: i32,
    pub tyre_compound: String,
    pub road_temp_c: Option<f32>,
    pub surface_grip: Option<f32>,
    pub setup_name: String,
    pub setup_hash: Option<String>,
    #[serde(default)]
    pub setup_trim_hash: Option<String>,
    #[serde(default)]
    pub setup_parameters: BTreeMap<String, String>,
    pub track_length_m: f32,
    pub exported_at_ms: i64,
    pub trace: Vec<TraceSample>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default = "default_legacy_config_version")]
    pub config_version: u32,
    #[serde(default = "default_sim_source")]
    pub simulator_source: String,
    #[serde(default)]
    pub ac_install_dir: String,
    #[serde(default = "default_driver_name")]
    pub driver_name: String,
    #[serde(default = "default_safety_margin")]
    pub safety_margin_laps: f32,
    #[serde(default = "default_ptt_hotkey")]
    pub ptt_hotkey: String,
    #[serde(default)]
    pub ptt_controller_button: Option<ControllerButtonBinding>,
    #[serde(default)]
    pub audio_input_device: Option<String>,
    #[serde(default)]
    pub mic_gain_boost_db: f32,
    #[serde(default = "default_true")]
    pub pitstop_auto_apply: bool,
    #[serde(default = "default_stt_model")]
    pub stt_model: String,
    #[serde(default = "default_tts_backend")]
    pub tts_backend: String,
    #[serde(default)]
    pub tts_muted: bool,
    #[serde(default)]
    pub piper_model_path: String,
    #[serde(default = "default_radio_brevity")]
    pub radio_brevity: String,
    #[serde(default)]
    pub llm_enabled: bool,
    #[serde(default)]
    pub llm_model_path: String,
    #[serde(default)]
    pub llm_server_path: String,
    #[serde(default = "default_llm_max_tokens")]
    pub llm_max_tokens: u16,
    #[serde(default = "default_llm_timeout_ms")]
    pub llm_timeout_ms: u64,
}

pub const CURRENT_CONFIG_VERSION: u32 = 2;

fn default_legacy_config_version() -> u32 {
    1
}
fn default_sim_source() -> String {
    "assetto_corsa".to_string()
}
fn default_driver_name() -> String {
    "Piloto FDA".to_string()
}
fn default_safety_margin() -> f32 {
    1.0
}
fn default_ptt_hotkey() -> String {
    "f8".to_string()
}
fn default_stt_model() -> String {
    "auto".to_string()
}
fn default_tts_backend() -> String {
    "auto".to_string()
}
fn default_radio_brevity() -> String {
    "race_concise".to_string()
}
fn default_llm_max_tokens() -> u16 {
    96
}
fn default_llm_timeout_ms() -> u64 {
    2500
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            config_version: CURRENT_CONFIG_VERSION,
            simulator_source: default_sim_source(),
            ac_install_dir: String::new(),
            driver_name: default_driver_name(),
            safety_margin_laps: default_safety_margin(),
            ptt_hotkey: default_ptt_hotkey(),
            ptt_controller_button: None,
            audio_input_device: None,
            mic_gain_boost_db: 0.0,
            pitstop_auto_apply: true,
            stt_model: default_stt_model(),
            tts_backend: default_tts_backend(),
            tts_muted: false,
            piper_model_path: String::new(),
            radio_brevity: default_radio_brevity(),
            llm_enabled: false,
            llm_model_path: String::new(),
            llm_server_path: String::new(),
            llm_max_tokens: default_llm_max_tokens(),
            llm_timeout_ms: default_llm_timeout_ms(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CarProfile {
    pub car_model: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub available_compounds: Vec<String>,
    #[serde(default)]
    pub baseline_fuel_per_lap_liters: Option<f32>,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriverReplyPayload {
    pub category: MessageCategory,
    pub intent_type: String,
    pub reply: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pit_stop: Option<PitStopPlan>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PitExecutionResult {
    pub succeeded: bool,
    pub mode: PitExecutionMode,
    pub message: String,
    pub checklist: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PitConfirmResponse {
    pub pit_stop: PitStopPlan,
    pub result: PitExecutionResult,
}

pub fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_settings_deserialize_legacy_defaults() {
        let legacy_json = r#"{
            "simulator_source": "assetto_corsa",
            "ac_install_dir": "E:\\SteamLibrary\\steamapps\\common\\assettocorsa",
            "driver_name": "Piloto FDA",
            "safety_margin_laps": 1.5,
            "ptt_hotkey": "f8",
            "stt_model": "base",
            "tts_backend": "auto",
            "tts_muted": false,
            "piper_model_path": "",
            "radio_brevity": "race_concise",
            "server_host": "127.0.0.1",
            "server_port": 8765
        }"#;

        let parsed: AppSettings = serde_json::from_str(legacy_json).expect("legacy settings json");
        assert!(parsed.ptt_controller_button.is_none());
        assert!(parsed.pitstop_auto_apply);
        assert_eq!(parsed.ptt_hotkey, "f8");
        assert_eq!(parsed.safety_margin_laps, 1.5);
    }

    #[test]
    fn app_settings_roundtrip_with_controller_and_auto_apply() {
        let settings = AppSettings {
            ptt_controller_button: Some(ControllerButtonBinding {
                device_id: "vid_046d_pid_c262".to_string(),
                device_name: "Logitech G HUB G920 Driving Force Racing Wheel USB".to_string(),
                joy_id: 0,
                button_index: 5,
                is_pov: false,
                pov_value: None,
            }),
            pitstop_auto_apply: false,
            ..AppSettings::default()
        };

        let json = serde_json::to_string(&settings).expect("serialize settings");
        let parsed: AppSettings = serde_json::from_str(&json).expect("deserialize settings");
        assert_eq!(parsed.ptt_controller_button, settings.ptt_controller_button);
        assert!(!parsed.pitstop_auto_apply);
    }

    #[test]
    fn pit_stop_plan_and_voice_status_deserialize_without_new_fields() {
        let plan_json = r#"{
            "plan_id": "abc12345",
            "status": "AWAITING_CONFIRMATION",
            "execution_mode": "ASSISTED_SAFE",
            "compound": "Medium",
            "is_compound_verified": true,
            "fuel_to_add_liters": 20.0,
            "projected_fuel_after_stop_liters": 45.0,
            "change_tyres": true,
            "refuel": true,
            "repair_bodywork": false,
            "target_lap": 12,
            "checklist": [],
            "warnings": [],
            "confirmation_prompt": null,
            "execution_note": null,
            "updated_at_ms": 100
        }"#;
        let plan: PitStopPlan = serde_json::from_str(plan_json).expect("legacy PitStopPlan");
        assert_eq!(plan.compound_index, None);

        let voice_json = r#"{
            "stt_available": true,
            "stt_backend": "whisper",
            "stt_model": "base",
            "tts_available": true,
            "tts_backend": "sapi",
            "is_listening": false,
            "is_speaking": false,
            "is_muted": false,
            "ptt_hotkey": "f8",
            "last_error": null
        }"#;
        let voice: VoiceStatus = serde_json::from_str(voice_json).expect("legacy VoiceStatus");
        assert_eq!(voice.ptt_controller_label, None);
    }

    #[test]
    fn controller_binding_short_device_name_and_display_label() {
        let g920 = ControllerButtonBinding {
            device_id: "vid_046d_pid_c262".to_string(),
            device_name: "  Logitech   G HUB G920 Driving Force Racing Wheel USB ".to_string(),
            joy_id: 0,
            button_index: 5,
            is_pov: false,
            pov_value: None,
        };
        assert_eq!(g920.short_device_name(), "Logitech G HUB G");
        assert!(g920.short_device_name().chars().count() <= 16);
        assert_eq!(g920.display_label(), "Logitech G HUB G · Botón 5");

        let pov_up = ControllerButtonBinding {
            device_id: "xinput_0".to_string(),
            device_name: "Volante   Pro".to_string(),
            joy_id: 0,
            button_index: 0,
            is_pov: true,
            pov_value: Some(0),
        };
        assert_eq!(pov_up.short_device_name(), "Volante Pro");
        assert_eq!(pov_up.display_label(), "Volante Pro · POV Arriba");

        let pov_right = ControllerButtonBinding {
            pov_value: Some(9000),
            ..pov_up.clone()
        };
        assert_eq!(pov_right.display_label(), "Volante Pro · POV Derecha");

        let pov_down = ControllerButtonBinding {
            pov_value: Some(18000),
            ..pov_up.clone()
        };
        assert_eq!(pov_down.display_label(), "Volante Pro · POV Abajo");

        let pov_left = ControllerButtonBinding {
            pov_value: Some(27000),
            ..pov_up.clone()
        };
        assert_eq!(pov_left.display_label(), "Volante Pro · POV Izquierda");

        let utf8_name = ControllerButtonBinding {
            device_id: "vid_1234_pid_5678".to_string(),
            device_name: "Dirección Fórmula Español Pro".to_string(),
            joy_id: 1,
            button_index: 2,
            is_pov: false,
            pov_value: None,
        };
        assert!(utf8_name.short_device_name().chars().count() <= 16);
        assert_eq!(utf8_name.display_label(), "Dirección Fórmul · Botón 2");
    }
}
