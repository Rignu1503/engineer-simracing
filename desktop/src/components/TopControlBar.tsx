import { Mic, MicOff, RefreshCw, RotateCcw, Settings } from "lucide-react";
import { useState } from "react";
import { engineerApi } from "../services/api";
import {
  useConnectionState,
  useEngineerStore,
  useSimulatorSource,
  useTopBarSessionMeta,
  useVoice,
} from "../state/useEngineerStore";
import { formatSessionLabel, formatTrackName } from "../utils/formatters";

export function TopControlBar() {
  const connectionState = useConnectionState();
  const simulatorSource = useSimulatorSource();
  const sessionMeta = useTopBarSessionMeta();
  const voice = useVoice();
  const setSettingsOpen = useEngineerStore((s) => s.setSettingsOpen);
  const setLastError = useEngineerStore((s) => s.setLastError);
  const applySnapshot = useEngineerStore((s) => s.applySnapshot);

  const [isSwitching, setIsSwitching] = useState(false);

  const handleToggleSource = async () => {
    setIsSwitching(true);
    setLastError(null);
    try {
      const next = simulatorSource === "replay" ? "assetto_corsa" : "replay";
      const snap = await engineerApi.switchSource(next, next === "replay");
      applySnapshot(snap);
    } catch (err) {
      setLastError(err instanceof Error ? err.message : "No se pudo cambiar la fuente.");
    } finally {
      setIsSwitching(false);
    }
  };

  const handlePttDown = async () => {
    setLastError(null);
    try {
      await engineerApi.startPtt();
    } catch (err) {
      setLastError(err instanceof Error ? err.message : "Error activando micrófono.");
    }
  };

  const handlePttUp = async () => {
    try {
      await engineerApi.stopPtt();
    } catch {
      // Errors reported via voice status snapshot
    }
  };

  const statusMeta =
    connectionState === "CONNECTED"
      ? {
          cls: "border-[#10b981]/30 bg-[#10b981]/10 text-[#10b981]",
          dot: "bg-[#10b981]",
          label: "AC1 LIVE",
        }
      : connectionState === "REPLAY"
        ? {
            cls: "border-[#f59e0b]/30 bg-[#f59e0b]/10 text-[#f59e0b]",
            dot: "bg-[#f59e0b]",
            label: "REPLAY",
          }
        : {
            cls: "border-[rgb(255_255_255/12%)] bg-[#1f1f1f] text-[#a8a8a8]",
            dot: "bg-[#e10600]",
            label: "SIN CONEXIÓN",
          };

  const isListening = Boolean(voice?.is_listening);
  const canUseStt = Boolean(voice?.stt_available);
  const hotkeyLabel = voice?.ptt_hotkey.toUpperCase() ?? "F8";
  const controllerLabel = voice?.ptt_controller_label?.trim() || null;
  const pttDisplayLabel = controllerLabel ? `${hotkeyLabel} · ${controllerLabel}` : hotkeyLabel;
  const lapText =
    sessionMeta.totalLaps > 0
      ? `${sessionMeta.completedLaps} / ${sessionMeta.totalLaps}`
      : String(sessionMeta.completedLaps);

  return (
    <header
      data-testid="top-control-bar"
      className="sticky top-0 z-20 flex min-h-[54px] shrink-0 flex-wrap items-center justify-between gap-x-4 gap-y-1 border-b border-[rgb(255_255_255/10%)] bg-[#0b0b0b] px-4 py-1 sm:px-6"
    >
      {/* Left: Official FDA Slanted Vector Mark + Title + Live Badge */}
      <div className="flex min-w-0 items-center gap-3">
        <div
          className="flex shrink-0 items-center gap-2.5"
          aria-label="FDA — Federación De Automovilismo"
        >
          <svg
            aria-hidden="true"
            width="61"
            height="25"
            viewBox="0 0 61 25"
            fill="none"
            className="shrink-0"
          >
            <path fill="#E10600" d="M8 3h4L5 22H1L8 3Z" />
            <path
              fill="#fff"
              d="M15 3h13l-2 5h-7l-1 3h6l-2 4h-6l-3 7H8l7-19Zm15 0h9l4 4-4 11-5 4H23l7-19Zm3 5-3 9h4l3-9h-4Zm17-5h8l-1 19h-5l.3-4h-6L44 22h-6L50 3Zm2 5-3 6h4l.5-6H52Z"
            />
          </svg>
          <span className="hidden text-[10px] leading-[1.08] font-bold tracking-[0.045em] text-[#a8a8a8] sm:inline">
            FEDERACIÓN DE
            <br />
            AUTOMOVILISMO
          </span>
        </div>

        <span className="hidden h-6 w-px bg-[rgb(255_255_255/10%)] sm:inline-block" />

        <h1 className="whitespace-nowrap text-[18px] font-bold tracking-[-0.035em] text-white">
          Race Engineer
        </h1>

        <span
          className={`hidden items-center gap-1.5 whitespace-nowrap rounded border px-2 py-0.5 font-mono text-[11px] font-medium xl:inline-flex ${statusMeta.cls}`}
        >
          <span className={`inline-block h-2 w-2 shrink-0 rounded-full ${statusMeta.dot}`} />
          {statusMeta.label}
        </span>
      </div>

      {/* Center: Compact Live Session Strip */}
      <div className="order-last flex min-h-7 flex-wrap items-center gap-x-2 text-xs text-[#a8a8a8] lg:order-none">
        {sessionMeta.hasTelemetry ? (
          <>
            <span className="max-w-[190px] truncate font-semibold text-white">
              {sessionMeta.carModel}
            </span>
            <span>·</span>
            <span className="max-w-[140px] truncate capitalize">
              {formatTrackName(sessionMeta.trackName)}
            </span>
            <span>·</span>
            <span>{formatSessionLabel(sessionMeta.sessionType)}</span>
            {sessionMeta.position > 0 ? (
              <>
                <span>·</span>
                <span className="font-mono font-semibold text-white">P{sessionMeta.position}</span>
              </>
            ) : null}
            <span>·</span>
            <span className="whitespace-nowrap">
              Vuelta <span className="font-mono text-white">{lapText}</span>
            </span>
            {sessionMeta.isInPitLane ? (
              <span className="rounded border border-[#e10600]/40 bg-[#e10600]/15 px-1.5 py-0.5 font-mono text-[10px] font-semibold text-[#fca5a5]">
                PIT LANE
              </span>
            ) : null}
          </>
        ) : (
          <span className="text-[#949494]">Esperando sesión en pista o Modo Replay</span>
        )}
      </div>

      {/* Right: Unified Controls */}
      <div className="flex shrink-0 items-center gap-1.5 sm:gap-2">
        <button
          type="button"
          onClick={() => void handleToggleSource()}
          disabled={isSwitching}
          aria-pressed={simulatorSource === "replay"}
          className="btn-base btn-secondary min-h-9 px-3 text-xs"
          title="Alternar entre Assetto Corsa real y modo Replay de pruebas"
        >
          {isSwitching ? (
            <RefreshCw className="h-3.5 w-3.5 animate-spin" strokeWidth={1.5} />
          ) : (
            <RotateCcw
              className={`h-3.5 w-3.5 ${simulatorSource === "replay" ? "text-[#f59e0b]" : "text-[#a8a8a8]"}`}
              strokeWidth={1.5}
            />
          )}
          <span>{simulatorSource === "replay" ? "Volver a AC1" : "Modo Replay"}</span>
        </button>

        <button
          type="button"
          onMouseDown={canUseStt ? () => void handlePttDown() : undefined}
          onMouseUp={canUseStt ? () => void handlePttUp() : undefined}
          onMouseLeave={isListening ? () => void handlePttUp() : undefined}
          onTouchStart={canUseStt ? () => void handlePttDown() : undefined}
          onTouchEnd={canUseStt ? () => void handlePttUp() : undefined}
          disabled={!canUseStt}
          aria-keyshortcuts={hotkeyLabel}
          className={`btn-base min-h-9 whitespace-nowrap px-3 text-xs ${
            isListening
              ? "btn-primary"
              : "btn-secondary border-[#8b3834] text-white"
          }`}
          title={
            canUseStt
              ? controllerLabel
                ? `Mantén pulsado para hablar (tecla ${hotkeyLabel} o ${controllerLabel})`
                : `Mantén pulsado para hablar (tecla ${hotkeyLabel})`
              : "Sin reconocedor de voz en español: instala el paquete de voz Español en Windows o añade whisper.cpp"
          }
        >
          {canUseStt ? (
            <Mic className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          ) : (
            <MicOff className="h-3.5 w-3.5 shrink-0 text-[#a8a8a8]" strokeWidth={1.5} />
          )}
          <span className="max-w-[190px] truncate">
            {isListening ? "Escuchando..." : `Radio (${pttDisplayLabel})`}
          </span>
          <span
            className={`inline-block h-2 w-2 shrink-0 rounded-full ${
              isListening ? "bg-white" : canUseStt ? "bg-[#10b981]" : "bg-[#737373]"
            }`}
          />
        </button>

        <button
          type="button"
          onClick={() => setSettingsOpen(true)}
          aria-label="Abrir configuración"
          title="Configuración"
          className="btn-base btn-secondary min-h-9 w-9 px-0 text-[#a8a8a8]"
        >
          <Settings className="h-4 w-4" strokeWidth={1.5} />
        </button>
      </div>
    </header>
  );
}
