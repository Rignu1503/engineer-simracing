import { Cpu, FileJson2, Power, RefreshCw } from "lucide-react";
import type {
  AppSettings,
  DialogueCatalogStatus,
  LocalLlmStatus,
} from "../../types/engineer";

interface LocalAiDialoguesSectionProps {
  draft: AppSettings;
  llmStatus: LocalLlmStatus | null;
  dialogueStatus: DialogueCatalogStatus | null;
  isTogglingLlm: boolean;
  isReloadingDialogues: boolean;
  onChangeDraft: (next: AppSettings) => void;
  onToggleLlmImmediate: (enabled: boolean) => void;
  onReloadDialogues: () => void;
}

export function LocalAiDialoguesSection({
  draft,
  llmStatus,
  dialogueStatus,
  isTogglingLlm,
  isReloadingDialogues,
  onChangeDraft,
  onToggleLlmImmediate,
  onReloadDialogues,
}: LocalAiDialoguesSectionProps) {
  const isLlmEnabled = Boolean(draft.llm_enabled);
  const statusBadge = !isLlmEnabled
    ? { text: "Desactivado · 0 MB RAM", cls: "text-[#a8a8a8]" }
    : llmStatus?.server_warm
      ? { text: "Warm en RAM · Listo", cls: "text-[#10b981]" }
      : llmStatus?.assets_ready
        ? { text: "Cargando en RAM…", cls: "text-[#38bdf8]" }
        : { text: "Falta modelo GGUF local", cls: "text-[#f59e0b]" };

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

      {/* 2. Optional Local Conversational AI (llama-server + Qwen2.5-1.5B Q4_K_M) */}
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

          <button
            type="button"
            role="switch"
            aria-checked={isLlmEnabled}
            aria-label="Activar Modo IA Local"
            disabled={isTogglingLlm}
            onClick={() => onToggleLlmImmediate(!isLlmEnabled)}
            className={`btn-base shrink-0 gap-1.5 px-3 py-1.5 text-xs font-semibold ${
              isLlmEnabled
                ? "border border-[#10b981]/50 bg-[#10b981]/20 text-[#6ee7b7]"
                : "btn-secondary text-[#a8a8a8]"
            }`}
          >
            <Power className="h-3.5 w-3.5" strokeWidth={1.9} />
            <span>{isLlmEnabled ? "IA Activa" : "Activar IA"}</span>
          </button>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-[rgb(255_255_255/8%)] pt-2 font-mono text-[10px]">
          <span className={statusBadge.cls}>{statusBadge.text}</span>
          <span className="truncate text-[var(--text-muted)]">
            {llmStatus?.model_label ?? "Qwen2.5-1.5B-Instruct Q4_K_M"}
          </span>
        </div>

        {isLlmEnabled ? (
          <div className="space-y-2 pt-1">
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

            {llmStatus?.last_error ? (
              <p className="rounded bg-[#f59e0b]/10 px-2 py-1 text-[10px] text-[#fcd34d]">
                {llmStatus.last_error}
              </p>
            ) : null}
          </div>
        ) : null}
      </div>
    </div>
  );
}
