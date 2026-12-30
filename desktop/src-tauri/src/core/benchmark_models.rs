//! Domain models for Car + Circuit historical benchmarks, Theoretical Best records,
//! canonical setup fingerprints (`chassis_hash` / `trim_hash`), parameter diffs, and setup value leaderboards.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::core::models::{SessionRecord, SetupCompatibility};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SetupSourceKind {
    SavedFile,
    ServerFixed,
    CspLastUsed,
    ManualOverride,
    Unverified,
}

impl SetupSourceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SavedFile => "SAVED_FILE",
            Self::ServerFixed => "SERVER_FIXED",
            Self::CspLastUsed => "CSP_LAST_USED",
            Self::ManualOverride => "MANUAL_OVERRIDE",
            Self::Unverified => "UNVERIFIED",
        }
    }

    pub fn from_db(raw: &str) -> Self {
        match raw {
            "SAVED_FILE" => Self::SavedFile,
            "SERVER_FIXED" => Self::ServerFixed,
            "CSP_LAST_USED" => Self::CspLastUsed,
            "MANUAL_OVERRIDE" => Self::ManualOverride,
            _ => Self::Unverified,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedActiveSetup {
    pub setup_name: String,
    pub source: SetupSourceKind,
    pub chassis_hash: String,
    pub trim_hash: String,
    #[serde(default)]
    pub matched_file_path: Option<String>,
    #[serde(default)]
    pub parameters: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetupParameterDiff {
    pub key: String,
    pub label: String,
    pub category: String,
    pub is_chassis_change: bool,
    pub left_value: String,
    pub right_value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetupDiffReport {
    pub status: SetupCompatibility,
    pub headline: String,
    pub left_name: String,
    pub right_name: String,
    pub chassis_changes_count: usize,
    pub trim_changes_count: usize,
    pub diffs: Vec<SetupParameterDiff>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CarTrackGroupSummary {
    pub car_model: String,
    pub track_name: String,
    pub track_config: String,
    pub total_sessions: usize,
    pub practice_qualy_sessions: usize,
    pub race_sessions: usize,
    pub valid_lap_count: usize,
    pub best_lap_id: Option<i64>,
    pub best_lap_ms: Option<i32>,
    pub best_lap_setup_name: Option<String>,
    pub best_practice_lap_ms: Option<i32>,
    pub best_race_lap_ms: Option<i32>,
    pub theoretical_best_ms: Option<i32>,
    pub driving_potential_ms: Option<i32>,
    pub distinct_setup_count: usize,
    pub last_driven_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetupPerformanceEntry {
    pub chassis_hash: String,
    pub trim_hash: String,
    pub setup_name: String,
    pub source_kind: String,
    pub is_pinned_base: bool,
    pub valid_lap_count: usize,
    pub best_lap_id: i64,
    pub best_lap_ms: i32,
    pub top5_avg_lap_ms: Option<i32>,
    pub theoretical_best_ms: Option<i32>,
    pub avg_fuel_per_lap_liters: Option<f32>,
    pub avg_road_temp_c: Option<f32>,
    pub primary_compound: String,
    pub delta_vs_reference_setup_ms: i32,
    pub pace_delta_vs_reference_ms: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CarTrackOverview {
    pub summary: CarTrackGroupSummary,
    pub pinned_base_chassis_hash: Option<String>,
    pub active_detected_setup: Option<crate::core::models::AcSetupFileInfo>,
    pub sessions: Vec<SessionRecord>,
    pub setup_leaderboard: Vec<SetupPerformanceEntry>,
}
