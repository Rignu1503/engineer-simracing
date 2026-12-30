import { AlertCircle, Flag, Gauge, Layers, Route, Shield, X } from "lucide-react";
import { useEffect, useState } from "react";
import { AnalysisWorkspace } from "./components/analysis/AnalysisWorkspace";
import { FuelStrategyPanel } from "./components/FuelStrategyPanel";
import { PitStopPanel } from "./components/PitStopPanel";
import { RadioPanel } from "./components/RadioPanel";
import { SettingsDrawer } from "./components/SettingsDrawer";
import { StrategyWorkspace } from "./components/strategy/StrategyWorkspace";
import { TelemetryStrip } from "./components/TelemetryStrip";
import { TopControlBar } from "./components/TopControlBar";
import { TyresConditionsPanel } from "./components/TyresConditionsPanel";
import { engineerApi } from "./services/api";
import { connectEngineerEventStream } from "./services/telemetryStream";
import { useConnectionState, useEngineerStore } from "./state/useEngineerStore";

export function App() {
  const backendOnline = useEngineerStore((s) => s.backendOnline);
  const lastError = useEngineerStore((s) => s.lastError);
  const setLastError = useEngineerStore((s) => s.setLastError);
  const setBackendOnline = useEngineerStore((s) => s.setBackendOnline);
  const setSettings = useEngineerStore((s) => s.setSettings);
  const applySnapshot = useEngineerStore((s) => s.applySnapshot);
  const connectionState = useConnectionState();
  const liveCorner = useEngineerStore((s) => s.snapshot?.live_corner_feedback ?? null);
  const [activeTab, setActiveTab] = useState<"live" | "strategy" | "analysis">("live");

  useEffect(() => {
    let isCancelled = false;
    engineerApi
      .getConfig()
      .then((cfg) => {
        if (!isCancelled) setSettings(cfg);
      })
      .catch(() => {
        // Event stream status will reflect backend connectivity
      });

    const disposeStream = connectEngineerEventStream(applySnapshot, setBackendOnline);
    return () => {
      isCancelled = true;
      disposeStream();
    };
  }, [applySnapshot, setBackendOnline, setSettings]);

  const sessionPill =
    connectionState === "CONNECTED"
      ? {
          text: "En carrera",
          cls: "border-[#10b981]/30 bg-[#10b981]/10 text-[#10b981]",
          dot: "bg-[#10b981]",
          source: "Assetto Corsa · Telemetría en vivo",
        }
      : {
          text: "En espera",
          cls: "border-[rgb(255_255_255/12%)] bg-[#1f1f1f] text-[#a8a8a8]",
          dot: "bg-[#a8a8a8]",
          source: "Assetto Corsa · Sin conexión",
        };

  return (
    <div className="flex min-h-screen flex-col border-t-2 border-[#e10600] bg-[#0b0b0b] text-white">
      <TopControlBar />

      <main className="mx-auto flex w-full max-w-[1640px] flex-1 flex-col gap-3 px-4 pt-2.5 pb-5 sm:px-6">
        {!backendOnline ? (
          <div
            data-testid="offline-banner"
            role="status"
            className="flex shrink-0 items-center gap-2 rounded-[4px] border border-[#e10600]/40 bg-[#e10600]/10 px-3 py-1.5 text-xs text-white"
          >
            <AlertCircle className="h-3.5 w-3.5 shrink-0 text-[#e10600]" strokeWidth={1.75} />
            <span className="truncate">
              Reconectando con el servicio local de FDA Race Engineer...
            </span>
          </div>
        ) : null}

        {lastError ? (
          <div
            data-testid="error-banner"
            role="alert"
            className="flex shrink-0 items-center justify-between gap-2 rounded-[4px] border border-[#e10600]/50 bg-[#8b0000]/25 px-3 py-1.5 text-xs text-white"
          >
            <span className="min-w-0 truncate">{lastError}</span>
            <button
              type="button"
              onClick={() => setLastError(null)}
              aria-label="Cerrar error"
              className="btn-base btn-ghost shrink-0 p-1"
            >
              <X className="h-3.5 w-3.5" strokeWidth={1.75} />
            </button>
          </div>
        ) : null}

        {/* Subheader matching Figma Make + View Switcher */}
        <div className="flex shrink-0 flex-wrap items-center justify-between gap-x-4 gap-y-1.5">
          <div className="flex flex-wrap items-center gap-2.5">
            <div
              role="tablist"
              aria-label="Vista principal"
              className="inline-flex items-center rounded-[4px] border border-[rgb(255_255_255/10%)] bg-[#161616] p-0.5"
            >
              <button
                type="button"
                role="tab"
                aria-selected={activeTab === "live"}
                onClick={() => setActiveTab("live")}
                className={`btn-base gap-1.5 px-2.5 py-1 text-xs ${
                  activeTab === "live"
                    ? "bg-[#E10600] text-white"
                    : "text-[#A8A8A8] hover:text-white"
                }`}
              >
                <Gauge className="h-3.5 w-3.5" strokeWidth={1.5} />
                <span>En Pista</span>
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={activeTab === "strategy"}
                onClick={() => setActiveTab("strategy")}
                className={`btn-base gap-1.5 px-2.5 py-1 text-xs ${
                  activeTab === "strategy"
                    ? "bg-[#E10600] text-white"
                    : "text-[#A8A8A8] hover:text-white"
                }`}
              >
                <Layers className="h-3.5 w-3.5" strokeWidth={1.5} />
                <span>Estrategia</span>
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={activeTab === "analysis"}
                onClick={() => setActiveTab("analysis")}
                className={`btn-base gap-1.5 px-2.5 py-1 text-xs ${
                  activeTab === "analysis"
                    ? "bg-[#E10600] text-white"
                    : "text-[#A8A8A8] hover:text-white"
                }`}
              >
                <Route className="h-3.5 w-3.5" strokeWidth={1.5} />
                <span>Análisis y Trazadas</span>
              </button>
            </div>

            <span
              className={`inline-flex items-center gap-1.5 rounded border px-2 py-0.5 text-[11px] font-medium ${sessionPill.cls}`}
            >
              <span className={`inline-block h-1.5 w-1.5 rounded-full ${sessionPill.dot}`} />
              {sessionPill.text}
            </span>

            {liveCorner && activeTab === "live" ? (
              <span className="hidden items-center gap-2 rounded border border-[rgb(255_255_255/10%)] bg-[#1F1F1F] px-2 py-0.5 font-mono text-[11px] text-[#A8A8A8] xl:inline-flex">
                <strong className="text-white">{liveCorner.next_corner_label}</strong>
                <span>{liveCorner.meters_to_apex.toFixed(0)} m</span>
                {liveCorner.delta_vs_ref_ms !== null ? (
                  <span
                    className={
                      liveCorner.delta_vs_ref_ms > 0 ? "text-[#E10600]" : "text-[#10B981]"
                    }
                  >
                    {liveCorner.delta_vs_ref_ms >= 0 ? "+" : ""}
                    {(liveCorner.delta_vs_ref_ms / 1000).toFixed(2)} s
                  </span>
                ) : null}
              </span>
            ) : null}
          </div>

          <div className="flex items-center gap-1.5 text-xs text-[#a8a8a8]">
            <Flag className="h-3.5 w-3.5 text-[#a8a8a8]" strokeWidth={1.5} />
            <span>{sessionPill.source}</span>
          </div>
        </div>

        {activeTab === "live" ? (
          <>
            <TelemetryStrip />

            {/* Asymmetric 2-column pit-wall grid with natural page scroll + internal chat scroll */}
            <div className="grid items-start gap-3 lg:grid-cols-[minmax(0,1.63fr)_minmax(0,1fr)]">
              <div className="flex min-w-0 flex-col gap-3">
                <FuelStrategyPanel />
                <TyresConditionsPanel />
              </div>

              <div className="flex min-w-0 flex-col gap-3">
                <PitStopPanel />
                <RadioPanel />
              </div>
            </div>
          </>
        ) : activeTab === "strategy" ? (
          <StrategyWorkspace onNavigateToLive={() => setActiveTab("live")} />
        ) : (
          <AnalysisWorkspace />
        )}
      </main>

      {/* Compact Official FDA Footer */}
      <footer className="flex min-h-8 shrink-0 flex-wrap items-center justify-between gap-x-4 border-t border-[rgb(255_255_255/10%)] px-4 text-[11px] font-medium tracking-[0.055em] text-[#a8a8a8] sm:px-6">
        <span className="flex items-center gap-1.5">
          <Shield className="h-3.5 w-3.5 text-[#a8a8a8]" strokeWidth={1.5} />
          USO EXCLUSIVO FDA
        </span>
        <span className="flex items-center gap-1.5 font-mono">
          <span
            className={`inline-block h-1.5 w-1.5 rounded-full ${
              backendOnline ? "bg-[#10b981]" : "bg-[#e10600]"
            }`}
          />
          {backendOnline ? "SISTEMAS NOMINALES · FDA / RE 01" : "RECONECTANDO · FDA / RE 01"}
        </span>
      </footer>

      <SettingsDrawer />
    </div>
  );
}

export default App;
