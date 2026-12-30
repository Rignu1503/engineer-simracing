import {
  CheckCircle2,
  Flag,
  Layers,
  SlidersHorizontal,
  Sparkles,
  Trophy,
} from "lucide-react";
import { memo } from "react";
import type {
  AcSetupFileInfo,
  CarTrackGroupSummary,
  SessionKindFilter,
} from "../../types/engineer";
import { formatLapTime, formatTrackName } from "../../utils/formatters";

export function makeCarTrackKey(
  carModel: string,
  trackName: string,
  trackConfig: string,
): string {
  return `${carModel.trim().toLowerCase()}::${trackName.trim().toLowerCase()}::${(
    trackConfig ?? ""
  )
    .trim()
    .toLowerCase()}`;
}

interface CarTrackBenchmarkBarProps {
  groups: CarTrackGroupSummary[];
  selectedGroupKey: string;
  onSelectGroupKey: (key: string) => void;
  sessionKindFilter: SessionKindFilter;
  onChangeSessionKindFilter: (filter: SessionKindFilter) => void;
  activeSummary: CarTrackGroupSummary | null;
  activeDetectedSetup: AcSetupFileInfo | null;
  pinnedBaseSetupName: string | null;
  setupLeaderboardCount: number;
  isSetupPanelOpen: boolean;
  onToggleSetupPanel: () => void;
  onLoadBestLap: (lapId: number) => void;
  onCompareTheoretical: () => void;
  canCompareTheoretical: boolean;
}

const SESSION_FILTER_OPTIONS: ReadonlyArray<{
  id: SessionKindFilter;
  label: string;
}> = [
  { id: "ALL", label: "Todas" },
  { id: "PRACTICE", label: "Práctica / Qualy" },
  { id: "RACE", label: "Carrera" },
];

export const CarTrackBenchmarkBar = memo(function CarTrackBenchmarkBar({
  groups,
  selectedGroupKey,
  onSelectGroupKey,
  sessionKindFilter,
  onChangeSessionKindFilter,
  activeSummary,
  activeDetectedSetup,
  pinnedBaseSetupName,
  setupLeaderboardCount,
  isSetupPanelOpen,
  onToggleSetupPanel,
  onLoadBestLap,
  onCompareTheoretical,
  canCompareTheoretical,
}: CarTrackBenchmarkBarProps) {
  if (groups.length === 0 && !activeSummary) {
    return null;
  }

  const summary = activeSummary ?? groups[0] ?? null;

  return (
    <section
      aria-label="Base histórica por auto y circuito"
      data-testid="car-track-benchmark-bar"
      className="fda-panel flex flex-col gap-3 p-3"
    >
      {/* Top Row: Unified Car+Track Selector, Practice/Race Filter & Setup Value Toggle */}
      <div className="flex flex-wrap items-end justify-between gap-2.5">
        <div className="min-w-[240px] flex-1">
          <label
            htmlFor="an-car-track-group"
            className="mb-1 block text-[11px] text-[#A8A8A8]"
          >
            Historial por Auto y Circuito
          </label>
          <select
            id="an-car-track-group"
            className="fda-input font-medium"
            value={selectedGroupKey}
            onChange={(e) => onSelectGroupKey(e.target.value)}
          >
            {groups.map((g) => {
              const key = makeCarTrackKey(g.car_model, g.track_name, g.track_config);
              const cfgSuffix = g.track_config ? ` (${g.track_config})` : "";
              return (
                <option key={key} value={key}>
                  {g.car_model} · {formatTrackName(g.track_name)}
                  {cfgSuffix} — {g.total_sessions} ses. · {g.valid_lap_count} vtas limpias
                </option>
              );
            })}
          </select>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <div
            role="group"
            aria-label="Filtrar sesiones por tipo"
            className="inline-flex items-center rounded-[4px] border border-[rgb(255_255_255/10%)] bg-[#0E1014] p-0.5"
          >
            {SESSION_FILTER_OPTIONS.map((opt) => {
              const isActive = sessionKindFilter === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() => onChangeSessionKindFilter(opt.id)}
                  aria-pressed={isActive}
                  className={`btn-base px-2.5 py-1 text-xs ${
                    isActive
                      ? "bg-[#E10600] text-white"
                      : "text-[#A8A8A8] hover:text-white"
                  }`}
                >
                  {opt.label}
                </button>
              );
            })}
          </div>

          <button
            type="button"
            onClick={onToggleSetupPanel}
            aria-expanded={isSetupPanelOpen}
            data-testid="toggle-setup-value-btn"
            className={`btn-base gap-1.5 px-3 py-1.5 text-xs ${
              isSetupPanelOpen ? "btn-primary" : "btn-secondary"
            }`}
          >
            <SlidersHorizontal className="h-3.5 w-3.5" strokeWidth={1.6} />
            <span>Valor y Validación de Setups</span>
            <span className="rounded bg-black/35 px-1.5 py-0.2 font-mono text-[11px] tabular">
              {setupLeaderboardCount}
            </span>
          </button>
        </div>
      </div>

      {/* Bottom Row: 4-Column Single-Row Motorsport KPI Strip */}
      {summary ? (
        <div className="grid grid-cols-1 gap-2 sm:grid-cols-2 xl:grid-cols-4">
          {/* 1. Absolute Personal Best */}
          <div className="flex flex-col justify-between gap-1.5 rounded-[4px] border border-[rgb(255_255_255/8%)] bg-[#121316] px-3 py-2">
            <div className="flex items-center justify-between gap-2">
              <span className="inline-flex items-center gap-1.5 text-[11px] text-[#A8A8A8]">
                <Trophy className="h-3.5 w-3.5 text-[#10B981]" strokeWidth={1.6} />
                Mejor Registro (PB)
              </span>
              {summary.best_lap_id !== null ? (
                <button
                  type="button"
                  onClick={() => onLoadBestLap(summary.best_lap_id!)}
                  className="rounded border border-[rgb(255_255_255/12%)] bg-[#1F1F1F] px-1.5 py-0.5 text-[10px] font-medium text-white hover:border-white/25"
                >
                  Cargar PB
                </button>
              ) : null}
            </div>
            <div className="flex items-baseline justify-between gap-2">
              <strong
                data-testid="benchmark-pb-time"
                className="font-mono text-base font-bold text-white tabular"
              >
                {formatLapTime(summary.best_lap_ms)}
              </strong>
              <span className="truncate text-[11px] text-[#A8A8A8]">
                {summary.best_lap_setup_name ?? "Setup sin etiqueta"}
              </span>
            </div>
          </div>

          {/* 2. Practice / Qualy vs Race Split */}
          <div className="flex flex-col justify-between gap-1.5 rounded-[4px] border border-[rgb(255_255_255/8%)] bg-[#121316] px-3 py-2">
            <div className="flex items-center justify-between gap-2 text-[11px] text-[#A8A8A8]">
              <span className="inline-flex items-center gap-1.5">
                <Flag className="h-3.5 w-3.5 text-[#A8A8A8]" strokeWidth={1.6} />
                Práctica vs. Carrera
              </span>
              <span className="font-mono tabular">
                {summary.practice_qualy_sessions} P/Q · {summary.race_sessions} Carr.
              </span>
            </div>
            <div className="grid grid-cols-2 gap-2 font-mono text-xs tabular">
              <div>
                <span className="block font-sans text-[10px] text-[#A8A8A8]">
                  Práctica / Qualy
                </span>
                <strong className="text-white">
                  {formatLapTime(summary.best_practice_lap_ms)}
                </strong>
              </div>
              <div>
                <span className="block font-sans text-[10px] text-[#A8A8A8]">
                  Ritmo Carrera
                </span>
                <strong className="text-white">
                  {formatLapTime(summary.best_race_lap_ms)}
                </strong>
              </div>
            </div>
          </div>

          {/* 3. Historical Theoretical Best & Driving Potential */}
          <div className="flex flex-col justify-between gap-1.5 rounded-[4px] border border-[#38BDF8]/25 bg-[#0A1926]/65 px-3 py-2">
            <div className="flex items-center justify-between gap-2">
              <span className="inline-flex items-center gap-1.5 text-[11px] text-[#7DD3FC]">
                <Sparkles className="h-3.5 w-3.5" strokeWidth={1.6} />
                Mejor Teórico Histórico
              </span>
              {canCompareTheoretical && summary.theoretical_best_ms !== null ? (
                <button
                  type="button"
                  onClick={onCompareTheoretical}
                  className="rounded bg-[#0284C7] px-1.5 py-0.5 text-[10px] font-semibold text-white hover:bg-[#0369A1]"
                >
                  Comparar
                </button>
              ) : null}
            </div>
            <div className="flex items-baseline justify-between gap-2 font-mono tabular">
              <strong
                data-testid="benchmark-theoretical-time"
                className="text-base font-bold text-white"
              >
                {formatLapTime(summary.theoretical_best_ms)}
              </strong>
              {summary.driving_potential_ms !== null &&
              summary.driving_potential_ms > 0 ? (
                <span className="text-[11px] text-[#6EE7B7]">
                  Margen -{(summary.driving_potential_ms / 1000).toFixed(3)} s
                </span>
              ) : (
                <span className="font-sans text-[11px] text-[#A8A8A8]">
                  {summary.valid_lap_count} vtas analizadas
                </span>
              )}
            </div>
          </div>

          {/* 4. Active Setup Validation Summary */}
          <div className="flex flex-col justify-between gap-1.5 rounded-[4px] border border-[rgb(255_255_255/8%)] bg-[#121316] px-3 py-2">
            <div className="flex items-center justify-between gap-2 text-[11px] text-[#A8A8A8]">
              <span className="inline-flex items-center gap-1.5">
                <Layers className="h-3.5 w-3.5 text-[#E10600]" strokeWidth={1.6} />
                Validación de Setup AC
              </span>
              <span className="font-mono tabular">
                {summary.distinct_setup_count} setups
              </span>
            </div>
            <div className="flex items-center justify-between gap-2">
              <div className="min-w-0">
                <strong className="block truncate text-xs font-semibold text-white">
                  {pinnedBaseSetupName
                    ? `Base: ${pinnedBaseSetupName}`
                    : activeDetectedSetup
                      ? activeDetectedSetup.name
                      : "Detección pasiva activa"}
                </strong>
                <span className="block truncate text-[10px] text-[#A8A8A8]">
                  {activeDetectedSetup
                    ? `Detectado en disco (${activeDetectedSetup.parameter_count ?? 0} params)`
                    : "Huella SHA-256 chasis + trim"}
                </span>
              </div>
              {activeDetectedSetup ? (
                <CheckCircle2
                  className="h-4 w-4 shrink-0 text-[#10B981]"
                  strokeWidth={1.75}
                  aria-label="Setup detectado en Assetto Corsa"
                />
              ) : null}
            </div>
          </div>
        </div>
      ) : null}
    </section>
  );
});
