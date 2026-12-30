import { ChevronLeft, ChevronRight, Eye, Maximize2, Minimize2 } from "lucide-react";
import { memo, useMemo, useState } from "react";
import type {
  AlignedTraceBin,
  CornerLossInsight,
  TrackRibbonPoint,
  TrackSegmentAnalysis,
} from "../../types/engineer";
import {
  buildSmoothSvgSplinePath,
  buildTrackSurfacePolygonPath,
} from "./racingLineSpline";
import {
  build2DProjector,
  buildTrackSegments2D,
  ensureTrackRibbon,
  findIndexByDistance,
} from "./track2dProjection";

interface TrackLineMapProps {
  bins: AlignedTraceBin[];
  trackRibbon?: TrackRibbonPoint[];
  trackLengthM?: number;
  corners?: CornerLossInsight[];
  segments?: TrackSegmentAnalysis[];
  selectedCorner: CornerLossInsight | null;
  onSelectCorner?: (corner: CornerLossInsight) => void;
  isolatedSegmentIndex?: number | null;
  onSelectSegment?: (segmentIndex: number | null) => void;
  zoomToCorner: boolean;
  onToggleZoom: () => void;
  cursorDistanceM: number | null;
  onCursorDistanceChange: (distanceM: number | null) => void;
  expandedStage?: boolean;
}

const SVG_W = 640;
const SVG_H = 440;
const PAD_X = 48;
const PAD_Y = 34;

export const TrackLineMap = memo(function TrackLineMap({
  bins,
  trackRibbon,
  trackLengthM,
  corners = [],
  segments,
  selectedCorner,
  onSelectCorner,
  isolatedSegmentIndex = null,
  onSelectSegment,
  zoomToCorner,
  onToggleZoom,
  cursorDistanceM,
  onCursorDistanceChange,
  expandedStage = false,
}: TrackLineMapProps) {
  const [showRacingLines, setShowRacingLines] = useState(true);

  const fullRibbon = useMemo(
    () => ensureTrackRibbon(bins, trackRibbon),
    [bins, trackRibbon],
  );

  const activeCanonicalSegment = useMemo(() => {
    if (isolatedSegmentIndex === null || !segments) return null;
    return segments.find((s) => s.segment_index === isolatedSegmentIndex) ?? null;
  }, [isolatedSegmentIndex, segments]);

  const viewRange = useMemo(() => {
    if (!zoomToCorner) return null;
    if (activeCanonicalSegment) {
      return {
        minD: Math.max(0, activeCanonicalSegment.start_m - 25),
        maxD: activeCanonicalSegment.end_m + 25,
      };
    }
    if (!selectedCorner) return null;
    return {
      minD: Math.max(0, selectedCorner.apex_m - 190),
      maxD: selectedCorner.apex_m + 95,
    };
  }, [zoomToCorner, activeCanonicalSegment, selectedCorner]);

  const viewBins = useMemo(() => {
    if (!viewRange) return bins;
    const slice = bins.filter(
      (b) => b.distance_m >= viewRange.minD && b.distance_m <= viewRange.maxD,
    );
    return slice.length >= 4 ? slice : bins;
  }, [bins, viewRange]);

  const viewRibbon = useMemo(() => {
    if (!viewRange) return fullRibbon;
    const slice = fullRibbon.filter(
      (r) => r.distance_m >= viewRange.minD && r.distance_m <= viewRange.maxD,
    );
    return slice.length >= 4 ? slice : fullRibbon;
  }, [fullRibbon, viewRange]);

  const projector = useMemo(() => {
    const coords: Array<{ x: number; z: number }> = [];
    for (const r of viewRibbon) {
      coords.push({ x: r.left_x, z: r.left_z });
      coords.push({ x: r.right_x, z: r.right_z });
    }
    for (const b of viewBins) {
      coords.push({ x: b.target_x, z: b.target_z });
      coords.push({ x: b.ref_x, z: b.ref_z });
    }
    return build2DProjector(
      coords,
      SVG_W,
      SVG_H,
      viewRange ? 30 : PAD_X,
      viewRange ? 28 : PAD_Y,
      true,
    );
  }, [viewRibbon, viewBins, viewRange]);

  const isClosedLoop = useMemo(() => {
    if (viewRange || viewRibbon.length < 8) return false;
    const first = viewRibbon[0];
    const last = viewRibbon[viewRibbon.length - 1];
    return (
      Math.hypot(first.center_x - last.center_x, first.center_z - last.center_z) < 90
    );
  }, [viewRibbon, viewRange]);

  const roadCenterPath = useMemo(() => {
    if (viewRibbon.length < 2) return "";
    const parts = viewRibbon.map((r, idx) => {
      const p = projector.project(r.center_x, r.center_z);
      return `${idx === 0 ? "M" : "L"}${p.px.toFixed(1)},${p.py.toFixed(1)}`;
    });
    if (isClosedLoop) parts.push("Z");
    return parts.join(" ");
  }, [viewRibbon, projector, isClosedLoop]);

  const asphaltWidthPx = useMemo(() => {
    if (!viewRange) return 17.5;
    return Math.max(20, Math.min(44, 13 * projector.scale));
  }, [viewRange, projector.scale]);

  const borderWidthPx = asphaltWidthPx + 5.2;

  const segments2D = useMemo(() => {
    if (viewRange) return [];
    const totalLen =
      trackLengthM ??
      (bins.length > 0 ? bins[bins.length - 1].distance_m : 1000);
    return buildTrackSegments2D(
      bins,
      fullRibbon,
      corners,
      totalLen,
      projector,
      asphaltWidthPx * 0.52,
      asphaltWidthPx * 0.5 + 24,
      segments,
    );
  }, [
    viewRange,
    bins,
    fullRibbon,
    corners,
    trackLengthM,
    projector,
    asphaltWidthPx,
    segments,
  ]);

  const activeSeg2D = useMemo(() => {
    if (segments2D.length === 0) return null;
    if (isolatedSegmentIndex !== null) {
      return segments2D.find((s) => s.index === isolatedSegmentIndex) ?? null;
    }
    if (selectedCorner) {
      return (
        segments2D.find(
          (s) => s.corner?.corner_index === selectedCorner.corner_index,
        ) ?? null
      );
    }
    return null;
  }, [segments2D, isolatedSegmentIndex, selectedCorner]);

  const selectedSegmentPath = useMemo(() => {
    if (viewRange || !activeSeg2D || fullRibbon.length < 4) return "";
    const pts = fullRibbon.filter((r) =>
      activeSeg2D.endM >= activeSeg2D.startM
        ? r.distance_m >= activeSeg2D.startM && r.distance_m <= activeSeg2D.endM
        : r.distance_m >= activeSeg2D.startM || r.distance_m <= activeSeg2D.endM,
    );
    if (pts.length < 2) return "";
    return pts
      .map((r, i) => {
        const p = projector.project(r.center_x, r.center_z);
        return `${i === 0 ? "M" : "L"}${p.px.toFixed(1)},${p.py.toFixed(1)}`;
      })
      .join(" ");
  }, [viewRange, activeSeg2D, fullRibbon, projector]);

  const zoomedTrackPaths = useMemo(() => {
    if (!viewRange || viewRibbon.length < 2) return null;
    const leftPts = viewRibbon.map((r) => projector.project(r.left_x, r.left_z));
    const rightPts = viewRibbon.map((r) => projector.project(r.right_x, r.right_z));
    return {
      surface: buildTrackSurfacePolygonPath(leftPts, rightPts, false),
      leftEdge: buildSmoothSvgSplinePath(leftPts, false),
      rightEdge: buildSmoothSvgSplinePath(rightPts, false),
    };
  }, [viewRange, viewRibbon, projector]);

  const refLinePath = useMemo(() => {
    if (viewBins.length < 2) return "";
    const pts = viewBins.map((b) => projector.project(b.ref_x, b.ref_z));
    return buildSmoothSvgSplinePath(pts, isClosedLoop);
  }, [viewBins, projector, isClosedLoop]);

  const targetLinePath = useMemo(() => {
    if (viewBins.length < 2) return "";
    const pts = viewBins.map((b) => projector.project(b.target_x, b.target_z));
    return buildSmoothSvgSplinePath(pts, isClosedLoop);
  }, [viewBins, projector, isClosedLoop]);

  const zoomMarkers = useMemo(() => {
    if (!viewRange || !selectedCorner || viewBins.length === 0) return [];
    const out: Array<{
      key: string;
      label: string;
      px: number;
      py: number;
      color: string;
      offsetY: number;
    }> = [];

    for (const beforeM of [150, 100, 50, 0]) {
      const targetD = selectedCorner.apex_m - beforeM;
      const b = viewBins[findIndexByDistance(viewBins, targetD)];
      if (!b || Math.abs(b.distance_m - targetD) > 15) continue;
      const p = projector.project(b.ref_x, b.ref_z);
      out.push({
        key: `d-${beforeM}`,
        label: beforeM === 0 ? "ÁPICE" : `-${beforeM} m`,
        px: p.px,
        py: p.py,
        color: beforeM === 0 ? "#F59E0B" : "#D4D4D8",
        offsetY: -12,
      });
    }

    if (selectedCorner.brake_before_apex_target_m !== null) {
      const d = selectedCorner.apex_m - selectedCorner.brake_before_apex_target_m;
      const b = viewBins[findIndexByDistance(viewBins, d)];
      if (b) {
        const p = projector.project(b.target_x, b.target_z);
        out.push({
          key: "bt",
          label: `FRENO TÚ (${selectedCorner.brake_before_apex_target_m.toFixed(0)} m)`,
          px: p.px,
          py: p.py,
          color: "#F97316",
          offsetY: 16,
        });
      }
    }

    if (selectedCorner.brake_before_apex_ref_m !== null) {
      const d = selectedCorner.apex_m - selectedCorner.brake_before_apex_ref_m;
      const b = viewBins[findIndexByDistance(viewBins, d)];
      if (b) {
        const p = projector.project(b.ref_x, b.ref_z);
        out.push({
          key: "br",
          label: `FRENO REF (${selectedCorner.brake_before_apex_ref_m.toFixed(0)} m)`,
          px: p.px,
          py: p.py,
          color: "#38BDF8",
          offsetY: -22,
        });
      }
    }

    return out;
  }, [viewRange, selectedCorner, viewBins, projector]);

  const activeCursorBin = useMemo(() => {
    if (cursorDistanceM === null || viewBins.length === 0) return null;
    return viewBins[findIndexByDistance(viewBins, cursorDistanceM)] ?? null;
  }, [viewBins, cursorDistanceM]);

  const totalSegmentsCount =
    (segments && segments.length > 0 ? segments.length : segments2D.length) || 0;

  const handleStepSegment = (dir: -1 | 1) => {
    if (totalSegmentsCount === 0 || !onSelectSegment) return;
    if (isolatedSegmentIndex === null) {
      const initial = activeSeg2D?.index ?? (dir === 1 ? 1 : totalSegmentsCount);
      onSelectSegment(initial);
      return;
    }
    const zeroBased =
      (isolatedSegmentIndex - 1 + dir + totalSegmentsCount) % totalSegmentsCount;
    onSelectSegment(zeroBased + 1);
  };

  const stepperSegmentMeta = useMemo(() => {
    if (isolatedSegmentIndex !== null) {
      const seg = segments?.find((s) => s.segment_index === isolatedSegmentIndex);
      if (seg) {
        const sec = seg.delta_ms / 1000;
        return {
          title: `Segmento ${seg.segment_index}: ${sec > 0.0005 ? "+" : ""}${sec.toFixed(3)}`,
          isIsolated: true,
        };
      }
      if (activeSeg2D) {
        return {
          title: `Segmento ${activeSeg2D.index}: ${activeSeg2D.deltaSec > 0.0005 ? "+" : ""}${activeSeg2D.deltaSec.toFixed(3)}`,
          isIsolated: true,
        };
      }
    }
    return {
      title:
        totalSegmentsCount > 0
          ? `Toda la vuelta (${totalSegmentsCount} segmentos)`
          : "Toda la vuelta",
      isIsolated: false,
    };
  }, [isolatedSegmentIndex, segments, activeSeg2D, totalSegmentsCount]);

  return (
    <section
      className="fda-panel flex shrink-0 flex-col overflow-hidden"
      aria-label="Mapa de trazadas 2D"
    >
      {/* Top Map Header */}
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[rgb(255_255_255/10%)] px-3 py-2">
        <div className="flex flex-wrap items-center gap-2.5 text-xs">
          <h3 className="font-semibold text-white">
            {zoomToCorner && (activeCanonicalSegment || selectedCorner)
              ? `${activeCanonicalSegment?.label ?? selectedCorner?.label} · Tramo ampliado`
              : "Mapa de segmentos y trazadas 2D"}
          </h3>
          <span className="hidden items-center gap-3 text-[11px] text-[#A8A8A8] sm:inline-flex">
            <span className="inline-flex items-center gap-1.5">
              <span className="h-0.5 w-3.5 bg-[#F97316]" /> Tu vuelta
            </span>
            <span className="inline-flex items-center gap-1.5">
              <span className="h-0.5 w-3.5 bg-[#38BDF8]" /> Referencia
            </span>
          </span>
        </div>

        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => setShowRacingLines((v) => !v)}
            aria-pressed={showRacingLines}
            className="btn-base btn-secondary min-h-7 px-2.5 py-0.5 text-[11px]"
            title="Mostrar u ocultar líneas de trazada sobre el asfalto"
          >
            <Eye className="h-3.5 w-3.5" strokeWidth={1.5} />
            <span>{showRacingLines ? "Trazadas: Sí" : "Solo pista"}</span>
          </button>

          <button
            type="button"
            onClick={onToggleZoom}
            disabled={!selectedCorner && !activeCanonicalSegment}
            className="btn-base btn-secondary min-h-7 px-2.5 py-0.5 text-[11px]"
          >
            {zoomToCorner ? (
              <>
                <Minimize2 className="h-3.5 w-3.5" strokeWidth={1.5} /> Circuito
              </>
            ) : (
              <>
                <Maximize2 className="h-3.5 w-3.5" strokeWidth={1.5} /> Zoom tramo
              </>
            )}
          </button>
        </div>
      </div>

      {/* Main 2D Circuit SVG Canvas — Full-bleed aspect-matched viewport */}
      <div className="relative bg-[#141619]">
        <svg
          viewBox={`0 0 ${SVG_W} ${SVG_H}`}
          className={`w-full select-none ${
            expandedStage ? "h-[460px] sm:h-[540px]" : "h-[400px] sm:h-[450px]"
          }`}
          onMouseLeave={() => onCursorDistanceChange(null)}
        >
          {/* 1. Double-walled circuit ribbon (or true variable-width metric borders when zoomed) */}
          {zoomedTrackPaths ? (
            <g>
              <path
                d={zoomedTrackPaths.surface}
                fill="#262930"
                fillRule="evenodd"
              />
              <path
                d={zoomedTrackPaths.leftEdge}
                fill="none"
                stroke="#D4D4D8"
                strokeWidth={1.6}
                strokeLinecap="round"
                strokeLinejoin="round"
              />
              <path
                d={zoomedTrackPaths.rightEdge}
                fill="none"
                stroke="#D4D4D8"
                strokeWidth={1.6}
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            </g>
          ) : roadCenterPath ? (
            <g>
              <path
                d={roadCenterPath}
                fill="none"
                stroke="#EA580C"
                strokeWidth={borderWidthPx}
                strokeLinecap="round"
                strokeLinejoin="round"
              />
              {selectedSegmentPath ? (
                <path
                  d={selectedSegmentPath}
                  fill="none"
                  stroke="#22C55E"
                  strokeWidth={borderWidthPx + 2.4}
                  strokeLinecap="butt"
                  strokeLinejoin="round"
                />
              ) : null}
              <path
                d={roadCenterPath}
                fill="none"
                stroke="#2D3036"
                strokeWidth={asphaltWidthPx}
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            </g>
          ) : null}

          {/* 2. Racing lines */}
          {showRacingLines || zoomToCorner ? (
            <g>
              <path
                d={refLinePath}
                fill="none"
                stroke="#38BDF8"
                strokeWidth={zoomToCorner ? 2.2 : 1.45}
                strokeDasharray={zoomToCorner ? undefined : "4 3"}
                strokeOpacity={0.92}
              />
              <path
                d={targetLinePath}
                fill="none"
                stroke="#F97316"
                strokeWidth={zoomToCorner ? 2.4 : 1.65}
                strokeOpacity={0.96}
              />
            </g>
          ) : null}

          {/* 3. White perpendicular segment divider ticks */}
          {segments2D.map((seg) => (
            <line
              key={`div-${seg.index}`}
              x1={seg.dividerA.px}
              y1={seg.dividerA.py}
              x2={seg.dividerB.px}
              y2={seg.dividerB.py}
              stroke="#FFFFFF"
              strokeWidth={2.8}
              strokeLinecap="butt"
            />
          ))}

          {/* 4. TrackTitan-style Green Rectangular Segment Highlight Frame */}
          {!viewRange && activeSeg2D ? (
            <rect
              data-testid="active-segment-frame"
              x={activeSeg2D.boundsBox.x}
              y={activeSeg2D.boundsBox.y}
              width={activeSeg2D.boundsBox.width}
              height={activeSeg2D.boundsBox.height}
              rx={2}
              fill="rgba(34, 197, 94, 0.06)"
              stroke="#4ADE80"
              strokeWidth={2.5}
              className="pointer-events-none"
            />
          ) : null}

          {/* 5. Numbered Circular Segment Badges (White unselected, Green active) */}
          {segments2D.map((seg) => {
            const isSelected = activeSeg2D?.index === seg.index;
            const deltaText = `${seg.deltaSec > 0.0005 ? "+" : ""}${seg.deltaSec.toFixed(3)}`;
            const deltaColor =
              seg.deltaSec > 0.02
                ? "#FCA5A5"
                : seg.deltaSec < -0.02
                  ? "#6EE7B7"
                  : "#D4D4D8";
            const textX =
              seg.labelAlign === "right"
                ? seg.badgePos.px + 16
                : seg.badgePos.px - 16;

            return (
              <g
                key={`badge-${seg.index}`}
                role="button"
                aria-label={`Separar Segmento ${seg.index}`}
                className="cursor-pointer"
                onClick={() => {
                  onCursorDistanceChange(seg.startM);
                  if (onSelectSegment) {
                    onSelectSegment(
                      isolatedSegmentIndex === seg.index ? null : seg.index,
                    );
                  }
                  if (seg.corner && onSelectCorner) {
                    onSelectCorner(seg.corner);
                  }
                }}
              >
                <circle
                  cx={seg.badgePos.px}
                  cy={seg.badgePos.py}
                  r={13}
                  fill={isSelected ? "#22C55E" : "#F4F4F5"}
                  stroke={isSelected ? "#14532D" : "#18181B"}
                  strokeWidth={1.8}
                />
                <text
                  x={seg.badgePos.px}
                  y={seg.badgePos.py + 4}
                  textAnchor="middle"
                  fill="#0B0B0B"
                  fontSize={11.5}
                  fontWeight={800}
                  fontFamily="Inter, system-ui, sans-serif"
                >
                  {seg.index}
                </text>
                {isolatedSegmentIndex === null ? (
                  <text
                    x={textX}
                    y={seg.badgePos.py + 4}
                    textAnchor={seg.labelAlign === "right" ? "start" : "end"}
                    fill={deltaColor}
                    fontSize={11}
                    fontWeight={700}
                    fontFamily="JetBrains Mono, Consolas, monospace"
                  >
                    {deltaText}
                  </text>
                ) : null}
              </g>
            );
          })}

          {/* 6. Zoomed-tramo braking & distance markers */}
          {zoomMarkers.map((zm) => (
            <g key={zm.key}>
              <circle
                cx={zm.px}
                cy={zm.py}
                r={5.2}
                fill={zm.color}
                stroke="#0B0B0B"
                strokeWidth={1.5}
              />
              <text
                x={zm.px + 9}
                y={zm.py + zm.offsetY}
                fill={zm.color}
                stroke="#0E1014"
                strokeWidth={3}
                paintOrder="stroke"
                fontSize={11.5}
                fontWeight={800}
                fontFamily="JetBrains Mono, Consolas, monospace"
              >
                {zm.label}
              </text>
            </g>
          ))}

          {/* 7. Live scrub cursor dots */}
          {activeCursorBin
            ? (() => {
                const tp = projector.project(
                  activeCursorBin.target_x,
                  activeCursorBin.target_z,
                );
                const rp = projector.project(
                  activeCursorBin.ref_x,
                  activeCursorBin.ref_z,
                );
                return (
                  <g>
                    <circle
                      cx={rp.px}
                      cy={rp.py}
                      r={5.2}
                      fill="#38BDF8"
                      stroke="#0B0B0B"
                      strokeWidth={1.6}
                    />
                    <circle
                      cx={tp.px}
                      cy={tp.py}
                      r={5.6}
                      fill="#F97316"
                      stroke="#FFFFFF"
                      strokeWidth={1.6}
                    />
                  </g>
                );
              })()
            : null}
        </svg>

        {activeCursorBin ? (
          <div className="pointer-events-none absolute right-2.5 top-2.5 rounded border border-[rgb(255_255_255/12%)] bg-[#161616]/95 px-2.5 py-1 font-mono text-[10px] text-[#A8A8A8]">
            Dist: <span className="text-white">{activeCursorBin.distance_m.toFixed(0)} m</span> ·{" "}
            Delta:{" "}
            <span
              className={
                activeCursorBin.delta_ms > 0 ? "text-[#FCA5A5]" : "text-[#6EE7B7]"
              }
            >
              {activeCursorBin.delta_ms >= 0 ? "+" : ""}
              {(activeCursorBin.delta_ms / 1000).toFixed(3)} s
            </span>
          </div>
        ) : null}
      </div>

      {/* Bottom TrackTitan-style `< Segmento X: +0.000 >` Stepper Bar */}
      <div className="flex items-center justify-between gap-2 border-t border-[rgb(255_255_255/10%)] bg-[#111317] px-3 py-2">
        <button
          type="button"
          onClick={() => handleStepSegment(-1)}
          disabled={totalSegmentsCount === 0}
          aria-label="Segmento anterior"
          className="btn-base btn-ghost min-h-7 w-8 px-0 text-white"
        >
          <ChevronLeft className="h-4 w-4" strokeWidth={2} />
        </button>

        <div className="flex flex-wrap items-center justify-center gap-2 text-center">
          <span
            data-testid="segment-stepper-label"
            className="font-mono text-xs font-bold text-white"
          >
            {stepperSegmentMeta.title}
          </span>
          {stepperSegmentMeta.isIsolated && onSelectSegment ? (
            <button
              type="button"
              onClick={() => onSelectSegment(null)}
              className="rounded border border-[rgb(255_255_255/14%)] bg-[#1F2229] px-2 py-0.5 text-[10px] font-semibold text-[#A8A8A8] hover:text-white"
            >
              Ver toda la vuelta
            </button>
          ) : null}
        </div>

        <button
          type="button"
          onClick={() => handleStepSegment(1)}
          disabled={totalSegmentsCount === 0}
          aria-label="Segmento siguiente"
          className="btn-base btn-ghost min-h-7 w-8 px-0 text-white"
        >
          <ChevronRight className="h-4 w-4" strokeWidth={2} />
        </button>
      </div>
    </section>
  );
});
