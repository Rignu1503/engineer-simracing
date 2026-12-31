export type ConnectionState = "DISCONNECTED" | "CONNECTED";
export type SourceMode = "LIVE";
export type DataQuality = "LIVE" | "DERIVED" | "MANUAL_PROFILE" | "UNAVAILABLE";
export type SimulatorSource = "assetto_corsa";
export type PitStopStatus =
  | "IDLE"
  | "DRAFT"
  | "AWAITING_CONFIRMATION"
  | "CONFIRMED"
  | "CANCELLED";
export type MessageCategory = "QUERY" | "COMMAND" | "ENGINEER_REPLY" | "ALERT" | "SYSTEM";
export type PaceTrend = "IMPROVING" | "STABLE" | "DEGRADING" | "INSUFFICIENT_DATA";
export type StrategyStatus = "OK" | "INSUFFICIENT_DATA";

export interface WheelQuad {
  fl: number | null;
  fr: number | null;
  rl: number | null;
  rr: number | null;
}

export interface TyreTelemetry {
  compound: string;
  compound_quality: DataQuality;
  available_compounds: string[];
  available_compounds_quality: DataQuality;
  core_temp_c: WheelQuad;
  temp_inner_c: WheelQuad;
  temp_middle_c: WheelQuad;
  temp_outer_c: WheelQuad;
  pressure_psi: WheelQuad;
  wear_pct: WheelQuad;
  temp_quality: DataQuality;
  wear_quality: DataQuality;
}

export interface EnvironmentTelemetry {
  air_temp_c: number | null;
  road_temp_c: number | null;
  surface_grip: number | null;
  wind_speed_kmh: number | null;
  wind_direction_deg: number | null;
}

export interface TelemetryFrame {
  timestamp_ms: number;
  packet_id: number;
  source_mode: SourceMode;
  simulator_name: string;
  sim_status: string;
  session_type: string;
  car_model: string;
  track_name: string;
  track_config: string;
  driver_name: string;
  speed_kmh: number;
  rpms: number;
  max_rpm: number;
  gear: number;
  gas: number;
  brake: number;
  fuel_liters: number;
  max_fuel_liters: number;
  completed_laps: number;
  total_laps: number;
  is_timed_race: boolean;
  has_extra_lap: boolean;
  session_time_left_s: number;
  position: number;
  current_lap_ms: number;
  last_lap_ms: number;
  best_lap_ms: number;
  normalized_spline_pos: number;
  is_in_pit: boolean;
  is_in_pit_lane: boolean;
  pit_window_start: number;
  pit_window_end: number;
  mandatory_pit_done: boolean;
  flag: string;
  tyres: TyreTelemetry;
  environment: EnvironmentTelemetry;
  steer_angle?: number;
  acc_g_lat?: number;
  acc_g_lon?: number;
  wheel_slip?: WheelQuad;
  car_pos_x?: number;
  car_pos_y?: number;
  car_pos_z?: number;
  track_length_m?: number;
}

export interface PaceAnalysis {
  last_lap_ms: number | null;
  best_lap_ms: number | null;
  rolling_avg_ms: number | null;
  delta_vs_rolling_ms: number | null;
  delta_vs_best_ms: number | null;
  sample_laps_count: number;
  trend: PaceTrend;
}

export interface FuelMetrics {
  current_fuel_liters: number | null;
  max_fuel_liters: number | null;
  avg_per_lap_liters: number | null;
  recent_per_lap_liters: number | null;
  conservative_per_lap_liters: number | null;
  sample_laps_count: number;
  quality: DataQuality;
}

export interface StrategyOption {
  stops: number;
  label: string;
  is_feasible: boolean;
  pit_laps: number[];
  fuel_to_add_per_stop_liters: number[];
  total_fuel_needed_liters: number;
  rationale: string;
  plan_id?: string | null;
  compounds_sequence?: string[];
  estimated_total_time_ms?: number | null;
  delta_vs_best_ms?: number | null;
  starting_fuel_liters?: number | null;
}

export type RaceLengthMode = "LAPS" | "TIMED_MINUTES";

export interface ManualCompoundOverride {
  compound: string;
  base_lap_time_ms?: number | null;
  pace_deg_ms_per_lap?: number | null;
  wear_pct_per_lap?: number | null;
  fuel_burn_l_per_lap?: number | null;
}

export interface RaceRulesConfig {
  preset_id?: string | null;
  preset_name: string;
  mode: RaceLengthMode;
  total_laps: number;
  duration_minutes: number;
  has_extra_lap: boolean;
  leader_pace_offset_s: number;
  mandatory_pit_stop: boolean;
  pit_window_start?: number | null;
  pit_window_end?: number | null;
  min_distinct_compounds: number;
  pit_transit_loss_override_s?: number | null;
  refuel_rate_l_per_s: number;
  tyre_change_time_s: number;
  simultaneous_fuel_and_tyres: boolean;
  fuel_weight_penalty_s_per_kg_lap: number;
  min_safe_tyre_life_pct: number;
  safety_margin_laps: number;
  max_fuel_override_liters?: number | null;
  manual_compound_overrides: ManualCompoundOverride[];
}

export interface RaceRulesPresetRecord {
  id: string;
  name: string;
  is_builtin: boolean;
  car_model: string;
  track_name: string;
  track_config: string;
  rules: RaceRulesConfig;
  updated_at_ms: number;
}

export interface TrackPitProfile {
  track_name: string;
  track_config: string;
  measured_transit_loss_s: number | null;
  sample_count: number;
  manual_transit_loss_s: number | null;
  effective_transit_loss_s: number;
  quality: DataQuality;
}

export interface CompoundStintProfile {
  compound: string;
  quality: DataQuality;
  sample_laps: number;
  live_sample_laps: number;
  base_lap_time_ms: number | null;
  pace_deg_ms_per_lap: number | null;
  wear_pct_per_lap: number | null;
  limiting_wheel: string | null;
  fuel_burn_l_per_lap: number | null;
  estimated_max_stint_laps: number | null;
  cliff_lap: number | null;
  notes: string;
}

export interface StintPlan {
  stint_index: number;
  compound: string;
  start_lap: number;
  end_lap: number;
  laps: number;
  fuel_start_liters: number;
  fuel_end_liters: number;
  projected_end_wear_pct: number | null;
  projected_stint_time_ms: number;
}

export interface ProjectedLapPoint {
  lap: number;
  compound: string;
  projected_lap_ms: number;
  projected_wear_pct: number | null;
  is_pit_lap: boolean;
}

export interface OptimizedStrategyPlan {
  id: string;
  label: string;
  stops: number;
  compounds_sequence: string[];
  is_feasible: boolean;
  is_recommended: boolean;
  is_pinned: boolean;
  estimated_total_time_ms: number | null;
  delta_vs_best_ms: number | null;
  starting_fuel_liters: number;
  total_fuel_needed_liters: number;
  pit_laps: number[];
  fuel_to_add_per_stop_liters: number[];
  pit_time_loss_total_s: number;
  stints: StintPlan[];
  lap_projections: ProjectedLapPoint[];
  warnings: string[];
  rationale: string;
}

export interface FuelSaveTarget {
  is_viable: boolean;
  stops_saved: number;
  deficit_liters: number;
  current_burn_per_lap_liters: number;
  target_burn_per_lap_liters: number;
  save_per_lap_liters: number;
  laps_to_save: number;
  estimated_time_saved_s: number;
  summary: string;
}

export interface TacticalLiveAdvice {
  active_plan_id: string | null;
  active_plan_label: string | null;
  limiting_wheel: string | null;
  limiting_wheel_life_pct: number | null;
  estimated_tyre_laps_left: number | null;
  wear_drift_pct: number | null;
  wear_drift_warning: string | null;
  undercut_gain_s: number | null;
  pit_recommendation_reason: string | null;
  fuel_save: FuelSaveTarget | null;
  next_stop_compound: string | null;
  next_stop_fuel_liters: number | null;
  next_stop_lap: number | null;
}

export interface SimulateStrategyRequest {
  car_model: string;
  track_name: string;
  track_config: string;
  use_live_state: boolean;
  rules: RaceRulesConfig;
}

export interface StrategyWorkspacePayload {
  car_model: string;
  track_name: string;
  track_config: string;
  is_live_session_matching: boolean;
  estimated_total_race_laps: number;
  max_fuel_liters: number;
  rules: RaceRulesConfig;
  presets: RaceRulesPresetRecord[];
  pit_profile: TrackPitProfile;
  compound_profiles: CompoundStintProfile[];
  plans: OptimizedStrategyPlan[];
  pinned_plan_id: string | null;
  tactical_advice: TacticalLiveAdvice | null;
  status_note: string;
}

export interface FuelStrategySnapshot {
  status: StrategyStatus;
  status_reason: string;
  safety_margin_laps: number;
  laps_remaining_est: number | null;
  laps_of_fuel_raw: number | null;
  laps_of_fuel_safe: number | null;
  fuel_needed_to_finish_liters: number | null;
  fuel_delta_liters: number | null;
  recommended_fuel_to_add_liters: number | null;
  recommended_pit_lap: number | null;
  pit_window_start: number | null;
  pit_window_end: number | null;
  strategy_options: StrategyOption[];
  fuel_metrics: FuelMetrics;
  optimized_plans?: OptimizedStrategyPlan[];
  tactical_advice?: TacticalLiveAdvice | null;
  compound_profiles?: CompoundStintProfile[];
  pit_transit_loss_s?: number | null;
}

export interface ControllerButtonBinding {
  device_id: string;
  device_name: string;
  joy_id: number;
  button_index: number;
  is_pov?: boolean;
  pov_value?: number | null;
}

export interface PitStopPlan {
  plan_id: string | null;
  status: PitStopStatus;
  execution_mode: "ASSISTED_SAFE" | "QUICK_PITS_EXPERIMENTAL";
  compound: string | null;
  compound_index?: number | null;
  is_compound_verified: boolean;
  fuel_to_add_liters: number;
  projected_fuel_after_stop_liters: number | null;
  change_tyres: boolean;
  refuel: boolean;
  repair_bodywork: boolean;
  target_lap: number | null;
  checklist: string[];
  warnings: string[];
  confirmation_prompt: string | null;
  execution_note: string | null;
  updated_at_ms: number;
}

export interface RadioMessage {
  id: string;
  timestamp_ms: number;
  category: MessageCategory;
  intent_type: string | null;
  text: string;
  origin: "VOICE" | "TEXT" | "UI" | "SYSTEM";
}

export interface VoiceStatus {
  stt_available: boolean;
  stt_backend: string;
  stt_model: string;
  tts_available: boolean;
  tts_backend: string;
  is_listening: boolean;
  is_speaking: boolean;
  is_muted: boolean;
  ptt_hotkey: string;
  ptt_controller_label?: string | null;
  input_level_pct?: number;
  active_input_device?: string | null;
  radio_silence_label?: string | null;
  llm_active?: boolean;
  last_error: string | null;
}

export interface SimulatorCapabilities {
  simulator_name: string;
  supports_live_telemetry: boolean;
  supports_tyre_temps: boolean;
  supports_tyre_wear: boolean;
  supports_compound_list: boolean;
  supports_pitstop_write: boolean;
  pitstop_limitation_note: string;
}

export interface EngineerStateSnapshot {
  connection_state: ConnectionState;
  source_mode: SourceMode;
  simulator_source: SimulatorSource;
  capabilities: SimulatorCapabilities;
  telemetry: TelemetryFrame | null;
  pace: PaceAnalysis;
  strategy: FuelStrategySnapshot;
  pit_stop: PitStopPlan;
  voice: VoiceStatus;
  radio_log: RadioMessage[];
  available_compounds: string[];
  compounds_source: DataQuality;
  live_corner_feedback?: LiveCornerFeedback | null;
}

export type HandlingBalance = "NEUTRAL" | "UNDERSTEER" | "OVERSTEER";
export type SetupCompatibility =
  | "EXACT_SETUP_MATCH"
  | "SAME_CHASSIS_TRIM_MODIFIED"
  | "SAME_CAR_TRACK_SETUP_UNVERIFIED"
  | "DIFFERENT_SETUP"
  | "CAR_OR_TRACK_MISMATCH";

export type SessionKindFilter = "ALL" | "PRACTICE" | "RACE";

export interface SessionRecord {
  id: number;
  started_at_ms: number;
  ended_at_ms?: number | null;
  simulator_name: string;
  source_mode: string;
  car_model: string;
  track_name: string;
  track_config: string;
  session_type: string;
  lap_count: number;
  valid_lap_count?: number;
  best_lap_ms: number | null;
  road_temp_c?: number | null;
  setup_name?: string | null;
  setup_chassis_hash?: string | null;
  setup_source?: string | null;
}

export interface StoredLapRecord {
  id: number;
  session_id: number;
  lap_number: number;
  lap_time_ms: number;
  tyre_compound: string;
  is_valid_for_pace: boolean;
  fuel_used_liters: number | null;
  track_length_m: number;
  has_trace: boolean;
  recorded_at_ms: number;
  driver_name: string;
  car_model: string;
  track_name: string;
  track_config: string;
  session_type?: string;
  road_temp_c?: number | null;
  setup_name?: string | null;
  setup_chassis_hash?: string | null;
  setup_trim_hash?: string | null;
}

export interface ReferenceLapRecord {
  id: string;
  driver_name: string;
  car_model: string;
  track_name: string;
  track_config: string;
  lap_time_ms: number;
  tyre_compound: string;
  road_temp_c: number | null;
  surface_grip: number | null;
  setup_name: string;
  setup_hash: string | null;
  setup_trim_hash?: string | null;
  track_length_m: number;
  imported_at_ms: number;
}

export interface CompatibilityReport {
  status: SetupCompatibility;
  headline: string;
  notices: string[];
}

export interface CornerLossInsight {
  corner_index: number;
  label: string;
  direction: string;
  start_m: number;
  apex_m: number;
  end_m: number;
  time_loss_ms: number;
  brake_before_apex_target_m: number | null;
  brake_before_apex_ref_m: number | null;
  brake_diff_m: number | null;
  min_speed_target_kmh: number;
  min_speed_ref_kmh: number;
  min_speed_diff_kmh: number;
  throttle_diff_m: number | null;
  handling_issue: HandlingBalance;
  handling_severity_pct: number;
  diagnosis: string;
}

export interface TrackRibbonPoint {
  distance_m: number;
  left_x: number;
  left_y: number;
  left_z: number;
  right_x: number;
  right_y: number;
  right_z: number;
  center_x: number;
  center_y: number;
  center_z: number;
}

export interface AlignedTraceBin {
  distance_m: number;
  delta_ms: number;
  target_lap_time_ms?: number;
  ref_lap_time_ms?: number;
  target_speed_kmh: number;
  ref_speed_kmh: number;
  target_gas: number;
  ref_gas: number;
  target_brake: number;
  ref_brake: number;
  target_steer: number;
  ref_steer: number;
  target_g_lat: number;
  target_g_lon: number;
  target_x: number;
  target_y?: number;
  target_z: number;
  ref_x: number;
  ref_y?: number;
  ref_z: number;
  handling: HandlingBalance;
}

export type ComparisonRefKind = "best" | "theoretical" | "lap" | "external";

export interface TrackSegmentAnalysis {
  segment_index: number;
  label: string;
  corner_index?: number | null;
  corner_label?: string | null;
  direction?: string | null;
  start_m: number;
  end_m: number;
  anchor_m: number;
  target_time_ms: number;
  ref_time_ms: number;
  delta_ms: number;
  target_entry_speed_kmh: number;
  ref_entry_speed_kmh: number;
  target_min_speed_kmh: number;
  ref_min_speed_kmh: number;
  target_exit_speed_kmh: number;
  ref_exit_speed_kmh: number;
  best_lap_number?: number | null;
}

export interface TheoreticalBestSummary {
  available: boolean;
  theoretical_lap_ms: number | null;
  personal_best_lap_ms: number | null;
  potential_gain_vs_target_ms: number | null;
  potential_gain_vs_pb_ms: number | null;
  source_lap_count: number;
  scope_label: string;
}

export interface LapComparisonResult {
  target_label: string;
  ref_label: string;
  target_lap_ms: number;
  ref_lap_ms: number;
  total_delta_ms: number;
  track_length_m: number;
  compatibility: CompatibilityReport;
  bins: AlignedTraceBin[];
  track_ribbon?: TrackRibbonPoint[];
  corners: CornerLossInsight[];
  segments?: TrackSegmentAnalysis[];
  theoretical_best?: TheoreticalBestSummary;
  understeer_pct: number;
  oversteer_pct: number;
  neutral_pct: number;
}

export interface LiveCornerFeedback {
  next_corner_label: string;
  meters_to_apex: number;
  delta_vs_ref_ms: number | null;
  handling: HandlingBalance;
  severity_pct: number;
  reference_label: string;
}

export interface AcSetupFileInfo {
  name: string;
  path: string;
  sha256_hash: string;
  scope?: string;
  chassis_hash?: string;
  trim_hash?: string;
  parameter_count?: number;
  modified_at_ms?: number;
}

export interface SetupParameterDiff {
  key: string;
  label: string;
  category: string;
  is_chassis_change: boolean;
  left_value: string;
  right_value: string;
}

export interface SetupDiffReport {
  status: SetupCompatibility;
  headline: string;
  left_name: string;
  right_name: string;
  chassis_changes_count: number;
  trim_changes_count: number;
  diffs: SetupParameterDiff[];
}

export interface CarTrackGroupSummary {
  car_model: string;
  track_name: string;
  track_config: string;
  total_sessions: number;
  practice_qualy_sessions: number;
  race_sessions: number;
  valid_lap_count: number;
  best_lap_id: number | null;
  best_lap_ms: number | null;
  best_lap_setup_name: string | null;
  best_practice_lap_ms: number | null;
  best_race_lap_ms: number | null;
  theoretical_best_ms: number | null;
  driving_potential_ms: number | null;
  distinct_setup_count: number;
  last_driven_at_ms: number;
}

export interface SetupPerformanceEntry {
  chassis_hash: string;
  trim_hash: string;
  setup_name: string;
  source_kind: string;
  is_pinned_base: boolean;
  valid_lap_count: number;
  best_lap_id: number;
  best_lap_ms: number;
  top5_avg_lap_ms: number | null;
  theoretical_best_ms: number | null;
  avg_fuel_per_lap_liters: number | null;
  avg_road_temp_c: number | null;
  primary_compound: string;
  delta_vs_reference_setup_ms: number;
  pace_delta_vs_reference_ms: number | null;
}

export interface CarTrackOverview {
  summary: CarTrackGroupSummary;
  pinned_base_chassis_hash: string | null;
  active_detected_setup: AcSetupFileInfo | null;
  sessions: SessionRecord[];
  setup_leaderboard: SetupPerformanceEntry[];
}

export interface AppSettings {
  config_version?: number;
  simulator_source: SimulatorSource;
  ac_install_dir: string;
  driver_name: string;
  safety_margin_laps: number;
  ptt_hotkey: string;
  ptt_controller_button?: ControllerButtonBinding | null;
  audio_input_device?: string | null;
  mic_gain_boost_db?: number;
  pitstop_auto_apply?: boolean;
  stt_model: "auto" | "tiny" | "base" | "small";
  tts_backend: "auto" | "piper" | "sapi" | "disabled";
  tts_muted: boolean;
  piper_model_path: string;
  radio_brevity: "race_concise" | "detailed";
  llm_enabled?: boolean;
  llm_model_path?: string;
  llm_server_path?: string;
  llm_max_tokens?: number;
  llm_timeout_ms?: number;
}

export interface LocalLlmStatus {
  enabled: boolean;
  server_warm: boolean;
  assets_ready: boolean;
  server_exe_path: string | null;
  model_path: string | null;
  model_label: string;
  expected_models_dir: string;
  last_latency_ms: number | null;
  last_error: string | null;
}

export type LlmInstallState =
  | "IDLE"
  | "RESOLVING"
  | "DOWNLOADING_SERVER"
  | "EXTRACTING_SERVER"
  | "DOWNLOADING_MODEL"
  | "COMPLETED"
  | "CANCELLED"
  | "ERROR";

export interface LlmInstallProgress {
  state: LlmInstallState;
  progress_pct: number;
  downloaded_mb: number;
  total_mb: number;
  stage_label: string;
  error: string | null;
}

export interface DialogueCatalogStatus {
  file_path: string;
  loaded_keys: number;
  variant_count: number;
  using_fallback: boolean;
  warning?: string | null;
}

export type DiagnosticLevel = "INFO" | "WARN" | "ERROR";

export interface DiagnosticEvent {
  seq: number;
  timestamp_ms: number;
  level: DiagnosticLevel;
  subsystem: string;
  message: string;
  detail?: string | null;
}

export interface AudioInputDeviceInfo {
  id: string;
  name: string;
  is_default: boolean;
  sample_rate_hz: number;
  channels: number;
}

export interface VoiceCaptureDiagnostic {
  timestamp_ms: number;
  device_name: string;
  native_sample_rate_hz: number;
  channels: number;
  capture_duration_ms: number;
  speech_duration_ms: number;
  rms_db: number;
  peak_db: number;
  noise_floor_db: number;
  vad_passed: boolean;
  stt_backend: string;
  stt_model: string;
  inference_latency_ms: number;
  raw_transcript: string;
  normalized_transcript: string;
  matched_intent?: string | null;
  intent_confidence: number;
  match_method: string;
  error_detail?: string | null;
}

export interface MicTestResult {
  succeeded: boolean;
  device_name: string;
  capture_duration_ms: number;
  speech_duration_ms: number;
  rms_db: number;
  peak_db: number;
  noise_floor_db: number;
  vad_passed: boolean;
  stt_backend: string;
  stt_model: string;
  inference_latency_ms: number;
  transcript: string;
  normalized_transcript: string;
  matched_intent: string;
  intent_confidence: number;
  engineer_preview_reply: string;
  advice: string;
}

export interface SystemDiagnosticsSnapshot {
  log_file_path: string;
  stt_backend: string;
  stt_model_resolved: string;
  whisper_server_warm: boolean;
  tts_backend: string;
  selected_input_device?: string | null;
  active_input_device?: string | null;
  llm_enabled?: boolean;
  llm_server_warm?: boolean;
  llm_model_resolved?: string;
  llm_last_latency_ms?: number | null;
  llm_last_error?: string | null;
  dialogue_catalog_path?: string;
  dialogue_catalog_variants?: number;
  last_voice_capture?: VoiceCaptureDiagnostic | null;
  events: DiagnosticEvent[];
}

export interface CarProfile {
  car_model: string;
  display_name: string;
  available_compounds: string[];
  baseline_fuel_per_lap_liters: number | null;
  notes: string;
}

export interface PitStopPreparePayload {
  compound?: string | null;
  fuel_to_add_liters?: number | null;
  change_tyres: boolean;
  refuel: boolean;
  target_lap?: number | null;
  repair_bodywork: boolean;
  origin: "UI" | "VOICE" | "TEXT";
}
