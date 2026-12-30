import { create } from "zustand";
import { useShallow } from "zustand/react/shallow";
import type {
  AppSettings,
  ConnectionState,
  DataQuality,
  EngineerStateSnapshot,
  FuelMetrics,
  FuelStrategySnapshot,
  PaceAnalysis,
  PitStopPlan,
  RadioMessage,
  SimulatorCapabilities,
  SimulatorSource,
  StrategyOption,
  TelemetryFrame,
  VoiceStatus,
} from "../types/engineer";

const EMPTY_STRING_ARRAY: string[] = [];
const EMPTY_RADIO_LOG: RadioMessage[] = [];

export interface EngineerStore {
  backendOnline: boolean;
  isSettingsOpen: boolean;
  lastError: string | null;
  settings: AppSettings | null;
  snapshot: EngineerStateSnapshot | null;

  // Derived shortcuts for selective subscriptions
  connectionState: ConnectionState;
  simulatorSource: SimulatorSource;
  capabilities: SimulatorCapabilities | null;
  telemetry: TelemetryFrame | null;
  pitStop: PitStopPlan | null;
  voice: VoiceStatus | null;
  radioLog: RadioMessage[];
  availableCompounds: string[];
  compoundsSource: DataQuality;

  setBackendOnline: (online: boolean) => void;
  setSettingsOpen: (open: boolean) => void;
  setLastError: (error: string | null) => void;
  setSettings: (settings: AppSettings) => void;
  applySnapshot: (snapshot: EngineerStateSnapshot) => void;
}

function areArraysEqual<T>(a: readonly T[], b: readonly T[]): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

function resolveTelemetry(
  prev: TelemetryFrame | null,
  next: TelemetryFrame | null,
): TelemetryFrame | null {
  if (prev === null && next === null) return null;
  if (
    prev !== null &&
    next !== null &&
    prev.timestamp_ms === next.timestamp_ms &&
    prev.packet_id === next.packet_id
  ) {
    return prev;
  }
  return next;
}

function resolveCapabilities(
  prev: SimulatorCapabilities | null,
  next: SimulatorCapabilities,
): SimulatorCapabilities {
  if (
    prev !== null &&
    prev.simulator_name === next.simulator_name &&
    prev.supports_live_telemetry === next.supports_live_telemetry &&
    prev.supports_tyre_temps === next.supports_tyre_temps &&
    prev.supports_tyre_wear === next.supports_tyre_wear &&
    prev.supports_compound_list === next.supports_compound_list &&
    prev.supports_pitstop_write === next.supports_pitstop_write &&
    prev.pitstop_limitation_note === next.pitstop_limitation_note
  ) {
    return prev;
  }
  return next;
}

function resolvePitStop(prev: PitStopPlan | null, next: PitStopPlan): PitStopPlan {
  if (
    prev !== null &&
    prev.plan_id === next.plan_id &&
    prev.status === next.status &&
    prev.execution_mode === next.execution_mode &&
    prev.compound === next.compound &&
    (prev.compound_index ?? null) === (next.compound_index ?? null) &&
    prev.is_compound_verified === next.is_compound_verified &&
    prev.fuel_to_add_liters === next.fuel_to_add_liters &&
    prev.projected_fuel_after_stop_liters === next.projected_fuel_after_stop_liters &&
    prev.change_tyres === next.change_tyres &&
    prev.refuel === next.refuel &&
    prev.repair_bodywork === next.repair_bodywork &&
    prev.target_lap === next.target_lap &&
    prev.confirmation_prompt === next.confirmation_prompt &&
    prev.execution_note === next.execution_note &&
    prev.updated_at_ms === next.updated_at_ms &&
    areArraysEqual(prev.checklist, next.checklist) &&
    areArraysEqual(prev.warnings, next.warnings)
  ) {
    return prev;
  }
  return next;
}

function resolveVoice(prev: VoiceStatus | null, next: VoiceStatus): VoiceStatus {
  if (
    prev !== null &&
    prev.stt_available === next.stt_available &&
    prev.stt_backend === next.stt_backend &&
    prev.stt_model === next.stt_model &&
    prev.tts_available === next.tts_available &&
    prev.tts_backend === next.tts_backend &&
    prev.is_listening === next.is_listening &&
    prev.is_speaking === next.is_speaking &&
    prev.is_muted === next.is_muted &&
    prev.ptt_hotkey === next.ptt_hotkey &&
    (prev.ptt_controller_label ?? null) === (next.ptt_controller_label ?? null) &&
    (prev.input_level_pct ?? 0) === (next.input_level_pct ?? 0) &&
    (prev.active_input_device ?? null) === (next.active_input_device ?? null) &&
    (prev.radio_silence_label ?? null) === (next.radio_silence_label ?? null) &&
    Boolean(prev.llm_active) === Boolean(next.llm_active) &&
    prev.last_error === next.last_error
  ) {
    return prev;
  }
  return next;
}

function resolveRadioLog(prev: RadioMessage[], next: RadioMessage[]): RadioMessage[] {
  if (prev === next) return prev;
  if (prev.length !== next.length) return next;
  if (prev.length === 0) return prev;

  const lastIndex = prev.length - 1;
  if (
    prev[0].id !== next[0].id ||
    prev[0].timestamp_ms !== next[0].timestamp_ms ||
    prev[lastIndex].id !== next[lastIndex].id ||
    prev[lastIndex].timestamp_ms !== next[lastIndex].timestamp_ms
  ) {
    return next;
  }

  for (let i = 0; i < prev.length; i += 1) {
    const a = prev[i];
    const b = next[i];
    if (
      a.id !== b.id ||
      a.timestamp_ms !== b.timestamp_ms ||
      a.category !== b.category ||
      a.text !== b.text ||
      a.intent_type !== b.intent_type ||
      a.origin !== b.origin
    ) {
      return next;
    }
  }
  return prev;
}

function resolveCompounds(prev: string[], next: string[]): string[] {
  return areArraysEqual(prev, next) ? prev : next;
}

function resolvePace(prev: PaceAnalysis | undefined, next: PaceAnalysis): PaceAnalysis {
  if (
    prev !== undefined &&
    prev.last_lap_ms === next.last_lap_ms &&
    prev.best_lap_ms === next.best_lap_ms &&
    prev.rolling_avg_ms === next.rolling_avg_ms &&
    prev.delta_vs_rolling_ms === next.delta_vs_rolling_ms &&
    prev.delta_vs_best_ms === next.delta_vs_best_ms &&
    prev.sample_laps_count === next.sample_laps_count &&
    prev.trend === next.trend
  ) {
    return prev;
  }
  return next;
}

function areFuelMetricsEqual(a: FuelMetrics, b: FuelMetrics): boolean {
  return (
    a.current_fuel_liters === b.current_fuel_liters &&
    a.max_fuel_liters === b.max_fuel_liters &&
    a.avg_per_lap_liters === b.avg_per_lap_liters &&
    a.recent_per_lap_liters === b.recent_per_lap_liters &&
    a.conservative_per_lap_liters === b.conservative_per_lap_liters &&
    a.sample_laps_count === b.sample_laps_count &&
    a.quality === b.quality
  );
}

function areStrategyOptionsEqual(
  prev: readonly StrategyOption[],
  next: readonly StrategyOption[],
): boolean {
  if (prev === next) return true;
  if (prev.length !== next.length) return false;
  for (let i = 0; i < prev.length; i += 1) {
    const a = prev[i];
    const b = next[i];
    if (
      a.stops !== b.stops ||
      a.label !== b.label ||
      a.is_feasible !== b.is_feasible ||
      a.total_fuel_needed_liters !== b.total_fuel_needed_liters ||
      a.rationale !== b.rationale ||
      a.plan_id !== b.plan_id ||
      a.delta_vs_best_ms !== b.delta_vs_best_ms ||
      !areArraysEqual(a.pit_laps, b.pit_laps) ||
      !areArraysEqual(a.fuel_to_add_per_stop_liters, b.fuel_to_add_per_stop_liters)
    ) {
      return false;
    }
  }
  return true;
}

function areTacticalAdvicesEqual(
  a: FuelStrategySnapshot["tactical_advice"],
  b: FuelStrategySnapshot["tactical_advice"],
): boolean {
  if (a === b) return true;
  if (!a || !b) return !a && !b;
  return (
    a.active_plan_id === b.active_plan_id &&
    a.limiting_wheel === b.limiting_wheel &&
    a.limiting_wheel_life_pct === b.limiting_wheel_life_pct &&
    a.estimated_tyre_laps_left === b.estimated_tyre_laps_left &&
    a.wear_drift_warning === b.wear_drift_warning &&
    a.next_stop_lap === b.next_stop_lap &&
    a.next_stop_compound === b.next_stop_compound &&
    (a.fuel_save?.summary ?? null) === (b.fuel_save?.summary ?? null)
  );
}

function resolveStrategy(
  prev: FuelStrategySnapshot | undefined,
  next: FuelStrategySnapshot,
): FuelStrategySnapshot {
  if (
    prev !== undefined &&
    prev.status === next.status &&
    prev.status_reason === next.status_reason &&
    prev.safety_margin_laps === next.safety_margin_laps &&
    prev.laps_remaining_est === next.laps_remaining_est &&
    prev.laps_of_fuel_raw === next.laps_of_fuel_raw &&
    prev.laps_of_fuel_safe === next.laps_of_fuel_safe &&
    prev.fuel_needed_to_finish_liters === next.fuel_needed_to_finish_liters &&
    prev.fuel_delta_liters === next.fuel_delta_liters &&
    prev.recommended_fuel_to_add_liters === next.recommended_fuel_to_add_liters &&
    prev.recommended_pit_lap === next.recommended_pit_lap &&
    prev.pit_window_start === next.pit_window_start &&
    prev.pit_window_end === next.pit_window_end &&
    areFuelMetricsEqual(prev.fuel_metrics, next.fuel_metrics) &&
    areStrategyOptionsEqual(prev.strategy_options, next.strategy_options) &&
    areTacticalAdvicesEqual(prev.tactical_advice, next.tactical_advice)
  ) {
    return prev;
  }
  return next;
}

function synchronizeSettingsFromSnapshot(
  current: AppSettings | null,
  next: EngineerStateSnapshot,
): AppSettings | null {
  if (current === null) return null;
  const nextLlm = Boolean(next.voice.llm_active);
  const curLlm = Boolean(current.llm_enabled);
  if (
    current.simulator_source === next.simulator_source &&
    current.tts_muted === next.voice.is_muted &&
    (next.voice.llm_active === undefined || curLlm === nextLlm)
  ) {
    return current;
  }
  return {
    ...current,
    simulator_source: next.simulator_source,
    tts_muted: next.voice.is_muted,
    ...(next.voice.llm_active !== undefined ? { llm_enabled: nextLlm } : {}),
  };
}

export const useEngineerStore = create<EngineerStore>((set) => ({
  backendOnline: false,
  isSettingsOpen: false,
  lastError: null,
  settings: null,
  snapshot: null,

  connectionState: "DISCONNECTED",
  simulatorSource: "assetto_corsa",
  capabilities: null,
  telemetry: null,
  pitStop: null,
  voice: null,
  radioLog: EMPTY_RADIO_LOG,
  availableCompounds: EMPTY_STRING_ARRAY,
  compoundsSource: "UNAVAILABLE",

  setBackendOnline: (backendOnline) => set({ backendOnline }),
  setSettingsOpen: (isSettingsOpen) => set({ isSettingsOpen }),
  setLastError: (lastError) => set({ lastError }),
  setSettings: (settings) => set({ settings }),

  applySnapshot: (next) =>
    set((state) => {
      const prevSnap = state.snapshot;
      const nextTelemetry = resolveTelemetry(
        state.telemetry ?? prevSnap?.telemetry ?? null,
        next.telemetry,
      );
      const nextCapabilities = resolveCapabilities(
        state.capabilities ?? prevSnap?.capabilities ?? null,
        next.capabilities,
      );
      const nextPitStop = resolvePitStop(
        state.pitStop ?? prevSnap?.pit_stop ?? null,
        next.pit_stop,
      );
      const nextVoice = resolveVoice(state.voice ?? prevSnap?.voice ?? null, next.voice);
      const nextRadioLog = resolveRadioLog(
        state.radioLog.length > 0 ? state.radioLog : (prevSnap?.radio_log ?? EMPTY_RADIO_LOG),
        next.radio_log,
      );
      const nextCompounds = resolveCompounds(
        state.availableCompounds.length > 0
          ? state.availableCompounds
          : (prevSnap?.available_compounds ?? EMPTY_STRING_ARRAY),
        next.available_compounds,
      );
      const nextPace = resolvePace(prevSnap?.pace, next.pace);
      const nextStrategy = resolveStrategy(prevSnap?.strategy, next.strategy);
      const nextSettings = synchronizeSettingsFromSnapshot(state.settings, next);

      const isSameSnapshot =
        prevSnap !== null &&
        prevSnap.connection_state === next.connection_state &&
        prevSnap.source_mode === next.source_mode &&
        prevSnap.simulator_source === next.simulator_source &&
        prevSnap.compounds_source === next.compounds_source &&
        prevSnap.telemetry === nextTelemetry &&
        prevSnap.capabilities === nextCapabilities &&
        prevSnap.pit_stop === nextPitStop &&
        prevSnap.voice === nextVoice &&
        prevSnap.radio_log === nextRadioLog &&
        prevSnap.available_compounds === nextCompounds &&
        prevSnap.pace === nextPace &&
        prevSnap.strategy === nextStrategy;

      const resolvedSnapshot: EngineerStateSnapshot = isSameSnapshot
        ? prevSnap
        : {
            ...next,
            capabilities: nextCapabilities,
            telemetry: nextTelemetry,
            pace: nextPace,
            strategy: nextStrategy,
            pit_stop: nextPitStop,
            voice: nextVoice,
            radio_log: nextRadioLog,
            available_compounds: nextCompounds,
          };

      if (
        isSameSnapshot &&
        state.settings === nextSettings &&
        state.connectionState === next.connection_state &&
        state.simulatorSource === next.simulator_source &&
        state.compoundsSource === next.compounds_source &&
        state.telemetry === nextTelemetry &&
        state.capabilities === nextCapabilities &&
        state.pitStop === nextPitStop &&
        state.voice === nextVoice &&
        state.radioLog === nextRadioLog &&
        state.availableCompounds === nextCompounds
      ) {
        return state;
      }

      return {
        settings: nextSettings,
        snapshot: resolvedSnapshot,
        connectionState: next.connection_state,
        simulatorSource: next.simulator_source,
        capabilities: nextCapabilities,
        telemetry: nextTelemetry,
        pitStop: nextPitStop,
        voice: nextVoice,
        radioLog: nextRadioLog,
        availableCompounds: nextCompounds,
        compoundsSource: next.compounds_source,
      };
    }),
}));

/* Granular Test-Compatible Slice & Shallow Selector Hooks */

export function useConnectionState(): ConnectionState {
  return useEngineerStore((s) =>
    s.connectionState !== "DISCONNECTED"
      ? s.connectionState
      : (s.snapshot?.connection_state ?? s.connectionState),
  );
}

export function useSimulatorSource(): SimulatorSource {
  return useEngineerStore((s) =>
    s.simulatorSource !== "assetto_corsa"
      ? s.simulatorSource
      : (s.snapshot?.simulator_source ?? s.simulatorSource),
  );
}

export function useCapabilities(): SimulatorCapabilities | null {
  return useEngineerStore((s) => s.capabilities ?? s.snapshot?.capabilities ?? null);
}

export function useTelemetry(): TelemetryFrame | null {
  return useEngineerStore((s) => s.telemetry ?? s.snapshot?.telemetry ?? null);
}

export function usePace(): PaceAnalysis | null {
  return useEngineerStore((s) => s.snapshot?.pace ?? null);
}

export function useStrategy(): FuelStrategySnapshot | null {
  return useEngineerStore((s) => s.snapshot?.strategy ?? null);
}

export function usePitStop(): PitStopPlan | null {
  return useEngineerStore((s) => s.pitStop ?? s.snapshot?.pit_stop ?? null);
}

export function useVoice(): VoiceStatus | null {
  return useEngineerStore((s) => s.voice ?? s.snapshot?.voice ?? null);
}

export function useRadioLog(): RadioMessage[] {
  return useEngineerStore((s) =>
    s.radioLog.length > 0 ? s.radioLog : (s.snapshot?.radio_log ?? EMPTY_RADIO_LOG),
  );
}

export function useAvailableCompounds(): string[] {
  return useEngineerStore((s) =>
    s.availableCompounds.length > 0
      ? s.availableCompounds
      : (s.snapshot?.available_compounds ?? EMPTY_STRING_ARRAY),
  );
}

export function useCompoundsSource(): DataQuality {
  return useEngineerStore((s) =>
    s.compoundsSource !== "UNAVAILABLE"
      ? s.compoundsSource
      : (s.snapshot?.compounds_source ?? s.compoundsSource),
  );
}

export function useCarModel(): string {
  return useEngineerStore((s) => (s.telemetry ?? s.snapshot?.telemetry)?.car_model ?? "");
}

export function useTopBarSessionMeta() {
  return useEngineerStore(
    useShallow((s) => {
      const telemetry = s.telemetry ?? s.snapshot?.telemetry;
      return {
        hasTelemetry: telemetry !== null && telemetry !== undefined,
        carModel: telemetry?.car_model ?? "",
        trackName: telemetry?.track_name ?? "",
        sessionType: telemetry?.session_type ?? "",
        position: telemetry?.position ?? 0,
        completedLaps: telemetry?.completed_laps ?? 0,
        totalLaps: telemetry?.total_laps ?? 0,
        isInPitLane: Boolean(telemetry?.is_in_pit_lane),
      };
    }),
  );
}

export function useFuelTelemetry() {
  return useEngineerStore(
    useShallow((s) => {
      const telemetry = s.telemetry ?? s.snapshot?.telemetry;
      return {
        hasTelemetry: telemetry !== null && telemetry !== undefined,
        fuelLiters: telemetry?.fuel_liters ?? 0,
        maxFuelLiters: telemetry?.max_fuel_liters ?? 0,
      };
    }),
  );
}
