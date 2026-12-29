import { Layers, LayoutList } from "lucide-react";
import { memo, useEffect, useMemo, useRef, useState } from "react";
import type {
  AlignedTraceBin,
  CornerLossInsight,
  TrackSegmentAnalysis,
} from "../../types/engineer";
import { findIndexByDistance } from "./track2dProjection";

interface SyncedTelemetryChartsProps {
  bins: AlignedTraceBin[];
  selectedCorner: CornerLossInsight | null;
  isolatedSegment?: TrackSegmentAnalysis | null;
  zoomToCorner: boolean;
  cursorDistanceM: number | null;
  onCursorDistanceChange: (distanceM: number | null) => void;
}

type ChannelKey = "speed" | "delta" | "throttle" | "brake" | "steer";

interface ChartLine {
  label: string;
  color: string;
  points: string;
  dashed?: boolean;
}

interface ChartGeometry {
  key: ChannelKey;
  label: string;
  unit: string;
  minV: number;
  maxV: number;
  lines: ChartLine[];
  zeroLineRatio: number | null;
}

const CHART_W = 780;
const TAB_CHART_H = 210;
const STACK_CHART_H = 92;
const PAD_LEFT = 46;
const PAD_RIGHT = 14;
const PAD_TOP = 12;
const PAD_BOTTOM = 22;

function makePolyline(
  bins: ReadonlyArray<AlignedTraceBin>,
  minD: number,
  maxD: number,
  minV: number,
  maxV: number,
  chartH: number,
  accessor: (b: AlignedTraceBin) => number,
): string {
  const spanD = Math.max(1, maxD - minD);
  const spanV = Math.max(1e-4, maxV - minV);
  const plotW = CHART_W - PAD_LEFT - PAD_RIGHT;
  const plotH = chartH - PAD_TOP - PAD_BOTTOM;
  const parts = new Array<string>(bins.length);
  for (let i = 0; i < bins.length; i += 1) {
    const b = bins[i];
    const x = PAD_LEFT + ((b.distance_m - minD) / spanD) * plotW;
    const y = chartH - PAD_BOTTOM - ((accessor(b) - minV) / spanV) * plotH;
    parts[i] = `${x.toFixed(1)},${y.toFixed(1)}`;
  }
  return parts.join(" ");
}

export const SyncedTelemetryCharts = memo(function SyncedTelemetryCharts({
  bins,
  selectedCorner,
  isolatedSegment = null,
  zoomToCorner,
  cursorDistanceM,
  onCursorDistanceChange,
}: SyncedTelemetryChartsProps) {
  const [layoutMode, setLayoutMode] = useState<"tabs" | "stacked">("tabs");
  const [activeTab, setActiveTab] = useState<ChannelKey>("speed");

  const viewBins = useMemo(() => {
    if (isolatedSegment) {
      const minD = isolatedSegment.start_m;
      const maxD = isolatedSegment.end_m;
      const sIdx = findIndexByDistance(bins, minD);
      const eIdx = findIndexByDistance(bins, maxD);
      const slice = bins
        .slice(Math.max(0, sIdx - 1), Math.min(bins.length, eIdx + 2))
        .filter((b) => b.distance_m >= minD && b.distance_m <= maxD);
      if (slice.length >= 2) return slice;
    }
    if (!zoomToCorner || !selectedCorner) return bins;
    const minD = Math.max(0, selectedCorner.apex_m - 190);
    const maxD = selectedCorner.apex_m + 95;
    const startIdx = findIndexByDistance(bins, minD);
    const endIdx = findIndexByDistance(bins, maxD);
    const slice = bins
      .slice(Math.max(0, startIdx - 1), Math.min(bins.length, endIdx + 2))
      .filter((b) => b.distance_m >= minD && b.distance_m <= maxD);
    return slice.length >= 4 ? slice : bins;
  }, [bins, isolatedSegment, selectedCorner, zoomToCorner]);

  const { minD, maxD, minDelta, maxDelta, maxSpeed, lossZone } = useMemo(() => {
    if (viewBins.length === 0) {
      return {
        minD: 0,
        maxD: 100,
        minDelta: -1000,
        maxDelta: 1000,
        maxSpeed: 280,
        lossZone: null as { startM: number; endM: number } | null,
      };
    }
    const dMin = viewBins[0].distance_m;
    const dMax = viewBins[viewBins.length - 1].distance_m;
    let delMin = -150;
    let delMax = 150;
    let vMax = 120;
    for (const b of viewBins) {
      delMin = Math.min(delMin, b.delta_ms);
      delMax = Math.max(delMax, b.delta_ms);
      vMax = Math.max(vMax, b.target_speed_kmh, b.ref_speed_kmh);
    }

    // Detect steepest time-loss window (~50m window) as TrackTitan Focus Zone
    let worstGain = 25;
    let focus: { startM: number; endM: number } | null = null;
    const winStep = Math.max(2, Math.min(10, Math.floor(viewBins.length / 6)));
    for (let i = 0; i + winStep < viewBins.length; i += 1) {
      const loss = viewBins[i + winStep].delta_ms - viewBins[i].delta_ms;
      if (loss > worstGain) {
        worstGain = loss;
        focus = {
          startM: viewBins[i].distance_m,
          endM: viewBins[i + winStep].distance_m,
        };
      }
    }

    return {
      minD: dMin,
      maxD: Math.max(dMin + 10, dMax),
      minDelta: delMin,
      maxDelta: delMax,
      maxSpeed: Math.ceil(vMax / 20) * 20,
      lossZone: focus,
    };
  }, [viewBins]);

  const pendingHoverRef = useRef<{ rafId: number | null; nextDist: number | null }>({
    rafId: null,
    nextDist: null,
  });

  useEffect(() => {
    const pending = pendingHoverRef.current;
    return () => {
      if (pending.rafId !== null) {
        cancelAnimationFrame(pending.rafId);
        pending.rafId = null;
      }
    };
  }, []);

  const scheduleCursorDistance = (nextDist: number | null) => {
    const pending = pendingHoverRef.current;
    pending.nextDist = nextDist;
    if (pending.rafId !== null) return;
    pending.rafId = requestAnimationFrame(() => {
      pending.rafId = null;
      onCursorDistanceChange(pending.nextDist);
    });
  };

  const handlePointerMove = (evt: React.MouseEvent<SVGSVGElement>) => {
    const rect = evt.currentTarget.getBoundingClientRect();
    const width = Math.max(1, rect.width);
    const relX = ((evt.clientX - rect.left) / width) * CHART_W;
    const plotW = CHART_W - PAD_LEFT - PAD_RIGHT;
    const ratio = Math.max(0, Math.min(1, (relX - PAD_LEFT) / plotW));
    scheduleCursorDistance(minD + ratio * (maxD - minD));
  };

  const chartH = layoutMode === "tabs" ? TAB_CHART_H : STACK_CHART_H;

  const chartGeometries = useMemo<ChartGeometry[]>(
    () => [
      {
        key: "speed",
        label: "Velocidad",
        unit: "km/h",
        minV: 0,
        maxV: maxSpeed,
        lines: [
          {
            label: "Referencia",
            color: "#38BDF8",
            points: makePolyline(
              viewBins,
              minD,
              maxD,
              0,
              maxSpeed,
              chartH,
              (b) => b.ref_speed_kmh,
            ),
            dashed: true,
          },
          {
            label: "Tu vuelta",
            color: "#F97316",
            points: makePolyline(
              viewBins,
              minD,
              maxD,
              0,
              maxSpeed,
              chartH,
              (b) => b.target_speed_kmh,
            ),
          },
        ],
        zeroLineRatio: null,
      },
      {
        key: "delta",
        label: "Delta vs Ref",
        unit: "s",
        minV: minDelta,
        maxV: maxDelta,
        lines: [
          {
            label: "Delta",
            color: "#E10600",
            points: makePolyline(
              viewBins,
              minD,
              maxD,
              minDelta,
              maxDelta,
              chartH,
              (b) => b.delta_ms,
            ),
          },
        ],
        zeroLineRatio:
          minDelta < 0 && maxDelta > 0
            ? (0 - minDelta) / (maxDelta - minDelta)
            : null,
      },
      {
        key: "throttle",
        label: "Acelerador",
        unit: "%",
        minV: 0,
        maxV: 1,
        lines: [
          {
            label: "Ref Gas",
            color: "#38BDF8",
            points: makePolyline(
              viewBins,
              minD,
              maxD,
              0,
              1,
              chartH,
              (b) => b.ref_gas,
            ),
            dashed: true,
          },
          {
            label: "Tu Gas",
            color: "#10B981",
            points: makePolyline(
              viewBins,
              minD,
              maxD,
              0,
              1,
              chartH,
              (b) => b.target_gas,
            ),
          },
        ],
        zeroLineRatio: null,
      },
      {
        key: "brake",
        label: "Frenada",
        unit: "%",
        minV: 0,
        maxV: 1,
        lines: [
          {
            label: "Ref Freno",
            color: "#38BDF8",
            points: makePolyline(
              viewBins,
              minD,
              maxD,
              0,
              1,
              chartH,
              (b) => b.ref_brake,
            ),
            dashed: true,
          },
          {
            label: "Tu Freno",
            color: "#E10600",
            points: makePolyline(
              viewBins,
              minD,
              maxD,
              0,
              1,
              chartH,
              (b) => b.target_brake,
            ),
          },
        ],
        zeroLineRatio: null,
      },
      {
        key: "steer",
        label: "Volante / G",
        unit: "G",
        minV: -2.5,
        maxV: 2.5,
        lines: [
          {
            label: "Volante (x2)",
            color: "#38BDF8",
            points: makePolyline(
              viewBins,
              minD,
              maxD,
              -2.5,
              2.5,
              chartH,
              (b) => b.target_steer * 2,
            ),
            dashed: true,
          },
          {
            label: "G Lateral",
            color: "#F59E0B",
            points: makePolyline(
              viewBins,
              minD,
              maxD,
              -2.5,
              2.5,
              chartH,
              (b) => b.target_g_lat,
            ),
          },
        ],
        zeroLineRatio: 0.5,
      },
    ],
    [viewBins, minD, maxD, minDelta, maxDelta, maxSpeed, chartH],
  );

  const activeBin = useMemo(() => {
    if (viewBins.length === 0) return null;
    if (cursorDistanceM === null) return viewBins[Math.floor(viewBins.length / 2)];
    return viewBins[findIndexByDistance(viewBins, cursorDistanceM)] ?? null;
  }, [viewBins, cursorDistanceM]);

  const plotW = CHART_W - PAD_LEFT - PAD_RIGHT;
  const plotH = chartH - PAD_TOP - PAD_BOTTOM;

  const distToX = (d: number) =>
    PAD_LEFT + ((d - minD) / Math.max(1, maxD - minD)) * plotW;

  const cursorX =
    cursorDistanceM !== null && cursorDistanceM >= minD && cursorDistanceM <= maxD
      ? distToX(cursorDistanceM)
      : null;

  const apexX =
    selectedCorner && selectedCorner.apex_m >= minD && selectedCorner.apex_m <= maxD
      ? distToX(selectedCorner.apex_m)
      : null;

  const distanceTicks = useMemo(() => {
    const span = maxD - minD;
    const rawStep = span <= 300 ? 50 : span <= 900 ? 150 : span <= 2500 ? 400 : 1000;
    const firstTick = Math.ceil(minD / rawStep) * rawStep;
    const ticks: number[] = [];
    for (let d = firstTick; d <= maxD; d += rawStep) {
      ticks.push(d);
    }
    return ticks;
  }, [minD, maxD]);

  const getReadout = (key: ChannelKey): { text: string; color: string } => {
    if (!activeBin) return { text: "--", color: "text-[#A8A8A8]" };
    switch (key) {
      case "speed":
        return {
          text: `Tú ${activeBin.target_speed_kmh.toFixed(0)} · Ref ${activeBin.ref_speed_kmh.toFixed(0)} km/h`,
          color: "text-white",
        };
      case "delta":
        return {
          text: `${activeBin.delta_ms >= 0 ? "+" : ""}${(activeBin.delta_ms / 1000).toFixed(3)} s`,
          color: activeBin.delta_ms > 0 ? "text-[#FCA5A5]" : "text-[#6EE7B7]",
        };
      case "throttle":
        return {
          text: `Tú ${(activeBin.target_gas * 100).toFixed(0)}% · Ref ${(activeBin.ref_gas * 100).toFixed(0)}%`,
          color: "text-[#6EE7B7]",
        };
      case "brake":
        return {
          text: `Tú ${(activeBin.target_brake * 100).toFixed(0)}% · Ref ${(activeBin.ref_brake * 100).toFixed(0)}%`,
          color: "text-[#FCA5A5]",
        };
      case "steer":
        return {
          text: `Vol ${(activeBin.target_steer * 100).toFixed(0)}% · G ${activeBin.target_g_lat.toFixed(2)}`,
          color: "text-[#FCD34D]",
        };
    }
  };

  const visibleCharts =
    layoutMode === "tabs"
      ? chartGeometries.filter((c) => c.key === activeTab)
      : chartGeometries;

  return (
    <section
      className="fda-panel flex shrink-0 flex-col gap-2.5 p-3.5"
      aria-label="Gráficas de telemetría sincronizadas"
    >
      {/* Header & Layout Switcher */}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2 text-xs">
          <h3 className="font-semibold text-white">
            {isolatedSegment
              ? `Telemetría · ${isolatedSegment.label} (${minD.toFixed(0)} – ${maxD.toFixed(0)} m)`
              : `Telemetría por distancia (${minD.toFixed(0)} – ${maxD.toFixed(0)} m)`}
          </h3>
          {activeBin ? (
            <span className="rounded bg-[#1F2229] px-2 py-0.5 font-mono text-[11px] text-[#A8A8A8]">
              Cursor: <strong className="text-white">{activeBin.distance_m.toFixed(0)} m</strong>
            </span>
          ) : null}
        </div>

        <button
          type="button"
          onClick={() => setLayoutMode((m) => (m === "tabs" ? "stacked" : "tabs"))}
          className="btn-base btn-secondary min-h-7 px-2.5 py-0.5 text-[11px]"
          title="Alternar entre gráfica grande por pestañas (estilo TrackTitan) y vista avanzada apilada"
        >
          {layoutMode === "tabs" ? (
            <>
              <LayoutList className="h-3.5 w-3.5" strokeWidth={1.5} />
              <span>Vista avanzada (5 gráficas)</span>
            </>
          ) : (
            <>
              <Layers className="h-3.5 w-3.5" strokeWidth={1.5} />
              <span>Vista por pestañas</span>
            </>
          )}
        </button>
      </div>

      {/* TrackTitan-style Channel Tabs */}
      {layoutMode === "tabs" ? (
        <div
          role="tablist"
          aria-label="Canales de telemetría"
          className="grid grid-cols-2 gap-1.5 sm:grid-cols-5"
        >
          {chartGeometries.map((ch) => {
            const isActive = ch.key === activeTab;
            return (
              <button
                key={ch.key}
                type="button"
                role="tab"
                aria-selected={isActive}
                onClick={() => setActiveTab(ch.key)}
                className={`rounded-[4px] border px-2.5 py-2 text-left transition-colors ${
                  isActive
                    ? "border-[#EA580C] bg-[#EA580C]/20 text-white"
                    : "border-[rgb(255_255_255/8%)] bg-[#14161A] text-[#A8A8A8] hover:border-[rgb(255_255_255/18%)] hover:text-white"
                }`}
              >
                <div className="text-xs font-bold">{ch.label}</div>
              </button>
            );
          })}
        </div>
      ) : null}

      {/* Chart Canvas(es) */}
      <div className="space-y-2">
        {visibleCharts.map((chart) => {
          const readout = getReadout(chart.key);
          const zeroY =
            chart.zeroLineRatio !== null
              ? chartH - PAD_BOTTOM - chart.zeroLineRatio * plotH
              : null;
          const yMidVal = (chart.minV + chart.maxV) * 0.5;
          const formatAxisVal = (val: number) => {
            if (chart.unit === "%") return `${Math.round(val * 100)}%`;
            if (chart.key === "delta") return `${(val / 1000).toFixed(1)}s`;
            return `${val.toFixed(0)}`;
          };

          return (
            <div
              key={chart.key}
              className="rounded-[4px] border border-[rgb(255_255_255/8%)] bg-[#0B0C0F] px-2.5 py-2"
            >
              <div className="mb-1 flex flex-wrap items-center justify-between gap-2 text-xs">
                <div className="flex items-center gap-3">
                  <span className="font-semibold text-white">{chart.label}</span>
                  <span className="hidden items-center gap-2.5 text-[11px] text-[#A8A8A8] sm:inline-flex">
                    {chart.lines.map((l) => (
                      <span key={l.label} className="inline-flex items-center gap-1">
                        <span
                          className="inline-block h-0.5 w-3"
                          style={{ backgroundColor: l.color }}
                        />
                        {l.label}
                      </span>
                    ))}
                  </span>
                </div>
                <span className={`font-mono text-xs font-semibold ${readout.color}`}>
                  {readout.text}
                </span>
              </div>

              <svg
                viewBox={`0 0 ${CHART_W} ${chartH}`}
                className={`w-full cursor-crosshair select-none ${
                  layoutMode === "tabs" ? "h-[210px] sm:h-[235px]" : "h-[92px]"
                }`}
                onMouseMove={handlePointerMove}
                onMouseLeave={() => {
                  if (pendingHoverRef.current.rafId !== null) {
                    cancelAnimationFrame(pendingHoverRef.current.rafId);
                    pendingHoverRef.current.rafId = null;
                  }
                  onCursorDistanceChange(null);
                }}
              >
                {/* Shaded Time-Loss Focus Zone */}
                {lossZone ? (
                  <rect
                    x={distToX(lossZone.startM)}
                    y={PAD_TOP}
                    width={Math.max(4, distToX(lossZone.endM) - distToX(lossZone.startM))}
                    height={plotH}
                    fill="rgba(225, 6, 0, 0.09)"
                  />
                ) : null}

                {/* Horizontal Y-axis gridlines & labels */}
                {[
                  { y: PAD_TOP, label: formatAxisVal(chart.maxV) },
                  { y: PAD_TOP + plotH * 0.5, label: formatAxisVal(yMidVal) },
                  { y: chartH - PAD_BOTTOM, label: formatAxisVal(chart.minV) },
                ].map((row, idx) => (
                  <g key={idx}>
                    <line
                      x1={PAD_LEFT}
                      y1={row.y}
                      x2={CHART_W - PAD_RIGHT}
                      y2={row.y}
                      stroke="rgba(255,255,255,0.07)"
                      strokeWidth={1}
                    />
                    <text
                      x={PAD_LEFT - 6}
                      y={row.y + 3.5}
                      textAnchor="end"
                      fill="#71717A"
                      fontSize={10}
                      fontFamily="JetBrains Mono, Consolas, monospace"
                    >
                      {row.label}
                    </text>
                  </g>
                ))}

                {/* Zero reference line */}
                {zeroY !== null ? (
                  <line
                    x1={PAD_LEFT}
                    y1={zeroY}
                    x2={CHART_W - PAD_RIGHT}
                    y2={zeroY}
                    stroke="rgba(255,255,255,0.18)"
                    strokeWidth={1}
                    strokeDasharray="3 3"
                  />
                ) : null}

                {/* Distance X-axis ticks */}
                {distanceTicks.map((d) => {
                  const tx = distToX(d);
                  return (
                    <g key={d}>
                      <line
                        x1={tx}
                        y1={PAD_TOP}
                        x2={tx}
                        y2={chartH - PAD_BOTTOM}
                        stroke="rgba(255,255,255,0.05)"
                        strokeWidth={1}
                      />
                      <text
                        x={tx}
                        y={chartH - 5}
                        textAnchor="middle"
                        fill="#71717A"
                        fontSize={9.5}
                        fontFamily="JetBrains Mono, Consolas, monospace"
                      >
                        {d.toFixed(0)}m
                      </text>
                    </g>
                  );
                })}

                {/* Corner Apex Vertical Marker */}
                {apexX !== null ? (
                  <line
                    x1={apexX}
                    y1={PAD_TOP}
                    x2={apexX}
                    y2={chartH - PAD_BOTTOM}
                    stroke="rgba(245,158,11,0.5)"
                    strokeWidth={1.2}
                    strokeDasharray="3 2"
                  />
                ) : null}

                {/* Telemetry Curves */}
                {chart.lines.map((line) => (
                  <polyline
                    key={line.label}
                    fill="none"
                    stroke={line.color}
                    strokeWidth={line.dashed ? 1.5 : 2.1}
                    strokeDasharray={line.dashed ? "4 3" : undefined}
                    points={line.points}
                  />
                ))}

                {/* Active Scrub Crosshair */}
                {cursorX !== null ? (
                  <line
                    x1={cursorX}
                    y1={PAD_TOP}
                    x2={cursorX}
                    y2={chartH - PAD_BOTTOM}
                    stroke="rgba(255,255,255,0.65)"
                    strokeWidth={1.2}
                  />
                ) : null}
              </svg>
            </div>
          );
        })}
      </div>
    </section>
  );
});
