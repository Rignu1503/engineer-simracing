import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import App from "../App";
import { FuelStrategyPanel } from "../components/FuelStrategyPanel";
import { useEngineerStore } from "../state/useEngineerStore";
import type {
  AppSettings,
  CarTrackGroupSummary,
  PitStopPlan,
  StrategyWorkspacePayload,
} from "../types/engineer";

const { invokeMock, listenMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  listenMock: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: listenMock,
}));

function makeSettings(): AppSettings {
  return {
    simulator_source: "assetto_corsa",
    ac_install_dir: "E:\\SteamLibrary\\steamapps\\common\\assettocorsa",
    driver_name: "RIGNU",
    safety_margin_laps: 1.0,
    ptt_hotkey: "f8",
    stt_model: "base",
    tts_backend: "auto",
    tts_muted: false,
    piper_model_path: "",
    radio_brevity: "race_concise",
  };
}

const mockGroups: CarTrackGroupSummary[] = [
  {
    car_model: "rss_gtm_macca_72_evo_v8",
    track_name: "lilski_watkins_glen",
    track_config: "short_classic",
    total_sessions: 3,
    practice_qualy_sessions: 2,
    race_sessions: 1,
    valid_lap_count: 14,
    best_lap_id: 1,
    best_lap_ms: 104200,
    best_lap_setup_name: "FDA_Base.ini",
    best_practice_lap_ms: 104200,
    best_race_lap_ms: 104850,
    theoretical_best_ms: 103780,
    driving_potential_ms: 420,
    distinct_setup_count: 1,
    last_driven_at_ms: 1700000000000,
  },
];

const mockWorkspace: StrategyWorkspacePayload = {
  car_model: "rss_gtm_macca_72_evo_v8",
  track_name: "lilski_watkins_glen",
  track_config: "short_classic",
  is_live_session_matching: false,
  estimated_total_race_laps: 24,
  max_fuel_liters: 100,
  rules: {
    preset_id: "builtin_fda_feature",
    preset_name: "FDA Feature (1 parada obligatoria)",
    mode: "LAPS",
    total_laps: 24,
    duration_minutes: 45,
    has_extra_lap: false,
    leader_pace_offset_s: 0,
    mandatory_pit_stop: true,
    pit_window_start: 8,
    pit_window_end: 18,
    min_distinct_compounds: 2,
    pit_transit_loss_override_s: null,
    refuel_rate_l_per_s: 2.5,
    tyre_change_time_s: 11,
    simultaneous_fuel_and_tyres: true,
    fuel_weight_penalty_s_per_kg_lap: 0.032,
    min_safe_tyre_life_pct: 20,
    safety_margin_laps: 1.0,
    max_fuel_override_liters: null,
    manual_compound_overrides: [],
  },
  presets: [
    {
      id: "builtin_fda_feature",
      name: "FDA Feature (1 parada obligatoria)",
      is_builtin: true,
      car_model: "rss_gtm_macca_72_evo_v8",
      track_name: "lilski_watkins_glen",
      track_config: "short_classic",
      rules: {
        preset_id: "builtin_fda_feature",
        preset_name: "FDA Feature (1 parada obligatoria)",
        mode: "LAPS",
        total_laps: 24,
        duration_minutes: 45,
        has_extra_lap: false,
        leader_pace_offset_s: 0,
        mandatory_pit_stop: true,
        pit_window_start: 8,
        pit_window_end: 18,
        min_distinct_compounds: 2,
        pit_transit_loss_override_s: null,
        refuel_rate_l_per_s: 2.5,
        tyre_change_time_s: 11,
        simultaneous_fuel_and_tyres: true,
        fuel_weight_penalty_s_per_kg_lap: 0.032,
        min_safe_tyre_life_pct: 20,
        safety_margin_laps: 1.0,
        max_fuel_override_liters: null,
        manual_compound_overrides: [],
      },
      updated_at_ms: 0,
    },
  ],
  pit_profile: {
    track_name: "lilski_watkins_glen",
    track_config: "short_classic",
    measured_transit_loss_s: 19.4,
    sample_count: 2,
    manual_transit_loss_s: null,
    effective_transit_loss_s: 19.4,
    quality: "DERIVED",
  },
  compound_profiles: [
    {
      compound: "Soft",
      quality: "DERIVED",
      sample_laps: 6,
      live_sample_laps: 0,
      base_lap_time_ms: 103900,
      pace_deg_ms_per_lap: 190,
      wear_pct_per_lap: 3.8,
      limiting_wheel: "FL",
      fuel_burn_l_per_lap: 2.7,
      estimated_max_stint_laps: 21,
      cliff_lap: 22,
      notes: "Aprendido de 6 vueltas limpias en SQLite.",
    },
    {
      compound: "Medium",
      quality: "DERIVED",
      sample_laps: 8,
      live_sample_laps: 0,
      base_lap_time_ms: 104650,
      pace_deg_ms_per_lap: 80,
      wear_pct_per_lap: 2.2,
      limiting_wheel: "FL",
      fuel_burn_l_per_lap: 2.7,
      estimated_max_stint_laps: 36,
      cliff_lap: 38,
      notes: "Aprendido de 8 vueltas limpias en SQLite.",
    },
    {
      compound: "Hard",
      quality: "UNAVAILABLE",
      sample_laps: 0,
      live_sample_laps: 0,
      base_lap_time_ms: null,
      pace_deg_ms_per_lap: null,
      wear_pct_per_lap: null,
      limiting_wheel: null,
      fuel_burn_l_per_lap: 2.7,
      estimated_max_stint_laps: null,
      cliff_lap: null,
      notes: "Sin datos de práctica registrados para este compuesto.",
    },
  ],
  plans: [
    {
      id: "stops1_soft_medium",
      label: "1 parada · Soft → Medium",
      stops: 1,
      compounds_sequence: ["Soft", "Medium"],
      is_feasible: true,
      is_recommended: true,
      is_pinned: false,
      estimated_total_time_ms: 2548400,
      delta_vs_best_ms: 0,
      starting_fuel_liters: 28.0,
      total_fuel_needed_liters: 67.5,
      pit_laps: [10],
      fuel_to_add_per_stop_liters: [39.5],
      pit_time_loss_total_s: 35.2,
      stints: [
        {
          stint_index: 1,
          compound: "Soft",
          start_lap: 1,
          end_lap: 10,
          laps: 10,
          fuel_start_liters: 28.0,
          fuel_end_liters: 1.0,
          projected_end_wear_pct: 62.0,
          projected_stint_time_ms: 1052000,
        },
        {
          stint_index: 2,
          compound: "Medium",
          start_lap: 11,
          end_lap: 24,
          laps: 14,
          fuel_start_liters: 40.5,
          fuel_end_liters: 2.7,
          projected_end_wear_pct: 69.2,
          projected_stint_time_ms: 1496400,
        },
      ],
      lap_projections: [
        { lap: 1, compound: "Soft", projected_lap_ms: 104500, projected_wear_pct: 96.2, is_pit_lap: false },
        { lap: 10, compound: "Soft", projected_lap_ms: 105800, projected_wear_pct: 62.0, is_pit_lap: true },
        { lap: 11, compound: "Medium", projected_lap_ms: 105400, projected_wear_pct: 97.8, is_pit_lap: false },
        { lap: 24, compound: "Medium", projected_lap_ms: 105900, projected_wear_pct: 69.2, is_pit_lap: false },
      ],
      warnings: [],
      rationale: "Salida 28.0 L · Box en V10 (+39.5 L) · Pit total 35.2 s.",
    },
    {
      id: "stops1_medium_soft",
      label: "1 parada · Medium → Soft",
      stops: 1,
      compounds_sequence: ["Medium", "Soft"],
      is_feasible: true,
      is_recommended: false,
      is_pinned: false,
      estimated_total_time_ms: 2551800,
      delta_vs_best_ms: 3400,
      starting_fuel_liters: 38.7,
      total_fuel_needed_liters: 67.5,
      pit_laps: [14],
      fuel_to_add_per_stop_liters: [28.8],
      pit_time_loss_total_s: 30.9,
      stints: [],
      lap_projections: [
        { lap: 1, compound: "Medium", projected_lap_ms: 105400, projected_wear_pct: 97.8, is_pit_lap: false },
        { lap: 24, compound: "Soft", projected_lap_ms: 105700, projected_wear_pct: 65.0, is_pit_lap: false },
      ],
      warnings: [],
      rationale: "Salida 38.7 L · Box en V14 (+28.8 L).",
    },
  ],
  pinned_plan_id: null,
  tactical_advice: null,
  status_note: "Simulación Pre-Carrera basada en vueltas reales guardadas en SQLite.",
};

const mockPreparedPit: PitStopPlan = {
  plan_id: "pit-opt-1",
  status: "AWAITING_CONFIRMATION",
  execution_mode: "ASSISTED_SAFE",
  compound: "Medium",
  compound_index: 1,
  is_compound_verified: true,
  fuel_to_add_liters: 39.5,
  projected_fuel_after_stop_liters: 40.5,
  change_tyres: true,
  refuel: true,
  repair_bodywork: false,
  target_lap: 10,
  checklist: [],
  warnings: [],
  confirmation_prompt: "¿Confirmas parada en V10 con Medium y 39.5 L?",
  execution_note: null,
  updated_at_ms: 1700000005000,
};

describe("Pestaña Estrategia & Fuel Save Táctico", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    listenMock.mockReset();
    listenMock.mockResolvedValue(() => {});

    useEngineerStore.setState({
      backendOnline: true,
      lastError: null,
      settings: makeSettings(),
      snapshot: null,
      telemetry: null,
    });

    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_config") return makeSettings();
      if (cmd === "list_car_track_groups") return mockGroups;
      if (cmd === "get_strategy_workspace") return mockWorkspace;
      if (cmd === "simulate_race_strategy") return mockWorkspace;
      if (cmd === "pin_active_strategy") {
        return {
          status: "OK",
          status_reason: "OK",
          safety_margin_laps: 1,
          laps_remaining_est: 24,
          laps_of_fuel_raw: 10,
          laps_of_fuel_safe: 9,
          fuel_needed_to_finish_liters: 67.5,
          fuel_delta_liters: -39.5,
          recommended_fuel_to_add_liters: 39.5,
          recommended_pit_lap: 10,
          pit_window_start: 8,
          pit_window_end: 18,
          strategy_options: [],
          fuel_metrics: {
            current_fuel_liters: 28,
            max_fuel_liters: 100,
            avg_per_lap_liters: 2.7,
            recent_per_lap_liters: 2.7,
            conservative_per_lap_liters: 2.7,
            sample_laps_count: 6,
            quality: "DERIVED",
          },
        };
      }
      if (cmd === "apply_strategy_to_pit_stop") return mockPreparedPit;
      return null;
    });
  });

  it("navega a la pestaña Estrategia, muestra compuestos SQLite + Sin datos de práctica, ranking y precarga parada en Box", async () => {
    render(<App />);

    const strategyTab = screen.getByRole("tab", { name: /Estrategia/i });
    fireEvent.click(strategyTab);

    await waitFor(() => {
      expect(screen.getByTestId("strategy-workspace")).toBeTruthy();
    });

    // Shows measured pit profile & compound cards including honest "Sin datos de práctica" for Hard
    expect(screen.getByText(/Medido \(2 muestras\)/i)).toBeTruthy();
    expect(screen.getByText("Sin datos de práctica")).toBeTruthy();

    // Ranked multivariable plans & SVG degradation chart
    expect(screen.getAllByText("1 parada · Soft → Medium").length).toBeGreaterThanOrEqual(1);
    expect(screen.getByText("+3.4 s")).toBeTruthy();
    expect(screen.getByTestId("stint-degradation-chart")).toBeTruthy();

    // Clicking "Cargar en Box" syncs optimal stop to PitStopManager
    fireEvent.click(screen.getByTestId("apply-pit-btn-0"));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("apply_strategy_to_pit_stop", {
        planId: "stops1_soft_medium",
      });
      expect(screen.getByTestId("strategy-pit-synced-banner")).toBeTruthy();
    });
  });

  it("muestra banner táctico de Fuel Save (Lift & Coast) y vida de rueda limitante en En Pista", () => {
    useEngineerStore.setState({
      snapshot: {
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
          pitstop_limitation_note: "",
        },
        telemetry: null,
        pace: {
          last_lap_ms: 104500,
          best_lap_ms: 104200,
          rolling_avg_ms: 104400,
          delta_vs_rolling_ms: 100,
          delta_vs_best_ms: 300,
          sample_laps_count: 6,
          trend: "STABLE",
        },
        pit_stop: mockPreparedPit,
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
        radio_log: [],
        available_compounds: ["Soft", "Medium"],
        compounds_source: "DERIVED",
        strategy: {
          status: "OK",
          status_reason: "Estrategia multivariable optimizada por tiempo total.",
          safety_margin_laps: 1.0,
          laps_remaining_est: 10,
          laps_of_fuel_raw: 10.0,
          laps_of_fuel_safe: 9.0,
          fuel_needed_to_finish_liters: 26.2,
          fuel_delta_liters: -1.0,
          recommended_fuel_to_add_liters: 1.0,
          recommended_pit_lap: 19,
          pit_window_start: null,
          pit_window_end: null,
          strategy_options: [
            {
              stops: 1,
              label: "1 parada · Medium → Soft",
              is_feasible: true,
              pit_laps: [19],
              fuel_to_add_per_stop_liters: [4.5],
              total_fuel_needed_liters: 26.2,
              rationale: "Parada en V19",
              plan_id: "stops1_medium_soft",
              compounds_sequence: ["Medium", "Soft"],
              delta_vs_best_ms: 0,
            },
          ],
          fuel_metrics: {
            current_fuel_liters: 25.2,
            max_fuel_liters: 100,
            avg_per_lap_liters: 2.5,
            recent_per_lap_liters: 2.5,
            conservative_per_lap_liters: 2.5,
            sample_laps_count: 8,
            quality: "DERIVED",
          },
          tactical_advice: {
            active_plan_id: "stops1_medium_soft",
            active_plan_label: "1 parada · Medium → Soft",
            limiting_wheel: "FL",
            limiting_wheel_life_pct: 74.0,
            estimated_tyre_laps_left: 14.0,
            wear_drift_pct: 4.0,
            wear_drift_warning: null,
            undercut_gain_s: 0.6,
            pit_recommendation_reason: null,
            fuel_save: {
              is_viable: true,
              stops_saved: 1,
              deficit_liters: 0.95,
              current_burn_per_lap_liters: 2.5,
              target_burn_per_lap_liters: 2.41,
              save_per_lap_liters: 0.09,
              laps_to_save: 10,
              estimated_time_saved_s: 21.5,
              summary:
                "Ahorro viable: faltan 0.95 L. Baja consumo a 2.41 L/vta (-0.09 L/vta por 10 vtas) y evitas parada (+22 s netos).",
            },
            next_stop_compound: "Soft",
            next_stop_fuel_liters: 4.5,
            next_stop_lap: 19,
          },
        },
      },
    });

    render(<FuelStrategyPanel />);

    expect(screen.getByTestId("fuel-save-banner")).toBeTruthy();
    expect(screen.getByText(/FL ~14v/i)).toBeTruthy();
    expect(screen.getByText("Óptima")).toBeTruthy();
  });
});
