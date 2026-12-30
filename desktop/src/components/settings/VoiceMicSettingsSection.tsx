import { CheckCircle2, Gamepad2, Keyboard, Mic, RefreshCw, TriangleAlert } from "lucide-react";
import type {
  AppSettings,
  AudioInputDeviceInfo,
  ControllerButtonBinding,
  MicTestResult,
  VoiceStatus,
} from "../../types/engineer";
import { isTypingKey } from "../../utils/hotkeys";

const STT_ENGINE_LABELS: Record<string, string> = {
  "whisper-server": "Whisper Server Warm en RAM",
  "whisper.cpp": "Whisper local (whisper.cpp)",
  "windows-sapi": "Reconocedor de Windows (español)",
  unavailable: "No disponible",
};

function formatControllerBinding(binding: ControllerButtonBinding): string {
  const shortName =
    binding.device_name.replace(/\s+/g, " ").trim().slice(0, 16).trimEnd() || "Mando";
  let btnLabel = `Botón ${binding.button_index}`;
  if (binding.is_pov) {
    if (binding.pov_value === 0) btnLabel = "POV Arriba";
    else if (binding.pov_value === 9000) btnLabel = "POV Derecha";
    else if (binding.pov_value === 18000) btnLabel = "POV Abajo";
    else if (binding.pov_value === 27000) btnLabel = "POV Izquierda";
    else btnLabel = "POV";
  }
  return `${shortName} · ${btnLabel}`;
}

interface VoiceMicSettingsSectionProps {
  draft: AppSettings;
  voice: VoiceStatus | null;
  microphones: AudioInputDeviceInfo[];
  isLoadingMics: boolean;
  isTestingMic: boolean;
  micTestResult: MicTestResult | null;
  micTestError: string | null;
  isCapturingKey: boolean;
  isCapturingController: boolean;
  controllerCaptureMsg: string | null;
  onChangeDraft: (next: AppSettings) => void;
  onRefreshMicrophones: () => void;
  onRunMicTest: () => void;
  onToggleKeyCapture: () => void;
  onToggleControllerCapture: () => void;
  onClearControllerBinding: () => void;
}

export function VoiceMicSettingsSection({
  draft,
  voice,
  microphones,
  isLoadingMics,
  isTestingMic,
  micTestResult,
  micTestError,
  isCapturingKey,
  isCapturingController,
  controllerCaptureMsg,
  onChangeDraft,
  onRefreshMicrophones,
  onRunMicTest,
  onToggleKeyCapture,
  onToggleControllerCapture,
  onClearControllerBinding,
}: VoiceMicSettingsSectionProps) {
  const backendId = voice?.stt_backend ?? "unavailable";
  const engineLabel = STT_ENGINE_LABELS[backendId] ?? backendId;
  const resolvedModel = voice?.stt_model ? ` · ${voice.stt_model}` : "";
  const liveLevelPct = voice?.input_level_pct ?? 0;

  return (
    <div className="space-y-3 border-t border-[var(--border-subtle)] pt-4">
      <div className="flex items-center justify-between gap-2">
        <h3 className="text-sm font-semibold text-white">Micrófono, Voz y Push-to-Talk</h3>
        <span
          className={`font-mono text-[10px] font-medium ${
            voice?.stt_available ? "text-[#10b981]" : "text-[#f59e0b]"
          }`}
        >
          {engineLabel}
          {resolvedModel}
        </span>
      </div>

      {/* Microphone device selector + gain boost */}
      <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-[1fr_118px]">
        <div>
          <label htmlFor="cfg-mic-device" className="mb-1 block text-[var(--text-secondary)]">
            Micrófono de entrada
          </label>
          <div className="flex gap-1.5">
            <select
              id="cfg-mic-device"
              className="fda-input min-w-0 flex-1"
              value={draft.audio_input_device ?? ""}
              onChange={(e) =>
                onChangeDraft({
                  ...draft,
                  audio_input_device: e.target.value || null,
                })
              }
            >
              <option value="">Predeterminado de Windows</option>
              {microphones.map((mic) => (
                <option key={mic.id} value={mic.name}>
                  {mic.is_default ? `★ ${mic.name}` : mic.name} ({mic.sample_rate_hz / 1000}kHz)
                </option>
              ))}
            </select>
            <button
              type="button"
              disabled={isLoadingMics}
              onClick={onRefreshMicrophones}
              className="btn-base btn-secondary shrink-0 px-2"
              aria-label="Actualizar lista de micrófonos"
              title="Actualizar micrófonos conectados"
            >
              <RefreshCw
                className={`h-3.5 w-3.5 ${isLoadingMics ? "animate-spin" : ""}`}
                strokeWidth={1.75}
              />
            </button>
          </div>
        </div>

        <div>
          <label htmlFor="cfg-mic-gain" className="mb-1 block text-[var(--text-secondary)]">
            Pre-ganancia
          </label>
          <select
            id="cfg-mic-gain"
            className="fda-input tabular"
            value={String(Math.round(draft.mic_gain_boost_db ?? 0))}
            onChange={(e) =>
              onChangeDraft({
                ...draft,
                mic_gain_boost_db: Number(e.target.value) || 0,
              })
            }
          >
            <option value="0">+0 dB (Auto)</option>
            <option value="6">+6 dB (Bajo)</option>
            <option value="12">+12 dB (Muy bajo)</option>
            <option value="18">+18 dB (Máximo)</option>
          </select>
        </div>
      </div>

      {/* Live 3-second microphone & STT diagnostic test */}
      <div className="rounded-[4px] border border-[var(--border-subtle)] bg-[#1f1f1f] p-2.5">
        <div className="flex items-center justify-between gap-2">
          <div className="min-w-0">
            <span className="block font-medium text-white">Prueba de micrófono e interpretación</span>
            <span className="block text-[10px] text-[var(--text-muted)]">
              {isTestingMic
                ? "Habla ahora (ej. «¿Cuánto combustible me queda?» o «Parada con blandos y 30 litros»)…"
                : "Graba 3 s, mide señal dBFS y verifica transcripción + intención."}
            </span>
          </div>
          <button
            type="button"
            disabled={isTestingMic}
            onClick={onRunMicTest}
            className={`btn-base shrink-0 px-2.5 py-1.5 text-xs ${
              isTestingMic ? "btn-primary" : "btn-secondary"
            }`}
          >
            {isTestingMic ? (
              <RefreshCw className="h-3.5 w-3.5 animate-spin" strokeWidth={1.75} />
            ) : (
              <Mic className="h-3.5 w-3.5" strokeWidth={1.75} />
            )}
            <span>{isTestingMic ? "Escuchando 3 s…" : "Probar voz"}</span>
          </button>
        </div>

        {(isTestingMic || voice?.is_listening) ? (
          <div className="mt-2 space-y-1">
            <div className="flex justify-between font-mono text-[10px] text-[var(--text-secondary)] tabular">
              <span>Nivel entrada en vivo</span>
              <span>{liveLevelPct}%</span>
            </div>
            <div className="h-1.5 w-full overflow-hidden rounded-full bg-[#0b0b0b]">
              <div
                className="h-full bg-[#10b981] transition-[width] duration-75 ease-out"
                style={{ width: `${Math.max(3, liveLevelPct)}%` }}
              />
            </div>
          </div>
        ) : null}

        {micTestError ? (
          <p className="mt-2 text-[11px] text-[#fca5a5]">{micTestError}</p>
        ) : null}

        {micTestResult ? (
          <div className="mt-2.5 space-y-1.5 border-t border-[var(--border-subtle)] pt-2 text-[11px]">
            <div className="flex items-center justify-between gap-2">
              <span className="flex items-center gap-1.5 font-semibold text-white">
                {micTestResult.succeeded ? (
                  <CheckCircle2 className="h-3.5 w-3.5 text-[#10b981]" strokeWidth={1.75} />
                ) : (
                  <TriangleAlert className="h-3.5 w-3.5 text-[#f59e0b]" strokeWidth={1.75} />
                )}
                <span className="truncate">{micTestResult.device_name}</span>
              </span>
              <span className="shrink-0 font-mono text-[10px] text-[var(--text-secondary)] tabular">
                Pico {micTestResult.peak_db.toFixed(0)} dBFS · {micTestResult.inference_latency_ms} ms
              </span>
            </div>

            {micTestResult.transcript ? (
              <div className="rounded bg-[#121212] px-2 py-1.5">
                <p className="text-white">
                  «<span className="font-medium">{micTestResult.transcript}</span>»
                </p>
                <p className="mt-0.5 font-mono text-[10px] text-[#10b981] tabular">
                  Intención: {micTestResult.matched_intent} ({Math.round(micTestResult.intent_confidence * 100)}%)
                </p>
                {micTestResult.engineer_preview_reply ? (
                  <p className="mt-0.5 text-[10px] text-[var(--text-secondary)]">
                    Respuesta: {micTestResult.engineer_preview_reply}
                  </p>
                ) : null}
              </div>
            ) : null}

            <p className="text-[10px] text-[var(--text-secondary)]">{micTestResult.advice}</p>
          </div>
        ) : null}
      </div>

      {/* Keyboard + Steering wheel Push-to-Talk bindings */}
      <div className="grid grid-cols-2 gap-3">
        <div>
          <label htmlFor="cfg-ptt" className="mb-1 block text-[var(--text-secondary)]">
            Tecla Push-to-Talk
          </label>
          <button
            id="cfg-ptt"
            type="button"
            aria-pressed={isCapturingKey}
            onClick={onToggleKeyCapture}
            className={`btn-base w-full justify-between px-2.5 py-2 text-xs ${
              isCapturingKey ? "btn-primary" : "btn-secondary"
            }`}
          >
            <span className="font-mono tabular">
              {isCapturingKey ? "Pulsa una tecla…" : draft.ptt_hotkey.toUpperCase()}
            </span>
            <Keyboard className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          </button>
          <p className="mt-1 text-[10px] leading-snug text-[var(--text-muted)]">
            {isCapturingKey
              ? "Admite Ctrl/Alt/Shift + tecla. Esc cancela."
              : isTypingKey(draft.ptt_hotkey)
                ? "Aviso: esa tecla dejará de escribirse en otras apps."
                : "Funciona en paralelo con el botón del volante."}
          </p>
        </div>

        <div>
          <label htmlFor="cfg-ptt-wheel" className="mb-1 block text-[var(--text-secondary)]">
            Botón de volante / mando
          </label>
          <div className="flex gap-1.5">
            <button
              id="cfg-ptt-wheel"
              type="button"
              aria-pressed={isCapturingController}
              onClick={onToggleControllerCapture}
              className={`btn-base min-w-0 flex-1 justify-between px-2.5 py-2 text-xs ${
                isCapturingController ? "btn-primary" : "btn-secondary"
              }`}
            >
              <span className="truncate font-mono">
                {isCapturingController
                  ? "Pulsa un botón…"
                  : draft.ptt_controller_button
                    ? formatControllerBinding(draft.ptt_controller_button)
                    : "Asignar botón"}
              </span>
              <Gamepad2 className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
            </button>
            {draft.ptt_controller_button ? (
              <button
                type="button"
                onClick={onClearControllerBinding}
                className="btn-base btn-secondary shrink-0 px-2 py-2 text-[11px]"
                title="Quitar botón de volante o mando"
              >
                Quitar
              </button>
            ) : null}
          </div>
          <p className="mt-1 text-[10px] leading-snug text-[var(--text-muted)]">
            {isCapturingController
              ? "Pulsa cualquier botón del volante o mando. Esc cancela."
              : controllerCaptureMsg
                ? controllerCaptureMsg
                : draft.ptt_controller_button
                  ? `Asignado: ${formatControllerBinding(draft.ptt_controller_button)}`
                  : "Sin asignar. Captura directa de volante o mando."}
          </p>
        </div>
      </div>

      {/* STT Model & TTS Engine */}
      <div className="grid grid-cols-2 gap-3">
        <div>
          <label htmlFor="cfg-whisper" className="mb-1 block text-[var(--text-secondary)]">
            Modelo Whisper local
          </label>
          <select
            id="cfg-whisper"
            className="fda-input"
            value={draft.stt_model}
            onChange={(e) =>
              onChangeDraft({
                ...draft,
                stt_model: e.target.value as AppSettings["stt_model"],
              })
            }
          >
            <option value="auto">auto (Small Q5 recomendado)</option>
            <option value="small">small (máxima precisión)</option>
            <option value="base">base (ligero)</option>
            <option value="tiny">tiny (mínimo consumo)</option>
          </select>
        </div>
        <div>
          <label htmlFor="cfg-tts" className="mb-1 block text-[var(--text-secondary)]">
            Motor de voz (TTS español)
          </label>
          <select
            id="cfg-tts"
            className="fda-input"
            value={draft.tts_backend}
            onChange={(e) =>
              onChangeDraft({
                ...draft,
                tts_backend: e.target.value as AppSettings["tts_backend"],
              })
            }
          >
            <option value="auto">Automático (Piper → Windows SAPI)</option>
            <option value="piper">Solo Piper ONNX local</option>
            <option value="sapi">Solo Windows SAPI</option>
            <option value="disabled">Desactivado</option>
          </select>
        </div>
      </div>
    </div>
  );
}
