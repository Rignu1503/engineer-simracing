import { Pause, Play, RotateCcw, ZoomIn, ZoomOut } from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Color,
  DirectionalLight,
  FogExp2,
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
  positionCameraForPose,
  setCarRigGhostMode,
  stepCameraFollowHeading,
  type SyncAxis3D,
} from "./track3dSceneBuilder";

interface GhostCars3DViewerProps {
  comparison: LapComparisonResult;
  selectedCorner: CornerLossInsight | null;
  isolatedSegment: TrackSegmentAnalysis | null;
  cursorDistanceM: number | null;
  onCursorDistanceChange: (distanceM: number | null) => void;
}

const UI_SYNC_INTERVAL_MS = 42;

export const GhostCars3DViewer = memo(function GhostCars3DViewer({
  comparison,
  selectedCorner,
  isolatedSegment,
  cursorDistanceM,
  onCursorDistanceChange,
}: GhostCars3DViewerProps) {
  const [cameraPreset, setCameraPreset] = useState<CameraPreset3D>("aerial");
  const [syncAxis, setSyncAxis] = useState<SyncAxis3D>("time");
  const [ghostOpacity, setGhostOpacity] = useState<number>(0.5);
  const [isPlaying, setIsPlaying] = useState(false);
  const [zoom, setZoom] = useState(0.92);
  const [progress, setProgress] = useState(0);
  const [webglReady, setWebglReady] = useState(true);

  const containerRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const progressRef = useRef(0);
  const orbitRef = useRef({
    dragging: false,
    lastX: 0,
    lastY: 0,
    yaw: 0,
    pitch: 0.06,
  });
  const followRef = useRef<CameraFollowHeading>({
    dirX: 0,
    dirY: 0,
    dirZ: 1,
    initialized: false,
  });

  const resetCameraSpring = useCallback(() => {
    followRef.current.initialized = false;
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
      const firstD = comparison.bins[0]?.distance_m ?? 0;
      return {
        rangeStartM: firstD,
        rangeEndM: Math.max(firstD + 20, fullTrackMaxM),
        rangeStartMs: 0,
        rangeEndMs: totalMs,
      };
    }
    const sBin = comparison.bins[findIndexByDistance(comparison.bins, isolatedSegment.start_m)];
    const eBin = comparison.bins[findIndexByDistance(comparison.bins, isolatedSegment.end_m)];
    const sTime = Math.min(sBin?.target_lap_time_ms ?? 0, sBin?.ref_lap_time_ms ?? 0);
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

  // Sync external cursorDistanceM (from main 3D player, Diff vs Ref chart, or Racing Line chart)
  useEffect(() => {
    if (isPlaying) return;
    if (cursorDistanceM !== null) {
      const clamped = Math.max(rangeStartM, Math.min(rangeEndM, cursorDistanceM));
      const nextP = (clamped - rangeStartM) / rangeSpanM;
      progressRef.current = nextP;
      setProgress(nextP);
      return;
    }
    if (selectedCorner && !isolatedSegment) {
      const entryD = Math.max(rangeStartM, selectedCorner.apex_m - 120);
      const nextP = Math.max(0, Math.min(1, (entryD - rangeStartM) / rangeSpanM));
      progressRef.current = nextP;
      setProgress(nextP);
    }
  }, [
    cursorDistanceM,
    isPlaying,
    selectedCorner,
    isolatedSegment,
    rangeStartM,
    rangeEndM,
    rangeSpanM,
  ]);

  const computePoses = useCallback(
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

  const { targetPose, refPose } = useMemo(
    () => computePoses(progress),
    [computePoses, progress],
  );

  const threeRef = useRef<{
    renderer: WebGLRenderer;
    scene: Scene;
    camera: PerspectiveCamera;
    targetCar: GtCarRig;
    refCar: GtCarRig;
  } | null>(null);

  const latestRef = useRef({
    targetPose,
    refPose,
    cameraPreset,
    zoom,
    ghostOpacity,
  });
  latestRef.current = {
    targetPose,
    refPose,
    cameraPreset,
    zoom,
    ghostOpacity,
  };

  const renderGhostScene = useCallback(
    (overrideTarget?: CarPose3D | null, overrideRef?: CarPose3D | null, dtSec = 0) => {
      const st = threeRef.current;
      const container = containerRef.current;
      if (!st || !container) return;

      const width = Math.max(1, container.clientWidth);
      const height = Math.max(1, container.clientHeight);
      const {
        targetPose: fallbackT,
        refPose: fallbackR,
        cameraPreset: preset,
        zoom: zm,
        ghostOpacity: op,
      } = latestRef.current;

      const tPose = overrideTarget !== undefined ? overrideTarget : fallbackT;
      const rPose = overrideRef !== undefined ? overrideRef : fallbackR;

      // Both cars are permanently rendered as crisp translucent motorsport holograms
      setCarRigGhostMode(st.refCar, true, Math.max(0.28, op - 0.03), 11);
      setCarRigGhostMode(st.targetCar, true, op, 12);

      if (tPose) {
        applyPoseToCarRig(st.targetCar, tPose, false);
      }
      if (rPose) {
        applyPoseToCarRig(st.refCar, rPose, true);
      }

      // Anchor camera between both ghost cars when close (< 32 m) so neither leaves frame!
      const anchorPose: CarPose3D | null =
        tPose && rPose && Math.hypot(tPose.x - rPose.x, tPose.z - rPose.z) < 32
          ? {
              ...tPose,
              x: (tPose.x + rPose.x) * 0.5,
              y: (tPose.y + rPose.y) * 0.5,
              z: (tPose.z + rPose.z) * 0.5,
            }
          : (tPose ?? rPose);

      if (anchorPose) {
        stepCameraFollowHeading(followRef.current, anchorPose, dtSec);
        positionCameraForPose(
          st.camera,
          anchorPose,
          preset,
          zm,
          orbitRef.current.yaw,
          orbitRef.current.pitch,
          followRef.current,
        );
      }

      st.camera.aspect = width / height;
      st.camera.updateProjectionMatrix();
      st.renderer.setViewport(0, 0, width, height);
      st.renderer.render(st.scene, st.camera);
    },
    [],
  );

  // VSync animation loop when played directly from the Ghost 3D card
  useEffect(() => {
    if (!isPlaying || comparison.bins.length < 2) return;
    let rafId = 0;
    let lastTs = performance.now();
    let lastSyncTs = lastTs;

    const step = (now: number) => {
      const dtSec = Math.min(0.08, Math.max(0.001, (now - lastTs) / 1000));
      lastTs = now;

      let nextP = progressRef.current;
      if (syncAxis === "time") {
        nextP += (dtSec * 1000) / rangeSpanMs;
      } else {
        const curDist = rangeStartM + nextP * rangeSpanM;
        const curPose = samplePoseAtDistance(comparison.bins, curDist, "target");
        const speedMps = Math.max(12, (curPose?.speedKmh ?? 140) / 3.6);
        nextP += (speedMps * dtSec) / rangeSpanM;
      }

      let wrapped = false;
      if (nextP >= 1) {
        nextP -= 1;
        wrapped = true;
      }
      progressRef.current = nextP;
      if (wrapped) resetCameraSpring();

      const live = computePoses(nextP);
      renderGhostScene(live.targetPose, live.refPose, wrapped ? 0 : dtSec);

      if (now - lastSyncTs >= UI_SYNC_INTERVAL_MS || wrapped) {
        lastSyncTs = now;
        setProgress(nextP);
        onCursorDistanceChange(
          live.targetPose?.distanceM ?? rangeStartM + nextP * rangeSpanM,
        );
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
    syncAxis,
    comparison.bins,
    rangeStartM,
    rangeSpanM,
    rangeSpanMs,
    computePoses,
    renderGhostScene,
    resetCameraSpring,
    onCursorDistanceChange,
  ]);

  // Initialize Three.js WebGL context for Dual-Ghost Overlay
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
    renderer.setClearColor(new Color("#0B0D11"), 1);

    const scene = new Scene();
    scene.background = new Color("#0B0D11");
    scene.fog = new FogExp2("#0B0D11", 0.0022);

    const hemi = new HemisphereLight("#FFFFFF", "#1F242D", 1.25);
    hemi.layers.enableAll();
    scene.add(hemi);

    const sun = new DirectionalLight("#FFF7ED", 1.35);
    sun.position.set(120, 260, 90);
    sun.layers.enableAll();
    scene.add(sun);

    const camera = new PerspectiveCamera(50, 1.6, 0.35, 1400);
    camera.layers.enable(LAYER_WORLD);
    camera.layers.enable(LAYER_TARGET);
    camera.layers.enable(LAYER_REF);

    const targetCar = createGtCarRig("#F97316", LAYER_TARGET);
    const refCar = createGtCarRig("#38BDF8", LAYER_REF);
    setCarRigGhostMode(refCar, true, 0.47, 11);
    setCarRigGhostMode(targetCar, true, 0.5, 12);
    scene.add(refCar.group);
    scene.add(targetCar.group);

    threeRef.current = {
      renderer,
      scene,
      camera,
      targetCar,
      refCar,
    };

    const updateSize = () => {
      const w = Math.max(1, container.clientWidth);
      const h = Math.max(1, container.clientHeight);
      renderer.setSize(w, h, false);
      renderGhostScene();
    };
    updateSize();

    const ro =
      typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(() => updateSize())
        : null;
    ro?.observe(container);

    return () => {
      ro?.disconnect();
      threeRef.current = null;
      disposeThreeScene(scene);
      renderer.dispose();
    };
  }, [renderGhostScene]);

  // Build calibrated 3D road + both racing lines
  useEffect(() => {
    const st = threeRef.current;
    if (!st || comparison.bins.length < 4) return;
    const ribbon = ensureTrackRibbon(comparison.bins, comparison.track_ribbon);
    if (ribbon.length < 4) return;

    resetCameraSpring();
    const built = buildTrackWorldGroup({
      ribbon,
      bins: comparison.bins,
      corners: comparison.corners,
      trackLengthM: comparison.track_length_m,
      lineColorMode: "solid",
      initialShowSigns: true,
    });
    st.scene.add(built.group);
    renderGhostScene();

    return () => {
      st.scene.remove(built.group);
      built.dispose();
    };
  }, [comparison, resetCameraSpring, renderGhostScene]);

  useEffect(() => {
    if (isPlaying) return;
    renderGhostScene();
  }, [
    isPlaying,
    targetPose,
    refPose,
    cameraPreset,
    zoom,
    ghostOpacity,
    renderGhostScene,
  ]);

  const gapMeters = useMemo(() => {
    if (!targetPose || !refPose) return null;
    return Math.hypot(targetPose.x - refPose.x, targetPose.z - refPose.z);
  }, [targetPose, refPose]);

  return (
    <section
      className="fda-panel flex shrink-0 flex-col overflow-hidden"
      aria-label="Visor 3D de ambos autos en fantasma"
      data-testid="ghost-cars-3d-viewer"
    >
      {/* Header with Live Ghost-to-Ghost Spatial Separation */}
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[rgb(255_255_255/10%)] bg-[#14161A] px-3 py-2">
        <div className="flex flex-wrap items-center gap-2.5 text-xs">
          <h3 className="font-semibold text-white">
            Trazada 3D · Ambos Autos Fantasma
          </h3>
          <span className="inline-flex items-center gap-2.5 text-[11px] text-[#A8A8A8]">
            <span className="inline-flex items-center gap-1">
              <span className="h-2 w-2 rounded-full bg-[#F97316]/80 ring-1 ring-[#F97316]" />
              Fantasma Tú
            </span>
            <span className="inline-flex items-center gap-1">
              <span className="h-2 w-2 rounded-full bg-[#38BDF8]/80 ring-1 ring-[#38BDF8]" />
              Fantasma Ref
            </span>
          </span>
        </div>

        <div className="flex items-center gap-2 font-mono text-[11px] tabular">
          {gapMeters !== null ? (
            <span className="rounded border border-[rgb(255_255_255/10%)] bg-[#0E1014] px-2 py-0.5 text-[#D4D4D8]">
              Separación:{" "}
              <strong className="text-white">{gapMeters.toFixed(2)} m</strong>
            </span>
          ) : null}
          {targetPose && refPose ? (
            <span className="rounded border border-[rgb(255_255_255/10%)] bg-[#0E1014] px-2 py-0.5 text-[#D4D4D8]">
              Δ Vel:{" "}
              <strong
                className={
                  targetPose.speedKmh >= refPose.speedKmh
                    ? "text-[#6EE7B7]"
                    : "text-[#FCA5A5]"
                }
              >
                {targetPose.speedKmh >= refPose.speedKmh ? "+" : ""}
                {(targetPose.speedKmh - refPose.speedKmh).toFixed(0)} km/h
              </strong>
            </span>
          ) : null}
        </div>
      </div>

      {/* Controls Bar */}
      <div className="flex flex-wrap items-center justify-between gap-1.5 border-b border-[rgb(255_255_255/8%)] bg-[#101216] px-2.5 py-1.5 text-xs">
        <div className="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            onClick={() => setIsPlaying((p) => !p)}
            aria-label={
              isPlaying
                ? "Pausar reproducción de autos fantasma"
                : "Reproducir autos fantasma"
            }
            className="btn-base btn-secondary min-h-7 w-7 px-0 text-white"
          >
            {isPlaying ? (
              <Pause className="h-3.5 w-3.5" strokeWidth={1.75} />
            ) : (
              <Play className="h-3.5 w-3.5" strokeWidth={1.75} />
            )}
          </button>

          <select
            aria-label="Cámara 3D Fantasmas"
            value={cameraPreset}
            onChange={(e) => setCameraPreset(e.target.value as CameraPreset3D)}
            className="fda-input min-h-7 w-auto py-0.5 pr-6 text-xs"
          >
            <option value="aerial">Cámara: Aérea (Fantasmas)</option>
            <option value="chase">Cámara: Persecución</option>
            <option value="top_down">Cámara: Cenital (Ápice)</option>
            <option value="hood">Cámara: Capó Superpuesto</option>
          </select>

          <select
            aria-label="Sincronización Fantasmas 3D"
            value={syncAxis}
            onChange={(e) => setSyncAxis(e.target.value as SyncAxis3D)}
            className="fda-input min-h-7 w-auto py-0.5 pr-6 text-xs"
          >
            <option value="time">Sincr.: Tiempo real (Gap real)</option>
            <option value="distance">Sincr.: Misma distancia</option>
          </select>

          <label className="hidden items-center gap-1.5 text-[11px] text-[#A8A8A8] sm:inline-flex">
            <span>Opacidad</span>
            <input
              type="range"
              aria-label="Opacidad de autos fantasma"
              min={0.28}
              max={0.76}
              step={0.04}
              value={ghostOpacity}
              onChange={(e) => setGhostOpacity(Number(e.target.value))}
              className="h-1 w-16 accent-[#F97316]"
            />
          </label>
        </div>

        <div className="flex items-center gap-1">
          <button
            type="button"
            aria-label="Acercar cámara fantasmas"
            onClick={() => setZoom((z) => Math.max(0.5, Number((z - 0.15).toFixed(2))))}
            className="btn-base btn-secondary min-h-7 w-7 px-0"
          >
            <ZoomIn className="h-3.5 w-3.5" strokeWidth={1.5} />
          </button>
          <button
            type="button"
            aria-label="Alejar cámara fantasmas"
            onClick={() => setZoom((z) => Math.min(2.1, Number((z + 0.15).toFixed(2))))}
            className="btn-base btn-secondary min-h-7 w-7 px-0"
          >
            <ZoomOut className="h-3.5 w-3.5" strokeWidth={1.5} />
          </button>
          <button
            type="button"
            aria-label="Restablecer cámara fantasmas"
            onClick={() => {
              orbitRef.current.yaw = 0;
              orbitRef.current.pitch = 0.06;
              setZoom(0.92);
              renderGhostScene();
            }}
            className="btn-base btn-secondary min-h-7 w-7 px-0"
          >
            <RotateCcw className="h-3.5 w-3.5" strokeWidth={1.5} />
          </button>
        </div>
      </div>

      {/* Three.js WebGL Dual-Ghost Canvas */}
      <div
        ref={containerRef}
        className="relative h-[300px] w-full shrink-0 select-none bg-[#0B0D11] sm:h-[330px]"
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
          renderGhostScene();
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
        {!webglReady ? (
          <div className="absolute inset-0 flex items-center justify-center px-4 text-center text-xs text-[#A8A8A8]">
            Visor 3D de Ambos Autos Fantasma (Three.js WebGL) listo.
          </div>
        ) : null}
      </div>
    </section>
  );
});
