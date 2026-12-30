import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { PitStopPanel } from "../components/PitStopPanel";
import { SettingsDrawer } from "../components/SettingsDrawer";
import { useEngineerStore } from "../state/useEngineerStore";
import type {
  AppSettings,
  ControllerButtonBinding,
  EngineerStateSnapshot,
  PitStopPlan,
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
    ac_install_dir: "E:\\SteamLibrary\\steamapps\\common\\assettocorsa",
    driver_name: "Piloto FDA",
    safety_margin_laps: 1,
    ptt_hotkey: "f8",
    ptt_controller_button: null,
    pitstop_auto_apply: true,
    stt_model: "base",
    tts_backend: "auto",
    tts_muted: false,
    piper_model_path: "",
    radio_brevity: "race_concise",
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
      supports_pitstop_write: true,
      pitstop_limitation_note: "Aplicación automática activa en Quick Pits.",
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
      status_reason: "Sin datos",
      safety_margin_laps: 1,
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
      execution_mode: "QUICK_PITS_EXPERIMENTAL",
      compound: null,
      compound_index: null,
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
      stt_available: true,
      stt_backend: "windows-sapi",
      stt_model: "base",
      tts_available: true,
      tts_backend: "windows-sapi",
      is_listening: false,
      is_speaking: false,
      is_muted: false,
      ptt_hotkey: "f8",
      ptt_controller_label: null,
      last_error: null,
    },
    radio_log: [],
    available_compounds: [],
    compounds_source: "UNAVAILABLE",
    ...overrides,
  };
}

const G920_BUTTON_5: ControllerButtonBinding = {
  device_id: "vid_046d_pid_c262",
  device_name: "Logitech G HUB G920 Driving Force Racing Wheel USB",
  joy_id: 0,
  button_index: 5,
  is_pov: false,
  pov_value: null,
};

function resetStore(): void {
  useEngineerStore.setState({
    backendOnline: true,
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

describe("SettingsDrawer PTT controller capture, store voice & PitStopPanel >6 compounds", () => {
  beforeEach(() => {
    resetStore();
    invokeMock.mockReset();
    listenMock.mockReset();
    listenMock.mockResolvedValue(() => {});
    invokeMock.mockResolvedValue(null);
  });

  it("captures a wheel button, persists ptt_controller_button via updateConfig, and clears via Quitar", async () => {
    const initialSettings = makeSettings({ ptt_controller_button: null });
    useEngineerStore.setState({
      isSettingsOpen: true,
      settings: initialSettings,
    });

    invokeMock.mockImplementation((cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "capture_controller_button") {
        return Promise.resolve(G920_BUTTON_5);
      }
      if (cmd === "update_config") {
        return Promise.resolve((args as { settings: AppSettings }).settings);
      }
      return Promise.resolve(null);
    });

    render(<SettingsDrawer />);

    const captureBtn = screen.getByRole("button", { name: "Botón de volante / mando" });
    expect(captureBtn).toHaveTextContent("Asignar botón");
    fireEvent.click(captureBtn);

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("set_ptt_capture_paused", { paused: true });
      expect(invokeMock).toHaveBeenCalledWith("capture_controller_button", { timeoutMs: 8000 });
      expect(captureBtn).toHaveTextContent("Logitech G HUB G · Botón 5");
    });

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("set_ptt_capture_paused", { paused: false });
    });

    // Save config and verify ptt_controller_button is preserved
    fireEvent.click(screen.getByRole("button", { name: /Guardar cambios/i }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("update_config", {
        settings: expect.objectContaining({
          ptt_hotkey: "f8",
          ptt_controller_button: G920_BUTTON_5,
        }),
      });
      expect(useEngineerStore.getState().isSettingsOpen).toBe(false);
    });

    // Re-open with saved binding, clear via "Quitar", and save
    act(() => {
      useEngineerStore.setState({
        isSettingsOpen: true,
        settings: makeSettings({ ptt_controller_button: G920_BUTTON_5 }),
      });
    });

    const quitarBtn = await screen.findByRole("button", { name: "Quitar" });
    fireEvent.click(quitarBtn);
    expect(screen.getByRole("button", { name: "Botón de volante / mando" })).toHaveTextContent(
      "Asignar botón",
    );

    fireEvent.click(screen.getByRole("button", { name: /Guardar cambios/i }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("update_config", {
        settings: expect.objectContaining({
          ptt_controller_button: null,
        }),
      });
    });
  });

  it("cancels controller capture on Escape and on drawer close, restoring PTT capture", async () => {
    let resolveCapture: ((val: ControllerButtonBinding | null) => void) | undefined;
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "capture_controller_button") {
        return new Promise<ControllerButtonBinding | null>((resolve) => {
          resolveCapture = resolve;
        });
      }
      return Promise.resolve(null);
    });

    useEngineerStore.setState({
      isSettingsOpen: true,
      settings: makeSettings(),
    });

    render(<SettingsDrawer />);

    // Start capture
    const wheelBtn = screen.getByRole("button", { name: "Botón de volante / mando" });
    fireEvent.click(wheelBtn);
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("set_ptt_capture_paused", { paused: true });
      expect(wheelBtn).toHaveTextContent("Pulsa un botón…");
    });

    // First Escape cancels capture ONLY (drawer remains open)
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cancel_controller_capture", undefined);
      expect(invokeMock).toHaveBeenCalledWith("set_ptt_capture_paused", { paused: false });
    });
    expect(useEngineerStore.getState().isSettingsOpen).toBe(true);

    // Resolve old promise late to ensure stale capture does not mutate draft
    resolveCapture?.(G920_BUTTON_5);

    // Start capture again and close drawer via close button
    invokeMock.mockClear();
    fireEvent.click(screen.getByRole("button", { name: "Botón de volante / mando" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("set_ptt_capture_paused", { paused: true });
    });

    fireEvent.click(screen.getByRole("button", { name: "Cerrar configuración" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cancel_controller_capture", undefined);
      expect(invokeMock).toHaveBeenCalledWith("set_ptt_capture_paused", { paused: false });
      expect(useEngineerStore.getState().isSettingsOpen).toBe(false);
    });
  });

  it("updates store voice slice reference only when ptt_controller_label changes", () => {
    const snap1 = makeSnapshot();
    useEngineerStore.getState().applySnapshot(snap1);
    const voice1 = useEngineerStore.getState().voice;
    expect(voice1?.ptt_controller_label).toBeNull();

    // Identical tick preserves voice reference
    const snap1Clone = structuredClone(snap1);
    useEngineerStore.getState().applySnapshot(snap1Clone);
    expect(useEngineerStore.getState().voice).toBe(voice1);

    // Changing ptt_controller_label updates voice reference
    const snap2 = structuredClone(snap1);
    snap2.voice.ptt_controller_label = "Logitech G HUB G · Botón 5";
    useEngineerStore.getState().applySnapshot(snap2);
    const voice2 = useEngineerStore.getState().voice;
    expect(voice2).not.toBe(voice1);
    expect(voice2?.ptt_controller_label).toBe("Logitech G HUB G · Botón 5");

    // Clearing ptt_controller_label updates voice reference again
    const snap3 = structuredClone(snap2);
    snap3.voice.ptt_controller_label = null;
    useEngineerStore.getState().applySnapshot(snap3);
    expect(useEngineerStore.getState().voice).not.toBe(voice2);
    expect(useEngineerStore.getState().voice?.ptt_controller_label).toBeNull();
  });

  it("renders >6 compounds in PitStopPanel without truncation and displays execution_note when confirmed", () => {
    const sevenCompounds = [
      "Pirelli C5",
      "Pirelli C4",
      "Pirelli C3",
      "Pirelli C2",
      "Pirelli C1",
      "Intermediate",
      "Wet",
    ];
    const confirmedPit: PitStopPlan = {
      plan_id: "pit-7",
      status: "CONFIRMED",
      execution_mode: "QUICK_PITS_EXPERIMENTAL",
      compound: "Pirelli C3",
      compound_index: 2,
      is_compound_verified: true,
      fuel_to_add_liters: 32,
      projected_fuel_after_stop_liters: 64,
      change_tyres: true,
      refuel: true,
      repair_bodywork: false,
      target_lap: 12,
      checklist: ["Entrar en vuelta 12"],
      warnings: [],
      confirmation_prompt: null,
      execution_note:
        "Preset last.sp actualizado (FUEL=32, COMPOUND=2). Quick Pits en vivo aplicado en Assetto Corsa (+32 L, Pirelli C3).",
      updated_at_ms: 500,
    };

    useEngineerStore.setState({
      availableCompounds: sevenCompounds,
      compoundsSource: "LIVE",
      snapshot: makeSnapshot({ available_compounds: sevenCompounds, compounds_source: "LIVE" }),
      pitStop: confirmedPit,
    });

    render(<PitStopPanel />);

    for (const compoundName of sevenCompounds) {
      expect(screen.getByRole("button", { name: compoundName })).toBeInTheDocument();
    }
    expect(
      screen.getByText(
        "Preset last.sp actualizado (FUEL=32, COMPOUND=2). Quick Pits en vivo aplicado en Assetto Corsa (+32 L, Pirelli C3).",
      ),
    ).toBeInTheDocument();
  });

  it("enumerates microphones, runs live 3s voice test, and renders Diagnostics tab telemetry", async () => {
    invokeMock.mockImplementation((cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "list_audio_input_devices") {
        return Promise.resolve([
          {
            id: "Headset HyperX Cloud",
            name: "Headset HyperX Cloud",
            is_default: true,
            sample_rate_hz: 48000,
            channels: 1,
          },
          {
            id: "NVIDIA Virtual Audio",
            name: "NVIDIA Virtual Audio",
            is_default: false,
            sample_rate_hz: 48000,
            channels: 2,
          },
        ]);
      }
      if (cmd === "update_config") {
        return Promise.resolve((args as { settings: AppSettings }).settings);
      }
      if (cmd === "test_microphone") {
        return Promise.resolve({
          succeeded: true,
          device_name: "Headset HyperX Cloud",
          capture_duration_ms: 3000,
          speech_duration_ms: 1420,
          rms_db: -18.4,
          peak_db: -6.2,
          noise_floor_db: -52.1,
          vad_passed: true,
          stt_backend: "whisper-server",
          stt_model: "small-q5_1",
          inference_latency_ms: 215,
          transcript: "¿Cuánto falta para el final de la carrera?",
          normalized_transcript: "cuanto falta para el final de la carrera",
          matched_intent: "SESSION_REMAINING",
          intent_confidence: 1.0,
          engineer_preview_reply: "Faltan 7 vueltas para el final; estás en la vuelta 4 de 10.",
          advice: "Micrófono y reconocimiento óptimos (-6 dBFS, respuesta en 215 ms).",
        });
      }
      if (cmd === "get_diagnostics") {
        return Promise.resolve({
          log_file_path: "C:\\AppData\\FDA Race Engineer\\logs\\fda-engineer.log",
          stt_backend: "whisper-server",
          stt_model_resolved: "small-q5_1",
          whisper_server_warm: true,
          tts_backend: "windows-sapi",
          selected_input_device: "Headset HyperX Cloud",
          active_input_device: "Headset HyperX Cloud",
          last_voice_capture: {
            timestamp_ms: 1700000000000,
            device_name: "Headset HyperX Cloud",
            native_sample_rate_hz: 48000,
            channels: 1,
            capture_duration_ms: 3000,
            speech_duration_ms: 1420,
            rms_db: -18.4,
            peak_db: -6.2,
            noise_floor_db: -52.1,
            vad_passed: true,
            stt_backend: "whisper-server",
            stt_model: "small-q5_1",
            inference_latency_ms: 215,
            raw_transcript: "¿Cuánto falta para el final de la carrera?",
            normalized_transcript: "cuanto falta para el final de la carrera",
            matched_intent: "SESSION_REMAINING",
            intent_confidence: 1.0,
            match_method: "exact",
            error_detail: null,
          },
          events: [
            {
              seq: 1,
              timestamp_ms: 1700000000000,
              level: "INFO",
              subsystem: "VOICE_STT",
              message: "whisper-server activo en 127.0.0.1:54321 con modelo small-q5_1",
            },
          ],
        });
      }
      return Promise.resolve(null);
    });

    useEngineerStore.setState({
      isSettingsOpen: true,
      settings: makeSettings({ stt_model: "auto" }),
    });

    render(<SettingsDrawer />);

    const micSelect = await screen.findByLabelText("Micrófono de entrada");
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("list_audio_input_devices", undefined);
    });
    fireEvent.change(micSelect, { target: { value: "Headset HyperX Cloud" } });

    fireEvent.click(screen.getByRole("button", { name: /Probar voz/i }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("test_microphone", { durationMs: 3000 });
      expect(
        screen.getByText("¿Cuánto falta para el final de la carrera?"),
      ).toBeInTheDocument();
      expect(screen.getByText(/SESSION_REMAINING/i)).toBeInTheDocument();
    });

    // Switch to Diagnóstico tab
    fireEvent.click(screen.getByRole("button", { name: /Diagnóstico/i }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("get_diagnostics", undefined);
      expect(screen.getByText(/Warm en RAM/i)).toBeInTheDocument();
      expect(
        screen.getByText(/whisper-server activo en 127\.0\.0\.1:54321/i),
      ).toBeInTheDocument();
    });
  });
});
