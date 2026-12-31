import { invoke } from "@tauri-apps/api/core";
import type {
  AcSetupFileInfo,
  AppSettings,
  AudioInputDeviceInfo,
  CarProfile,
  CarTrackGroupSummary,
  CarTrackOverview,
  ComparisonRefKind,
  ControllerButtonBinding,
  DialogueCatalogStatus,
  EngineerStateSnapshot,
  FuelStrategySnapshot,
  LapComparisonResult,
  LlmInstallProgress,
  LocalLlmStatus,
  MicTestResult,
  PitStopPlan,
  PitStopPreparePayload,
  RaceRulesConfig,
  RaceRulesPresetRecord,
  ReferenceLapRecord,
  SessionKindFilter,
  SessionRecord,
  SetupDiffReport,
  SimulateStrategyRequest,
  StoredLapRecord,
  StrategyWorkspacePayload,
  SystemDiagnosticsSnapshot,
  VoiceStatus,
} from "../types/engineer";

function extractErrorMessage(err: unknown): Error {
  if (err instanceof Error) return err;
  if (typeof err === "string") return new Error(err);
  return new Error("Error de comunicación con el motor Rust de FDA.");
}

async function callCommand<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (err) {
    throw extractErrorMessage(err);
  }
}

export const engineerApi = {
  getState: () => callCommand<EngineerStateSnapshot>("get_state"),

  preparePitStop: (payload: PitStopPreparePayload) =>
    callCommand<PitStopPlan>("prepare_pit_stop", { payload }),

  confirmPitStop: () =>
    callCommand<{ pit_stop: PitStopPlan }>("confirm_pit_stop"),

  cancelPitStop: () => callCommand<PitStopPlan>("cancel_pit_stop"),

  sendMessage: (text: string, origin: "TEXT" | "UI" = "TEXT") =>
    callCommand<{ reply: string; intent_type: string }>("send_driver_message", {
      text,
      origin,
    }),

  startPtt: () => callCommand<VoiceStatus>("start_ptt"),

  stopPtt: () => callCommand<VoiceStatus>("stop_ptt"),

  getConfig: () => callCommand<AppSettings>("get_config"),

  updateConfig: (settings: AppSettings) =>
    callCommand<AppSettings>("update_config", { settings }),

  upsertCarProfile: (profile: CarProfile) =>
    callCommand<CarProfile>("upsert_car_profile", { profile }),

  detectAcInstallDir: () =>
    callCommand<string | null>("detect_ac_install_dir"),

  listSessions: (limit = 100) =>
    callCommand<SessionRecord[]>("list_sessions", { limit }),

  listCarTrackGroups: () =>
    callCommand<CarTrackGroupSummary[]>("list_car_track_groups"),

  getCarTrackOverview: (params: {
    carModel: string;
    trackName: string;
    trackConfig?: string;
    sessionKindFilter?: SessionKindFilter;
  }) =>
    callCommand<CarTrackOverview>("get_car_track_overview", {
      carModel: params.carModel,
      trackName: params.trackName,
      trackConfig: params.trackConfig ?? "",
      sessionKindFilter: params.sessionKindFilter ?? "ALL",
    }),

  pinCarTrackBaseSetup: (params: {
    carModel: string;
    trackName: string;
    trackConfig?: string;
    chassisHash?: string | null;
  }) =>
    callCommand<void>("pin_car_track_base_setup", {
      carModel: params.carModel,
      trackName: params.trackName,
      trackConfig: params.trackConfig ?? "",
      chassisHash: params.chassisHash ?? null,
    }),

  assignSessionSetup: (params: {
    sessionId: number;
    carModel: string;
    trackName: string;
    setupHash?: string | null;
    customName?: string | null;
  }) =>
    callCommand<void>("assign_session_setup", {
      sessionId: params.sessionId,
      carModel: params.carModel,
      trackName: params.trackName,
      setupHash: params.setupHash ?? null,
      customName: params.customName ?? null,
    }),

  compareSetupsDiff: (params: {
    carModel: string;
    trackName: string;
    leftChassisHash: string;
    rightChassisHash: string;
  }) =>
    callCommand<SetupDiffReport>("compare_setups_diff", {
      carModel: params.carModel,
      trackName: params.trackName,
      leftChassisHash: params.leftChassisHash,
      rightChassisHash: params.rightChassisHash,
    }),

  listSessionLaps: (sessionId: number) =>
    callCommand<StoredLapRecord[]>("list_session_laps", { sessionId }),

  listReferenceLaps: () =>
    callCommand<ReferenceLapRecord[]>("list_reference_laps"),

  compareLaps: (params: {
    targetLapId: number;
    refKind: ComparisonRefKind;
    refLapId?: number | null;
    refExternalId?: string | null;
    targetSetupHash?: string | null;
  }) =>
    callCommand<LapComparisonResult>("compare_laps", {
      targetLapId: params.targetLapId,
      refKind: params.refKind,
      refLapId: params.refLapId ?? null,
      refExternalId: params.refExternalId ?? null,
      targetSetupHash: params.targetSetupHash ?? null,
    }),

  exportLapFdalap: (lapId: number, setupName: string, setupHash?: string | null) =>
    callCommand<string>("export_lap_fdalap", {
      lapId,
      setupName,
      setupHash: setupHash ?? null,
    }),

  importReferenceFdalap: (jsonText: string) =>
    callCommand<ReferenceLapRecord>("import_reference_fdalap", { jsonText }),

  deleteReferenceLap: (id: string) =>
    callCommand<void>("delete_reference_lap", { id }),

  setActiveReferenceLap: (referenceId: string | null) =>
    callCommand<void>("set_active_reference_lap", { referenceId }),

  listAcSetups: (carModel: string, trackName: string) =>
    callCommand<AcSetupFileInfo[]>("list_ac_setups", { carModel, trackName }),

  captureControllerButton: (timeoutMs?: number) =>
    callCommand<ControllerButtonBinding | null>("capture_controller_button", {
      timeoutMs: timeoutMs ?? null,
    }),

  cancelControllerCapture: () =>
    callCommand<void>("cancel_controller_capture"),

  setPttCapturePaused: (paused: boolean) =>
    callCommand<void>("set_ptt_capture_paused", { paused }),

  listAudioInputDevices: () =>
    callCommand<AudioInputDeviceInfo[]>("list_audio_input_devices"),

  testMicrophone: (durationMs = 3000) =>
    callCommand<MicTestResult>("test_microphone", { durationMs }),

  getDiagnostics: () =>
    callCommand<SystemDiagnosticsSnapshot>("get_diagnostics"),

  clearDiagnostics: () =>
    callCommand<void>("clear_diagnostics"),

  getLocalLlmStatus: () =>
    callCommand<LocalLlmStatus>("get_local_llm_status"),

  setLocalLlmEnabled: (enabled: boolean) =>
    callCommand<LocalLlmStatus>("set_local_llm_enabled", { enabled }),

  startLocalLlmInstall: () =>
    callCommand<LlmInstallProgress>("start_local_llm_install"),

  getLocalLlmInstallProgress: () =>
    callCommand<LlmInstallProgress>("get_local_llm_install_progress"),

  cancelLocalLlmInstall: () =>
    callCommand<void>("cancel_local_llm_install"),

  getDialogueCatalogStatus: () =>
    callCommand<DialogueCatalogStatus>("get_dialogue_catalog_status"),

  reloadDialogueCatalog: () =>
    callCommand<DialogueCatalogStatus>("reload_dialogue_catalog"),

  getStrategyWorkspace: (params?: {
    carModel?: string;
    trackName?: string;
    trackConfig?: string;
  }) =>
    callCommand<StrategyWorkspacePayload>("get_strategy_workspace", {
      carModel: params?.carModel ?? null,
      trackName: params?.trackName ?? null,
      trackConfig: params?.trackConfig ?? null,
    }),

  simulateRaceStrategy: (request: SimulateStrategyRequest) =>
    callCommand<StrategyWorkspacePayload>("simulate_race_strategy", { request }),

  saveRaceRulesPreset: (params: {
    name: string;
    carModel: string;
    trackName: string;
    trackConfig?: string;
    rules: RaceRulesConfig;
  }) =>
    callCommand<RaceRulesPresetRecord>("save_race_rules_preset", {
      name: params.name,
      carModel: params.carModel,
      trackName: params.trackName,
      trackConfig: params.trackConfig ?? "",
      rules: params.rules,
    }),

  deleteRaceRulesPreset: (presetId: string) =>
    callCommand<void>("delete_race_rules_preset", { presetId }),

  pinActiveStrategy: (planId: string | null) =>
    callCommand<FuelStrategySnapshot>("pin_active_strategy", { planId }),

  applyStrategyToPitStop: (planId?: string | null) =>
    callCommand<PitStopPlan>("apply_strategy_to_pit_stop", {
      planId: planId ?? null,
    }),
};
