//! Domain contracts for multivariable race strategy optimization, compound stint profiling,
//! FDA championship rules presets, and live tactical advice (Fuel Save / Undercut).

use serde::{Deserialize, Serialize};

use crate::core::models::DataQuality;

pub const DEFAULT_PIT_TRANSIT_LOSS_S: f32 = 22.0;
pub const DEFAULT_REFUEL_RATE_L_PER_S: f32 = 2.5;
pub const DEFAULT_TYRE_CHANGE_TIME_S: f32 = 11.0;
pub const DEFAULT_FUEL_WEIGHT_PENALTY_S_PER_KG_LAP: f32 = 0.032;
pub const FUEL_DENSITY_KG_PER_LITER: f32 = 0.74;
pub const DEFAULT_MIN_SAFE_TYRE_LIFE_PCT: f32 = 20.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RaceLengthMode {
    Laps,
    TimedMinutes,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManualCompoundOverride {
    pub compound: String,
    #[serde(default)]
    pub base_lap_time_ms: Option<f64>,
    #[serde(default)]
    pub pace_deg_ms_per_lap: Option<f64>,
    #[serde(default)]
    pub wear_pct_per_lap: Option<f32>,
    #[serde(default)]
    pub fuel_burn_l_per_lap: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RaceRulesConfig {
    #[serde(default)]
    pub preset_id: Option<String>,
    pub preset_name: String,
    pub mode: RaceLengthMode,
    pub total_laps: i32,
    pub duration_minutes: f32,
    pub has_extra_lap: bool,
    #[serde(default)]
    pub leader_pace_offset_s: f32,
    pub mandatory_pit_stop: bool,
    #[serde(default)]
    pub pit_window_start: Option<i32>,
    #[serde(default)]
    pub pit_window_end: Option<i32>,
    pub min_distinct_compounds: u8,
    #[serde(default)]
    pub pit_transit_loss_override_s: Option<f32>,
    pub refuel_rate_l_per_s: f32,
    pub tyre_change_time_s: f32,
    pub simultaneous_fuel_and_tyres: bool,
    pub fuel_weight_penalty_s_per_kg_lap: f32,
    pub min_safe_tyre_life_pct: f32,
    pub safety_margin_laps: f32,
    #[serde(default)]
    pub max_fuel_override_liters: Option<f32>,
    #[serde(default)]
    pub manual_compound_overrides: Vec<ManualCompoundOverride>,
}

impl Default for RaceRulesConfig {
    fn default() -> Self {
        Self::fda_feature_mandatory_pit_default()
    }
}

impl RaceRulesConfig {
    pub fn fda_sprint_default() -> Self {
        Self {
            preset_id: Some("builtin_fda_sprint".to_string()),
            preset_name: "FDA Sprint (Sin parada obligatoria)".to_string(),
            mode: RaceLengthMode::Laps,
            total_laps: 15,
            duration_minutes: 25.0,
            has_extra_lap: false,
            leader_pace_offset_s: 0.0,
            mandatory_pit_stop: false,
            pit_window_start: None,
            pit_window_end: None,
            min_distinct_compounds: 1,
            pit_transit_loss_override_s: None,
            refuel_rate_l_per_s: DEFAULT_REFUEL_RATE_L_PER_S,
            tyre_change_time_s: DEFAULT_TYRE_CHANGE_TIME_S,
            simultaneous_fuel_and_tyres: true,
            fuel_weight_penalty_s_per_kg_lap: DEFAULT_FUEL_WEIGHT_PENALTY_S_PER_KG_LAP,
            min_safe_tyre_life_pct: DEFAULT_MIN_SAFE_TYRE_LIFE_PCT,
            safety_margin_laps: 1.0,
            max_fuel_override_liters: None,
            manual_compound_overrides: Vec::new(),
        }
    }

    pub fn fda_feature_mandatory_pit_default() -> Self {
        Self {
            preset_id: Some("builtin_fda_feature".to_string()),
            preset_name: "FDA Feature (1 parada obligatoria)".to_string(),
            mode: RaceLengthMode::Laps,
            total_laps: 24,
            duration_minutes: 45.0,
            has_extra_lap: false,
            leader_pace_offset_s: 0.0,
            mandatory_pit_stop: true,
            pit_window_start: Some(8),
            pit_window_end: Some(18),
            min_distinct_compounds: 2,
            pit_transit_loss_override_s: None,
            refuel_rate_l_per_s: DEFAULT_REFUEL_RATE_L_PER_S,
            tyre_change_time_s: DEFAULT_TYRE_CHANGE_TIME_S,
            simultaneous_fuel_and_tyres: true,
            fuel_weight_penalty_s_per_kg_lap: DEFAULT_FUEL_WEIGHT_PENALTY_S_PER_KG_LAP,
            min_safe_tyre_life_pct: DEFAULT_MIN_SAFE_TYRE_LIFE_PCT,
            safety_margin_laps: 1.0,
            max_fuel_override_liters: None,
            manual_compound_overrides: Vec::new(),
        }
    }

    pub fn fda_endurance_default() -> Self {
        Self {
            preset_id: Some("builtin_fda_endurance".to_string()),
            preset_name: "FDA Endurance (60 min + 1 vta)".to_string(),
            mode: RaceLengthMode::TimedMinutes,
            total_laps: 36,
            duration_minutes: 60.0,
            has_extra_lap: true,
            leader_pace_offset_s: 0.5,
            mandatory_pit_stop: true,
            pit_window_start: None,
            pit_window_end: None,
            min_distinct_compounds: 1,
            pit_transit_loss_override_s: None,
            refuel_rate_l_per_s: DEFAULT_REFUEL_RATE_L_PER_S,
            tyre_change_time_s: DEFAULT_TYRE_CHANGE_TIME_S,
            simultaneous_fuel_and_tyres: true,
            fuel_weight_penalty_s_per_kg_lap: DEFAULT_FUEL_WEIGHT_PENALTY_S_PER_KG_LAP,
            min_safe_tyre_life_pct: DEFAULT_MIN_SAFE_TYRE_LIFE_PCT,
            safety_margin_laps: 1.2,
            max_fuel_override_liters: None,
            manual_compound_overrides: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RaceRulesPresetRecord {
    pub id: String,
    pub name: String,
    pub is_builtin: bool,
    pub car_model: String,
    pub track_name: String,
    pub track_config: String,
    pub rules: RaceRulesConfig,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackPitProfile {
    pub track_name: String,
    pub track_config: String,
    pub measured_transit_loss_s: Option<f32>,
    pub sample_count: usize,
    pub manual_transit_loss_s: Option<f32>,
    pub effective_transit_loss_s: f32,
    pub quality: DataQuality,
}

impl TrackPitProfile {
    pub fn fallback(track_name: &str, track_config: &str) -> Self {
        Self {
            track_name: track_name.to_string(),
            track_config: track_config.to_string(),
            measured_transit_loss_s: None,
            sample_count: 0,
            manual_transit_loss_s: None,
            effective_transit_loss_s: DEFAULT_PIT_TRANSIT_LOSS_S,
            quality: DataQuality::Unavailable,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompoundStintProfile {
    pub compound: String,
    pub quality: DataQuality,
    pub sample_laps: usize,
    pub live_sample_laps: usize,
    pub base_lap_time_ms: Option<f64>,
    pub pace_deg_ms_per_lap: Option<f64>,
    pub wear_pct_per_lap: Option<f32>,
    pub limiting_wheel: Option<String>,
    pub fuel_burn_l_per_lap: Option<f32>,
    pub estimated_max_stint_laps: Option<i32>,
    pub cliff_lap: Option<i32>,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StintPlan {
    pub stint_index: u8,
    pub compound: String,
    pub start_lap: i32,
    pub end_lap: i32,
    pub laps: i32,
    pub fuel_start_liters: f32,
    pub fuel_end_liters: f32,
    pub projected_end_wear_pct: Option<f32>,
    pub projected_stint_time_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectedLapPoint {
    pub lap: i32,
    pub compound: String,
    pub projected_lap_ms: i32,
    pub projected_wear_pct: Option<f32>,
    pub is_pit_lap: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptimizedStrategyPlan {
    pub id: String,
    pub label: String,
    pub stops: u8,
    pub compounds_sequence: Vec<String>,
    pub is_feasible: bool,
    pub is_recommended: bool,
    pub is_pinned: bool,
    pub estimated_total_time_ms: Option<i64>,
    pub delta_vs_best_ms: Option<i64>,
    pub starting_fuel_liters: f32,
    pub total_fuel_needed_liters: f32,
    pub pit_laps: Vec<i32>,
    pub fuel_to_add_per_stop_liters: Vec<f32>,
    pub pit_time_loss_total_s: f32,
    pub stints: Vec<StintPlan>,
    pub lap_projections: Vec<ProjectedLapPoint>,
    pub warnings: Vec<String>,
    pub rationale: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FuelSaveTarget {
    pub is_viable: bool,
    pub stops_saved: u8,
    pub deficit_liters: f32,
    pub current_burn_per_lap_liters: f32,
    pub target_burn_per_lap_liters: f32,
    pub save_per_lap_liters: f32,
    pub laps_to_save: i32,
    pub estimated_time_saved_s: f32,
    pub summary: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TacticalLiveAdvice {
    pub active_plan_id: Option<String>,
    pub active_plan_label: Option<String>,
    pub limiting_wheel: Option<String>,
    pub limiting_wheel_life_pct: Option<f32>,
    pub estimated_tyre_laps_left: Option<f32>,
    pub wear_drift_pct: Option<f32>,
    pub wear_drift_warning: Option<String>,
    pub undercut_gain_s: Option<f32>,
    pub pit_recommendation_reason: Option<String>,
    pub fuel_save: Option<FuelSaveTarget>,
    pub next_stop_compound: Option<String>,
    pub next_stop_fuel_liters: Option<f32>,
    pub next_stop_lap: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimulateStrategyRequest {
    pub car_model: String,
    pub track_name: String,
    #[serde(default)]
    pub track_config: String,
    pub use_live_state: bool,
    pub rules: RaceRulesConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategyWorkspacePayload {
    pub car_model: String,
    pub track_name: String,
    pub track_config: String,
    pub is_live_session_matching: bool,
    pub estimated_total_race_laps: i32,
    pub max_fuel_liters: f32,
    pub rules: RaceRulesConfig,
    pub presets: Vec<RaceRulesPresetRecord>,
    pub pit_profile: TrackPitProfile,
    pub compound_profiles: Vec<CompoundStintProfile>,
    pub plans: Vec<OptimizedStrategyPlan>,
    pub pinned_plan_id: Option<String>,
    pub tactical_advice: Option<TacticalLiveAdvice>,
    pub status_note: String,
}
