import {
  ArrowRight,
  Check,
  FileDiff,
  GitCompareArrows,
  Pin,
  Route,
  ShieldCheck,
  X,
} from "lucide-react";
import { memo, useState } from "react";
import type {
  AcSetupFileInfo,
  SessionRecord,
  SetupDiffReport,
  SetupPerformanceEntry,
} from "../../types/engineer";
import { formatLapTime, formatSessionLabel } from "../../utils/formatters";

interface SetupValueComparisonPanelProps {
  selectedSession: SessionRecord | null;
  setupFiles: AcSetupFileInfo[];
  leaderboard: SetupPerformanceEntry[];
  pinnedBaseChassisHash: string | null;
  diffReport: SetupDiffReport | null;
  isDiffLoading: boolean;
  onPinBaseSetup: (chassisHash: string | null) => void;
  onAssignSessionSetup: (setupHash: string | null, customName: string | null) => void;
  onCompareSetupOnTrack: (targetLapId: number, referenceLapId: number) => void;
  onInspectSetupDiff: (leftChassisHash: string, rightChassisHash: string) => void;
  onClearDiff: () => void;
}

function formatSetupSourceLabel(source?: string | null): string {
  switch (source) {
    case "AUTO_CSP_LAST":
      return "Auto CSP (last.ini)";
    case "AUTO_TRACK_FILE":
      return "Auto Carpeta Circuito";
    case "AUTO_GENERIC_FILE":
      return "Auto Genérico";
    case "SERVER_FIXED":
      return "Servidor Fixed";
    case "MANUAL_ASSIGNED":
      return "Confirmado Piloto";
    default:
      return "Sin verificar";
  }
}

function formatSetupDeltaMs(deltaMs: number, isReference: boolean): {
  text: string;
  className: string;
} {
  if (isReference || deltaMs === 0) {
    return { text: "Referencia", className: "text-[#A8A8A8]" };
  }
  const sign = deltaMs > 0 ? "+" : "";
  return {
    text: `${sign}${(deltaMs / 1000).toFixed(3)} s`,
    className: deltaMs < 0 ? "text-[#10B981] font-semibold" : "text-[#E10600] font-semibold",
  };
}

export const SetupValueComparisonPanel = memo(function SetupValueComparisonPanel({
  selectedSession,
  setupFiles,
  leaderboard,
  pinnedBaseChassisHash,
  diffReport,
  isDiffLoading,
  onPinBaseSetup,
  onAssignSessionSetup,
  onCompareSetupOnTrack,
  onInspectSetupDiff,
  onClearDiff,
}: SetupValueComparisonPanelProps) {
  const [assignHash, setAssignHash] = useState<string>("");
  const [customSetupName, setCustomSetupName] = useState<string>("");

  const referenceEntry: SetupPerformanceEntry | null =
    leaderboard.find((e) => e.is_pinned_base) ?? leaderboard[0] ?? null;

  const handleConfirmSessionSetup = () => {
    if (!selectedSession) return;
    if (!assignHash && !customSetupName.trim()) return;
    onAssignSessionSetup(
      assignHash || null,
      customSetupName.trim() || null,
    );
    setCustomSetupName("");
  };

  return (
    <section
      aria-label="Valor y validación mecánica de setups"
      data-testid="setup-value-panel"
      className="fda-panel flex flex-col gap-3 p-3.5"
    >
      {/* Top Bar: Session Setup Verification & Assignment */}
      <div className="flex flex-wrap items-end justify-between gap-3 border-b border-[rgb(255_255_255/8%)] pb-3">
        <div>
          <h3 className="flex items-center gap-1.5 text-xs font-semibold text-white">
            <ShieldCheck className="h-4 w-4 text-[#10B981]" strokeWidth={1.75} />
            <span>¿Cuánto vale cada setup? · Validación Canónica AC1 (.ini)</span>
          </h3>
          <p className="mt-0.5 text-[11px] text-[#A8A8A8]">
            Huella dual SHA-256: separa geometría/aero (<code className="text-white">chasis</code>)
            de presiones/electrónica (<code className="text-white">trim</code>), ignorando litros de
            combustible.
          </p>
        </div>

        {selectedSession ? (
          <div className="flex flex-wrap items-end gap-2">
            <div>
              <label
                htmlFor="assign-session-setup"
                className="mb-1 block text-[10px] text-[#A8A8A8]"
              >
                Sesión #{selectedSession.id} ({formatSessionLabel(selectedSession.session_type)}):{" "}
                <strong className="text-white">
                  {selectedSession.setup_name ?? "Sin setup asignado"}
                </strong>
              </label>
              <div className="flex flex-wrap items-center gap-1.5">
                {setupFiles.length > 0 ? (
                  <select
                    id="assign-session-setup"
                    className="fda-input min-w-[180px] py-1 text-xs"
                    value={assignHash}
                    onChange={(e) => setAssignHash(e.target.value)}
                  >
                    <option value="">Seleccionar .ini detectado...</option>
                    {setupFiles.map((f) => {
                      const hashVal = f.chassis_hash ?? f.sha256_hash;
                      return (
                        <option key={`${f.path}-${hashVal}`} value={hashVal}>
                          {f.name} ({f.scope ?? "INI"})
                        </option>
                      );
                    })}
                  </select>
                ) : null}
                <input
                  type="text"
                  aria-label="Etiqueta manual de setup para la sesión"
                  placeholder="O etiqueta manual (ej. Qualy v2)"
                  value={customSetupName}
                  onChange={(e) => setCustomSetupName(e.target.value)}
                  className="fda-input w-[185px] py-1 text-xs"
                />
                <button
                  type="button"
                  disabled={!assignHash && !customSetupName.trim()}
                  onClick={handleConfirmSessionSetup}
                  className="btn-base btn-secondary gap-1 px-2.5 py-1 text-xs"
                >
                  <Check className="h-3.5 w-3.5" strokeWidth={1.75} />
                  <span>Asignar a sesión</span>
                </button>
              </div>
            </div>
          </div>
        ) : null}
      </div>

      {/* Setup Value Leaderboard Table */}
      {leaderboard.length === 0 ? (
        <div className="rounded-[4px] border border-[rgb(255_255_255/6%)] bg-[#111215] px-4 py-5 text-center text-xs text-[#A8A8A8]">
          Completa vueltas limpias o asigna un archivo <code className="text-white">.ini</code> a
          una sesión para cuantificar cuánto vale cada setup en tiempo por vuelta, ritmo Top-5 y
          consumo.
        </div>
      ) : (
        <div className="overflow-x-auto">
          <table className="w-full border-collapse text-left text-xs">
            <thead>
              <tr className="border-b border-[rgb(255_255_255/8%)] text-[11px] text-[#A8A8A8]">
                <th className="py-1.5 pr-3 font-medium">Setup</th>
                <th className="px-2 py-1.5 font-medium">Origen</th>
                <th className="px-2 py-1.5 text-right font-medium">Vtas</th>
                <th className="px-2 py-1.5 text-right font-medium">Mejor Vuelta</th>
                <th className="px-2 py-1.5 text-right font-medium">Media Top-5</th>
                <th className="px-2 py-1.5 text-right font-medium">Teórico</th>
                <th className="px-2 py-1.5 text-right font-medium">Consumo</th>
                <th className="px-2 py-1.5 text-right font-medium">Valor vs. Base</th>
                <th className="py-1.5 pl-3 text-right font-medium">Acciones</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[rgb(255_255_255/6%)]">
              {leaderboard.map((entry) => {
                const isRef =
                  referenceEntry !== null &&
                  referenceEntry.chassis_hash === entry.chassis_hash;
                const isPinned =
                  pinnedBaseChassisHash !== null &&
                  pinnedBaseChassisHash === entry.chassis_hash;
                const bestDelta = formatSetupDeltaMs(
                  entry.delta_vs_reference_setup_ms,
                  isRef,
                );

                return (
                  <tr
                    key={`${entry.chassis_hash}-${entry.setup_name}`}
                    className="hover:bg-white/[0.02]"
                  >
                    <td className="py-2 pr-3">
                      <div className="flex items-center gap-1.5">
                        <strong className="font-medium text-white">
                          {entry.setup_name}
                        </strong>
                        {isPinned ? (
                          <span className="rounded border border-[#E10600]/40 bg-[#E10600]/15 px-1.5 py-0.2 text-[10px] font-semibold text-[#FCA5A5]">
                            Base FDA
                          </span>
                        ) : null}
                        {entry.primary_compound ? (
                          <span className="rounded bg-[#1F1F1F] px-1.5 py-0.2 text-[10px] text-[#A8A8A8]">
                            {entry.primary_compound}
                          </span>
                        ) : null}
                      </div>
                    </td>
                    <td className="px-2 py-2 text-[11px] text-[#A8A8A8]">
                      {formatSetupSourceLabel(entry.source_kind)}
                    </td>
                    <td className="px-2 py-2 text-right font-mono text-white tabular">
                      {entry.valid_lap_count}
                    </td>
                    <td className="px-2 py-2 text-right font-mono font-semibold text-white tabular">
                      {formatLapTime(entry.best_lap_ms)}
                    </td>
                    <td className="px-2 py-2 text-right font-mono text-[#D4D4D8] tabular">
                      {formatLapTime(entry.top5_avg_lap_ms)}
                    </td>
                    <td className="px-2 py-2 text-right font-mono text-[#7DD3FC] tabular">
                      {formatLapTime(entry.theoretical_best_ms)}
                    </td>
                    <td className="px-2 py-2 text-right font-mono text-[#D4D4D8] tabular">
                      {entry.avg_fuel_per_lap_liters !== null
                        ? `${entry.avg_fuel_per_lap_liters.toFixed(2)} L`
                        : "--"}
                    </td>
                    <td className="px-2 py-2 text-right font-mono tabular">
                      <span className={bestDelta.className}>{bestDelta.text}</span>
                      {!isRef && entry.pace_delta_vs_reference_ms !== null ? (
                        <span className="block text-[10px] text-[#A8A8A8]">
                          Ritmo {entry.pace_delta_vs_reference_ms > 0 ? "+" : ""}
                          {(entry.pace_delta_vs_reference_ms / 1000).toFixed(3)} s
                        </span>
                      ) : null}
                    </td>
                    <td className="py-2 pl-3 text-right">
                      <div className="inline-flex items-center justify-end gap-1">
                        <button
                          type="button"
                          onClick={() =>
                            onPinBaseSetup(isPinned ? null : entry.chassis_hash)
                          }
                          title={
                            isPinned
                              ? "Quitar como Setup Base FDA"
                              : "Fijar como Setup Base FDA para medir ganancias"
                          }
                          className={`btn-base gap-1 px-2 py-1 text-[11px] ${
                            isPinned
                              ? "border border-[#E10600]/50 bg-[#E10600]/20 text-white"
                              : "btn-secondary"
                          }`}
                        >
                          <Pin className="h-3 w-3" strokeWidth={1.6} />
                          <span>{isPinned ? "Base" : "Fijar Base"}</span>
                        </button>

                        {referenceEntry &&
                        !isRef &&
                        entry.best_lap_id !== referenceEntry.best_lap_id ? (
                          <button
                            type="button"
                            onClick={() =>
                              onCompareSetupOnTrack(
                                entry.best_lap_id,
                                referenceEntry.best_lap_id,
                              )
                            }
                            className="btn-base btn-secondary gap-1 px-2 py-1 text-[11px]"
                            title="Comparar mejor vuelta de este setup contra el Setup Base en 3D y telemetría"
                          >
                            <Route className="h-3 w-3" strokeWidth={1.6} />
                            <span>3D</span>
                          </button>
                        ) : null}

                        {referenceEntry &&
                        !isRef &&
                        !entry.chassis_hash.startsWith("manual:") &&
                        !referenceEntry.chassis_hash.startsWith("manual:") ? (
                          <button
                            type="button"
                            disabled={isDiffLoading}
                            onClick={() =>
                              onInspectSetupDiff(
                                referenceEntry.chassis_hash,
                                entry.chassis_hash,
                              )
                            }
                            className="btn-base btn-secondary gap-1 px-2 py-1 text-[11px]"
                            title="Inspeccionar qué parámetros mecánicos cambiaron en el .ini respecto al Base"
                          >
                            <FileDiff className="h-3 w-3" strokeWidth={1.6} />
                            <span>Diff .ini</span>
                          </button>
                        ) : null}
                      </div>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}

      {/* Mechanical & Trim .ini Diff Inspector */}
      {diffReport ? (
        <div
          data-testid="setup-diff-inspector"
          className="rounded-[4px] border border-[rgb(255_255_255/12%)] bg-[#0E1014] p-3"
        >
          <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-2 text-xs">
              <GitCompareArrows className="h-4 w-4 text-[#38BDF8]" strokeWidth={1.75} />
              <strong className="text-white">{diffReport.left_name}</strong>
              <ArrowRight className="h-3.5 w-3.5 text-[#A8A8A8]" strokeWidth={1.75} />
              <strong className="text-white">{diffReport.right_name}</strong>
              <span className="rounded border border-[rgb(255_255_255/10%)] bg-[#161616] px-2 py-0.5 font-mono text-[11px] text-[#A8A8A8] tabular">
                {diffReport.chassis_changes_count} chasis · {diffReport.trim_changes_count}{" "}
                trim
              </span>
            </div>
            <button
              type="button"
              onClick={onClearDiff}
              aria-label="Cerrar comparador de parámetros de setup"
              className="btn-base btn-ghost p-1 text-[#A8A8A8] hover:text-white"
            >
              <X className="h-3.5 w-3.5" strokeWidth={1.75} />
            </button>
          </div>

          {diffReport.diffs.length === 0 ? (
            <p className="text-xs text-[#10B981]">
              {diffReport.headline} — No hay diferencias mecánicas ni de presiones entre
              ambos archivos.
            </p>
          ) : (
            <div className="max-h-56 overflow-y-auto">
              <table className="w-full border-collapse text-left text-xs">
                <thead>
                  <tr className="border-b border-[rgb(255_255_255/8%)] text-[10px] text-[#A8A8A8]">
                    <th className="py-1 pr-2 font-medium">Categoría</th>
                    <th className="px-2 py-1 font-medium">Parámetro</th>
                    <th className="px-2 py-1 text-right font-medium">
                      {diffReport.left_name}
                    </th>
                    <th className="py-1 pl-2 text-right font-medium">
                      {diffReport.right_name}
                    </th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-[rgb(255_255_255/6%)]">
                  {diffReport.diffs.map((d) => (
                    <tr key={d.key}>
                      <td className="py-1.5 pr-2">
                        <span
                          className={`inline-block rounded px-1.5 py-0.2 text-[10px] font-medium ${
                            d.is_chassis_change
                              ? "bg-[#E10600]/15 text-[#FCA5A5]"
                              : "bg-[#38BDF8]/15 text-[#7DD3FC]"
                          }`}
                        >
                          {d.category}
                        </span>
                      </td>
                      <td className="px-2 py-1.5 text-white">
                        <span>{d.label}</span>
                        <span className="ml-1.5 font-mono text-[10px] text-[#A8A8A8]">
                          [{d.key}]
                        </span>
                      </td>
                      <td className="px-2 py-1.5 text-right font-mono text-[#A8A8A8] tabular">
                        {d.left_value}
                      </td>
                      <td className="py-1.5 pl-2 text-right font-mono font-semibold text-white tabular">
                        {d.right_value}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      ) : null}
    </section>
  );
});
