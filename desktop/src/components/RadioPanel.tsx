import { Radio, Send, Volume2, VolumeX } from "lucide-react";
import { memo, useEffect, useRef, useState } from "react";
import { engineerApi } from "../services/api";
import {
  useEngineerStore,
  useRadioLog,
  useSimulatorSource,
  useVoice,
} from "../state/useEngineerStore";
import type { RadioMessage } from "../types/engineer";
import { formatTimeClock } from "../utils/formatters";

const QUICK_PROMPTS: ReadonlyArray<{ label: string; text: string }> = [
  { label: "Combustible", text: "¿Cuánto combustible me queda?" },
  { label: "Vueltas", text: "¿Cuántas vueltas puedo hacer?" },
  { label: "Boxes", text: "¿Cuándo recomiendas entrar a boxes?" },
  { label: "Ritmo", text: "¿Cómo está mi ritmo?" },
];

const RadioLogRow = memo(function RadioLogRow({ msg }: { msg: RadioMessage }) {
  const isEngineer = msg.category === "ENGINEER_REPLY";
  const isAlert = msg.category === "ALERT";
  const isCommand = msg.category === "COMMAND";
  const isQuery = msg.category === "QUERY";

  const author = isEngineer ? "Ingeniero FDA" : isAlert ? "Alerta FDA" : isCommand || isQuery ? "Piloto" : "Sistema";
  const subtitle = isCommand ? "Orden" : isQuery ? "Consulta" : null;
  const borderClass = isAlert
    ? "border-l-[#e10600]"
    : isEngineer
      ? "border-l-[#8b0000]"
      : isCommand || isQuery
        ? "border-l-white/70"
        : "border-l-[#525252]";

  return (
    <div className={`rounded-r-[4px] border-l-2 bg-[#1f1f1f] px-2.5 py-1.5 text-xs ${borderClass}`}>
      <div className="flex items-center justify-between gap-2 text-[11px]">
        <span className="flex items-center gap-1.5">
          <strong className="font-semibold text-white">{author}</strong>
          {subtitle ? <span className="text-[#a8a8a8]">{subtitle}</span> : null}
        </span>
        <span className="tabular text-[#a8a8a8]">{formatTimeClock(msg.timestamp_ms)}</span>
      </div>
      <p className="mt-0.5 leading-snug text-[#e5e5e5]">{msg.text}</p>
    </div>
  );
});

export function RadioPanel() {
  const radioLog = useRadioLog();
  const voice = useVoice();
  const settings = useEngineerStore((s) => s.settings);
  const simulatorSource = useSimulatorSource();
  const setSettings = useEngineerStore((s) => s.setSettings);
  const setLastError = useEngineerStore((s) => s.setLastError);

  const [inputText, setInputText] = useState("");
  const [isSending, setIsSending] = useState(false);
  const feedRef = useRef<HTMLDivElement | null>(null);
  const isPinnedToBottomRef = useRef(true);

  useEffect(() => {
    const el = feedRef.current;
    if (el && isPinnedToBottomRef.current) {
      el.scrollTop = el.scrollHeight;
    }
  }, [radioLog.length]);

  const handleFeedScroll = () => {
    const el = feedRef.current;
    if (!el) return;
    isPinnedToBottomRef.current = el.scrollHeight - el.scrollTop - el.clientHeight <= 24;
  };

  const submitMessage = async (text: string) => {
    const trimmed = text.trim();
    if (!trimmed) return;
    setIsSending(true);
    setLastError(null);
    try {
      await engineerApi.sendMessage(trimmed, "TEXT");
      setInputText("");
    } catch (err) {
      setLastError(err instanceof Error ? err.message : "No se pudo enviar la instrucción.");
    } finally {
      setIsSending(false);
    }
  };

  const toggleMute = async () => {
    if (!settings) return;
    try {
      const updated = await engineerApi.updateConfig({
        ...settings,
        simulator_source: simulatorSource,
        tts_muted: !settings.tts_muted,
      });
      setSettings(updated);
    } catch (err) {
      setLastError(err instanceof Error ? err.message : "No se pudo cambiar audio.");
    }
  };

  const isMuted = Boolean(voice?.is_muted ?? settings?.tts_muted);

  const voiceStatusLabel =
    voice?.tts_backend === "unavailable" || voice?.tts_backend === "disabled"
      ? { text: "Sin TTS", cls: "text-[#949494]", dot: "bg-[#737373]" }
      : isMuted
        ? { text: "Silenciada", cls: "text-[#a8a8a8]", dot: "bg-[#a8a8a8]" }
        : voice?.is_speaking
          ? { text: "Hablando...", cls: "text-[#e10600]", dot: "bg-[#e10600]" }
          : { text: "Voz activa", cls: "text-[#10b981]", dot: "bg-[#10b981]" };

  return (
    <section
      data-testid="radio-panel"
      className="fda-panel flex min-h-[240px] flex-1 flex-col overflow-hidden"
      aria-label="Radio del Ingeniero"
    >
      <header className="flex min-h-11 shrink-0 items-center justify-between gap-2 border-b border-[rgb(255_255_255/10%)] px-4 py-1.5 sm:px-[18px]">
        <h2 className="flex shrink-0 items-center gap-2.5 text-[15px] leading-tight font-bold text-white">
          <Radio className="h-4 w-4 text-[#a8a8a8]" strokeWidth={1.5} />
          Radio del Ingeniero
        </h2>

        <div className="flex min-w-0 items-center gap-2">
          {voice?.ptt_hotkey ? (
            <span
              className="hidden max-w-[155px] truncate rounded border border-[rgb(255_255_255/10%)] bg-[#1f1f1f] px-1.5 py-0.5 font-mono text-[10px] text-[#a8a8a8] sm:inline-block"
              title={
                voice.ptt_controller_label
                  ? `${voice.ptt_hotkey.toUpperCase()} · ${voice.ptt_controller_label}`
                  : voice.ptt_hotkey.toUpperCase()
              }
            >
              {voice.ptt_controller_label
                ? `${voice.ptt_hotkey.toUpperCase()} · ${voice.ptt_controller_label}`
                : voice.ptt_hotkey.toUpperCase()}
            </span>
          ) : null}
          <span className={`inline-flex shrink-0 items-center gap-1.5 text-xs font-medium ${voiceStatusLabel.cls}`}>
            <span className={`h-1.5 w-1.5 rounded-full ${voiceStatusLabel.dot}`} />
            {voiceStatusLabel.text}
          </span>
          <button
            type="button"
            disabled={settings === null}
            onClick={() => void toggleMute()}
            className="btn-base btn-secondary min-h-8 w-8 px-0 text-[#a8a8a8]"
            aria-label={isMuted ? "Activar voz" : "Silenciar voz"}
            title={isMuted ? "Activar voz" : "Silenciar voz"}
          >
            {isMuted ? (
              <VolumeX className="h-3.5 w-3.5" strokeWidth={1.5} />
            ) : (
              <Volume2 className="h-3.5 w-3.5" strokeWidth={1.5} />
            )}
          </button>
        </div>
      </header>

      <div className="flex flex-1 min-h-0 flex-col gap-2 px-4 py-2.5 sm:px-[18px]">
        {/* Message Feed (strictly internal scrolling) */}
        <div
          ref={feedRef}
          onScroll={handleFeedScroll}
          role="log"
          aria-live="polite"
          className="flex-1 min-h-[100px] space-y-1.5 overflow-y-auto pr-1"
        >
          {radioLog.length === 0 ? (
            <div className="rounded-[4px] border border-dashed border-[rgb(255_255_255/12%)] p-3 text-xs text-[#a8a8a8]">
              Sin mensajes aún. Pregunta por combustible, vueltas restantes, ritmo o prepara una parada.
            </div>
          ) : (
            radioLog.map((msg) => <RadioLogRow key={msg.id} msg={msg} />)
          )}
        </div>

        {/* Live mic status + real-time level meter / last STT error (never hidden from the pilot) */}
        {voice?.is_listening ? (
          <div
            role="status"
            className="shrink-0 space-y-1 rounded-[4px] border border-[#e10600]/40 bg-[#e10600]/10 px-2.5 py-1.5 text-[11px] font-medium text-white"
          >
            <div className="flex items-center justify-between gap-2">
              <span className="truncate">
                {voice.ptt_controller_label
                  ? `Escuchando… suelta ${voice.ptt_hotkey.toUpperCase()} o ${voice.ptt_controller_label} para enviar.`
                  : `Escuchando… suelta la tecla ${voice.ptt_hotkey.toUpperCase()} para enviar.`}
              </span>
              <span className="shrink-0 font-mono text-[10px] text-[#fca5a5] tabular">
                {voice.input_level_pct ?? 0}%
              </span>
            </div>
            <div className="h-1 w-full overflow-hidden rounded-full bg-black/50">
              <div
                className="h-full bg-[#10b981] transition-[width] duration-75 ease-out"
                style={{ width: `${Math.max(4, voice.input_level_pct ?? 0)}%` }}
              />
            </div>
          </div>
        ) : voice?.last_error ? (
          <p
            role="status"
            className="shrink-0 rounded-[4px] border border-[#f59e0b]/40 bg-[#f59e0b]/10 px-2.5 py-1 text-[11px] text-[#f59e0b]"
          >
            {voice.last_error}
          </p>
        ) : null}

        {/* 4 Quick Chips */}
        <div className="grid shrink-0 grid-cols-4 gap-1.5">
          {QUICK_PROMPTS.map((chip) => (
            <button
              key={chip.label}
              type="button"
              disabled={isSending}
              onClick={() => void submitMessage(chip.text)}
              className="btn-base btn-secondary min-h-8 bg-[#1f1f1f] px-2 text-xs font-medium"
            >
              {chip.label}
            </button>
          ))}
        </div>

        {/* Input Form */}
        <form
          className="flex shrink-0 gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            void submitMessage(inputText);
          }}
        >
          <input
            type="text"
            value={inputText}
            onChange={(e) => setInputText(e.target.value)}
            placeholder="Escribe una orden o consulta…"
            aria-label="Instrucción para el ingeniero"
            className="fda-input min-h-10 bg-[#0b0b0b]"
          />
          <button
            type="submit"
            disabled={isSending || inputText.trim().length === 0}
            className="btn-base btn-primary min-h-10 min-w-10 px-0"
            aria-label="Enviar mensaje"
          >
            <Send className="h-4 w-4" strokeWidth={1.75} />
          </button>
        </form>
      </div>
    </section>
  );
}
