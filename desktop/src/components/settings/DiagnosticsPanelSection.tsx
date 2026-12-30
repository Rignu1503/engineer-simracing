import { RefreshCw, Trash2 } from "lucide-react";
import { useMemo, useState } from "react";
import type { DiagnosticEvent, SystemDiagnosticsSnapshot } from "../../types/engineer";
import { formatTimeClock } from "../../utils/formatters";

interface DiagnosticsPanelSectionProps {
  diagnostics: SystemDiagnosticsSnapshot | null;
  isLoading: boolean;
  onRefresh: () => void;
  onClear: () => void;
}

type EventFilter = "all" | "voice" | "errors";

export function DiagnosticsPanelSection({
  diagnostics,
  isLoading,
  onRefresh,
  onClear,
}: DiagnosticsPanelSectionProps) {
  const [filter, setFilter] = useState<EventFilter>("all");

  const filteredEvents = useMemo<DiagnosticEvent[]>(() => {
    const events = diagnostics?.events ?? [];
    const reversed = [...events].reverse();
    if (filter === "errors") {
      return reversed.filter((e) => e.level !== "INFO");
    }
    if (filter === "voice") {
      return reversed.filter(
        (e) =>
          e.subsystem.startsWith("VOICE") ||
          e.subsystem === "INTENT_NLU" ||
          e.subsystem === "AI_LLM" ||
          e.subsystem === "DIALOGUES",
      );
    }
    return reversed;
  }, [diagnostics?.events, filter]);

  const lastVoice = diagnostics?.last_voice_capture ?? null;

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-2">
        <div>
          <h3 className="text-sm font-semibold text-white">Diagnóstico de Voz y Sistema</h3>
          <p className="text-[10px] text-[var(--text-muted)]">
            Telemetría acústica, estado del servidor Whisper y registro estructurado.
          </p>
        </div>
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            disabled={isLoading}
            onClick={onRefresh}
            className="btn-base btn-secondary px-2.5 py-1.5 text-[11px]"
          >
            <RefreshCw
              className={`h-3 w-3 ${isLoading ? "animate-spin" : ""}`}
              strokeWidth={1.75}
            />
            <span>Actualizar</span>
          </button>
          <button
            type="button"
            onClick={onClear}
            className="btn-base btn-secondary px-2 py-1.5 text-[11px]"
            title="Limpiar historial en memoria"
          >
            <Trash2 className="h-3 w-3" strokeWidth={1.75} />
          </button>
        </div>
      </div>

      {/* Engine health summary */}
      <div className="grid grid-cols-2 gap-2 rounded-[4px] border border-[var(--border-subtle)] bg-[#1f1f1f] p-2.5 text-[11px]">
        <div>
          <span className="block text-[10px] text-[var(--text-muted)]">Motor STT activo</span>
          <span className="font-mono font-semibold text-white">
            {diagnostics?.stt_backend ?? "—"} ({diagnostics?.stt_model_resolved ?? "—"})
          </span>
        </div>
        <div>
          <span className="block text-[10px] text-[var(--text-muted)]">Estado RAM Whisper</span>
          <span
            className={`font-mono font-semibold ${
              diagnostics?.whisper_server_warm ? "text-[#10b981]" : "text-[#a8a8a8]"
            }`}
          >
            {diagnostics?.whisper_server_warm ? "Warm en RAM (<350 ms)" : "Bajo demanda / CLI"}
          </span>
        </div>
        <div>
          <span className="block text-[10px] text-[var(--text-muted)]">IA Local (Qwen2.5)</span>
          <span
            className={`font-mono font-semibold ${
              diagnostics?.llm_server_warm
                ? "text-[#10b981]"
                : diagnostics?.llm_enabled
                  ? "text-[#f59e0b]"
                  : "text-[#a8a8a8]"
            }`}
          >
            {diagnostics?.llm_server_warm
              ? `Warm en RAM${
                  diagnostics.llm_last_latency_ms != null
                    ? ` (${diagnostics.llm_last_latency_ms} ms)`
                    : ""
                }`
              : diagnostics?.llm_enabled
                ? "Activada (sin warm)"
                : "Apagada · 0 MB RAM"}
          </span>
        </div>
        <div>
          <span className="block text-[10px] text-[var(--text-muted)]">Diálogos JSON</span>
          <span className="font-mono font-semibold text-white">
            {diagnostics?.dialogue_catalog_variants != null
              ? `${diagnostics.dialogue_catalog_variants} variantes`
              : "Catálogo base"}
          </span>
        </div>
        <div className="col-span-2">
          <span className="block text-[10px] text-[var(--text-muted)]">Micrófono activo</span>
          <span className="truncate font-mono text-white">
            {diagnostics?.active_input_device ??
              diagnostics?.selected_input_device ??
              "Predeterminado de Windows"}
          </span>
        </div>
      </div>

      {/* Last Voice Capture Telemetry */}
      <div className="space-y-1.5 rounded-[4px] border border-[var(--border-subtle)] bg-[#1f1f1f] p-2.5 text-[11px]">
        <div className="flex items-center justify-between">
          <span className="font-semibold text-white">Última captura de micrófono</span>
          {lastVoice ? (
            <span className="font-mono text-[10px] text-[var(--text-muted)] tabular">
              {formatTimeClock(lastVoice.timestamp_ms)}
            </span>
          ) : null}
        </div>

        {lastVoice ? (
          <div className="space-y-1 font-mono text-[10px] text-[var(--text-secondary)] tabular">
            <p className="truncate text-white">
              {lastVoice.device_name} ({lastVoice.native_sample_rate_hz} Hz · {lastVoice.channels} ch)
            </p>
            <p>
              Duración: {lastVoice.capture_duration_ms} ms (voz útil {lastVoice.speech_duration_ms}{" "}
              ms) · VAD:{" "}
              <span className={lastVoice.vad_passed ? "text-[#10b981]" : "text-[#f59e0b]"}>
                {lastVoice.vad_passed ? "OK" : "RECHAZADO"}
              </span>
            </p>
            <p>
              Pico: {lastVoice.peak_db.toFixed(1)} dBFS · RMS: {lastVoice.rms_db.toFixed(1)} dBFS ·
              Ruido: {lastVoice.noise_floor_db.toFixed(1)} dBFS
            </p>
            <p>
              Inferencia: {lastVoice.inference_latency_ms} ms ({lastVoice.stt_backend}/
              {lastVoice.stt_model})
            </p>
            {lastVoice.raw_transcript ? (
              <p className="font-sans text-[11px] text-white">
                Crudo: «{lastVoice.raw_transcript}»
              </p>
            ) : null}
            {lastVoice.normalized_transcript ? (
              <p className="text-[#a8a8a8]">Norm: «{lastVoice.normalized_transcript}»</p>
            ) : null}
            {lastVoice.matched_intent ? (
              <p className="text-[#10b981]">
                Intención: {lastVoice.matched_intent} (
                {Math.round(lastVoice.intent_confidence * 100)}% · {lastVoice.match_method})
              </p>
            ) : null}
            {lastVoice.error_detail ? (
              <p className="font-sans text-[#fca5a5]">{lastVoice.error_detail}</p>
            ) : null}
          </div>
        ) : (
          <p className="text-[11px] text-[var(--text-muted)]">
            Aún no se ha registrado ninguna captura de voz en esta sesión.
          </p>
        )}
      </div>

      {/* Filterable event log */}
      <div className="space-y-2">
        <div className="flex items-center justify-between gap-2">
          <span className="font-semibold text-white">
            Eventos recientes ({filteredEvents.length})
          </span>
          <div className="flex gap-1">
            {(
              [
                ["all", "Todos"],
                ["voice", "Voz/Mic"],
                ["errors", "Avisos/Errores"],
              ] as const
            ).map(([id, label]) => (
              <button
                key={id}
                type="button"
                onClick={() => setFilter(id)}
                className={`rounded px-2 py-0.5 text-[10px] font-medium ${
                  filter === id
                    ? "bg-[#e10600] text-white"
                    : "bg-[#1f1f1f] text-[var(--text-secondary)]"
                }`}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        <div className="max-h-[240px] space-y-1 overflow-y-auto rounded-[4px] border border-[var(--border-subtle)] bg-[#0b0b0b] p-2">
          {filteredEvents.length === 0 ? (
            <p className="py-4 text-center text-[11px] text-[var(--text-muted)]">
              Sin eventos para este filtro.
            </p>
          ) : (
            filteredEvents.map((ev) => (
              <div
                key={ev.seq}
                className="rounded border-l-2 bg-[#161616] px-2 py-1 text-[10px]"
                style={{
                  borderLeftColor:
                    ev.level === "ERROR"
                      ? "#e10600"
                      : ev.level === "WARN"
                        ? "#f59e0b"
                        : "#525252",
                }}
              >
                <div className="flex items-center justify-between gap-2 font-mono text-[#a8a8a8] tabular">
                  <span>
                    [{ev.level}] {ev.subsystem}
                  </span>
                  <span>{formatTimeClock(ev.timestamp_ms)}</span>
                </div>
                <p className="mt-0.5 text-[#e5e5e5]">{ev.message}</p>
                {ev.detail ? (
                  <p className="mt-0.5 break-all font-mono text-[9px] text-[#949494]">
                    {ev.detail}
                  </p>
                ) : null}
              </div>
            ))
          )}
        </div>

        {diagnostics?.log_file_path ? (
          <p className="break-all font-mono text-[9px] text-[var(--text-muted)]">
            Archivo log: {diagnostics.log_file_path}
          </p>
        ) : null}
      </div>
    </div>
  );
}
