import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import App from "../App";
import { AnalysisWorkspace } from "../components/analysis/AnalysisWorkspace";
import { useEngineerStore } from "../state/useEngineerStore";
import type {
  AcSetupFileInfo,
  AppSettings,
  LapComparisonResult,
  ReferenceLapRecord,
  SessionRecord,
  StoredLapRecord,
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
    driver_name: "Piloto FDA",
    safety_margin_laps: 1,
    ptt_hotkey: "f8",
    stt_model: "base",
    tts_backend: "auto",
    tts_muted: false,
    piper_model_path: "",
    radio_brevity: "race_concise",
  };
}

const mockSession: SessionRecord = {
  id: 10,
  started_at_ms: 1700000000000,
  simulator_name: "Assetto Corsa",
  source_mode: "LIVE",
  car_model: "ks_ferrari_488_gt3",
  track_name: "monza",
  track_config: "",
  session_type: "RACE",
  lap_count: 2,
  best_lap_ms: 106820,
};

const mockLaps: StoredLapRecord[] = [
  {
    id: 101,
    session_id: 10,
    lap_number: 1,
    lap_time_ms: 106820,
    tyre_compound: "Soft",
    is_valid_for_pace: true,
    fuel_used_liters: 3.1,
    track_length_m: 5793,
    has_trace: true,
    recorded_at_ms: 1700000106820,
    driver_name: "Piloto FDA",
    car_model: "ks_ferrari_488_gt3",
    track_name: "monza",
    track_config: "",
  },
  {
    id: 102,
    session_id: 10,
    lap_number: 2,
    lap_time_ms: 107450,
    tyre_compound: "Soft",
    is_valid_for_pace: true,
    fuel_used_liters: 3.2,
    track_length_m: 5793,
    has_trace: true,
    recorded_at_ms: 1700000214270,
    driver_name: "Piloto FDA",
    car_model: "ks_ferrari_488_gt3",
    track_name: "monza",
    track_config: "",
  },
];

const mockReferences: ReferenceLapRecord[] = [
  {
    id: "ref-fda-1",
    driver_name: "Alex Coach",
    car_model: "ks_ferrari_488_gt3",
    track_name: "monza",
    track_config: "",
    lap_time_ms: 106200,
    tyre_compound: "Soft",
    road_temp_c: 29,
    surface_grip: 0.99,
    setup_name: "FDA Fixed Monza v2",
    setup_hash: "abc123def456",
    track_length_m: 5793,
    imported_at_ms: 1700000300000,
  },
];

const mockSetups: AcSetupFileInfo[] = [
  {
    name: "FDA Fixed Monza v2.ini",
    path: "C:\\Users\\pilot\\Documents\\Assetto Corsa\\setups\\ks_ferrari_488_gt3\\monza\\FDA Fixed Monza v2.ini",
    sha256_hash: "abc123def456",
  },
];

const mockComparison: LapComparisonResult = {
  target_label: "Vta 2 · Piloto FDA",
  ref_label: "Vta 1 · Piloto FDA",
  target_lap_ms: 107450,
  ref_lap_ms: 106820,
  total_delta_ms: 630,
  track_length_m: 5793,
  compatibility: {
    status: "EXACT_SETUP_MATCH",
    headline: "Mismo coche, circuito y setup verificado (SHA-256)",
    notices: [],
  },
  bins: [
    {
      distance_m: 400,
      delta_ms: 0,
      target_speed_kmh: 260,
      ref_speed_kmh: 262,
      target_gas: 1,
      ref_gas: 1,
      target_brake: 0,
      ref_brake: 0,
      target_steer: 0,
      ref_steer: 0,
      target_g_lat: 0.05,
      target_g_lon: 0.2,
      target_x: 0,
      target_z: 0,
      ref_x: 0,
      ref_z: 0,
      handling: "NEUTRAL",
    },
    {
      distance_m: 450,
      delta_ms: 60,
      target_speed_kmh: 220,
      ref_speed_kmh: 235,
      target_gas: 0,
      ref_gas: 0.4,
      target_brake: 0.9,
      ref_brake: 0.5,
      target_steer: 0.1,
      ref_steer: 0.05,
      target_g_lat: 0.2,
      target_g_lon: -1.3,
      target_x: 50,
      target_z: 2,
      ref_x: 50,
      ref_z: 1,
      handling: "NEUTRAL",
    },
    {
      distance_m: 500,
      delta_ms: 150,
      target_speed_kmh: 130,
      ref_speed_kmh: 142,
      target_gas: 0,
      ref_gas: 0.1,
      target_brake: 0.7,
      ref_brake: 0.6,
      target_steer: 0.45,
      ref_steer: 0.35,
      target_g_lat: 1.1,
      target_g_lon: -0.9,
      target_x: 95,
      target_z: 18,
      ref_x: 95,
      ref_z: 15,
      handling: "UNDERSTEER",
    },
    {
      distance_m: 550,
      delta_ms: 240,
      target_speed_kmh: 82,
      ref_speed_kmh: 89,
      target_gas: 0.2,
      ref_gas: 0.35,
      target_brake: 0.1,
      ref_brake: 0,
      target_steer: 0.62,
      ref_steer: 0.5,
      target_g_lat: 1.55,
      target_g_lon: -0.1,
      target_x: 130,
      target_z: 50,
      ref_x: 128,
      ref_z: 46,
      handling: "UNDERSTEER",
    },
    {
      distance_m: 600,
      delta_ms: 260,
      target_speed_kmh: 118,
      ref_speed_kmh: 124,
      target_gas: 0.9,
      ref_gas: 1,
      target_brake: 0,
      ref_brake: 0,
      target_steer: 0.25,
      ref_steer: 0.2,
      target_g_lat: 0.85,
      target_g_lon: 0.5,
      target_x: 155,
      target_z: 92,
      ref_x: 154,
      ref_z: 90,
      handling: "NEUTRAL",
    },
    {
      distance_m: 650,
      delta_ms: 270,
      target_speed_kmh: 155,
      ref_speed_kmh: 162,
      target_gas: 1,
      ref_gas: 1,
      target_brake: 0,
      ref_brake: 0,
      target_steer: 0.05,
      ref_steer: 0.04,
      target_g_lat: 0.15,
      target_g_lon: 0.6,
      target_x: 170,
      target_z: 140,
      ref_x: 169,
      ref_z: 138,
      handling: "NEUTRAL",
    },
  ],
  corners: [
    {
      corner_index: 1,
      label: "Curva 1",
      direction: "DER",
      start_m: 430,
      apex_m: 550,
      end_m: 620,
      time_loss_ms: 240,
      brake_before_apex_target_m: 114,
      brake_before_apex_ref_m: 100,
      brake_diff_m: 14,
      min_speed_target_kmh: 82,
      min_speed_ref_kmh: 89,
      min_speed_diff_kmh: -7,
      throttle_diff_m: 9,
      handling_issue: "UNDERSTEER",
      handling_severity_pct: 48,
      diagnosis: "Frenaste 14 m antes y perdiste 7 km/h en ápice con subviraje.",
    },
    {
      corner_index: 2,
      label: "Curva 2",
      direction: "IZQ",
      start_m: 980,
      apex_m: 1120,
      end_m: 1210,
      time_loss_ms: -60,
      brake_before_apex_target_m: 85,
      brake_before_apex_ref_m: 88,
      brake_diff_m: -3,
      min_speed_target_kmh: 118,
      min_speed_ref_kmh: 115,
      min_speed_diff_kmh: 3,
      throttle_diff_m: -4,
      handling_issue: "NEUTRAL",
      handling_severity_pct: 0,
      diagnosis: "Paso limpio y mejor tracción a la salida.",
    },
  ],
  segments: [
    {
      segment_index: 1,
      label: "Segmento 1",
      corner_index: 1,
      corner_label: "Curva 1",
      direction: "DER",
      start_m: 400,
      end_m: 550,
      anchor_m: 500,
      target_time_ms: 4840,
      ref_time_ms: 4600,
      delta_ms: 240,
      target_entry_speed_kmh: 260,
      ref_entry_speed_kmh: 262,
      target_min_speed_kmh: 82,
      ref_min_speed_kmh: 89,
      target_exit_speed_kmh: 118,
      ref_exit_speed_kmh: 124,
      best_lap_number: 1,
    },
    {
      segment_index: 2,
      label: "Segmento 2",
      corner_index: 2,
      corner_label: "Curva 2",
      direction: "IZQ",
      start_m: 550,
      end_m: 650,
      anchor_m: 600,
      target_time_ms: 3140,
      ref_time_ms: 3200,
      delta_ms: -60,
      target_entry_speed_kmh: 118,
      ref_entry_speed_kmh: 124,
      target_min_speed_kmh: 82,
      ref_min_speed_kmh: 89,
      target_exit_speed_kmh: 155,
      ref_exit_speed_kmh: 162,
      best_lap_number: 2,
    },
  ],
  theoretical_best: {
    available: true,
    theoretical_lap_ms: 106510,
    personal_best_lap_ms: 106820,
    potential_gain_vs_target_ms: 940,
    potential_gain_vs_pb_ms: 310,
    source_lap_count: 2,
    scope_label: "2 vueltas limpias · Sesión actual",
  },
  understeer_pct: 33.3,
  oversteer_pct: 0,
  neutral_pct: 66.7,
};

describe("Análisis y Trazadas UI", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    listenMock.mockReset();
    listenMock.mockResolvedValue(() => {});
    useEngineerStore.setState({
      backendOnline: true,
      isSettingsOpen: false,
      lastError: null,
      settings: makeSettings(),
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
  });

  it("switches to Análisis y Trazadas tab and shows empty state when no sessions exist", async () => {
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_config") return makeSettings();
      if (cmd === "list_sessions") return [];
      if (cmd === "list_reference_laps") return [];
      return null;
    });

    render(<App />);
    const analysisTab = screen.getByRole("tab", { name: /Análisis y Trazadas/i });
    fireEvent.click(analysisTab);

    await waitFor(() => {
      expect(
        screen.getByText("Sin trazadas grabadas para analizar todavía"),
      ).toBeInTheDocument();
    });
  });

  it("renders comparison panels, preserves target lap on local ref switch, zooms corner, and activates .fdalap ref", async () => {
    invokeMock.mockImplementation(async (cmd: string) => {
      switch (cmd) {
        case "list_sessions":
          return [mockSession];
        case "list_reference_laps":
          return mockReferences;
        case "list_session_laps":
          return mockLaps;
        case "list_ac_setups":
          return mockSetups;
        case "compare_laps":
          return mockComparison;
        case "set_active_reference_lap":
          return null;
        default:
          return null;
      }
    });

    render(<AnalysisWorkspace />);

    await waitFor(() => {
      expect(
        screen.getByText("Mismo coche, circuito y setup verificado (SHA-256)"),
      ).toBeInTheDocument();
    });

    expect(screen.getByLabelText("Visor 3D de trazadas")).toBeInTheDocument();
    expect(screen.getByLabelText("Mapa de trazadas 2D")).toBeInTheDocument();
    expect(screen.getByLabelText("Gráficas de telemetría sincronizadas")).toBeInTheDocument();
    expect(screen.getByLabelText("Comparador de pedales y volante")).toBeInTheDocument();
    expect(screen.getByLabelText("Dónde estoy perdiendo tiempo")).toBeInTheDocument();
    expect(screen.getByTestId("theoretical-best-strip")).toHaveTextContent("1:46.510");
    expect(screen.getByText("Subviraje 48%")).toBeInTheDocument();
    expect(screen.getByText("114 m")).toBeInTheDocument();

    // TrackTitan-style 2D segment isolation: stepping `< Segmento X >` highlights green frame & isolates segment
    fireEvent.click(screen.getByLabelText("Segmento siguiente"));
    expect(screen.getByTestId("segment-stepper-label")).toHaveTextContent(
      "Segmento 1: +0.240",
    );
    expect(screen.getByTestId("active-segment-frame")).toBeInTheDocument();
    fireEvent.click(screen.getByLabelText("Segmento siguiente"));
    expect(screen.getByTestId("segment-stepper-label")).toHaveTextContent(
      "Segmento 2: -0.060",
    );
    fireEvent.click(screen.getByRole("button", { name: /Ver toda la vuelta/i }));
    expect(screen.getByTestId("segment-stepper-label")).toHaveTextContent(
      "Toda la vuelta (2 segmentos)",
    );

    // 3D viewer controls: Dual/Ghost viewport toggle, Camera selector, Carteles toggle, stage switcher
    const splitSelect = screen.getByLabelText("Modo de pantalla 3D") as HTMLSelectElement;
    expect(splitSelect.value).toBe("dual");
    fireEvent.change(splitSelect, { target: { value: "ghost" } });
    expect(splitSelect.value).toBe("ghost");

    const signsBtn = screen.getByRole("button", { name: /Carteles/i });
    expect(signsBtn).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(signsBtn);
    expect(signsBtn).toHaveAttribute("aria-pressed", "false");

    // Stage switcher: Solo 3D hides 2D map, 3D + Mapa restores both
    fireEvent.click(screen.getByRole("button", { name: /Solo 3D/i }));
    expect(screen.queryByLabelText("Mapa de trazadas 2D")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /3D \+ Mapa/i }));
    expect(screen.getByLabelText("Mapa de trazadas 2D")).toBeInTheDocument();

    // Selecting a different target lap (lap 101), then changing local ref (lap:102)
    // must NOT trigger list_session_laps again or overwrite target lap back to 102.
    const lapSelect = screen.getByLabelText("Vuelta a analizar") as HTMLSelectElement;
    fireEvent.change(lapSelect, { target: { value: "101" } });
    expect(lapSelect.value).toBe("101");

    const listSessionLapsCallsBefore = invokeMock.mock.calls.filter(
      ([cmd]) => cmd === "list_session_laps",
    ).length;

    const refSelect = screen.getByLabelText("Comparar contra") as HTMLSelectElement;
    fireEvent.change(refSelect, { target: { value: "lap:102" } });

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "compare_laps",
        expect.objectContaining({
          targetLapId: 101,
          refKind: "lap",
          refLapId: 102,
        }),
      );
    });

    const listSessionLapsCallsAfter = invokeMock.mock.calls.filter(
      ([cmd]) => cmd === "list_session_laps",
    ).length;
    expect(listSessionLapsCallsAfter).toBe(listSessionLapsCallsBefore);
    expect(lapSelect.value).toBe("101");

    // Clicking a corner enables zoom mode and swaps the button label to "Circuito"
    fireEvent.click(screen.getByRole("button", { name: /Curva 1/i }));
    await waitFor(() => {
      expect(screen.getByRole("button", { name: /Circuito/i })).toBeInTheDocument();
    });

    // Switching to Mejor Teórico calls compare_laps with refKind: "theoretical"
    fireEvent.change(refSelect, { target: { value: "theoretical" } });
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "compare_laps",
        expect.objectContaining({
          targetLapId: 101,
          refKind: "theoretical",
        }),
      );
    });

    // Switching to external .fdalap reference calls compare_laps(external) + set_active_reference_lap
    fireEvent.change(refSelect, { target: { value: "ext:ref-fda-1" } });
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "compare_laps",
        expect.objectContaining({
          targetLapId: 101,
          refKind: "external",
          refExternalId: "ref-fda-1",
        }),
      );
      expect(invokeMock).toHaveBeenCalledWith("set_active_reference_lap", {
        referenceId: "ref-fda-1",
      });
    });
  });
});
