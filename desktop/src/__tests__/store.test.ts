import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import {
  useAvailableCompounds,
  useCapabilities,
  useCarModel,
  useCompoundsSource,
  useConnectionState,
  useEngineerStore,
  useFuelTelemetry,
  usePace,
  usePitStop,
  useRadioLog,
  useSimulatorSource,
  useStrategy,
  useTelemetry,
  useTopBarSessionMeta,
  useVoice,
} from "../state/useEngineerStore";
import type {
  AppSettings,
  EngineerStateSnapshot,
  PitStopPlan,
  TelemetryFrame,
} from "../types/engineer";

function makeTelemetry(overrides: Partial<TelemetryFrame> = {}): TelemetryFrame {
  return {
    timestamp_ms: 1700000000100,
    packet_id: 42,
    source_mode: "LIVE",
    simulator_name: "Assetto Corsa",
    sim_status: "AC_LIVE",
    session_type: "RACE",
    car_model: "ferrari_488_gt3",
    track_name: "ks_monza",
    track_config: "",
    driver_name: "Piloto FDA",
    speed_kmh: 245,
    rpms: 7200,
    max_rpm: 8000,
    gear: 5,
    gas: 1,
    brake: 0,
    fuel_liters: 44.5,
    max_fuel_liters: 100,
    completed_laps: 6,
    total_laps: 20,
    is_timed_race: false,
    has_extra_lap: false,
    session_time_left_s: 0,
    position: 3,
    current_lap_ms: 61200,
    last_lap_ms: 108450,
    best_lap_ms: 107900,
    normalized_spline_pos: 0.55,
    is_in_pit: false,
    is_in_pit_lane: false,
    pit_window_start: 10,
    pit_window_end: 14,
    mandatory_pit_done: false,
    flag: "NONE",
    tyres: {
      compound: "Medium",
      compound_quality: "LIVE",
      available_compounds: ["Soft", "Medium", "Hard"],
      available_compounds_quality: "LIVE",
      core_temp_c: { fl: 84, fr: 86, rl: 81, rr: 82 },
      temp_inner_c: { fl: 86, fr: 88, rl: 83, rr: 84 },
      temp_middle_c: { fl: 84, fr: 86, rl: 81, rr: 82 },
      temp_outer_c: { fl: 82, fr: 84, rl: 79, rr: 80 },
      pressure_psi: { fl: 27.4, fr: 27.5, rl: 26.8, rr: 26.9 },
      wear_pct: { fl: 94, fr: 93, rl: 95, rr: 95 },
      temp_quality: "LIVE",
      wear_quality: "LIVE",
    },
    environment: {
      air_temp_c: 23,
      road_temp_c: 31,
      surface_grip: 0.98,
      wind_speed_kmh: 6,
      wind_direction_deg: 120,
    },
    ...overrides,
  };
}

function makeSnapshot(overrides: Partial<EngineerStateSnapshot> = {}): EngineerStateSnapshot {
  return {
    connection_state: "CONNECTED",
    source_mode: "LIVE",
    simulator_source: "assetto_corsa",
    capabilities: {
      simulator_name: "Assetto Corsa (AC1)",
      supports_live_telemetry: true,
      supports_tyre_temps: true,
      supports_tyre_wear: true,
      supports_compound_list: true,
      supports_pitstop_write: false,
      pitstop_limitation_note: "Modo Asistido Seguro.",
    },
    telemetry: makeTelemetry(),
    pace: {
      last_lap_ms: 108450,
      best_lap_ms: 107900,
      rolling_avg_ms: 108200,
      delta_vs_rolling_ms: -150,
      delta_vs_best_ms: 550,
      sample_laps_count: 5,
      trend: "IMPROVING",
    },
    strategy: {
      status: "OK",
      status_reason: "Cálculo basado en 5 vueltas válidas.",
      safety_margin_laps: 1,
      laps_remaining_est: 14,
      laps_of_fuel_raw: 13.5,
      laps_of_fuel_safe: 12.5,
      fuel_needed_to_finish_liters: 49.5,
      fuel_delta_liters: -5,
      recommended_fuel_to_add_liters: 8,
      recommended_pit_lap: 12,
      pit_window_start: 10,
      pit_window_end: 14,
      strategy_options: [
        {
          stops: 1,
          label: "1 parada óptima",
          is_feasible: true,
          pit_laps: [12],
          fuel_to_add_per_stop_liters: [8],
          total_fuel_needed_liters: 49.5,
          rationale: "Ventana limpia en vuelta 12.",
        },
      ],
      fuel_metrics: {
        current_fuel_liters: 44.5,
        max_fuel_liters: 100,
        avg_per_lap_liters: 3.3,
        recent_per_lap_liters: 3.25,
        conservative_per_lap_liters: 3.4,
        sample_laps_count: 5,
        quality: "LIVE",
      },
    },
    pit_stop: {
      plan_id: "plan-1",
      status: "DRAFT",
      execution_mode: "ASSISTED_SAFE",
      compound: "Medium",
      is_compound_verified: true,
      fuel_to_add_liters: 8,
      projected_fuel_after_stop_liters: 52.5,
      change_tyres: true,
      refuel: true,
      repair_bodywork: false,
      target_lap: 12,
      checklist: ["Entrar en vuelta 12", "Cargar 8 L"],
      warnings: ["Tráfico en salida de boxes"],
      confirmation_prompt: null,
      execution_note: null,
      updated_at_ms: 1700000000000,
    },
    voice: {
      stt_available: true,
      stt_backend: "whisper",
      stt_model: "base",
      tts_available: true,
      tts_backend: "sapi",
      is_listening: false,
      is_speaking: false,
      is_muted: false,
      ptt_hotkey: "f8",
      last_error: null,
    },
    radio_log: [
      {
        id: "msg-1",
        timestamp_ms: 1700000000050,
        category: "ENGINEER_REPLY",
        intent_type: "FUEL_STATUS",
        text: "Tienes combustible para 12.5 vueltas seguras.",
        origin: "SYSTEM",
      },
    ],
    available_compounds: ["Soft", "Medium", "Hard"],
    compounds_source: "LIVE",
    ...overrides,
  };
}

function makeSettings(overrides: Partial<AppSettings> = {}): AppSettings {
  return {
    simulator_source: "assetto_corsa",
    ac_install_dir: "C:\\Games\\AssettoCorsa",
    driver_name: "Piloto FDA",
    safety_margin_laps: 1,
    ptt_hotkey: "f8",
    stt_model: "base",
    tts_backend: "auto",
    tts_muted: false,
    piper_model_path: "",
    radio_brevity: "race_concise",
    ...overrides,
  };
}

function cloneSnapshot(snap: EngineerStateSnapshot): EngineerStateSnapshot {
  return structuredClone(snap);
}

function resetStore(): void {
  useEngineerStore.setState({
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
    radioLog: [],
    availableCompounds: [],
    compoundsSource: "UNAVAILABLE",
  });
}

describe("useEngineerStore 10 Hz snapshot optimization & selectors", () => {
  beforeEach(() => {
    resetStore();
  });

  it("preserves all slice and snapshot references on unchanged 10 Hz ticks", () => {
    const first = makeSnapshot();
    useEngineerStore.getState().applySnapshot(first);
    const stateAfterFirst = useEngineerStore.getState();

    // Simulate a freshly deserialized 10 Hz tick with identical data
    const second = cloneSnapshot(first);
    useEngineerStore.getState().applySnapshot(second);
    const stateAfterSecond = useEngineerStore.getState();

    expect(stateAfterSecond).toBe(stateAfterFirst);
    expect(stateAfterSecond.snapshot).toBe(stateAfterFirst.snapshot);
    expect(stateAfterSecond.telemetry).toBe(stateAfterFirst.telemetry);
    expect(stateAfterSecond.capabilities).toBe(stateAfterFirst.capabilities);
    expect(stateAfterSecond.pitStop).toBe(stateAfterFirst.pitStop);
    expect(stateAfterSecond.voice).toBe(stateAfterFirst.voice);
    expect(stateAfterSecond.radioLog).toBe(stateAfterFirst.radioLog);
    expect(stateAfterSecond.availableCompounds).toBe(stateAfterFirst.availableCompounds);
    expect(stateAfterSecond.snapshot?.pace).toBe(stateAfterFirst.snapshot?.pace);
    expect(stateAfterSecond.snapshot?.strategy).toBe(stateAfterFirst.snapshot?.strategy);
  });

  it("preserves null and idle telemetry references while updating active packets", () => {
    const nullSnap1 = makeSnapshot({ telemetry: null });
    useEngineerStore.getState().applySnapshot(nullSnap1);
    expect(useEngineerStore.getState().telemetry).toBeNull();

    const nullSnap2 = cloneSnapshot(nullSnap1);
    const beforeNullRef = useEngineerStore.getState();
    useEngineerStore.getState().applySnapshot(nullSnap2);
    expect(useEngineerStore.getState()).toBe(beforeNullRef);
    expect(useEngineerStore.getState().telemetry).toBeNull();

    // Active telemetry packet arrives
    const activeSnap = makeSnapshot({ telemetry: makeTelemetry({ timestamp_ms: 2000, packet_id: 10 }) });
    useEngineerStore.getState().applySnapshot(activeSnap);
    const activeTelemetryRef = useEngineerStore.getState().telemetry;
    expect(activeTelemetryRef).not.toBeNull();

    // Idle stream (same timestamp_ms & packet_id) even if radioLog changes
    const idleWithRadioUpdate = cloneSnapshot(activeSnap);
    idleWithRadioUpdate.radio_log.push({
      id: "msg-2",
      timestamp_ms: 2500,
      category: "QUERY",
      intent_type: null,
      text: "¿Combustible?",
      origin: "TEXT",
    });
    useEngineerStore.getState().applySnapshot(idleWithRadioUpdate);

    expect(useEngineerStore.getState().telemetry).toBe(activeTelemetryRef);
    expect(useEngineerStore.getState().snapshot?.telemetry).toBe(activeTelemetryRef);
    expect(useEngineerStore.getState().radioLog).toHaveLength(2);

    // New telemetry tick preserves all unrelated slices
    const beforeTick = useEngineerStore.getState();
    const nextTick = cloneSnapshot(idleWithRadioUpdate);
    nextTick.telemetry = makeTelemetry({ timestamp_ms: 2100, packet_id: 11, speed_kmh: 250 });
    useEngineerStore.getState().applySnapshot(nextTick);

    const afterTick = useEngineerStore.getState();
    expect(afterTick.telemetry).not.toBe(beforeTick.telemetry);
    expect(afterTick.capabilities).toBe(beforeTick.capabilities);
    expect(afterTick.pitStop).toBe(beforeTick.pitStop);
    expect(afterTick.voice).toBe(beforeTick.voice);
    expect(afterTick.radioLog).toBe(beforeTick.radioLog);
    expect(afterTick.availableCompounds).toBe(beforeTick.availableCompounds);
    expect(afterTick.snapshot?.pace).toBe(beforeTick.snapshot?.pace);
    expect(afterTick.snapshot?.strategy).toBe(beforeTick.snapshot?.strategy);
  });

  it("updates slice references only when their scalars or nested arrays change", () => {
    const base = makeSnapshot();
    useEngineerStore.getState().applySnapshot(base);

    // capabilities change
    const capChanged = cloneSnapshot(base);
    capChanged.capabilities.supports_pitstop_write = true;
    const prevCap = useEngineerStore.getState().capabilities;
    useEngineerStore.getState().applySnapshot(capChanged);
    expect(useEngineerStore.getState().capabilities).not.toBe(prevCap);

    // pitStop checklist & warnings change
    const pitChecklistChanged = cloneSnapshot(capChanged);
    pitChecklistChanged.pit_stop.checklist = ["Entrar en vuelta 12", "Cargar 10 L"];
    const prevPit = useEngineerStore.getState().pitStop;
    useEngineerStore.getState().applySnapshot(pitChecklistChanged);
    expect(useEngineerStore.getState().pitStop).not.toBe(prevPit);

    const pitWarningChanged = cloneSnapshot(pitChecklistChanged);
    pitWarningChanged.pit_stop.warnings = ["Pit lane cerrado"];
    const prevPit2 = useEngineerStore.getState().pitStop;
    useEngineerStore.getState().applySnapshot(pitWarningChanged);
    expect(useEngineerStore.getState().pitStop).not.toBe(prevPit2);

    const pitScalarChanged = cloneSnapshot(pitWarningChanged);
    pitScalarChanged.pit_stop.status = "CONFIRMED";
    const prevPit3 = useEngineerStore.getState().pitStop;
    useEngineerStore.getState().applySnapshot(pitScalarChanged);
    expect(useEngineerStore.getState().pitStop).not.toBe(prevPit3);

    // voice change
    const voiceChanged = cloneSnapshot(pitScalarChanged);
    voiceChanged.voice.is_speaking = true;
    const prevVoice = useEngineerStore.getState().voice;
    useEngineerStore.getState().applySnapshot(voiceChanged);
    expect(useEngineerStore.getState().voice).not.toBe(prevVoice);

    // radioLog middle element text change (same length, same first/last id if >=3 items)
    const threeMsgs = cloneSnapshot(voiceChanged);
    threeMsgs.radio_log = [
      { id: "1", timestamp_ms: 1, category: "QUERY", intent_type: null, text: "A", origin: "TEXT" },
      { id: "2", timestamp_ms: 2, category: "ENGINEER_REPLY", intent_type: null, text: "B", origin: "SYSTEM" },
      { id: "3", timestamp_ms: 3, category: "ALERT", intent_type: null, text: "C", origin: "SYSTEM" },
    ];
    useEngineerStore.getState().applySnapshot(threeMsgs);
    const prevRadio = useEngineerStore.getState().radioLog;

    // Unchanged 3-item log preserves reference
    useEngineerStore.getState().applySnapshot(cloneSnapshot(threeMsgs));
    expect(useEngineerStore.getState().radioLog).toBe(prevRadio);

    // Changed middle item updates reference
    const middleChanged = cloneSnapshot(threeMsgs);
    middleChanged.radio_log[1].text = "B editado";
    useEngineerStore.getState().applySnapshot(middleChanged);
    expect(useEngineerStore.getState().radioLog).not.toBe(prevRadio);

    // availableCompounds change
    const compChanged = cloneSnapshot(middleChanged);
    compChanged.available_compounds = ["Soft", "Medium", "Hard", "Wet"];
    const prevComp = useEngineerStore.getState().availableCompounds;
    useEngineerStore.getState().applySnapshot(compChanged);
    expect(useEngineerStore.getState().availableCompounds).not.toBe(prevComp);

    // pace change
    const paceChanged = cloneSnapshot(compChanged);
    paceChanged.pace.trend = "DEGRADING";
    const prevPace = useEngineerStore.getState().snapshot?.pace;
    useEngineerStore.getState().applySnapshot(paceChanged);
    expect(useEngineerStore.getState().snapshot?.pace).not.toBe(prevPace);

    // strategy scalar, fuel_metrics, and nested strategy_options changes
    const stratScalarChanged = cloneSnapshot(paceChanged);
    stratScalarChanged.strategy.recommended_pit_lap = 13;
    const prevStrat1 = useEngineerStore.getState().snapshot?.strategy;
    useEngineerStore.getState().applySnapshot(stratScalarChanged);
    expect(useEngineerStore.getState().snapshot?.strategy).not.toBe(prevStrat1);

    const stratMetricsChanged = cloneSnapshot(stratScalarChanged);
    stratMetricsChanged.strategy.fuel_metrics.avg_per_lap_liters = 3.5;
    const prevStrat2 = useEngineerStore.getState().snapshot?.strategy;
    useEngineerStore.getState().applySnapshot(stratMetricsChanged);
    expect(useEngineerStore.getState().snapshot?.strategy).not.toBe(prevStrat2);

    const stratOptionArrayChanged = cloneSnapshot(stratMetricsChanged);
    stratOptionArrayChanged.strategy.strategy_options[0].pit_laps = [13];
    const prevStrat3 = useEngineerStore.getState().snapshot?.strategy;
    useEngineerStore.getState().applySnapshot(stratOptionArrayChanged);
    expect(useEngineerStore.getState().snapshot?.strategy).not.toBe(prevStrat3);
  });

  it("synchronizes settings.simulator_source and tts_muted from snapshot without clobbering matching refs", () => {
    // When settings is null, remains null
    useEngineerStore.getState().applySnapshot(makeSnapshot({ simulator_source: "assetto_corsa" }));
    expect(useEngineerStore.getState().settings).toBeNull();

    // Set initial settings matching snapshot -> reference preserved
    const initialSettings = makeSettings({ simulator_source: "assetto_corsa", tts_muted: false });
    useEngineerStore.getState().setSettings(initialSettings);

    const matchingSnap = makeSnapshot({ simulator_source: "assetto_corsa" });
    matchingSnap.voice.is_muted = false;
    useEngineerStore.getState().applySnapshot(matchingSnap);
    expect(useEngineerStore.getState().settings).toBe(initialSettings);

    // Divergent tts_muted -> settings synced, other fields kept
    const mutedSnap = makeSnapshot({ simulator_source: "assetto_corsa" });
    mutedSnap.voice.is_muted = true;
    useEngineerStore.getState().applySnapshot(mutedSnap);

    const synced = useEngineerStore.getState().settings;
    expect(synced).not.toBe(initialSettings);
    expect(synced).toMatchObject({
      simulator_source: "assetto_corsa",
      tts_muted: true,
      driver_name: "Piloto FDA",
      ptt_hotkey: "f8",
    });
  });

  it("falls back to snapshot slices in selector hooks on partial setState({ snapshot })", () => {
    const snap = makeSnapshot({
      connection_state: "CONNECTED",
      simulator_source: "assetto_corsa",
      compounds_source: "MANUAL_PROFILE",
      available_compounds: ["SuperSoft", "Hard"],
    });

    const { result } = renderHook(() => ({
      connectionState: useConnectionState(),
      simulatorSource: useSimulatorSource(),
      capabilities: useCapabilities(),
      telemetry: useTelemetry(),
      pace: usePace(),
      strategy: useStrategy(),
      pitStop: usePitStop(),
      voice: useVoice(),
      radioLog: useRadioLog(),
      availableCompounds: useAvailableCompounds(),
      compoundsSource: useCompoundsSource(),
      carModel: useCarModel(),
      topMeta: useTopBarSessionMeta(),
      fuelTelemetry: useFuelTelemetry(),
    }));

    act(() => {
      useEngineerStore.setState({ snapshot: snap });
    });

    expect(result.current.connectionState).toBe("CONNECTED");
    expect(result.current.simulatorSource).toBe("assetto_corsa");
    expect(result.current.capabilities).toBe(snap.capabilities);
    expect(result.current.telemetry).toBe(snap.telemetry);
    expect(result.current.pace).toBe(snap.pace);
    expect(result.current.strategy).toBe(snap.strategy);
    expect(result.current.pitStop).toBe(snap.pit_stop);
    expect(result.current.voice).toBe(snap.voice);
    expect(result.current.radioLog).toBe(snap.radio_log);
    expect(result.current.availableCompounds).toEqual(["SuperSoft", "Hard"]);
    expect(result.current.compoundsSource).toBe("MANUAL_PROFILE");
    expect(result.current.carModel).toBe("ferrari_488_gt3");
    expect(result.current.topMeta).toEqual({
      hasTelemetry: true,
      carModel: "ferrari_488_gt3",
      trackName: "ks_monza",
      sessionType: "RACE",
      position: 3,
      completedLaps: 6,
      totalLaps: 20,
      isInPitLane: false,
    });
    expect(result.current.fuelTelemetry).toEqual({
      hasTelemetry: true,
      fuelLiters: 44.5,
      maxFuelLiters: 100,
    });
  });

  it("prefers top-level slice overrides when partial setState({ pitStop }) is used and keeps shallow selectors stable", () => {
    const customPit: PitStopPlan = {
      plan_id: "override-1",
      status: "AWAITING_CONFIRMATION",
      execution_mode: "ASSISTED_SAFE",
      compound: "Soft",
      is_compound_verified: true,
      fuel_to_add_liters: 22,
      projected_fuel_after_stop_liters: 66.5,
      change_tyres: true,
      refuel: true,
      repair_bodywork: false,
      target_lap: 10,
      checklist: ["Confirmar cambio a Soft"],
      warnings: [],
      confirmation_prompt: "¿Confirmar parada?",
      execution_note: null,
      updated_at_ms: 999,
    };

    const { result } = renderHook(() => ({
      pitStop: usePitStop(),
      topMeta: useTopBarSessionMeta(),
      fuelTelemetry: useFuelTelemetry(),
    }));

    act(() => {
      useEngineerStore.setState({ pitStop: customPit });
    });
    expect(result.current.pitStop).toBe(customPit);

    // Shallow selectors stay referentially identical across unrelated telemetry changes
    act(() => {
      useEngineerStore.setState({
        telemetry: makeTelemetry({ packet_id: 1, speed_kmh: 210, rpms: 6800 }),
      });
    });
    const prevTopMeta = result.current.topMeta;
    const prevFuel = result.current.fuelTelemetry;

    act(() => {
      useEngineerStore.setState({
        telemetry: makeTelemetry({ packet_id: 2, speed_kmh: 265, rpms: 7700 }),
      });
    });

    expect(result.current.topMeta).toBe(prevTopMeta);
    expect(result.current.fuelTelemetry).toBe(prevFuel);
  });
});
