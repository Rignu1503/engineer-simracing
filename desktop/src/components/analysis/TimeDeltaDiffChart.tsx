import { ChevronDown, ChevronUp } from "lucide-react";
import { memo, useCallback, useMemo, useRef, useState } from "react";
import type {
  AlignedTraceBin,
  CornerLossInsight,
  TrackSegmentAnalysis,
} from "../../types/engineer";
import { buildSmoothSvgSplinePath } from "./racingLineSpline";
import { findIndexByDistance, type ScreenPoint } from "./track2dProjection";

interface TimeDeltaDiffChartProps {
  bins: AlignedTraceBin[];
  selectedCorner: CornerLossInsight | null;
  isolatedSegment: TrackSegmentAnalysis | null;
  zoomToCorner: boolean;
  cursorDistanceM: number | null;
  onCursorDistanceChange: (distanceM: number | null) => void;
}

const SVG_W = 860;
const SVG_H = 205;
const PAD_LEFT = 58;
const PAD_RIGHT = 20;
const PAD_TOP = 16;
const PAD_BOTTOM = 24;

function formatDeltaTickSeconds(ms: number): string {
  const sec = ms / 1000;
  if (Math.abs(sec) < 0.005) return "0.00s";
  return `${sec > 0 ? "+" : ""}${sec.toFixed(2)}s`;
}

export const TimeDeltaDiffChart = memo(function TimeDeltaDiffChart({
  bins,
  selectedCorner,
  isolatedSegment,
  zoomToCorner,
  cursorDistanceM,
  onCursorDistanceChange,
}: TimeDeltaDiffChartProps) {
  const [collapsed, setCollapsed] = useState(false);
  const scrubbingRef = useRef(false);

  const viewBins = useMemo(() => {
    if (isolatedSegment) {
      const sIdx = findIndexByDistance(bins, isolatedSegment.start_m);
      const eIdx = findIndexByDistance(bins, isolatedSegment.end_m);
      const slice = bins.slice(Math.max(0, sIdx), Math.min(bins.length, eIdx + 1));
      if (slice.length >= 3) return slice;
    }
    if (zoomToCorner && selectedCorner) {
      const minD = Math.max(0, selectedCorner.apex_m - 190);
      const maxD = selectedCorner.apex_m + 95;
      const slice = bins.filter((b) => b.distance_m >= minD && b.distance_m <= maxD);
      if (slice.length >= 4) return slice;
    }
    return bins;
  }, [bins, isolatedSegment, zoomToCorner, selectedCorner]);

  const { minD, maxD, minV, maxV, focusZone } = useMemo(() => {
    if (viewBins.length === 0) {
      return {
        minD: 0,
        maxD: 1000,
        minV: -500,
        maxV: 500,
        focusZone: null as { startM: number; endM: number; label: string } | null,
      };
    }

    const d0 = viewBins[0].distance_m;
    const d1 = Math.max(d0 + 10, viewBins[viewBins.length - 1].distance_m);

    // Always include 0.00s baseline inside [minV, maxV] so the white horizon line is anchored cleanly
    let rawMin = 0;
    let rawMax = 0;
    for (const b of viewBins) {
      if (b.delta_ms < rawMin) rawMin = b.delta_ms;
      if (b.delta_ms > rawMax) rawMax = b.delta_ms;
    }
    const span = Math.max(120, rawMax - rawMin);
    const pad = span * 0.08;
    const vMin = Math.min(-40, rawMin - pad);
    const vMax = Math.max(40, rawMax + pad);

    // Focus Zone: highlight selected corner braking-to-exit window, or steepest time-change window
    let zone: { startM: number; endM: number; label: string } | null = null;
    if (
      selectedCorner &&
      !isolatedSegment &&
      selectedCorner.end_m > d0 &&
      selectedCorner.start_m < d1
    ) {
      const brakeStart =
        selectedCorner.brake_before_apex_ref_m !== null
          ? selectedCorner.apex_m - selectedCorner.brake_before_apex_ref_m - 15
          : selectedCorner.start_m - 25;
      zone = {
        startM: Math.max(d0, brakeStart),
        endM: Math.min(d1, Math.max(brakeStart + 40, selectedCorner.end_m + 20)),
        label: "Zona de enfoque",
      };
    } else if (viewBins.length >= 8) {
      const win = Math.max(3, Math.min(18, Math.floor(viewBins.length / 7)));
      let bestMag = 30;
      for (let i = 0; i + win < viewBins.length; i += 1) {
        const change = Math.abs(viewBins[i + win].delta_ms - viewBins[i].delta_ms);
        if (change > bestMag) {
          bestMag = change;
          zone = {
            startM: viewBins[i].distance_m,
            endM: viewBins[i + win].distance_m,
            label: "Zona de enfoque",
          };
        }
      }
    }

    return {
      minD: d0,
      maxD: d1,
      minV: vMin,
      maxV: vMax,
      focusZone: zone,
    };
  }, [viewBins, selectedCorner, isolatedSegment]);

  const plotW = SVG_W - PAD_LEFT - PAD_RIGHT;
  const plotH = SVG_H - PAD_TOP - PAD_BOTTOM;
  const spanD = Math.max(1, maxD - minD);
  const spanV = Math.max(1, maxV - minV);

  const distToX = useCallback(
    (d: number) => PAD_LEFT + ((d - minD) / spanD) * plotW,
    [minD, spanD, plotW],
  );
  const valToY = useCallback(
    (ms: number) => PAD_TOP + plotH - ((ms - minV) / spanV) * plotH,
    [minV, spanV, plotH],
  );

  const curvePath = useMemo(() => {
    if (viewBins.length < 2) return "";
    // Downsample gently to <= 280 points so Catmull-Rom Bezier path stays razor-smooth & fast
    const step = Math.max(1, Math.floor(viewBins.length / 260));
    const pts: ScreenPoint[] = [];
    for (let i = 0; i < viewBins.length; i += step) {
      const b = viewBins[i];
      pts.push({ px: distToX(b.distance_m), py: valToY(b.delta_ms) });
    }
    const last = viewBins[viewBins.length - 1];
    if (pts.length === 0 || Math.abs(pts[pts.length - 1].px - distToX(last.distance_m)) > 0.5) {
      pts.push({ px: distToX(last.distance_m), py: valToY(last.delta_ms) });
    }
    return buildSmoothSvgSplinePath(pts, false, 0.85);
  }, [viewBins, distToX, valToY]);

  const yTicks = useMemo(() => {
    const count = 4;
    const rows: Array<{ y: number; label: string }> = [];
    for (let i = 0; i <= count; i += 1) {
      const ratio = i / count;
      const val = maxV - ratio * (maxV - minV);
      rows.push({
        y: PAD_TOP + ratio * plotH,
        label: formatDeltaTickSeconds(val),
      });
    }
    return rows;
  }, [minV, maxV, plotH]);

  const distanceTicks = useMemo(() => {
    const step =
      spanD <= 300 ? 50 : spanD <= 900 ? 150 : spanD <= 2600 ? 400 : 1000;
    const first = Math.ceil(minD / step) * step;
    const out: number[] = [];
    for (let d = first; d <= maxD; d += step) {
      out.push(d);
    }
    return out;
  }, [minD, maxD, spanD]);

  const activePoint = useMemo(() => {
    if (viewBins.length === 0) return null;
    const targetD =
      cursorDistanceM !== null
        ? Math.max(minD, Math.min(maxD, cursorDistanceM))
        : viewBins[Math.floor(viewBins.length * 0.5)].distance_m;

    const idx = findIndexByDistance(viewBins, targetD);
    const lo = idx > 0 && viewBins[idx].distance_m > targetD ? idx - 1 : idx;
    const hi = Math.min(viewBins.length - 1, lo + 1);
    const a = viewBins[lo];
    const b = viewBins[hi];
    const t =
      hi === lo
        ? 0
        : Math.max(
            0,
            Math.min(1, (targetD - a.distance_m) / Math.max(1e-4, b.distance_m - a.distance_m)),
          );
    const deltaMs = a.delta_ms + (b.delta_ms - a.delta_ms) * t;

    return {
      distanceM: targetD,
      deltaMs,
      cx: distToX(targetD),
      cy: valToY(deltaMs),
    };
  }, [viewBins, cursorDistanceM, minD, maxD, distToX, valToY]);

  const updateCursorFromClientX = useCallback(
    (svgEl: SVGSVGElement, clientX: number) => {
      const rect = svgEl.getBoundingClientRect();
      const relX = ((clientX - rect.left) / Math.max(1, rect.width)) * SVG_W;
      const ratio = Math.max(0, Math.min(1, (relX - PAD_LEFT) / plotW));
      onCursorDistanceChange(minD + ratio * spanD);
    },
    [minD, spanD, plotW, onCursorDistanceChange],
  );

  const zeroY = valToY(0);
  const diffSec = activePoint ? activePoint.deltaMs / 1000 : 0;

  return (
    <section
      className="fda-panel flex shrink-0 flex-col overflow-hidden"
      aria-label="Diferencia de tiempo entre ambas trazadas"
      data-testid="time-delta-diff-chart"
    >
      {/* TrackTitan-style Header: "Diff vs Ref" | "Distancia: 701 m ● Diff: -0.562 s" */}
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[rgb(255_255_255/8%)] bg-[#14161A] px-3.5 py-2.5">
        <h3 className="text-xs font-semibold text-white">
          Diferencia de Tiempo (Diff vs Ref)
        </h3>

        {activePoint ? (
          <div
            data-testid="time-delta-live-readout"
            className="flex items-center gap-2.5 font-mono text-xs tabular"
          >
            <span className="text-[#E4E4E7]">
              Distancia:{" "}
              <strong className="text-white">
                {activePoint.distanceM.toFixed(0)}m
              </strong>
            </span>
            <span
              className="inline-block h-2.5 w-2.5 rounded-full bg-[#F97316]"
              aria-hidden="true"
            />
            <span className="text-[#E4E4E7]">
              Diff:{" "}
              <strong
                className={
                  diffSec > 0.002
                    ? "text-[#FCA5A5]"
                    : diffSec < -0.002
                      ? "text-[#6EE7B7]"
                      : "text-white"
                }
              >
                {diffSec > 0.0005 ? "+" : ""}
                {diffSec.toFixed(3)}s
              </strong>
            </span>
          </div>
        ) : null}

        <button
          type="button"
          onClick={() => setCollapsed((c) => !c)}
          aria-expanded={!collapsed}
          aria-label={
            collapsed
              ? "Expandir gráfica de diferencia de tiempo"
              : "Contraer gráfica de diferencia de tiempo"
          }
          className="btn-base btn-ghost h-6 w-6 px-0 text-[#A8A8A8] hover:text-white"
        >
          {collapsed ? (
            <ChevronDown className="h-4 w-4" strokeWidth={1.8} />
          ) : (
            <ChevronUp className="h-4 w-4" strokeWidth={1.8} />
          )}
        </button>
      </div>

      {!collapsed ? (
        <div className="bg-[#111317] px-2 py-2">
          <svg
            viewBox={`0 0 ${SVG_W} ${SVG_H}`}
            className="h-[185px] w-full cursor-ew-resize select-none sm:h-[205px]"
            onPointerDown={(e) => {
              scrubbingRef.current = true;
              e.currentTarget.setPointerCapture?.(e.pointerId);
              updateCursorFromClientX(e.currentTarget, e.clientX);
            }}
            onPointerMove={(e) => {
              if (!scrubbingRef.current && e.buttons === 0) {
                updateCursorFromClientX(e.currentTarget, e.clientX);
                return;
              }
              if (scrubbingRef.current) {
                updateCursorFromClientX(e.currentTarget, e.clientX);
              }
            }}
            onPointerUp={(e) => {
              scrubbingRef.current = false;
              e.currentTarget.releasePointerCapture?.(e.pointerId);
            }}
          >
            {/* 1. Crimson Shaded Focus Zone */}
            {focusZone ? (
              <g data-testid="time-delta-focus-zone">
                <rect
                  x={distToX(focusZone.startM)}
                  y={PAD_TOP}
                  width={Math.max(
                    24,
                    distToX(focusZone.endM) - distToX(focusZone.startM),
                  )}
                  height={plotH}
                  fill="rgba(153, 27, 27, 0.42)"
                />
                <text
                  x={
                    (distToX(focusZone.startM) +
                      Math.max(
                        distToX(focusZone.startM) + 24,
                        distToX(focusZone.endM),
                      )) *
                    0.5
                  }
                  y={PAD_TOP + plotH - 7}
                  textAnchor="middle"
                  fill="#F4F4F5"
                  fontSize={11}
                  fontWeight={600}
                  fontFamily="Inter, system-ui, sans-serif"
                >
                  {focusZone.label}
                </text>
              </g>
            ) : null}

            {/* 2. Subtle distance grid ticks */}
            {distanceTicks.map((d) => {
              const tx = distToX(d);
              return (
                <g key={d}>
                  <line
                    x1={tx}
                    y1={PAD_TOP}
                    x2={tx}
                    y2={PAD_TOP + plotH}
                    stroke="rgba(255,255,255,0.045)"
                    strokeWidth={1}
                  />
                  <text
                    x={tx}
                    y={SVG_H - 6}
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

            {/* 3. Horizontal 0.00s reference baseline */}
            <line
              x1={PAD_LEFT}
              y1={zeroY}
              x2={SVG_W - PAD_RIGHT}
              y2={zeroY}
              stroke="rgba(244, 244, 245, 0.45)"
              strokeWidth={1.15}
            />

            {/* 4. Crisp Left Y-Axis Spine & Tick Labels */}
            <line
              x1={PAD_LEFT}
              y1={PAD_TOP}
              x2={PAD_LEFT}
              y2={PAD_TOP + plotH}
              stroke="#E4E4E7"
              strokeWidth={1.4}
            />
            {yTicks.map((t, idx) => (
              <g key={idx}>
                <line
                  x1={PAD_LEFT - 4}
                  y1={t.y}
                  x2={PAD_LEFT}
                  y2={t.y}
                  stroke="#E4E4E7"
                  strokeWidth={1.3}
                />
                <text
                  x={PAD_LEFT - 7}
                  y={t.y + 3.5}
                  textAnchor="end"
                  fill="#D4D4D8"
                  fontSize={10.5}
                  fontFamily="JetBrains Mono, Consolas, monospace"
                >
                  {t.label}
                </text>
              </g>
            ))}

            {/* 5. Smooth Orange Time-Delta Curve */}
            {curvePath ? (
              <path
                d={curvePath}
                fill="none"
                stroke="#F97316"
                strokeWidth={2.5}
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            ) : null}

            {/* 6. Active Dashed Cursor Line & Orange/White Marker Dot */}
            {activePoint ? (
              <g>
                <line
                  x1={activePoint.cx}
                  y1={PAD_TOP}
                  x2={activePoint.cx}
                  y2={PAD_TOP + plotH}
                  stroke="rgba(244, 244, 245, 0.78)"
                  strokeWidth={1.25}
                  strokeDasharray="5 5"
                />
                <circle
                  cx={activePoint.cx}
                  cy={activePoint.cy}
                  r={5.5}
                  fill="#F97316"
                  stroke="#FFFFFF"
                  strokeWidth={2}
                />
              </g>
            ) : null}
          </svg>
        </div>
      ) : null}
    </section>
  );
});
