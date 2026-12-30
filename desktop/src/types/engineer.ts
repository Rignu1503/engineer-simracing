export type ConnectionState = "DISCONNECTED" | "CONNECTED" | "REPLAY";
export type SourceMode = "LIVE" | "REPLAY";
export type DataQuality = "LIVE" | "DERIVED" | "MANUAL_PROFILE" | "UNAVAILABLE";
export type SimulatorSource = "assetto_corsa" | "replay";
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
  | "SAME_CAR_TRACK_SETUP_UNVERIFIED"
  | "DIFFERENT_SETUP"
  | "CAR_OR_TRACK_MISMATCH";

export interface SessionRecord {
  id: number;
  started_at_ms: number;
  simulator_name: string;
  source_mode: string;
  car_model: string;
  track_name: string;
  track_config: string;
  session_type: string;
  lap_count: number;
  best_lap_ms: number | null;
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
