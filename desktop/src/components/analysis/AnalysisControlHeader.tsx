import {
  Box,
  Columns2,
  Download,
  Map as MapIcon,
  ShieldCheck,
  Sparkles,
  Trash2,
  Upload,
} from "lucide-react";
import { memo, useRef } from "react";
import type {
  AcSetupFileInfo,
  ComparisonRefKind,
  LapComparisonResult,
  ReferenceLapRecord,
  SessionRecord,
  SetupCompatibility,
  StoredLapRecord,
} from "../../types/engineer";
import {
  formatLapTime,
  formatSessionLabel,
  formatTrackName,
} from "../../utils/formatters";
import type { VisualStageMode } from "./useAnalysisSessionData";

interface AnalysisControlHeaderProps {
  sessions: SessionRecord[];
  selectedSessionId: number | null;
  onSelectSessionId: (id: number | null) => void;
  traceLaps: StoredLapRecord[];
  selectedLapId: number | null;
  onSelectLapId: (id: number | null) => void;
  refMode: ComparisonRefKind;
  selectedRefLapId: number | null;
  selectedExternalId: string;
  references: ReferenceLapRecord[];
  onChangeReference: (
    mode: ComparisonRefKind,
    lapId?: number,
    externalId?: string,
  ) => void;
  onDeleteReference: () => void;
  setupFiles: AcSetupFileInfo[];
  selectedSetupHash: string;
  onSelectSetupHash: (hash: string) => void;
  setupLabel: string;
  onChangeSetupLabel: (label: string) => void;
  onExport: () => void;
  onImportFile: (file: File) => void;
  comparison: LapComparisonResult | null;
  stageMode: VisualStageMode;
  onChangeStageMode: (mode: VisualStageMode) => void;
}

function compatibilityBadge(status: SetupCompatibility) {
  switch (status) {
    case "EXACT_SETUP_MATCH":
      return "border-[#10B981]/40 bg-[#10B981]/10 text-[#10B981]";
    case "SAME_CHASSIS_TRIM_MODIFIED":
      return "border-[#38BDF8]/40 bg-[#38BDF8]/10 text-[#7DD3FC]";
    case "SAME_CAR_TRACK_SETUP_UNVERIFIED":
      return "border-[#F59E0B]/40 bg-[#F59E0B]/10 text-[#F59E0B]";
    case "DIFFERENT_SETUP":
    case "CAR_OR_TRACK_MISMATCH":
      return "border-[#E10600]/40 bg-[#E10600]/15 text-[#FCA5A5]";
  }
}

export const AnalysisControlHeader = memo(function AnalysisControlHeader({
  sessions,
  selectedSessionId,
  onSelectSessionId,
  traceLaps,
  selectedLapId,
  onSelectLapId,
  refMode,
  selectedRefLapId,
  selectedExternalId,
  references,
  onChangeReference,
  onDeleteReference,
  setupFiles,
  selectedSetupHash,
  onSelectSetupHash,
  setupLabel,
  onChangeSetupLabel,
  onExport,
  onImportFile,
  comparison,
  stageMode,
  onChangeStageMode,
}: AnalysisControlHeaderProps) {
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const selectValue =
    refMode === "best"
      ? "best"
      : refMode === "theoretical"
        ? "theoretical"
        : refMode === "lap"
          ? `lap:${selectedRefLapId ?? ""}`
          : `ext:${selectedExternalId}`;

  const theo = comparison?.theoretical_best;

  return (
    <div className="flex flex-col gap-2.5">
      {/* Primary Session, Lap, Reference & .fdalap Toolbar */}
      <section className="fda-panel flex flex-wrap items-end gap-2.5 p-3">
        <div className="min-w-[180px] flex-1">
          <label
            htmlFor="an-session"
            className="mb-1 block text-[11px] text-[#A8A8A8]"
          >
            Sesión guardada
          </label>
          <select
            id="an-session"
            className="fda-input"
            value={selectedSessionId ?? ""}
            onChange={(e) =>
              onSelectSessionId(e.target.value ? Number(e.target.value) : null)
            }
          >
            {sessions.length === 0 ? (
              <option value="">Sin sesiones grabadas</option>
            ) : null}
            {sessions.map((s) => (
              <option key={s.id} value={s.id}>
                {s.car_model} · {formatTrackName(s.track_name)} ·{" "}
                {formatSessionLabel(s.session_type)} ({s.lap_count} vtas)
                {s.setup_name ? ` · [${s.setup_name}]` : ""}
              </option>
            ))}
          </select>
        </div>

        <div className="min-w-[145px]">
          <label htmlFor="an-lap" className="mb-1 block text-[11px] text-[#A8A8A8]">
            Vuelta a analizar
          </label>
          <select
            id="an-lap"
            className="fda-input tabular"
            value={selectedLapId ?? ""}
            onChange={(e) =>
              onSelectLapId(e.target.value ? Number(e.target.value) : null)
            }
          >
            {traceLaps.length === 0 && selectedLapId === null ? (
              <option value="">Sin trazadas</option>
            ) : null}
            {selectedLapId !== null &&
            !traceLaps.some((l) => l.id === selectedLapId) ? (
              <option value={selectedLapId}>
                Vta histórica #{selectedLapId}
              </option>
            ) : null}
            {traceLaps.map((l) => (
              <option key={l.id} value={l.id}>
                Vta {l.lap_number} · {formatLapTime(l.lap_time_ms)}
              </option>
            ))}
          </select>
        </div>

        <div className="min-w-[220px] flex-1">
          <label htmlFor="an-ref" className="mb-1 block text-[11px] text-[#A8A8A8]">
            Comparar contra
          </label>
          <div className="flex gap-1.5">
            <select
              id="an-ref"
              className="fda-input"
              value={selectValue}
              onChange={(e) => {
                const v = e.target.value;
                if (v === "best") {
                  onChangeReference("best");
                } else if (v === "theoretical") {
                  onChangeReference("theoretical");
                } else if (v.startsWith("lap:")) {
                  onChangeReference("lap", Number(v.slice(4)));
                } else if (v.startsWith("ext:")) {
                  onChangeReference("external", undefined, v.slice(4));
                }
              }}
            >
              <option value="best">Mi récord personal (coche/circuito)</option>
              <option value="theoretical">
                Mejor teórico (óptimo por segmentos)
              </option>
              {refMode === "lap" &&
              selectedRefLapId !== null &&
              !traceLaps.some((l) => l.id === selectedRefLapId) ? (
                <option value={`lap:${selectedRefLapId}`}>
                  Setup Base · Vta #{selectedRefLapId}
                </option>
              ) : null}
              {traceLaps.map((l) => (
                <option key={`lap:${l.id}`} value={`lap:${l.id}`}>
                  Local · Vta {l.lap_number} ({formatLapTime(l.lap_time_ms)})
                </option>
              ))}
              {references.map((r) => (
                <option key={`ext:${r.id}`} value={`ext:${r.id}`}>
                  Piloto FDA: {r.driver_name} · {formatLapTime(r.lap_time_ms)} (
                  {r.setup_name})
                </option>
              ))}
            </select>
            {refMode === "external" && selectedExternalId ? (
              <button
                type="button"
                onClick={onDeleteReference}
                aria-label="Eliminar referencia importada"
                className="btn-base btn-secondary px-2"
              >
                <Trash2 className="h-3.5 w-3.5 text-[#A8A8A8]" strokeWidth={1.5} />
              </button>
            ) : null}
          </div>
        </div>

        <div className="min-w-[150px]">
          <label
            htmlFor="an-setup"
            className="mb-1 block text-[11px] text-[#A8A8A8]"
          >
            Setup (.ini SHA-256)
          </label>
          {setupFiles.length > 0 ? (
            <select
              id="an-setup"
              className="fda-input"
              value={selectedSetupHash}
              onChange={(e) => onSelectSetupHash(e.target.value)}
            >
              <option value="">Sin verificar</option>
              {setupFiles.map((f) => {
                const hashVal = f.chassis_hash ?? f.sha256_hash;
                return (
                  <option key={`${f.path}-${hashVal}`} value={hashVal}>
                    {f.name}
                  </option>
                );
              })}
            </select>
          ) : (
            <input
              id="an-setup"
              className="fda-input"
              placeholder="Etiqueta setup"
              value={setupLabel}
              onChange={(e) => onChangeSetupLabel(e.target.value)}
            />
          )}
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          <button
            type="button"
            disabled={selectedLapId === null}
            onClick={onExport}
            className="btn-base btn-secondary px-2.5 py-1.5 text-xs"
            title="Exportar vuelta actual para compartir con pilotos FDA (.fdalap)"
          >
            <Download className="h-3.5 w-3.5" strokeWidth={1.5} />
            <span>Exportar</span>
          </button>

          <input
            ref={fileInputRef}
            type="file"
            accept=".fdalap,.json"
            onChange={(e) => {
              const file = e.target.files?.[0];
              e.target.value = "";
              if (file) onImportFile(file);
            }}
            className="hidden"
          />
          <button
            type="button"
            onClick={() => fileInputRef.current?.click()}
            className="btn-base btn-primary px-2.5 py-1.5 text-xs"
            title="Importar vuelta de referencia .fdalap de otro piloto FDA"
          >
            <Upload className="h-3.5 w-3.5" strokeWidth={1.5} />
            <span>Importar .fdalap</span>
          </button>
        </div>
      </section>

      {/* Compatibility, Theoretical Best Stats & Stage Switcher Strip */}
      {comparison ? (
        <div className="flex flex-wrap items-center justify-between gap-2.5 rounded-[4px] border border-[rgb(255_255_255/8%)] bg-[#161616] px-3 py-2 text-xs">
          <div className="flex flex-wrap items-center gap-2">
            <span
              className={`inline-flex items-center gap-1.5 rounded border px-2 py-0.5 text-[11px] font-medium ${compatibilityBadge(
                comparison.compatibility.status,
              )}`}
            >
              <ShieldCheck className="h-3 w-3" strokeWidth={1.75} />
              {comparison.compatibility.headline}
            </span>

            {theo?.available && theo.theoretical_lap_ms != null ? (
              <div
                data-testid="theoretical-best-strip"
                className="inline-flex flex-wrap items-center gap-2 rounded border border-[#38BDF8]/30 bg-[#082438]/60 px-2.5 py-0.5 font-mono text-[11px]"
              >
                <span className="inline-flex items-center gap-1 text-[#7DD3FC]">
                  <Sparkles className="h-3 w-3" strokeWidth={1.75} />
                  Mejor Teórico:{" "}
                  <strong className="text-white">
                    {formatLapTime(theo.theoretical_lap_ms)}
                  </strong>
                </span>
                {theo.potential_gain_vs_target_ms != null &&
                theo.potential_gain_vs_target_ms > 0 ? (
                  <span className="text-[#6EE7B7]">
                    Potencial -{(theo.potential_gain_vs_target_ms / 1000).toFixed(3)} s
                  </span>
                ) : null}
                {refMode !== "theoretical" ? (
                  <button
                    type="button"
                    onClick={() => onChangeReference("theoretical")}
                    className="rounded bg-[#0284C7] px-1.5 py-0.5 font-sans text-[10px] font-bold text-white hover:bg-[#0369A1]"
                  >
                    Comparar
                  </button>
                ) : null}
              </div>
            ) : null}

            {comparison.compatibility.notices.map((n, i) => (
              <span key={i} className="text-[11px] text-[#A8A8A8]">
                {n}
              </span>
            ))}
          </div>

          <div className="flex flex-wrap items-center gap-3">
            <div
              role="group"
              aria-label="Modo de visualización de trazadas"
              className="inline-flex items-center rounded-[4px] border border-[rgb(255_255_255/10%)] bg-[#0E1014] p-0.5"
            >
              <button
                type="button"
                onClick={() => onChangeStageMode("both")}
                aria-pressed={stageMode === "both"}
                className={`btn-base gap-1 px-2 py-0.5 text-[11px] ${
                  stageMode === "both"
                    ? "bg-[#EA580C] text-white"
                    : "text-[#A8A8A8] hover:text-white"
                }`}
              >
                <Columns2 className="h-3 w-3" strokeWidth={1.6} />
                <span>3D + Mapa</span>
              </button>
              <button
                type="button"
                onClick={() => onChangeStageMode("3d")}
                aria-pressed={stageMode === "3d"}
                className={`btn-base gap-1 px-2 py-0.5 text-[11px] ${
                  stageMode === "3d"
                    ? "bg-[#EA580C] text-white"
                    : "text-[#A8A8A8] hover:text-white"
                }`}
              >
                <Box className="h-3 w-3" strokeWidth={1.6} />
                <span>Solo 3D</span>
              </button>
              <button
                type="button"
                onClick={() => onChangeStageMode("2d")}
                aria-pressed={stageMode === "2d"}
                className={`btn-base gap-1 px-2 py-0.5 text-[11px] ${
                  stageMode === "2d"
                    ? "bg-[#EA580C] text-white"
                    : "text-[#A8A8A8] hover:text-white"
                }`}
              >
                <MapIcon className="h-3 w-3" strokeWidth={1.6} />
                <span>Solo 2D</span>
              </button>
            </div>

            <div className="flex items-center gap-3 font-mono text-xs">
              <span className="text-[#A8A8A8]">
                {comparison.target_label}:{" "}
                <strong className="text-white">
                  {formatLapTime(comparison.target_lap_ms)}
                </strong>
              </span>
              <span className="text-[#A8A8A8]">
                Ref:{" "}
                <strong className="text-white">
                  {formatLapTime(comparison.ref_lap_ms)}
                </strong>
              </span>
              <span
                className={`font-bold ${
                  comparison.total_delta_ms > 0
                    ? "text-[#E10600]"
                    : "text-[#10B981]"
                }`}
              >
                {comparison.total_delta_ms >= 0 ? "+" : ""}
                {(comparison.total_delta_ms / 1000).toFixed(3)} s
              </span>
            </div>
          </div>
        </div>
      ) : null}
    </div>
  );
});
