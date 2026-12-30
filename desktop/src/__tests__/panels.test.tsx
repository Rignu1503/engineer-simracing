import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import App from "../App";
import { FuelStrategyPanel } from "../components/FuelStrategyPanel";
import { PitStopPanel } from "../components/PitStopPanel";
import { RadioPanel } from "../components/RadioPanel";
import { SettingsDrawer } from "../components/SettingsDrawer";
import { TelemetryStrip } from "../components/TelemetryStrip";
import { TyresConditionsPanel } from "../components/TyresConditionsPanel";
import { useEngineerStore } from "../state/useEngineerStore";
import type {
  AppSettings,
  EngineerStateSnapshot,
  PitStopPlan,
  TelemetryFrame,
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

function makeTelemetry(overrides: Partial<TelemetryFrame> = {}): TelemetryFrame {
  return {
    timestamp_ms: 1700000000100,
    packet_id: 100,
    source_mode: "LIVE",
    simulator_name: "Assetto Corsa",
    sim_status: "AC_LIVE",
    session_type: "RACE",
    car_model: "ks_ferrari_488_gt3",
    track_name: "ks_monza",
    track_config: "",
    driver_name: "Piloto FDA",
    speed_kmh: 238,
    rpms: 7100,
    max_rpm: 8000,
    gear: 5,
    gas: 1,
    brake: 0,
    fuel_liters: 42.0,
    max_fuel_liters: 100,
    completed_laps: 5,
    total_laps: 20,
    is_timed_race: false,
    has_extra_lap: false,
    session_time_left_s: 0,
    position: 2,
    current_lap_ms: 54123,
    last_lap_ms: 108450,
    best_lap_ms: 107900,
    normalized_spline_pos: 0.45,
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
      core_temp_c: { fl: 86, fr: 88, rl: 81, rr: 83 },
      temp_inner_c: { fl: 88, fr: 90, rl: 83, rr: 85 },
      temp_middle_c: { fl: 86, fr: 88, rl: 81, rr: 83 },
      temp_outer_c: { fl: 84, fr: 86, rl: 79, rr: 81 },
      pressure_psi: { fl: 27.4, fr: 27.6, rl: 26.8, rr: 26.9 },
      wear_pct: { fl: 92, fr: 91, rl: 94, rr: 93 },
      temp_quality: "LIVE",
      wear_quality: "LIVE",
    },
    environment: {
      air_temp_c: 24.5,
      road_temp_c: 33.0,
      surface_grip: 0.985,
      wind_speed_kmh: 12,
      wind_direction_deg: 90,
    },
    ...overrides,
  };
}

function makeSnapshot(overrides: Partial<EngineerStateSnapshot> = {}): EngineerStateSnapshot {
  return {
    connection_state: "DISCONNECTED",
    source_mode: "LIVE",
    simulator_source: "assetto_corsa",
    capabilities: {
      simulator_name: "Assetto Corsa (AC1)",
      supports_live_telemetry: true,
      supports_tyre_temps: true,
      supports_tyre_wear: true,
      supports_compound_list: false,
      supports_pitstop_write: false,
      pitstop_limitation_note: "Modo Asistido Seguro.",
    },
    telemetry: null,
    pace: {
      last_lap_ms: null,
      best_lap_ms: null,
      rolling_avg_ms: null,
      delta_vs_rolling_ms: null,
      delta_vs_best_ms: null,
      sample_laps_count: 0,
      trend: "INSUFFICIENT_DATA",
    },
    strategy: {
      status: "INSUFFICIENT_DATA",
      status_reason: "Aún no hay vueltas limpias para calcular consumo real.",
      safety_margin_laps: 1.0,
      laps_remaining_est: null,
      laps_of_fuel_raw: null,
      laps_of_fuel_safe: null,
      fuel_needed_to_finish_liters: null,
      fuel_delta_liters: null,
      recommended_fuel_to_add_liters: null,
      recommended_pit_lap: null,
      pit_window_start: null,
      pit_window_end: null,
      strategy_options: [],
      fuel_metrics: {
        current_fuel_liters: null,
        max_fuel_liters: null,
        avg_per_lap_liters: null,
        recent_per_lap_liters: null,
        conservative_per_lap_liters: null,
        sample_laps_count: 0,
        quality: "UNAVAILABLE",
      },
    },
    pit_stop: {
      plan_id: null,
      status: "IDLE",
      execution_mode: "ASSISTED_SAFE",
      compound: null,
      is_compound_verified: false,
      fuel_to_add_liters: 0,
      projected_fuel_after_stop_liters: null,
      change_tyres: true,
      refuel: true,
      repair_bodywork: false,
      target_lap: null,
      checklist: [],
      warnings: [],
      confirmation_prompt: null,
      execution_note: null,
      updated_at_ms: 0,
    },
    voice: {
      stt_available: false,
      stt_backend: "unavailable",
      stt_model: "base",
      tts_available: false,
      tts_backend: "unavailable",
      is_listening: false,
      is_speaking: false,
      is_muted: false,
      ptt_hotkey: "f8",
      last_error: null,
    },
    radio_log: [],
    available_compounds: [],
    compounds_source: "UNAVAILABLE",
    ...overrides,
  };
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

describe("FDA Race Engineer integration & acceptance panels", () => {
  beforeEach(() => {
    resetStore();
    invokeMock.mockReset();
    listenMock.mockReset();
    listenMock.mockResolvedValue(() => {});
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_config") {
        return Promise.resolve(makeSettings());
      }
      if (cmd === "get_state") {
        return Promise.reject(new Error("offline"));
      }
      return Promise.resolve(null);
    });
  });

  it("mounts full App cleanly on cold boot with offline banner and settles async IPC without warnings", async () => {
    render(<App />);

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("get_config", undefined);
      expect(invokeMock).toHaveBeenCalledWith("get_state", undefined);
      expect(useEngineerStore.getState().settings).not.toBeNull();
    });

    expect(screen.getByTestId("top-control-bar")).toBeInTheDocument();
    expect(screen.getByTestId("telemetry-strip")).toBeInTheDocument();
    expect(screen.getByTestId("fuel-strategy-panel")).toBeInTheDocument();
    expect(screen.getByTestId("tyres-conditions-panel")).toBeInTheDocument();
    expect(screen.getByTestId("pit-stop-panel")).toBeInTheDocument();
    expect(screen.getByTestId("radio-panel")).toBeInTheDocument();
    expect(screen.getByTestId("offline-banner")).toBeInTheDocument();
    expect(screen.getByText("Race Engineer")).toBeInTheDocument();
    expect(screen.getByText(/Combustible y estrategia/i)).toBeInTheDocument();
    expect(screen.getByText(/Próxima parada/i)).toBeInTheDocument();
  });

  it("renders dismissible error banner and clears lastError on Cerrar error click", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_config") return Promise.resolve(makeSettings());
      if (cmd === "get_state") return Promise.resolve(makeSnapshot({ connection_state: "CONNECTED" }));
      return Promise.resolve(null);
    });
    useEngineerStore.setState({
      backendOnline: true,
      lastError: "Error de conexión con Assetto Corsa",
    });

    render(<App />);
    await waitFor(() => {
      expect(useEngineerStore.getState().settings).not.toBeNull();
      expect(useEngineerStore.getState().snapshot).not.toBeNull();
    });

    expect(screen.queryByTestId("offline-banner")).not.toBeInTheDocument();
    const banner = screen.getByTestId("error-banner");
    expect(banner).toHaveTextContent("Error de conexión con Assetto Corsa");

    fireEvent.click(screen.getByRole("button", { name: "Cerrar error" }));
    expect(screen.queryByTestId("error-banner")).not.toBeInTheDocument();
    expect(useEngineerStore.getState().lastError).toBeNull();
  });

  describe("PitStopPanel workflows", () => {
    it("auto-syncs compound when availableCompounds excludes Medium and disables Auto without recommendation", async () => {
      invokeMock.mockResolvedValue({});
      useEngineerStore.setState({
        availableCompounds: ["Soft", "Hard"],
        compoundsSource: "LIVE",
        snapshot: makeSnapshot(),
      });

      render(<PitStopPanel />);

      const softPill = screen.getByRole("button", { name: "Soft" });
      await waitFor(() => {
        expect(softPill).toHaveAttribute("aria-pressed", "true");
      });

      const autoBtn = screen.getByRole("button", { name: "Auto" });
      expect(autoBtn).toBeDisabled();

      fireEvent.click(screen.getByRole("button", { name: /Preparar parada/i }));
      await waitFor(() => {
        expect(invokeMock).toHaveBeenCalledWith("prepare_pit_stop", {
          payload: expect.objectContaining({
            compound: "Soft",
            change_tyres: true,
            refuel: true,
            repair_bodywork: false,
            origin: "UI",
          }),
        });
        expect(screen.getByRole("button", { name: /Preparar parada/i })).toBeEnabled();
      });
    });

    it("enables Auto with strategy recommendation, locks form and shows confirmation_prompt in AWAITING_CONFIRMATION", async () => {
      const baseSnap = makeSnapshot();
      baseSnap.strategy.status = "OK";
      baseSnap.strategy.recommended_fuel_to_add_liters = 24.5;
      baseSnap.strategy.recommended_pit_lap = 12;

      useEngineerStore.setState({ snapshot: baseSnap });
      const { rerender } = render(<PitStopPanel />);

      const autoBtn = screen.getByRole("button", { name: "Auto" });
      expect(autoBtn).toBeEnabled();
      fireEvent.click(autoBtn);

      expect((screen.getByLabelText("Litros a añadir") as HTMLInputElement).value).toBe("24.5");
      expect((screen.getByLabelText("Vuelta objetivo") as HTMLInputElement).value).toBe("12");

      // Transition to AWAITING_CONFIRMATION
      const awaitingPlan: PitStopPlan = {
        plan_id: "plan-awaiting",
        status: "AWAITING_CONFIRMATION",
        execution_mode: "ASSISTED_SAFE",
        compound: "Medium",
        is_compound_verified: true,
        fuel_to_add_liters: 24.5,
        projected_fuel_after_stop_liters: 66.5,
        change_tyres: true,
        refuel: true,
        repair_bodywork: false,
        target_lap: 12,
        checklist: ["Entrar en vuelta 12", "Cargar 24.5 L"],
        warnings: ["Posible tráfico en salida"],
        confirmation_prompt: "¿Confirmas entrada en vuelta 12 con Medium y +24.5 L?",
        execution_note: null,
        updated_at_ms: 100,
      };
      act(() => {
        useEngineerStore.setState({ pitStop: awaitingPlan });
      });
      rerender(<PitStopPanel />);

      expect(
        screen.getByText("¿Confirmas entrada en vuelta 12 con Medium y +24.5 L?"),
      ).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Soft" })).toBeDisabled();
      expect(screen.getByRole("button", { name: "Medium" })).toBeDisabled();
      expect(screen.getByRole("button", { name: "Hard" })).toBeDisabled();
      expect(screen.getByLabelText("Litros a añadir")).toBeDisabled();
      expect(screen.getByLabelText("Vuelta objetivo")).toBeDisabled();
      expect(screen.getByRole("switch", { name: "Gomas" })).toBeDisabled();
      expect(screen.getByRole("switch", { name: "Gasolina" })).toBeDisabled();
      expect(screen.getByRole("switch", { name: "Daños" })).toBeDisabled();

      invokeMock.mockResolvedValueOnce({ pit_stop: awaitingPlan });
      fireEvent.click(screen.getByRole("button", { name: /Confirmar parada/i }));
      await waitFor(() => {
        expect(invokeMock).toHaveBeenCalledWith("confirm_pit_stop", undefined);
        expect(screen.getByRole("button", { name: /Confirmar parada/i })).toBeEnabled();
      });

      expect(screen.getByRole("button", { name: /Cancelar/i })).toBeInTheDocument();
    });

    it("shows Cancelar in CONFIRMED status and invokes cancel_pit_stop", async () => {
      const confirmedPlan: PitStopPlan = {
        plan_id: "plan-confirmed",
        status: "CONFIRMED",
        execution_mode: "ASSISTED_SAFE",
        compound: "Hard",
        is_compound_verified: true,
        fuel_to_add_liters: 30,
        projected_fuel_after_stop_liters: 72,
        change_tyres: true,
        refuel: true,
        repair_bodywork: false,
        target_lap: 15,
        checklist: ["Confirmada vuelta 15"],
        warnings: [],
        confirmation_prompt: null,
        execution_note: null,
        updated_at_ms: 200,
      };
      useEngineerStore.setState({ pitStop: confirmedPlan });
      invokeMock.mockResolvedValueOnce({ ...confirmedPlan, status: "CANCELLED" });

      render(<PitStopPanel />);
      expect(screen.getByRole("button", { name: /Preparar parada/i })).toBeInTheDocument();
      const cancelBtn = screen.getByRole("button", { name: /Cancelar/i });
      fireEvent.click(cancelBtn);

      await waitFor(() => {
        expect(invokeMock).toHaveBeenCalledWith("cancel_pit_stop", undefined);
        expect(cancelBtn).toBeEnabled();
      });
    });
  });

  describe("FuelStrategyPanel", () => {
    it("shows honest insufficient data notice when no valid laps exist", () => {
      useEngineerStore.setState({
        telemetry: null,
        snapshot: makeSnapshot(),
      });

      render(<FuelStrategyPanel />);
      expect(
        screen.getByText(/Aún no hay vueltas limpias para calcular consumo real\./i),
      ).toBeInTheDocument();
    });

    it("renders strict zero values (0.00 L and Cubierto) and viable/infeasible strategy table rows", () => {
      const snap = makeSnapshot({
        telemetry: makeTelemetry({ fuel_liters: 50, max_fuel_liters: 100 }),
        strategy: {
          status: "OK",
          status_reason: "Cálculo válido",
          safety_margin_laps: 1,
          laps_remaining_est: 10,
          laps_of_fuel_raw: 14,
          laps_of_fuel_safe: 13,
          fuel_needed_to_finish_liters: 30,
          fuel_delta_liters: 20,
          recommended_fuel_to_add_liters: 0,
          recommended_pit_lap: null,
          pit_window_start: 8,
          pit_window_end: 12,
          strategy_options: [
            {
              stops: 0,
              label: "Sin paradas",
              is_feasible: true,
              pit_laps: [],
              fuel_to_add_per_stop_liters: [],
              total_fuel_needed_liters: 30,
              rationale: "Llega directo.",
            },
            {
              stops: 1,
              label: "1 parada",
              is_feasible: false,
              pit_laps: [9],
              fuel_to_add_per_stop_liters: [15],
              total_fuel_needed_liters: 30,
              rationale: "Innecesaria.",
            },
          ],
          fuel_metrics: {
            current_fuel_liters: 50,
            max_fuel_liters: 100,
            avg_per_lap_liters: 0,
            recent_per_lap_liters: 0,
            conservative_per_lap_liters: 0,
            sample_laps_count: 3,
            quality: "DERIVED",
          },
        },
      });

      useEngineerStore.setState({ snapshot: snap });
      render(<FuelStrategyPanel />);

      expect(screen.getByText("0.00 L")).toBeInTheDocument();
      expect(screen.getByText("Cubierto")).toBeInTheDocument();
      expect(screen.getByText("Sin paradas")).toBeInTheDocument();
      expect(screen.getByText("Viable")).toBeInTheDocument();
      expect(screen.getByText("No viable")).toBeInTheDocument();
    });
  });

  describe("TyresConditionsPanel & TelemetryStrip", () => {
    it("renders 4-wheel layout, track conditions, and honest missing wear note", () => {
      const telemetry = makeTelemetry();
      telemetry.tyres.wear_quality = "UNAVAILABLE";
      useEngineerStore.setState({ telemetry });

      render(<TyresConditionsPanel />);

      expect(screen.getByText("Delantera izq.")).toBeInTheDocument();
      expect(screen.getByText("Delantera der.")).toBeInTheDocument();
      expect(screen.getByText("Trasera izq.")).toBeInTheDocument();
      expect(screen.getByText("Trasera der.")).toBeInTheDocument();
      expect(screen.getByRole("img", { name: "Vista cenital de un GT3" })).toBeInTheDocument();
      expect(screen.getByText("86")).toBeInTheDocument();
      expect(screen.getByText("27.4")).toBeInTheDocument();
      expect(screen.getAllByText(/88°/).length).toBeGreaterThanOrEqual(1);
      expect(screen.getByText("24.5 °C")).toBeInTheDocument();
      expect(screen.getByText("33.0 °C")).toBeInTheDocument();
      expect(screen.getByText("98.5%")).toBeInTheDocument();
      expect(screen.getByText("12.0 km/h")).toBeInTheDocument();
      expect(
        screen.getByText("AC1 no reporta desgaste activo en esta sesión."),
      ).toBeInTheDocument();
    });

    it("renders race flag badge and timed-race remaining clock in TelemetryStrip", () => {
      const telemetry = makeTelemetry({
        flag: "YELLOW",
        is_timed_race: true,
        session_time_left_s: 3665,
      });
      useEngineerStore.setState({ telemetry });

      render(<TelemetryStrip />);

      expect(screen.getByText("Bandera Amarilla")).toBeInTheDocument();
      expect(screen.getByText("1:01:05")).toBeInTheDocument();
    });
  });

  describe("RadioPanel", () => {
    it("disables mute button when settings is null, updates tts_muted cleanly, and sends full quick prompt queries", async () => {
      useEngineerStore.setState({
        settings: null,
        simulatorSource: "assetto_corsa",
      });

      const { rerender } = render(<RadioPanel />);
      const muteBtn = screen.getByRole("button", { name: "Silenciar voz" });
      expect(muteBtn).toBeDisabled();

      const settings = makeSettings({ simulator_source: "assetto_corsa", tts_muted: false });
      act(() => {
        useEngineerStore.setState({ settings, simulatorSource: "assetto_corsa" });
      });
      rerender(<RadioPanel />);

      const enabledMuteBtn = screen.getByRole("button", { name: "Silenciar voz" });
      expect(enabledMuteBtn).toBeEnabled();

      invokeMock.mockResolvedValueOnce({
        ...settings,
        simulator_source: "assetto_corsa",
        tts_muted: true,
      });
      fireEvent.click(enabledMuteBtn);

      await waitFor(() => {
        expect(invokeMock).toHaveBeenCalledWith("update_config", {
          settings: expect.objectContaining({
            simulator_source: "assetto_corsa",
            tts_muted: true,
          }),
        });
        expect(screen.getByRole("button", { name: "Activar voz" })).toBeEnabled();
      });

      const quickPromptCases = [
        { label: "Combustible", query: "¿Cuánto combustible me queda?" },
        { label: "Vueltas", query: "¿Cuántas vueltas puedo hacer?" },
        { label: "Boxes", query: "¿Cuándo recomiendas entrar a boxes?" },
        { label: "Ritmo", query: "¿Cómo está mi ritmo?" },
      ];

      for (const item of quickPromptCases) {
        invokeMock.mockResolvedValueOnce({ reply: "OK", intent_type: "QUERY" });
        const btn = screen.getByRole("button", { name: item.label });
        fireEvent.click(btn);
        await waitFor(() => {
          expect(invokeMock).toHaveBeenCalledWith("send_driver_message", {
            text: item.query,
            origin: "TEXT",
          });
          expect(btn).toBeEnabled();
        });
      }

      // Toggle 1-click IA Local ON/OFF button directly from RadioPanel
      const llmToggle = screen.getByTestId("radio-llm-toggle-btn");
      expect(llmToggle).toHaveTextContent("IA OFF");
      invokeMock.mockResolvedValueOnce({
        enabled: true,
        server_warm: true,
        assets_ready: true,
        server_exe_path: null,
        model_path: null,
        model_label: "qwen2.5-1.5b-instruct-q4_k_m.gguf",
        expected_models_dir: "models\\llm",
        last_latency_ms: 210,
        last_error: null,
      });
      fireEvent.click(llmToggle);
      await waitFor(() => {
        expect(invokeMock).toHaveBeenCalledWith("set_local_llm_enabled", { enabled: true });
        expect(screen.getByTestId("radio-llm-toggle-btn")).toHaveTextContent("IA ON");
      });

      // Open VoiceCommandsPopover and dispatch a new technical phrase in 1 click
      fireEvent.click(
        screen.getByRole("button", { name: "Ver oraciones disponibles para el ingeniero" }),
      );
      expect(screen.getByTestId("voice-commands-popover")).toBeInTheDocument();
      invokeMock.mockResolvedValueOnce({ reply: "PSI OK", intent_type: "TYRE_PRESSURES_STATUS" });
      fireEvent.click(screen.getByRole("button", { name: "¿Cómo están las presiones?" }));
      await waitFor(() => {
        expect(invokeMock).toHaveBeenCalledWith("send_driver_message", {
          text: "¿Cómo están las presiones?",
          origin: "TEXT",
        });
      });
    });
  });

  describe("SettingsDrawer", () => {
    it("opens cleanly when settings is null, retries config, and closes via Escape and backdrop click", async () => {
      useEngineerStore.setState({ isSettingsOpen: true, settings: null });

      render(<SettingsDrawer />);

      expect(screen.getByRole("dialog")).toBeInTheDocument();
      expect(
        screen.getByText(/No se pudo cargar la configuración del servicio local/i),
      ).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Cerrar configuración" })).toBeInTheDocument();

      // Close via Escape
      fireEvent.keyDown(window, { key: "Escape" });
      expect(useEngineerStore.getState().isSettingsOpen).toBe(false);

      // Re-open and close via backdrop click
      act(() => {
        useEngineerStore.setState({ isSettingsOpen: true });
      });
      await waitFor(() => {
        expect(screen.getByTestId("settings-drawer")).toBeInTheDocument();
      });
      fireEvent.click(screen.getByTestId("settings-drawer"));
      expect(useEngineerStore.getState().isSettingsOpen).toBe(false);

      // Re-open with settings === null and click Reintentar carga
      act(() => {
        useEngineerStore.setState({ isSettingsOpen: true, settings: null });
      });
      const retryBtn = await screen.findByRole("button", { name: "Reintentar carga" });
      fireEvent.click(retryBtn);
      await waitFor(() => {
        expect(invokeMock).toHaveBeenCalledWith("get_config", undefined);
        expect(screen.getByLabelText("Nombre del piloto")).toBeInTheDocument();
      });
    });

    it("validates empty compounds, shows Guardar perfil feedback, and resists 10 Hz background clobbering", async () => {
      const settings = makeSettings({ simulator_source: "assetto_corsa", driver_name: "Piloto FDA" });
      useEngineerStore.setState({
        isSettingsOpen: true,
        settings,
        simulatorSource: "assetto_corsa",
        telemetry: makeTelemetry({ car_model: "ks_porsche_911_gt3_r" }),
      });

      render(<SettingsDrawer />);

      // Verify carModel seeded from telemetry and explicit labels exist
      const carInput = screen.getByLabelText("ID del coche") as HTMLInputElement;
      expect(carInput.value).toBe("ks_porsche_911_gt3_r");

      // Empty compounds validation
      const compoundsInput = screen.getByLabelText("Compuestos disponibles") as HTMLInputElement;
      fireEvent.change(compoundsInput, { target: { value: " ,  " } });
      fireEvent.click(screen.getByRole("button", { name: "Guardar perfil" }));
      expect(
        screen.getByText("Indica al menos un compuesto válido separado por comas."),
      ).toBeInTheDocument();

      // Valid car profile save shows success feedback
      fireEvent.change(compoundsInput, { target: { value: "Soft, Medium" } });
      invokeMock.mockResolvedValueOnce({
        car_model: "ks_porsche_911_gt3_r",
        display_name: "ks_porsche_911_gt3_r",
        available_compounds: ["Soft", "Medium"],
        baseline_fuel_per_lap_liters: null,
        notes: "Perfil manual FDA",
      });
      fireEvent.click(screen.getByRole("button", { name: "Guardar perfil" }));

      await waitFor(() => {
        expect(
          screen.getByText("Perfil de ks_porsche_911_gt3_r guardado correctamente."),
        ).toBeInTheDocument();
      });

      // Edit driver_name draft and verify background telemetry/settings updates do not clobber it
      const driverInput = screen.getByLabelText("Nombre del piloto") as HTMLInputElement;
      fireEvent.change(driverInput, { target: { value: "Carlos Sainz FDA" } });

      act(() => {
        useEngineerStore.setState({
          telemetry: makeTelemetry({ packet_id: 999, speed_kmh: 280, car_model: "other_car" }),
          settings: makeSettings({ driver_name: "Background Sync" }),
        });
      });

      expect(driverInput.value).toBe("Carlos Sainz FDA");
      expect(carInput.value).toBe("ks_porsche_911_gt3_r");

      invokeMock.mockResolvedValueOnce(
        makeSettings({ simulator_source: "assetto_corsa", driver_name: "Carlos Sainz FDA" }),
      );
      fireEvent.click(screen.getByRole("button", { name: /Guardar cambios/i }));

      await waitFor(() => {
        expect(invokeMock).toHaveBeenCalledWith("update_config", {
          settings: expect.objectContaining({
            simulator_source: "assetto_corsa",
            driver_name: "Carlos Sainz FDA",
          }),
        });
        expect(useEngineerStore.getState().isSettingsOpen).toBe(false);
      });
    });
  });
});
