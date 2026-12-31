import { ChevronDown, ChevronUp, Cpu, Download, FileJson2, Power, RefreshCw, X } from "lucide-react";
import { useState } from "react";
import type {
  AppSettings,
  DialogueCatalogStatus,
  LlmInstallProgress,
  LocalLlmStatus,
} from "../../types/engineer";

interface LocalAiDialoguesSectionProps {
  draft: AppSettings;
  llmStatus: LocalLlmStatus | null;
  installProgress: LlmInstallProgress | null;
  dialogueStatus: DialogueCatalogStatus | null;
  isTogglingLlm: boolean;
  isReloadingDialogues: boolean;
  onChangeDraft: (next: AppSettings) => void;
  onToggleLlmImmediate: (enabled: boolean) => void;
  onStartLlmInstall: () => void;
  onCancelLlmInstall: () => void;
  onReloadDialogues: () => void;
}

const ACTIVE_INSTALL_STATES = new Set([
  "RESOLVING",
  "DOWNLOADING_SERVER",
  "EXTRACTING_SERVER",
  "DOWNLOADING_MODEL",
]);

export function LocalAiDialoguesSection({
  draft,
  llmStatus,
  installProgress,
  dialogueStatus,
  isTogglingLlm,
  isReloadingDialogues,
  onChangeDraft,
  onToggleLlmImmediate,
  onStartLlmInstall,
  onCancelLlmInstall,
  onReloadDialogues,
}: LocalAiDialoguesSectionProps) {
  const [showAdvancedPaths, setShowAdvancedPaths] = useState(false);

  const isInstalling = Boolean(
    installProgress && ACTIVE_INSTALL_STATES.has(installProgress.state),
  );
  const assetsReady = Boolean(llmStatus?.assets_ready);
  const isLlmEnabled = Boolean(draft.llm_enabled);

  // 3 clear states:
  // 1) Not installed (`!assetsReady`)
  // 2) Installed & OFF (`assetsReady && !isLlmEnabled`)
  // 3) Installed & Active (`assetsReady && isLlmEnabled`)
  const aiState: "not_installed" | "installed_off" | "active" = !assetsReady
    ? "not_installed"
    : isLlmEnabled
      ? "active"
      : "installed_off";

  const statusBadge = isInstalling
    ? { text: "Instalando IA Local…", cls: "text-[#38bdf8]" }
    : aiState === "not_installed"
      ? { text: "No instalada · 0 MB RAM", cls: "text-[#f59e0b]" }
      : aiState === "installed_off"
        ? { text: "Instalada · Apagada (0 MB RAM)", cls: "text-[#a8a8a8]" }
        : llmStatus?.server_warm
          ? { text: "IA Activa · Lista (~1.1 GB RAM)", cls: "text-[#10b981]" }
          : { text: "IA Activa · Cargando en RAM…", cls: "text-[#38bdf8]" };

  return (
    <div className="space-y-3 border-t border-[var(--border-subtle)] pt-4">
      {/* 1. Radio Brevity & Editable dialogues_es.json (0 MB RAM) */}
      <div className="flex items-center justify-between gap-2">
        <h3 className="text-sm font-semibold text-white">
          Diálogos del Ingeniero y Estilo de Radio
        </h3>
        <span className="font-mono text-[10px] text-[#10b981]">0 MB RAM extra</span>
      </div>

      <div>
        <label htmlFor="cfg-radio-brevity" className="mb-1 block text-[var(--text-secondary)]">
          Estilo de respuestas por radio
        </label>
        <select
          id="cfg-radio-brevity"
          className="fda-input"
          value={draft.radio_brevity}
          onChange={(e) =>
            onChangeDraft({
              ...draft,
              radio_brevity: e.target.value as AppSettings["radio_brevity"],
            })
          }
        >
          <option value="race_concise">Conciso de carrera (1 frase rápida)</option>
          <option value="detailed">Detallado de práctica e ingeniería</option>
        </select>
      </div>

      <div className="rounded-[4px] border border-[var(--border-subtle)] bg-[#1f1f1f] p-2.5">
        <div className="flex items-center justify-between gap-2">
          <div className="min-w-0">
            <span className="flex items-center gap-1.5 font-medium text-white">
              <FileJson2 className="h-3.5 w-3.5 text-[#a8a8a8]" strokeWidth={1.6} />
              <span>Catálogo editable dialogues_es.json</span>
            </span>
            <span className="mt-0.5 block truncate font-mono text-[10px] text-[var(--text-muted)]">
              {dialogueStatus
                ? `${dialogueStatus.loaded_keys} intenciones · ${dialogueStatus.variant_count} frases`
                : "Variantes dinámicas por posición y sesión"}
            </span>
          </div>
          <button
            type="button"
            disabled={isReloadingDialogues}
            onClick={onReloadDialogues}
            className="btn-base btn-secondary shrink-0 px-2.5 py-1.5 text-xs"
          >
            <RefreshCw
              className={`h-3.5 w-3.5 ${isReloadingDialogues ? "animate-spin" : ""}`}
              strokeWidth={1.75}
            />
            <span>Recargar</span>
          </button>
        </div>
        {dialogueStatus?.file_path ? (
          <p className="mt-1.5 break-all font-mono text-[9.5px] text-[var(--text-muted)]">
            Ruta: {dialogueStatus.file_path}
          </p>
        ) : null}
        {dialogueStatus?.warning ? (
          <p className="mt-1 text-[10px] text-[#f59e0b]">{dialogueStatus.warning}</p>
        ) : null}
      </div>

      {/* 2. Optional Local Conversational AI (3 Clear States + 1-Click Installer) */}
      <div
        data-testid="local-llm-settings-card"
        className="space-y-2.5 rounded-[4px] border border-[var(--border-subtle)] bg-[#1b1d22] p-3"
      >
        <div className="flex items-start justify-between gap-3">
          <div className="min-w-0">
            <div className="flex items-center gap-1.5">
              <Cpu className="h-4 w-4 text-[#38bdf8]" strokeWidth={1.6} />
              <span className="text-xs font-semibold text-white">
                Modo IA Conversacional Local (Qwen2.5-1.5B)
              </span>
            </div>
            <p className="mt-0.5 text-[10px] leading-snug text-[var(--text-secondary)]">
              Responde preguntas abiertas usando solo telemetría JSON verificada (~1.1 GB RAM
              activo; se libera al instante al desactivar).
            </p>
          </div>

          {isInstalling ? (
            <button
              type="button"
              onClick={onCancelLlmInstall}
              data-testid="llm-cancel-install-btn"
              className="btn-base btn-secondary shrink-0 gap-1.5 px-2.5 py-1.5 text-xs text-[#fca5a5]"
            >
              <X className="h-3.5 w-3.5" strokeWidth={1.9} />
              <span>Cancelar</span>
            </button>
          ) : aiState === "not_installed" ? (
            <button
              type="button"
              onClick={onStartLlmInstall}
              data-testid="llm-install-btn"
              className="btn-base btn-primary shrink-0 gap-1.5 whitespace-nowrap px-3 py-1.5 text-xs font-semibold"
            >
              <Download className="h-3.5 w-3.5" strokeWidth={1.9} />
              <span>Instalar IA (~1.1 GB)</span>
            </button>
          ) : aiState === "installed_off" ? (
            <button
              type="button"
              role="switch"
              aria-checked={false}
              aria-label="Activar Modo IA Local"
              disabled={isTogglingLlm}
              onClick={() => onToggleLlmImmediate(true)}
              data-testid="llm-toggle-btn"
              className="btn-base btn-secondary shrink-0 gap-1.5 whitespace-nowrap px-3 py-1.5 text-xs font-semibold text-white"
            >
              <Power className="h-3.5 w-3.5" strokeWidth={1.9} />
              <span>Activar IA</span>
            </button>
          ) : (
            <button
              type="button"
              role="switch"
              aria-checked={true}
              aria-label="Desactivar Modo IA Local"
              disabled={isTogglingLlm}
              onClick={() => onToggleLlmImmediate(false)}
              data-testid="llm-toggle-btn"
              className="btn-base shrink-0 gap-1.5 whitespace-nowrap border border-[#10b981]/50 bg-[#10b981]/20 px-3 py-1.5 text-xs font-semibold text-[#6ee7b7] hover:bg-[#10b981]/30"
            >
              <Power className="h-3.5 w-3.5" strokeWidth={1.9} />
              <span>Desactivar IA</span>
            </button>
          )}
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-[rgb(255_255_255/8%)] pt-2 font-mono text-[10px]">
          <span data-testid="llm-state-badge" className={statusBadge.cls}>
            {statusBadge.text}
          </span>
          <span className="truncate text-[var(--text-muted)]">
            {llmStatus?.model_label ?? "Qwen2.5-1.5B-Instruct Q4_K_M"}
          </span>
        </div>

        {/* Live 1-Click Download Progress Bar */}
        {isInstalling && installProgress ? (
          <div
            data-testid="llm-install-progress"
            className="space-y-1.5 rounded-[4px] border border-[#38bdf8]/30 bg-[#0b1b29] p-2.5"
          >
            <div className="flex items-center justify-between gap-2 text-[11px]">
              <span className="truncate font-medium text-[#bae6fd]">
                {installProgress.stage_label}
              </span>
              <span className="tabular shrink-0 font-mono text-[#7dd3fc]">
                {installProgress.progress_pct}%
              </span>
            </div>
            <div className="h-1.5 w-full overflow-hidden rounded-full bg-black/50">
              <div
                className="h-full bg-[#38bdf8] transition-[width] duration-200 ease-out"
                style={{ width: `${Math.max(3, installProgress.progress_pct)}%` }}
              />
            </div>
            {installProgress.total_mb > 0 ? (
              <div className="flex justify-between font-mono text-[10px] text-[#7dd3fc]/80">
                <span>
                  {installProgress.downloaded_mb.toFixed(1)} / {installProgress.total_mb.toFixed(0)} MB
                </span>
                <span>Descarga única en models\llm</span>
              </div>
            ) : null}
          </div>
        ) : null}

        {installProgress?.state === "ERROR" && installProgress.error ? (
          <p className="rounded bg-[#e10600]/15 px-2 py-1.5 text-[10px] text-[#fca5a5]">
            {installProgress.error}
          </p>
        ) : null}

        {installProgress?.state === "CANCELLED" ? (
          <p className="rounded bg-[#1f1f1f] px-2 py-1 text-[10px] text-[#a8a8a8]">
            Descarga cancelada. Puedes reanudarla cuando quieras con un clic.
          </p>
        ) : null}

        {aiState === "not_installed" && !isInstalling && isLlmEnabled ? (
          <div className="flex items-center justify-between gap-2 rounded bg-[#f59e0b]/10 px-2 py-1.5 text-[10px] text-[#fcd34d]">
            <span>
              La IA estaba marcada como activa, pero aún no se ha descargado el modelo local.
            </span>
            <button
              type="button"
              onClick={() => onToggleLlmImmediate(false)}
              className="btn-base btn-ghost shrink-0 px-1.5 py-0.5 text-[10px] text-white underline"
            >
              Apagar
            </button>
          </div>
        ) : null}

        {aiState === "active" && llmStatus?.last_error ? (
          <p className="rounded bg-[#f59e0b]/10 px-2 py-1 text-[10px] text-[#fcd34d]">
            {llmStatus.last_error}
          </p>
        ) : null}

        {/* Optional Advanced Manual Paths (collapsed by default for zero clutter) */}
        <div className="pt-0.5">
          <button
            type="button"
            onClick={() => setShowAdvancedPaths((v) => !v)}
            className="inline-flex items-center gap-1 text-[10px] font-medium text-[var(--text-muted)] hover:text-white"
          >
            {showAdvancedPaths ? (
              <ChevronUp className="h-3 w-3" strokeWidth={1.75} />
            ) : (
              <ChevronDown className="h-3 w-3" strokeWidth={1.75} />
            )}
            <span>Rutas personalizadas (opcional)</span>
          </button>

          {showAdvancedPaths ? (
            <div className="mt-2 space-y-2">
              <div>
                <label
                  htmlFor="cfg-llm-model-path"
                  className="mb-1 block text-[10px] text-[var(--text-secondary)]"
                >
                  Ruta opcional modelo .gguf (vacío = autodetección en models\llm)
                </label>
                <input
                  id="cfg-llm-model-path"
                  type="text"
                  placeholder={
                    llmStatus?.expected_models_dir
                      ? `${llmStatus.expected_models_dir}\\qwen2.5-1.5b-instruct-q4_k_m.gguf`
                      : "Autodetección en %APPDATA%\\FDA Race Engineer\\models\\llm"
                  }
                  value={draft.llm_model_path ?? ""}
                  onChange={(e) =>
                    onChangeDraft({ ...draft, llm_model_path: e.target.value })
                  }
                  className="fda-input py-1 font-mono text-[11px]"
                />
              </div>

              <div>
                <label
                  htmlFor="cfg-llm-server-path"
                  className="mb-1 block text-[10px] text-[var(--text-secondary)]"
                >
                  Ruta opcional llama-server.exe (vacío = autodetección)
                </label>
                <input
                  id="cfg-llm-server-path"
                  type="text"
                  placeholder={
                    llmStatus?.expected_models_dir
                      ? `${llmStatus.expected_models_dir}\\llama-server.exe`
                      : "Autodetección de llama-server.exe"
                  }
                  value={draft.llm_server_path ?? ""}
                  onChange={(e) =>
                    onChangeDraft({ ...draft, llm_server_path: e.target.value })
                  }
                  className="fda-input py-1 font-mono text-[11px]"
                />
              </div>
            </div>
          ) : null}
        </div>
      </div>
    </div>
  );
}
