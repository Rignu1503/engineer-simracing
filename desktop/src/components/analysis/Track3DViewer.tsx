import { Pause, Play, RotateCcw, Signpost, X, ZoomIn, ZoomOut } from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Color,
  DirectionalLight,
  FogExp2,
  type Group,
  HemisphereLight,
  PerspectiveCamera,
  Scene,
  WebGLRenderer,
} from "three";
import type {
  CornerLossInsight,
  LapComparisonResult,
  TrackSegmentAnalysis,
} from "../../types/engineer";
import { formatLapTime } from "../../utils/formatters";
import {
  type CarPose3D,
  distanceForElapsedTime,
  samplePoseAtDistance,
} from "./pose3dSampler";
import { ensureTrackRibbon, findIndexByDistance } from "./track2dProjection";
import {
  applyPoseToCarRig,
  buildTrackWorldGroup,
  type CameraFollowHeading,
  type CameraPreset3D,
  createGtCarRig,
  disposeThreeScene,
  type GtCarRig,
  LAYER_REF,
  LAYER_TARGET,
  LAYER_WORLD,
  type LineColorMode3D,
  positionCameraForPose,
  setCarRigGhostMode,
  stepCameraFollowHeading,
  type SyncAxis3D,
  type ViewportSplit3D,
} from "./track3dSceneBuilder";

export type { CameraPreset3D, LineColorMode3D, SyncAxis3D, ViewportSplit3D };

interface Track3DViewerProps {
  comparison: LapComparisonResult;
  selectedCorner: CornerLossInsight | null;
  isolatedSegment?: TrackSegmentAnalysis | null;
  onClearIsolatedSegment?: () => void;
  cursorDistanceM: number | null;
  onCursorDistanceChange: (distanceM: number | null) => void;
}

const UI_SYNC_INTERVAL_MS = 42; // ~24 Hz React HUD/chart sync while WebGL renders at full 60/144 Hz

export const Track3DViewer = memo(function Track3DViewer({
  comparison,
  selectedCorner,
  isolatedSegment = null,
  onClearIsolatedSegment,
  cursorDistanceM,
  onCursorDistanceChange,
}: Track3DViewerProps) {
  const [cameraPreset, setCameraPreset] = useState<CameraPreset3D>("chase");
  const [viewportSplit, setViewportSplit] = useState<ViewportSplit3D>("dual");
  const [syncAxis, setSyncAxis] = useState<SyncAxis3D>("distance");
  const [lineColorMode, setLineColorMode] = useState<LineColorMode3D>("solid");
  const [showSigns, setShowSigns] = useState(true);
  const [isPlaying, setIsPlaying] = useState(false);
  const [playbackSpeed, setPlaybackSpeed] = useState<0.25 | 0.5 | 1 | 2>(1);
  const [zoom, setZoom] = useState(1);
  const [progress, setProgress] = useState(0);
  const [webglReady, setWebglReady] = useState(true);

  const containerRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const orbitRef = useRef({
    dragging: false,
    lastX: 0,
    lastY: 0,
    yaw: 0,
    pitch: 0,
  });

  const targetFollowRef = useRef<CameraFollowHeading>({
    dirX: 0,
    dirY: 0,
    dirZ: 1,
    initialized: false,
  });
  const refFollowRef = useRef<CameraFollowHeading>({
    dirX: 0,
    dirY: 0,
    dirZ: 1,
    initialized: false,
  });

  const resetCameraSprings = useCallback(() => {
    targetFollowRef.current.initialized = false;
    refFollowRef.current.initialized = false;
  }, []);

  const fullTrackMaxM = useMemo(() => {
    const lastBinD =
      comparison.bins.length > 0
        ? comparison.bins[comparison.bins.length - 1].distance_m
        : 1000;
    return Math.max(comparison.track_length_m, lastBinD, 100);
  }, [comparison]);

  const { rangeStartM, rangeEndM, rangeStartMs, rangeEndMs } = useMemo(() => {
    const totalMs = Math.max(comparison.target_lap_ms, comparison.ref_lap_ms, 1000);
    if (!isolatedSegment || comparison.bins.length < 2) {
      const firstBinD = comparison.bins[0]?.distance_m ?? 0;
      return {
        rangeStartM: firstBinD,
        rangeEndM: Math.max(firstBinD + 20, fullTrackMaxM),
        rangeStartMs: 0,
        rangeEndMs: totalMs,
      };
    }
    const sIdx = findIndexByDistance(comparison.bins, isolatedSegment.start_m);
    const eIdx = findIndexByDistance(comparison.bins, isolatedSegment.end_m);
    const sBin = comparison.bins[sIdx];
    const eBin = comparison.bins[eIdx];
    const sTime = Math.min(
      sBin?.target_lap_time_ms ?? 0,
      sBin?.ref_lap_time_ms ?? 0,
    );
    const eTime = Math.max(
      eBin?.target_lap_time_ms ?? sTime + 1000,
      eBin?.ref_lap_time_ms ?? sTime + 1000,
      sTime + 500,
    );
    return {
      rangeStartM: isolatedSegment.start_m,
      rangeEndM: Math.max(isolatedSegment.start_m + 15, isolatedSegment.end_m),
      rangeStartMs: sTime,
      rangeEndMs: eTime,
    };
  }, [isolatedSegment, comparison, fullTrackMaxM]);

  const rangeSpanM = Math.max(10, rangeEndM - rangeStartM);
  const rangeSpanMs = Math.max(500, rangeEndMs - rangeStartMs);

  const computePosesForProgress = useCallback(
    (p: number): { targetPose: CarPose3D | null; refPose: CarPose3D | null } => {
      if (comparison.bins.length === 0) {
        return { targetPose: null, refPose: null };
      }
      if (syncAxis === "distance") {
        const dist = rangeStartM + p * rangeSpanM;
        return {
          targetPose: samplePoseAtDistance(comparison.bins, dist, "target"),
          refPose: samplePoseAtDistance(comparison.bins, dist, "ref"),
        };
      }
      const elapsedMs = rangeStartMs + p * rangeSpanMs;
      const targetDist = distanceForElapsedTime(
        comparison.bins,
        elapsedMs,
        comparison.target_lap_ms,
        "target",
      );
      const refDist = distanceForElapsedTime(
        comparison.bins,
        elapsedMs,
        comparison.ref_lap_ms,
        "ref",
      );
      return {
        targetPose: samplePoseAtDistance(comparison.bins, targetDist, "target"),
        refPose: samplePoseAtDistance(comparison.bins, refDist, "ref"),
      };
    },
    [comparison, syncAxis, rangeStartM, rangeSpanM, rangeStartMs, rangeSpanMs],
  );

  const lastSegmentRef = useRef<number | null>(null);
  useEffect(() => {
    const nextSegIdx = isolatedSegment?.segment_index ?? null;
    if (lastSegmentRef.current === nextSegIdx) return;
    lastSegmentRef.current = nextSegIdx;
    resetCameraSprings();
    if (isolatedSegment) {
      progressRef.current = 0;
      setProgress(0);
    }
  }, [isolatedSegment, resetCameraSprings]);

  const lastCornerRef = useRef<number | null>(null);
  useEffect(() => {
    if (!selectedCorner || isolatedSegment) return;
    if (lastCornerRef.current === selectedCorner.corner_index) return;
    lastCornerRef.current = selectedCorner.corner_index;
    resetCameraSprings();
    const entryD = Math.max(rangeStartM, selectedCorner.apex_m - 140);
    const nextP = Math.max(0, Math.min(1, (entryD - rangeStartM) / rangeSpanM));
    progressRef.current = nextP;
    setProgress(nextP);
  }, [selectedCorner, isolatedSegment, rangeStartM, rangeSpanM, resetCameraSprings]);

  useEffect(() => {
    if (isPlaying || cursorDistanceM === null) return;
    const clamped = Math.max(rangeStartM, Math.min(rangeEndM, cursorDistanceM));
    const nextP = (clamped - rangeStartM) / rangeSpanM;
    resetCameraSprings();
    progressRef.current = nextP;
    setProgress(nextP);
  }, [
    cursorDistanceM,
    isPlaying,
    rangeStartM,
    rangeEndM,
    rangeSpanM,
    resetCameraSprings,
  ]);

  const { targetPose, refPose } = useMemo(
    () => computePosesForProgress(progress),
    [computePosesForProgress, progress],
  );

  const progressRef = useRef(progress);

  const threeStateRef = useRef<{
    renderer: WebGLRenderer;
    scene: Scene;
    camTarget: PerspectiveCamera;
    camRef: PerspectiveCamera;
    targetCar: GtCarRig;
    refCar: GtCarRig;
    signsGroup: Group | null;
    renderFrame: (
      overrideTarget?: CarPose3D | null,
      overrideRef?: CarPose3D | null,
      dtSec?: number,
    ) => void;
  } | null>(null);

  const latestRenderParamsRef = useRef({
    targetPose,
    refPose,
    cameraPreset,
    viewportSplit,
    zoom,
    showSigns,
  });
  latestRenderParamsRef.current = {
    targetPose,
    refPose,
    cameraPreset,
    viewportSplit,
    zoom,
    showSigns,
  };

  const renderThreeFrame = useCallback(
    (
      overrideTarget?: CarPose3D | null,
      overrideRef?: CarPose3D | null,
      dtSec = 0,
    ) => {
      const st = threeStateRef.current;
      const container = containerRef.current;
      if (!st || !container) return;

      const width = Math.max(1, container.clientWidth);
      const height = Math.max(1, container.clientHeight);

      const {
        targetPose: fallbackTPose,
        refPose: fallbackRPose,
        cameraPreset: preset,
        viewportSplit: split,
        zoom: zm,
        showSigns: signsVisible,
      } = latestRenderParamsRef.current;

      const tPose = overrideTarget !== undefined ? overrideTarget : fallbackTPose;
      const rPose = overrideRef !== undefined ? overrideRef : fallbackRPose;

      if (st.signsGroup) {
        st.signsGroup.visible = signsVisible;
      }

      if (tPose) {
        applyPoseToCarRig(st.targetCar, tPose, false);
        stepCameraFollowHeading(targetFollowRef.current, tPose, dtSec);
      }

      if (rPose) {
        applyPoseToCarRig(st.refCar, rPose, true);
        stepCameraFollowHeading(refFollowRef.current, rPose, dtSec);
      }

      const { yaw, pitch } = orbitRef.current;
      st.renderer.setScissorTest(true);

      if (split === "dual") {
        setCarRigGhostMode(st.targetCar, false);
        setCarRigGhostMode(st.refCar, false);

        const halfW = Math.max(1, Math.floor(width / 2));
        const rightW = Math.max(1, width - halfW);

        st.camTarget.aspect = halfW / height;
        st.camTarget.updateProjectionMatrix();
        st.camTarget.layers.disableAll();
        st.camTarget.layers.enable(LAYER_WORLD);
        st.camTarget.layers.enable(LAYER_TARGET);
        if (tPose) {
          positionCameraForPose(
            st.camTarget,
            tPose,
            preset,
            zm,
            yaw,
            pitch,
            targetFollowRef.current,
          );
        }
        st.renderer.setViewport(0, 0, halfW, height);
        st.renderer.setScissor(0, 0, halfW, height);
        st.renderer.render(st.scene, st.camTarget);

        st.camRef.aspect = rightW / height;
        st.camRef.updateProjectionMatrix();
        st.camRef.layers.disableAll();
        st.camRef.layers.enable(LAYER_WORLD);
        st.camRef.layers.enable(LAYER_REF);
        if (rPose) {
          positionCameraForPose(
            st.camRef,
            rPose,
            preset,
            zm,
            yaw,
            pitch,
            refFollowRef.current,
          );
        }
        st.renderer.setViewport(halfW, 0, rightW, height);
        st.renderer.setScissor(halfW, 0, rightW, height);
        st.renderer.render(st.scene, st.camRef);
      } else {
        setCarRigGhostMode(st.refCar, true, 0.46, 11);
        setCarRigGhostMode(st.targetCar, true, 0.52, 12);

        st.camTarget.aspect = width / height;
        st.camTarget.updateProjectionMatrix();
        st.camTarget.layers.disableAll();
        st.camTarget.layers.enable(LAYER_WORLD);
        st.camTarget.layers.enable(LAYER_TARGET);
        st.camTarget.layers.enable(LAYER_REF);
        if (tPose) {
          positionCameraForPose(
            st.camTarget,
            tPose,
            preset,
            zm,
            yaw,
            pitch,
            targetFollowRef.current,
          );
        }
        st.renderer.setViewport(0, 0, width, height);
        st.renderer.setScissor(0, 0, width, height);
        st.renderer.render(st.scene, st.camTarget);
      }
    },
    [],
  );

  // Direct VSync 60/120/144 Hz WebGL animation loop decoupled from React re-renders
  useEffect(() => {
    if (!isPlaying || comparison.bins.length < 2) return;
    let rafId = 0;
    let lastTs = performance.now();
    let lastUiSyncTs = lastTs;

    const step = (now: number) => {
      const dtSec = Math.min(0.08, Math.max(0.001, (now - lastTs) / 1000));
      lastTs = now;

      let nextP = progressRef.current;
      if (syncAxis === "time") {
        const deltaMs = dtSec * 1000 * playbackSpeed;
        nextP += deltaMs / rangeSpanMs;
      } else {
        const curDist = rangeStartM + nextP * rangeSpanM;
        const curPose = samplePoseAtDistance(comparison.bins, curDist, "target");
        const speedMps = Math.max(12, (curPose?.speedKmh ?? 140) / 3.6);
        const deltaM = speedMps * dtSec * playbackSpeed;
        nextP += deltaM / rangeSpanM;
      }

      let wrapped = false;
      if (nextP >= 1) {
        nextP -= 1;
        wrapped = true;
      }
      progressRef.current = nextP;

      if (wrapped) {
        resetCameraSprings();
      }

      const livePoses = computePosesForProgress(nextP);
      renderThreeFrame(
        livePoses.targetPose,
        livePoses.refPose,
        wrapped ? 0 : dtSec,
      );

      if (now - lastUiSyncTs >= UI_SYNC_INTERVAL_MS || wrapped) {
        lastUiSyncTs = now;
        setProgress(nextP);
        onCursorDistanceChange(rangeStartM + nextP * rangeSpanM);
      }

      rafId = requestAnimationFrame(step);
    };

    rafId = requestAnimationFrame(step);
    return () => {
      cancelAnimationFrame(rafId);
      setProgress(progressRef.current);
    };
  }, [
    isPlaying,
    playbackSpeed,
    syncAxis,
    comparison.bins,
    rangeStartM,
    rangeSpanM,
    rangeSpanMs,
    computePosesForProgress,
    renderThreeFrame,
    resetCameraSprings,
    onCursorDistanceChange,
  ]);

  useEffect(() => {
    const canvas = canvasRef.current;
    const container = containerRef.current;
    if (!canvas || !container) return;

    if (typeof WebGLRenderingContext === "undefined") {
      setWebglReady(false);
      return;
    }
    let glProbe: RenderingContext | null = null;
    try {
      glProbe = canvas.getContext("webgl2") ?? canvas.getContext("webgl");
    } catch {
      glProbe = null;
    }
    if (!glProbe) {
      setWebglReady(false);
      return;
    }

    let renderer: WebGLRenderer;
    try {
      renderer = new WebGLRenderer({
        canvas,
        antialias: true,
        powerPreference: "high-performance",
      });
    } catch {
      setWebglReady(false);
      return;
    }

    setWebglReady(true);
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    renderer.setClearColor(new Color("#0D0F13"), 1);

    const scene = new Scene();
    scene.background = new Color("#0D0F13");
    scene.fog = new FogExp2("#0D0F13", 0.0022);

    const hemi = new HemisphereLight("#FFFFFF", "#1F242D", 1.2);
    hemi.layers.enableAll();
    scene.add(hemi);

    const sun = new DirectionalLight("#FFF7ED", 1.3);
    sun.position.set(120, 260, 90);
    sun.layers.enableAll();
    scene.add(sun);

    const camTarget = new PerspectiveCamera(52, 1.6, 0.35, 1400);
    const camRef = new PerspectiveCamera(52, 1.6, 0.35, 1400);

    const targetCar = createGtCarRig("#F97316", LAYER_TARGET);
    const refCar = createGtCarRig("#38BDF8", LAYER_REF);
    scene.add(targetCar.group);
    scene.add(refCar.group);

    const updateSize = () => {
      const w = Math.max(1, container.clientWidth);
      const h = Math.max(1, container.clientHeight);
      renderer.setSize(w, h, false);
      renderThreeFrame();
    };

    threeStateRef.current = {
      renderer,
      scene,
      camTarget,
      camRef,
      targetCar,
      refCar,
      signsGroup: null,
      renderFrame: renderThreeFrame,
    };

    updateSize();

    const ro =
      typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(() => updateSize())
        : null;
    ro?.observe(container);

    return () => {
      ro?.disconnect();
      threeStateRef.current = null;
      disposeThreeScene(scene);
      renderer.dispose();
    };
  }, [renderThreeFrame]);

  useEffect(() => {
    const st = threeStateRef.current;
    if (!st || comparison.bins.length < 4) return;

    const ribbon = ensureTrackRibbon(comparison.bins, comparison.track_ribbon);
    if (ribbon.length < 4) return;

    resetCameraSprings();
    const built = buildTrackWorldGroup({
      ribbon,
      bins: comparison.bins,
      corners: comparison.corners,
      trackLengthM: comparison.track_length_m,
      lineColorMode,
      initialShowSigns: latestRenderParamsRef.current.showSigns,
    });
    st.signsGroup = built.signsGroup;
    st.scene.add(built.group);
    st.renderFrame();

    return () => {
      st.scene.remove(built.group);
      st.signsGroup = null;
      built.dispose();
    };
  }, [comparison, lineColorMode, resetCameraSprings]);

  useEffect(() => {
    if (isPlaying) return;
    renderThreeFrame();
  }, [
    isPlaying,
    targetPose,
    refPose,
    cameraPreset,
    viewportSplit,
    zoom,
    showSigns,
    renderThreeFrame,
  ]);

  const handleScrub = (nextProgress: number) => {
    const clamped = Math.max(0, Math.min(1, nextProgress));
    setIsPlaying(false);
    resetCameraSprings();
    progressRef.current = clamped;
    setProgress(clamped);
    onCursorDistanceChange(rangeStartM + clamped * rangeSpanM);
  };

  return (
    <section
      className="fda-panel flex shrink-0 flex-col overflow-hidden"
      aria-label="Visor 3D de trazadas"
    >
      <div className="grid shrink-0 grid-cols-1 border-b border-[rgb(255_255_255/10%)] sm:grid-cols-2">
        <div className="flex items-center justify-between gap-2 border-b border-[rgb(255_255_255/10%)] bg-gradient-to-r from-[#EA580C]/90 to-[#C2410C]/85 px-3 py-2 text-white sm:border-b-0 sm:border-r">
          <div className="min-w-0">
            <div className="truncate text-xs font-bold">{comparison.target_label}</div>
            <div className="mt-0.5 flex items-center gap-2.5 font-mono text-[11px] text-white/95">
              <span>{targetPose ? `${targetPose.speedKmh.toFixed(0)} km/h` : "--"}</span>
              <span>Gas {targetPose ? `${(targetPose.gas * 100).toFixed(0)}%` : "--"}</span>
              <span>Freno {targetPose ? `${(targetPose.brake * 100).toFixed(0)}%` : "--"}</span>
            </div>
          </div>
          <div className="shrink-0 font-mono text-sm font-bold tabular">
            {formatLapTime(comparison.target_lap_ms)}
          </div>
        </div>

        <div className="flex items-center justify-between gap-2 bg-gradient-to-r from-[#0284C7]/90 to-[#0369A1]/85 px-3 py-2 text-white">
          <div className="min-w-0">
            <div className="truncate text-xs font-bold">{comparison.ref_label}</div>
            <div className="mt-0.5 flex items-center gap-2.5 font-mono text-[11px] text-white/95">
              <span>{refPose ? `${refPose.speedKmh.toFixed(0)} km/h` : "--"}</span>
              <span>Gas {refPose ? `${(refPose.gas * 100).toFixed(0)}%` : "--"}</span>
              <span>Freno {refPose ? `${(refPose.brake * 100).toFixed(0)}%` : "--"}</span>
            </div>
          </div>
          <div className="shrink-0 text-right font-mono">
            <div className="text-sm font-bold tabular">
              {formatLapTime(comparison.ref_lap_ms)}
            </div>
            {targetPose ? (
              <div className="text-[10px] font-semibold text-white/95">
                Δ {targetPose.deltaMs >= 0 ? "+" : ""}
                {(targetPose.deltaMs / 1000).toFixed(3)} s
              </div>
            ) : null}
          </div>
        </div>
      </div>

      <div className="flex shrink-0 flex-wrap items-center justify-between gap-1.5 border-b border-[rgb(255_255_255/10%)] bg-[#111317] px-2.5 py-1.5 text-xs">
        <div className="flex flex-wrap items-center gap-1.5">
          <select
            aria-label="Cámara 3D"
            value={cameraPreset}
            onChange={(e) => setCameraPreset(e.target.value as CameraPreset3D)}
            className="fda-input min-h-7 w-auto py-0.5 pr-6 text-xs"
          >
            <option value="chase">Cámara: Persecución</option>
            <option value="top_down">Cámara: Cenital (Top-Down)</option>
            <option value="aerial">Cámara: Aérea</option>
            <option value="hood">Cámara: Capó (Onboard)</option>
          </select>

          <select
            aria-label="Modo de pantalla 3D"
            value={viewportSplit}
            onChange={(e) => setViewportSplit(e.target.value as ViewportSplit3D)}
            className="fda-input min-h-7 w-auto py-0.5 pr-6 text-xs"
          >
            <option value="dual">Vista: Doble</option>
            <option value="ghost">Vista: Ambos Fantasmas (1 pista)</option>
          </select>

          <select
            aria-label="Sincronización 3D"
            value={syncAxis}
            onChange={(e) => setSyncAxis(e.target.value as SyncAxis3D)}
            className="fda-input min-h-7 w-auto py-0.5 pr-6 text-xs"
          >
            <option value="distance">Sincr.: Distancia</option>
            <option value="time">Sincr.: Tiempo real</option>
          </select>

          <select
            aria-label="Color de línea 3D"
            value={lineColorMode}
            onChange={(e) => setLineColorMode(e.target.value as LineColorMode3D)}
            className="fda-input min-h-7 w-auto py-0.5 pr-6 text-xs"
          >
            <option value="solid">Solo línea</option>
            <option value="pedals">Pedales (Gas / Freno)</option>
          </select>

          {isolatedSegment ? (
            <span className="inline-flex items-center gap-1 rounded border border-[#22C55E]/40 bg-[#22C55E]/15 px-2 py-0.5 font-mono text-[11px] font-semibold text-[#4ADE80]">
              <span>
                {isolatedSegment.label} ({isolatedSegment.start_m.toFixed(0)}–
                {isolatedSegment.end_m.toFixed(0)} m)
              </span>
              {onClearIsolatedSegment ? (
                <button
                  type="button"
                  onClick={onClearIsolatedSegment}
                  aria-label="Salir de segmento aislado"
                  className="ml-0.5 rounded p-0.5 text-[#4ADE80] hover:bg-white/10 hover:text-white"
                  title="Volver a toda la vuelta"
                >
                  <X className="h-3 w-3" strokeWidth={2} />
                </button>
              ) : null}
            </span>
          ) : null}
        </div>

        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => setShowSigns((v) => !v)}
            aria-pressed={showSigns}
            className={`btn-base min-h-7 px-2 py-0.5 text-[11px] ${
              showSigns ? "btn-secondary text-white" : "btn-ghost text-[#A8A8A8]"
            }`}
            title="Mostrar u ocultar carteles 3D de frenada (150m/100m/50m) y curvas"
          >
            <Signpost className="h-3.5 w-3.5" strokeWidth={1.5} />
            <span>Carteles</span>
          </button>

          <button
            type="button"
            aria-label="Acercar cámara 3D"
            onClick={() => setZoom((z) => Math.max(0.55, Number((z - 0.15).toFixed(2))))}
            className="btn-base btn-secondary min-h-7 w-7 px-0"
          >
            <ZoomIn className="h-3.5 w-3.5" strokeWidth={1.5} />
          </button>

          <button
            type="button"
            aria-label="Alejar cámara 3D"
            onClick={() => setZoom((z) => Math.min(2.1, Number((z + 0.15).toFixed(2))))}
            className="btn-base btn-secondary min-h-7 w-7 px-0"
          >
            <ZoomOut className="h-3.5 w-3.5" strokeWidth={1.5} />
          </button>

          <button
            type="button"
            aria-label="Centrar cámara 3D"
            title="Restablecer ángulo de cámara"
            onClick={() => {
              orbitRef.current.yaw = 0;
              orbitRef.current.pitch = 0;
              setZoom(1);
              renderThreeFrame();
            }}
            className="btn-base btn-secondary min-h-7 w-7 px-0"
          >
            <RotateCcw className="h-3.5 w-3.5" strokeWidth={1.5} />
          </button>
        </div>
      </div>

      <div
        ref={containerRef}
        className="relative h-[400px] w-full shrink-0 select-none bg-[#0D0F13] sm:h-[450px]"
        onPointerDown={(e) => {
          orbitRef.current.dragging = true;
          orbitRef.current.lastX = e.clientX;
          orbitRef.current.lastY = e.clientY;
        }}
        onPointerMove={(e) => {
          if (!orbitRef.current.dragging) return;
          const dx = e.clientX - orbitRef.current.lastX;
          const dy = e.clientY - orbitRef.current.lastY;
          orbitRef.current.lastX = e.clientX;
          orbitRef.current.lastY = e.clientY;
          orbitRef.current.yaw = Math.max(
            -Math.PI * 0.85,
            Math.min(Math.PI * 0.85, orbitRef.current.yaw + dx * 0.006),
          );
          orbitRef.current.pitch = Math.max(
            -0.25,
            Math.min(0.85, orbitRef.current.pitch + dy * 0.004),
          );
          renderThreeFrame();
        }}
        onPointerUp={() => {
          orbitRef.current.dragging = false;
        }}
        onPointerLeave={() => {
          orbitRef.current.dragging = false;
        }}
      >
        <canvas
          ref={canvasRef}
          className="block h-full w-full cursor-grab active:cursor-grabbing"
        />

        {viewportSplit === "dual" ? (
          <div className="pointer-events-none absolute inset-y-0 left-1/2 w-[1px] bg-white/20" />
        ) : null}

        {!webglReady ? (
          <div className="absolute inset-0 flex items-center justify-center px-4 text-center text-xs text-[#A8A8A8]">
            Lienzo 3D (Three.js WebGL) listo — aceleración gráfica disponible en la ventana nativa.
          </div>
        ) : null}
      </div>

      <div className="flex shrink-0 items-center gap-2.5 border-t border-[rgb(255_255_255/10%)] bg-[#0E1014] px-3 py-2">
        <button
          type="button"
          onClick={() => setIsPlaying((p) => !p)}
          aria-label={isPlaying ? "Pausar reproducción 3D" : "Reproducir trazada 3D"}
          className="btn-base btn-secondary min-h-7 w-8 shrink-0 px-0 text-white"
        >
          {isPlaying ? (
            <Pause className="h-3.5 w-3.5" strokeWidth={1.75} />
          ) : (
            <Play className="h-3.5 w-3.5" strokeWidth={1.75} />
          )}
        </button>

        <div className="flex shrink-0 items-center gap-1">
          {([0.25, 0.5, 1, 2] as const).map((spd) => (
            <button
              key={spd}
              type="button"
              onClick={() => setPlaybackSpeed(spd)}
              className={`rounded px-2 py-0.5 font-mono text-[11px] font-semibold transition-colors ${
                playbackSpeed === spd
                  ? "bg-[#EA580C] text-white"
                  : "bg-[#1F2229] text-[#A8A8A8] hover:text-white"
              }`}
            >
              {spd}x
            </button>
          ))}
        </div>

        <input
          type="range"
          aria-label="Posición en vuelta 3D"
          min={0}
          max={1000}
          value={Math.round(progress * 1000)}
          onChange={(e) => handleScrub(Number(e.target.value) / 1000)}
          className="h-1.5 flex-1 cursor-pointer accent-[#EA580C]"
        />

        <span className="shrink-0 font-mono text-[11px] text-[#A8A8A8] tabular">
          {targetPose ? `${targetPose.distanceM.toFixed(0)} m` : "0 m"}
        </span>
      </div>
    </section>
  );
});

export default Track3DViewer;
