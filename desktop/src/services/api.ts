import { invoke } from "@tauri-apps/api/core";
import type {
  AcSetupFileInfo,
  AppSettings,
  AudioInputDeviceInfo,
  CarProfile,
  ComparisonRefKind,
  ControllerButtonBinding,
  EngineerStateSnapshot,
  LapComparisonResult,
  MicTestResult,
  PitStopPlan,
  PitStopPreparePayload,
  ReferenceLapRecord,
  SessionRecord,
  SimulatorSource,
  StoredLapRecord,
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

  switchSource: (source: SimulatorSource, resetReplay = false) =>
    callCommand<EngineerStateSnapshot>("switch_simulator_source", {
      source,
      resetReplay,
    }),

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

  listSessions: (limit = 50) =>
    callCommand<SessionRecord[]>("list_sessions", { limit }),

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
};
