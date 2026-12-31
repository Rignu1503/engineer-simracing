import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { LocalAiDialoguesSection } from "../components/settings/LocalAiDialoguesSection";
import type { AppSettings, LocalLlmStatus } from "../types/engineer";

function makeDraft(llmEnabled: boolean): AppSettings {
  return {
    simulator_source: "assetto_corsa",
    ac_install_dir: "E:\\AC",
    driver_name: "Piloto FDA",
    safety_margin_laps: 1,
    ptt_hotkey: "f8",
    stt_model: "base",
    tts_backend: "auto",
    tts_muted: false,
    piper_model_path: "",
    radio_brevity: "race_concise",
    llm_enabled: llmEnabled,
  };
}

function makeStatus(overrides: Partial<LocalLlmStatus>): LocalLlmStatus {
  return {
    enabled: false,
    server_warm: false,
    assets_ready: false,
    server_exe_path: null,
    model_path: null,
    model_label: "Qwen2.5-1.5B-Instruct Q4_K_M (no instalado)",
    expected_models_dir: "C:\\Users\\test\\AppData\\Roaming\\FDA Race Engineer\\models\\llm",
    last_latency_ms: null,
    last_error: null,
    ...overrides,
  };
}

describe("LocalAiDialoguesSection — 3 estados claros e instalador 1-clic", () => {
  it("Estado 1 (No instalada): muestra 'No instalada' y botón 'Instalar IA (~1.1 GB)'", () => {
    const onStartInstall = vi.fn();
    render(
      <LocalAiDialoguesSection
        draft={makeDraft(false)}
        llmStatus={makeStatus({ assets_ready: false, enabled: false })}
        installProgress={null}
        dialogueStatus={null}
        isTogglingLlm={false}
        isReloadingDialogues={false}
        onChangeDraft={vi.fn()}
        onToggleLlmImmediate={vi.fn()}
        onStartLlmInstall={onStartInstall}
        onCancelLlmInstall={vi.fn()}
        onReloadDialogues={vi.fn()}
      />,
    );

    expect(screen.getByTestId("llm-state-badge").textContent).toContain("No instalada");
    const installBtn = screen.getByTestId("llm-install-btn");
    expect(installBtn.textContent).toContain("Instalar IA (~1.1 GB)");
    fireEvent.click(installBtn);
    expect(onStartInstall).toHaveBeenCalledTimes(1);
  });

  it("Durante descarga: muestra barra de progreso en vivo y botón Cancelar", () => {
    const onCancel = vi.fn();
    render(
      <LocalAiDialoguesSection
        draft={makeDraft(false)}
        llmStatus={makeStatus({ assets_ready: false })}
        installProgress={{
          state: "DOWNLOADING_MODEL",
          progress_pct: 48,
          downloaded_mb: 512,
          total_mb: 1066,
          stage_label: "Descargando modelo Qwen2.5-1.5B (Q4_K_M)…",
          error: null,
        }}
        dialogueStatus={null}
        isTogglingLlm={false}
        isReloadingDialogues={false}
        onChangeDraft={vi.fn()}
        onToggleLlmImmediate={vi.fn()}
        onStartLlmInstall={vi.fn()}
        onCancelLlmInstall={onCancel}
        onReloadDialogues={vi.fn()}
      />,
    );

    expect(screen.getByTestId("llm-install-progress").textContent).toContain("48%");
    fireEvent.click(screen.getByTestId("llm-cancel-install-btn"));
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it("Estado 2 (Instalada · Apagada) y Estado 3 (IA Activa): botones Activar IA / Desactivar IA", () => {
    const onToggle = vi.fn();
    const { rerender } = render(
      <LocalAiDialoguesSection
        draft={makeDraft(false)}
        llmStatus={makeStatus({
          assets_ready: true,
          enabled: false,
          server_warm: false,
          model_label: "qwen2.5-1.5b-instruct-q4_k_m.gguf",
        })}
        installProgress={null}
        dialogueStatus={null}
        isTogglingLlm={false}
        isReloadingDialogues={false}
        onChangeDraft={vi.fn()}
        onToggleLlmImmediate={onToggle}
        onStartLlmInstall={vi.fn()}
        onCancelLlmInstall={vi.fn()}
        onReloadDialogues={vi.fn()}
      />,
    );

    expect(screen.getByTestId("llm-state-badge").textContent).toContain("Instalada · Apagada");
    const activateBtn = screen.getByTestId("llm-toggle-btn");
    expect(activateBtn.textContent).toContain("Activar IA");
    fireEvent.click(activateBtn);
    expect(onToggle).toHaveBeenCalledWith(true);

    rerender(
      <LocalAiDialoguesSection
        draft={makeDraft(true)}
        llmStatus={makeStatus({
          assets_ready: true,
          enabled: true,
          server_warm: true,
          model_label: "qwen2.5-1.5b-instruct-q4_k_m.gguf",
        })}
        installProgress={null}
        dialogueStatus={null}
        isTogglingLlm={false}
        isReloadingDialogues={false}
        onChangeDraft={vi.fn()}
        onToggleLlmImmediate={onToggle}
        onStartLlmInstall={vi.fn()}
        onCancelLlmInstall={vi.fn()}
        onReloadDialogues={vi.fn()}
      />,
    );

    expect(screen.getByTestId("llm-state-badge").textContent).toContain("IA Activa · Lista");
    const deactivateBtn = screen.getByTestId("llm-toggle-btn");
    expect(deactivateBtn.textContent).toContain("Desactivar IA");
    fireEvent.click(deactivateBtn);
    expect(onToggle).toHaveBeenCalledWith(false);
  });
});
