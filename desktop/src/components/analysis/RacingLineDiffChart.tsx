import { Compass, Minus, Plus, RotateCcw, Settings } from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type {
  AlignedTraceBin,
  CornerLossInsight,
  TrackRibbonPoint,
  TrackSegmentAnalysis,
} from "../../types/engineer";
import {
  buildSmoothSvgSplinePath,
  buildTrackSurfacePolygonPath,
  sample2DRacingLineAtDistance,
} from "./racingLineSpline";
import {
  build2DProjector,
  ensureTrackRibbon,
  type ScreenPoint,
} from "./track2dProjection";

interface RacingLineDiffChartProps {
  bins: AlignedTraceBin[];
  trackRibbon?: TrackRibbonPoint[];
  selectedCorner: CornerLossInsight | null;
  isolatedSegment: TrackSegmentAnalysis | null;
  cursorDistanceM: number | null;
  onCursorDistanceChange: (distanceM: number | null) => void;
}

const VIEW_W = 680;
const VIEW_H = 380;
const PAD_PX = 34;

export const RacingLineDiffChart = memo(function RacingLineDiffChart({
  bins,
  trackRibbon,
  selectedCorner,
  isolatedSegment,
  cursorDistanceM,
  onCursorDistanceChange,
}: RacingLineDiffChartProps) {
  const [zoomFactor, setZoomFactor] = useState<number>(2.8);
  const [rotationEnabled, setRotationEnabled] = useState<boolean>(false);
  const [followCursor, setFollowCursor] = useState<boolean>(true);
  const [showTrackBorders, setShowTrackBorders] = useState<boolean>(true);
  const [lineWeight, setLineWeight] = useState<"normal" | "bold">("bold");
  const [settingsOpen, setSettingsOpen] = useState<boolean>(false);
  const [panPx, setPanPx] = useState<{ x: number; y: number }>({ x: 0, y: 0 });

  const dragRef = useRef<{
    active: boolean;
    startX: number;
    startY: number;
    originX: number;
    originY: number;
  }>({ active: false, startX: 0, startY: 0, originX: 0, originY: 0 });

  const fullRibbon = useMemo(
    () => ensureTrackRibbon(bins, trackRibbon),
    [bins, trackRibbon],
  );

  // Determine focus distance when cursor is idle
  const effectiveDistanceM = useMemo(() => {
    if (cursorDistanceM !== null) return cursorDistanceM;
    if (isolatedSegment) return isolatedSegment.anchor_m;
    if (selectedCorner) return selectedCorner.apex_m;
    return bins[Math.floor(bins.length * 0.25)]?.distance_m ?? 0;
  }, [cursorDistanceM, isolatedSegment, selectedCorner, bins]);

  // Reset manual pan when user switches corner or isolated segment
  useEffect(() => {
    setPanPx({ x: 0, y: 0 });
  }, [isolatedSegment?.segment_index, selectedCorner?.corner_index]);

  const sampledState = useMemo(
    () => sample2DRacingLineAtDistance(bins, effectiveDistanceM),
    [bins, effectiveDistanceM],
  );

  const isClosedLoop = useMemo(() => {
    if (fullRibbon.length < 10) return false;
    const first = fullRibbon[0];
    const last = fullRibbon[fullRibbon.length - 1];
    return (
      Math.hypot(first.center_x - last.center_x, first.center_z - last.center_z) < 90
    );
  }, [fullRibbon]);

  // Base isometric/right-handed 2D projector across the circuit (metric scale preserved!)
  const baseProjector = useMemo(() => {
    const coords: Array<{ x: number; z: number }> = [];
    for (const r of fullRibbon) {
      coords.push({ x: r.left_x, z: r.left_z });
      coords.push({ x: r.right_x, z: r.right_z });
    }
    for (const b of bins) {
      coords.push({ x: b.target_x, z: b.target_z });
      coords.push({ x: b.ref_x, z: b.ref_z });
    }
    return build2DProjector(coords, VIEW_W, VIEW_H, PAD_PX, PAD_PX, true);
  }, [fullRibbon, bins]);

  // Project full track edges and racing lines once per lap/comparison
  const projectedGeometry = useMemo(() => {
    const leftPts: ScreenPoint[] = fullRibbon.map((r) =>
      baseProjector.project(r.left_x, r.left_z),
    );
    const rightPts: ScreenPoint[] = fullRibbon.map((r) =>
      baseProjector.project(r.right_x, r.right_z),
    );
    const refPts: ScreenPoint[] = bins.map((b) =>
      baseProjector.project(b.ref_x, b.ref_z),
    );
    const targetPts: ScreenPoint[] = bins.map((b) =>
      baseProjector.project(b.target_x, b.target_z),
    );

    return {
      surfacePath: buildTrackSurfacePolygonPath(leftPts, rightPts, isClosedLoop),
      leftEdgePath: buildSmoothSvgSplinePath(leftPts, isClosedLoop),
      rightEdgePath: buildSmoothSvgSplinePath(rightPts, isClosedLoop),
      refLinePath: buildSmoothSvgSplinePath(refPts, isClosedLoop),
      targetLinePath: buildSmoothSvgSplinePath(targetPts, isClosedLoop),
    };
  }, [fullRibbon, bins, baseProjector, isClosedLoop]);

  // Compute cursor screen coordinates & heading angle in projected screen space
  const cursorScreen = useMemo(() => {
    if (!sampledState) {
      return {
        targetPt: { px: VIEW_W * 0.5, py: VIEW_H * 0.5 },
        refPt: { px: VIEW_W * 0.5, py: VIEW_H * 0.5 },
        screenHeadingDeg: 0,
      };
    }
    const targetPt = baseProjector.project(sampledState.targetX, sampledState.targetZ);
    const refPt = baseProjector.project(sampledState.refX, sampledState.refZ);

    // Project unit forward vector to compute exact screen-space heading for "Activar rotación"
    const aheadX = sampledState.refX + Math.sin(sampledState.headingRad) * 10;
    const aheadZ = sampledState.refZ + Math.cos(sampledState.headingRad) * 10;
    const aheadPt = baseProjector.project(aheadX, aheadZ);
    const sdx = aheadPt.px - refPt.px;
    const sdy = aheadPt.py - refPt.py;
    // Angle needed to rotate `(sdx, sdy)` so forward points straight UP `(0, -1)` on screen
    const currentAngleDeg = (Math.atan2(sdy, sdx) * 180) / Math.PI;
    const rotateToUpDeg = -90 - currentAngleDeg;

    return {
      targetPt,
      refPt,
      screenHeadingDeg: rotateToUpDeg,
    };
  }, [sampledState, baseProjector]);

  const handleZoomStep = useCallback((multiplier: number) => {
    setZoomFactor((prev) =>
      Math.max(1.0, Math.min(16.0, Number((prev * multiplier).toFixed(2)))),
    );
  }, []);

  const handleToggleRotation = useCallback(() => {
    setRotationEnabled((prev) => {
      const next = !prev;
      if (next) {
        setFollowCursor(true);
        setPanPx({ x: 0, y: 0 });
        setZoomFactor((z) => (z < 2.6 ? 3.8 : z));
      }
      return next;
    });
  }, []);

  const handleResetView = useCallback(() => {
    setZoomFactor(2.8);
    setRotationEnabled(false);
    setFollowCursor(true);
    setPanPx({ x: 0, y: 0 });
  }, []);

  // Camera transform matrix around center of viewport:
  // If `followCursor` (or `zoomFactor > 1.05`), anchor camera on `targetPt` (plus user drag pan)
  const cameraTransform = useMemo(() => {
    const cx = VIEW_W * 0.5;
    const cy = rotationEnabled ? VIEW_H * 0.62 : VIEW_H * 0.5;
    const anchorX =
      followCursor || rotationEnabled ? cursorScreen.targetPt.px : VIEW_W * 0.5;
    const anchorY =
      followCursor || rotationEnabled ? cursorScreen.targetPt.py : VIEW_H * 0.5;
    const rotDeg = rotationEnabled ? cursorScreen.screenHeadingDeg : 0;

    return `translate(${(cx + panPx.x).toFixed(2)} ${(cy + panPx.y).toFixed(2)}) rotate(${rotDeg.toFixed(2)}) scale(${zoomFactor.toFixed(3)}) translate(${(-anchorX).toFixed(2)} ${(-anchorY).toFixed(2)})`;
  }, [
    followCursor,
    rotationEnabled,
    cursorScreen.targetPt.px,
    cursorScreen.targetPt.py,
    cursorScreen.screenHeadingDeg,
    panPx.x,
    panPx.y,
    zoomFactor,
  ]);

  // Keep visual stroke widths crisp and proportional regardless of zoom level (`vector-effect` math)
  const invScale = 1 / Math.max(1, Math.pow(zoomFactor, 0.72));
  const edgeStrokeW = Math.max(0.32, 1.35 * invScale);
  const racingStrokeW =
    (lineWeight === "bold" ? 4.4 : 2.9) * invScale;
  const markerRadius = Math.max(1.4, 9.2 * invScale);

  const lateralSummary = useMemo(() => {
    if (!sampledState) return null;
    const absM = Math.abs(sampledState.lateralDiffM);
    if (absM < 0.12) {
      return { label: "Misma línea (0.0 m)", tone: "text-[#10B981]" };
    }
    const sideLabel = sampledState.lateralDiffM > 0 ? "der." : "izq.";
    return {
      label: `Δ Trazada: ${absM.toFixed(2)} m (${sideLabel})`,
      tone: absM > 1.8 ? "text-[#F97316]" : "text-white",
    };
  }, [sampledState]);

  return (
    <section
      className="fda-panel flex shrink-0 flex-col overflow-hidden"
      aria-label="Diferencias de trazada en pista"
      data-testid="racing-line-diff-chart"
    >
      {/* Clean Header Bar */}
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[rgb(255_255_255/10%)] px-3 py-2">
        <div className="flex flex-wrap items-center gap-2.5 text-xs">
          <h3 className="font-semibold text-white">Diferencias de Trazada</h3>
          <span className="inline-flex items-center gap-3 text-[11px] text-[#A8A8A8]">
            <span className="inline-flex items-center gap-1.5">
              <span className="h-1 w-3.5 rounded-full bg-[#F97316]" /> Tu vuelta
            </span>
            <span className="inline-flex items-center gap-1.5">
              <span className="h-1 w-3.5 rounded-full bg-[#2563EB]" /> Referencia
            </span>
          </span>
        </div>

        <div className="flex items-center gap-2 font-mono text-[11px] tabular">
          {sampledState ? (
            <span className="text-[#A8A8A8]">
              <strong className="text-white">
                {sampledState.distanceM.toFixed(0)} m
              </strong>
            </span>
          ) : null}
          {lateralSummary ? (
            <span
              data-testid="racing-line-lateral-delta"
              className={`rounded border border-[rgb(255_255_255/10%)] bg-[#14161A] px-2 py-0.5 font-semibold ${lateralSummary.tone}`}
            >
              {lateralSummary.label}
            </span>
          ) : null}
        </div>
      </div>

      {/* Interactive Metric-Calibrated Racing-Line Canvas */}
      <div
        className="relative select-none overflow-hidden bg-[#181A1F]"
        onWheel={(e) => {
          e.preventDefault();
          handleZoomStep(e.deltaY < 0 ? 1.18 : 1 / 1.18);
        }}
      >
        <svg
          viewBox={`0 0 ${VIEW_W} ${VIEW_H}`}
          className="h-[340px] w-full cursor-grab active:cursor-grabbing sm:h-[370px]"
          onPointerDown={(e) => {
            dragRef.current = {
              active: true,
              startX: e.clientX,
              startY: e.clientY,
              originX: panPx.x,
              originY: panPx.y,
            };
          }}
          onPointerMove={(e) => {
            if (!dragRef.current.active) return;
            const dx = e.clientX - dragRef.current.startX;
            const dy = e.clientY - dragRef.current.startY;
            setPanPx({
              x: dragRef.current.originX + dx,
              y: dragRef.current.originY + dy,
            });
          }}
          onPointerUp={() => {
            dragRef.current.active = false;
          }}
          onPointerLeave={() => {
            dragRef.current.active = false;
          }}
          onDoubleClick={handleResetView}
        >
          <g transform={cameraTransform}>
            {/* 1. True variable-width asphalt surface & crisp white/gray track borders */}
            {showTrackBorders && projectedGeometry.surfacePath ? (
              <g>
                <path
                  d={projectedGeometry.surfacePath}
                  fill="rgba(36, 40, 48, 0.72)"
                  fillRule="evenodd"
                />
                <path
                  d={projectedGeometry.leftEdgePath}
                  fill="none"
                  stroke="rgba(212, 212, 216, 0.75)"
                  strokeWidth={edgeStrokeW}
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
                <path
                  d={projectedGeometry.rightEdgePath}
                  fill="none"
                  stroke="rgba(212, 212, 216, 0.75)"
                  strokeWidth={edgeStrokeW}
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
              </g>
            ) : null}

            {/* 2. Smooth Catmull-Rom Reference (Blue) & Target (Orange) Racing Lines */}
            <path
              d={projectedGeometry.targetLinePath}
              fill="none"
              stroke="#EA580C"
              strokeWidth={racingStrokeW}
              strokeLinecap="round"
              strokeLinejoin="round"
            />
            <path
              d={projectedGeometry.refLinePath}
              fill="none"
              stroke="#2563EB"
              strokeWidth={racingStrokeW}
              strokeLinecap="round"
              strokeLinejoin="round"
            />

            {/* 3. Live Synchronized Car Position Markers */}
            {sampledState ? (
              <g
                className="cursor-pointer"
                onClick={() => onCursorDistanceChange(sampledState.distanceM)}
              >
                {sampledState.totalGapM > 0.35 ? (
                  <line
                    x1={cursorScreen.refPt.px}
                    y1={cursorScreen.refPt.py}
                    x2={cursorScreen.targetPt.px}
                    y2={cursorScreen.targetPt.py}
                    stroke="rgba(255, 255, 255, 0.45)"
                    strokeWidth={edgeStrokeW}
                    strokeDasharray={`${edgeStrokeW * 2} ${edgeStrokeW * 1.5}`}
                  />
                ) : null}
                <circle
                  cx={cursorScreen.refPt.px}
                  cy={cursorScreen.refPt.py}
                  r={markerRadius * 0.62}
                  fill="#38BDF8"
                  stroke="#0B0C0F"
                  strokeWidth={edgeStrokeW * 0.9}
                />
                <circle
                  cx={cursorScreen.targetPt.px}
                  cy={cursorScreen.targetPt.py}
                  r={markerRadius}
                  fill="#F97316"
                  stroke="#181A1F"
                  strokeWidth={edgeStrokeW * 0.85}
                />
              </g>
            ) : null}
          </g>
        </svg>

        {/* Left HUD Overlay Controls matching User Screenshot 1 */}
        <div className="absolute bottom-3 left-3 flex flex-col gap-1.5">
          <button
            type="button"
            onClick={() => handleZoomStep(1.35)}
            className="inline-flex items-center gap-2 rounded-[4px] border border-[rgb(255_255_255/12%)] bg-[#14161A]/90 px-2.5 py-1.5 text-xs font-medium text-white backdrop-blur-sm transition-colors hover:border-white/30 hover:bg-[#1E2128]"
          >
            <span className="inline-flex h-5 w-5 items-center justify-center rounded-[3px] border border-white/75">
              <Plus className="h-3.5 w-3.5" strokeWidth={2.2} />
            </span>
            <span>Acercar</span>
          </button>

          <button
            type="button"
            onClick={() => handleZoomStep(1 / 1.35)}
            className="inline-flex items-center gap-2 rounded-[4px] border border-[rgb(255_255_255/12%)] bg-[#14161A]/90 px-2.5 py-1.5 text-xs font-medium text-white backdrop-blur-sm transition-colors hover:border-white/30 hover:bg-[#1E2128]"
          >
            <span className="inline-flex h-5 w-5 items-center justify-center rounded-[3px] border border-white/75">
              <Minus className="h-3.5 w-3.5" strokeWidth={2.2} />
            </span>
            <span>Alejar</span>
          </button>

          <button
            type="button"
            onClick={handleToggleRotation}
            aria-pressed={rotationEnabled}
            className={`inline-flex items-center gap-2 rounded-[4px] border px-2.5 py-1.5 text-xs font-medium backdrop-blur-sm transition-colors ${
              rotationEnabled
                ? "border-[#F97316] bg-[#F97316]/20 text-white"
                : "border-[rgb(255_255_255/12%)] bg-[#14161A]/90 text-white hover:border-white/30 hover:bg-[#1E2128]"
            }`}
          >
            <Compass className="h-5 w-5 shrink-0" strokeWidth={1.9} />
            <span>{rotationEnabled ? "Rotación activa" : "Activar rotación"}</span>
          </button>

          <button
            type="button"
            onClick={() => setSettingsOpen((o) => !o)}
            aria-expanded={settingsOpen}
            className={`inline-flex items-center gap-2 rounded-[4px] border px-2.5 py-1.5 text-xs font-medium backdrop-blur-sm transition-colors ${
              settingsOpen
                ? "border-white/35 bg-[#22262F] text-white"
                : "border-[rgb(255_255_255/12%)] bg-[#14161A]/90 text-white hover:border-white/30 hover:bg-[#1E2128]"
            }`}
          >
            <Settings className="h-5 w-5 shrink-0" strokeWidth={1.9} />
            <span>Ajustes</span>
          </button>
        </div>

        {/* Zoom Level Pill & Reset */}
        <div className="absolute right-3 top-3 flex items-center gap-1.5">
          <span className="rounded border border-[rgb(255_255_255/12%)] bg-[#14161A]/90 px-2 py-0.5 font-mono text-[11px] text-[#A8A8A8] tabular">
            Zoom {zoomFactor.toFixed(1)}x
          </span>
          <button
            type="button"
            onClick={handleResetView}
            aria-label="Restablecer vista de diferencias de trazada"
            title="Restablecer zoom y centrado"
            className="btn-base btn-secondary h-6 w-6 px-0"
          >
            <RotateCcw className="h-3 w-3" strokeWidth={1.75} />
          </button>
        </div>

        {/* Compact Settings Popover */}
        {settingsOpen ? (
          <div
            role="dialog"
            aria-label="Ajustes de diferencias de trazada"
            className="absolute bottom-3 left-44 z-10 flex w-56 flex-col gap-2 rounded-[4px] border border-[rgb(255_255_255/16%)] bg-[#121419]/95 p-3 text-xs shadow-xl backdrop-blur-md"
          >
            <label className="flex cursor-pointer items-center justify-between gap-2 text-white">
              <span>Seguir cursor en pista</span>
              <input
                type="checkbox"
                checked={followCursor}
                onChange={(e) => setFollowCursor(e.target.checked)}
                className="accent-[#F97316]"
              />
            </label>
            <label className="flex cursor-pointer items-center justify-between gap-2 text-white">
              <span>Bordes reales de pista</span>
              <input
                type="checkbox"
                checked={showTrackBorders}
                onChange={(e) => setShowTrackBorders(e.target.checked)}
                className="accent-[#F97316]"
              />
            </label>
            <label className="flex items-center justify-between gap-2 text-white">
              <span>Grosor de línea</span>
              <select
                aria-label="Grosor de línea de trazada"
                value={lineWeight}
                onChange={(e) => setLineWeight(e.target.value as "normal" | "bold")}
                className="fda-input min-h-6 w-24 py-0.5 text-[11px]"
              >
                <option value="bold">Grueso</option>
                <option value="normal">Fino</option>
              </select>
            </label>
            <button
              type="button"
              onClick={() => {
                handleResetView();
                setSettingsOpen(false);
              }}
              className="btn-base btn-secondary mt-1 w-full py-1 text-[11px]"
            >
              Restablecer vista
            </button>
          </div>
        ) : null}
      </div>
    </section>
  );
});
