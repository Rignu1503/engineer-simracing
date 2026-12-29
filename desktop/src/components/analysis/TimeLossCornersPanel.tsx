import { AlertTriangle, Split, TrendingDown } from "lucide-react";
import { memo, useState } from "react";
import type {
  CornerLossInsight,
  HandlingBalance,
  TrackSegmentAnalysis,
} from "../../types/engineer";
import { formatLapTime } from "../../utils/formatters";

interface TimeLossCornersPanelProps {
  corners: CornerLossInsight[];
  segments?: TrackSegmentAnalysis[];
  selectedCornerIndex: number | null;
  isolatedSegmentIndex?: number | null;
  onSelectCorner: (corner: CornerLossInsight) => void;
  onSelectSegment?: (segmentIndex: number | null) => void;
  understeerPct: number;
  oversteerPct: number;
  neutralPct: number;
}

function handlingBadge(issue: HandlingBalance, severity: number) {
  if (issue === "UNDERSTEER") {
    return {
      text: `Subviraje ${severity}%`,
      cls: "border-[#E10600]/40 bg-[#E10600]/15 text-[#FCA5A5]",
    };
  }
  if (issue === "OVERSTEER") {
    return {
      text: `Sobreviraje ${severity}%`,
      cls: "border-[#F59E0B]/40 bg-[#F59E0B]/15 text-[#F59E0B]",
    };
  }
  return {
    text: "Neutro",
    cls: "border-[rgb(255_255_255/12%)] bg-[#1F1F1F] text-[#A8A8A8]",
  };
}

export const TimeLossCornersPanel = memo(function TimeLossCornersPanel({
  corners,
  segments = [],
  selectedCornerIndex,
  isolatedSegmentIndex = null,
  onSelectCorner,
  onSelectSegment,
  understeerPct,
  oversteerPct,
  neutralPct,
}: TimeLossCornersPanelProps) {
  const [panelTab, setPanelTab] = useState<"corners" | "segments">("corners");

  return (
    <section
      className="fda-panel flex flex-col p-3.5"
      aria-label="Dónde estoy perdiendo tiempo"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <TrendingDown className="h-4 w-4 text-[#E10600]" strokeWidth={1.75} />
          <h3 className="text-sm font-semibold text-white">
            ¿Dónde estoy perdiendo tiempo?
          </h3>
        </div>
        <span className="font-mono text-[11px] text-[#A8A8A8]">
          {panelTab === "corners"
            ? `${corners.length} curvas`
            : `${segments.length} segmentos`}
        </span>
      </div>

      {/* Mode Switcher: Corners Coaching vs TrackTitan Segment Table */}
      {segments.length > 0 ? (
        <div className="mt-2.5 grid grid-cols-2 gap-1 rounded-[4px] border border-[rgb(255_255_255/10%)] bg-[#121418] p-0.5 text-xs">
          <button
            type="button"
            onClick={() => setPanelTab("corners")}
            className={`rounded-[3px] py-1.5 font-semibold transition-colors ${
              panelTab === "corners"
                ? "bg-[#EA580C] text-white"
                : "text-[#A8A8A8] hover:text-white"
            }`}
          >
            Diagnóstico Curvas ({corners.length})
          </button>
          <button
            type="button"
            onClick={() => setPanelTab("segments")}
            className={`rounded-[3px] py-1.5 font-semibold transition-colors ${
              panelTab === "segments"
                ? "bg-[#EA580C] text-white"
                : "text-[#A8A8A8] hover:text-white"
            }`}
          >
            Tabla de Segmentos ({segments.length})
          </button>
        </div>
      ) : null}

      {/* Lap dynamics balance strip */}
      <div className="mt-2.5 grid grid-cols-3 gap-2 rounded-[4px] border border-[rgb(255_255_255/8%)] bg-[#1F1F1F] p-2 text-center text-[11px]">
        <div>
          <span className="text-[#A8A8A8]">Subviraje</span>
          <div className="tabular mt-0.5 font-semibold text-[#FCA5A5]">
            {understeerPct.toFixed(1)}%
          </div>
        </div>
        <div>
          <span className="text-[#A8A8A8]">Sobreviraje</span>
          <div className="tabular mt-0.5 font-semibold text-[#F59E0B]">
            {oversteerPct.toFixed(1)}%
          </div>
        </div>
        <div>
          <span className="text-[#A8A8A8]">Neutro</span>
          <div className="tabular mt-0.5 font-semibold text-[#10B981]">
            {neutralPct.toFixed(1)}%
          </div>
        </div>
      </div>

      {panelTab === "corners" ? (
        <div className="mt-3 max-h-[540px] space-y-2 overflow-y-auto pr-1">
          {corners.length === 0 ? (
            <div className="rounded border border-dashed border-[rgb(255_255_255/10%)] p-3 text-xs text-[#A8A8A8]">
              No se detectaron curvas con G lateral suficiente en esta vuelta de referencia.
            </div>
          ) : (
            corners.map((corner) => {
              const isSelected = selectedCornerIndex === corner.corner_index;
              const isLosing = corner.time_loss_ms > 15;
              const badge = handlingBadge(
                corner.handling_issue,
                corner.handling_severity_pct,
              );
              const owningSeg = segments.find(
                (s) => s.corner_index === corner.corner_index,
              );
              return (
                <button
                  key={corner.corner_index}
                  type="button"
                  onClick={() => onSelectCorner(corner)}
                  className={`w-full rounded-[4px] border p-2.5 text-left transition-colors ${
                    isSelected
                      ? "border-[#E10600] bg-[#1F1F1F]"
                      : "border-[rgb(255_255_255/8%)] bg-[#161616] hover:border-[rgb(255_255_255/20%)] hover:bg-[#1F1F1F]"
                  }`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex min-w-0 flex-wrap items-center gap-1.5">
                      <span className="text-xs font-semibold text-white">
                        {corner.label}
                      </span>
                      <span className="text-[11px] text-[#A8A8A8]">
                        {corner.direction}
                      </span>
                      {owningSeg ? (
                        <span className="rounded bg-[#22C55E]/15 px-1.5 py-0.5 font-mono text-[10px] font-semibold text-[#4ADE80]">
                          Seg {owningSeg.segment_index}
                        </span>
                      ) : null}
                      <span
                        className={`rounded border px-1.5 py-0.5 text-[10px] font-medium ${badge.cls}`}
                      >
                        {badge.text}
                      </span>
                    </div>
                    <span
                      className={`tabular text-xs font-bold ${
                        isLosing ? "text-[#E10600]" : "text-[#10B981]"
                      }`}
                    >
                      {corner.time_loss_ms >= 0 ? "+" : ""}
                      {(corner.time_loss_ms / 1000).toFixed(2)} s
                    </span>
                  </div>

                  <div className="mt-1.5 grid grid-cols-3 gap-2 font-mono text-[10px] text-[#A8A8A8]">
                    <span>
                      Freno:{" "}
                      <strong className="text-white">
                        {corner.brake_before_apex_target_m !== null
                          ? `${corner.brake_before_apex_target_m.toFixed(0)} m`
                          : "N/D"}
                      </strong>
                      {corner.brake_diff_m !== null
                        ? ` (${corner.brake_diff_m >= 0 ? "+" : ""}${corner.brake_diff_m.toFixed(0)} m)`
                        : ""}
                    </span>
                    <span>
                      Vmin:{" "}
                      <strong className="text-white">
                        {corner.min_speed_target_kmh.toFixed(0)}
                      </strong>
                      {` (${corner.min_speed_diff_kmh >= 0 ? "+" : ""}${corner.min_speed_diff_kmh.toFixed(1)})`}
                    </span>
                    <span>
                      Ápice:{" "}
                      <strong className="text-white">
                        {corner.apex_m.toFixed(0)} m
                      </strong>
                    </span>
                  </div>

                  <p className="mt-1.5 flex items-start gap-1.5 text-[11px] leading-snug text-[#A8A8A8]">
                    {isLosing ? (
                      <AlertTriangle
                        className="mt-0.5 h-3 w-3 shrink-0 text-[#F59E0B]"
                        strokeWidth={1.75}
                      />
                    ) : null}
                    <span>{corner.diagnosis}</span>
                  </p>
                </button>
              );
            })
          )}
        </div>
      ) : (
        <div className="mt-3 max-h-[540px] space-y-1.5 overflow-y-auto pr-1">
          {segments.map((seg) => {
            const isIsolated = isolatedSegmentIndex === seg.segment_index;
            const deltaSec = seg.delta_ms / 1000;
            const isLosing = seg.delta_ms > 15;
            return (
              <div
                key={seg.segment_index}
                className={`flex items-center justify-between gap-2 rounded-[4px] border px-2.5 py-2 text-xs transition-colors ${
                  isIsolated
                    ? "border-[#22C55E] bg-[#22C55E]/10"
                    : "border-[rgb(255_255_255/8%)] bg-[#161616] hover:border-[rgb(255_255_255/20%)]"
                }`}
              >
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <span
                      className={`inline-flex h-5 w-5 items-center justify-center rounded-full text-[11px] font-extrabold ${
                        isIsolated
                          ? "bg-[#22C55E] text-[#0B0B0B]"
                          : "bg-[#F4F4F5] text-[#0B0B0B]"
                      }`}
                    >
                      {seg.segment_index}
                    </span>
                    <span className="font-semibold text-white">
                      {seg.corner_label ? `${seg.label} · ${seg.corner_label}` : seg.label}
                    </span>
                    {seg.best_lap_number != null ? (
                      <span className="rounded border border-[#38BDF8]/30 bg-[#38BDF8]/10 px-1.5 py-0.5 font-mono text-[10px] text-[#7DD3FC]">
                        Óptimo: Vta {seg.best_lap_number}
                      </span>
                    ) : null}
                  </div>
                  <div className="mt-1 font-mono text-[10px] text-[#A8A8A8]">
                    {seg.start_m.toFixed(0)}–{seg.end_m.toFixed(0)} m · Tú{" "}
                    <strong className="text-white">
                      {formatLapTime(seg.target_time_ms)}
                    </strong>{" "}
                    vs Ref {formatLapTime(seg.ref_time_ms)} · Vmin{" "}
                    {seg.target_min_speed_kmh.toFixed(0)} km/h
                  </div>
                </div>

                <div className="flex shrink-0 items-center gap-2">
                  <span
                    className={`font-mono text-xs font-bold tabular ${
                      isLosing
                        ? "text-[#FCA5A5]"
                        : seg.delta_ms < -15
                          ? "text-[#6EE7B7]"
                          : "text-[#E5E7EB]"
                    }`}
                  >
                    {deltaSec > 0.0005 ? "+" : ""}
                    {deltaSec.toFixed(3)} s
                  </span>
                  {onSelectSegment ? (
                    <button
                      type="button"
                      onClick={() =>
                        onSelectSegment(isIsolated ? null : seg.segment_index)
                      }
                      className={`btn-base min-h-7 px-2 py-0.5 text-[11px] ${
                        isIsolated ? "btn-primary" : "btn-secondary"
                      }`}
                    >
                      <Split className="h-3 w-3" strokeWidth={1.6} />
                      <span>{isIsolated ? "Toda" : "Separar"}</span>
                    </button>
                  ) : null}
                </div>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
});
