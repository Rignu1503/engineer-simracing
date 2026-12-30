import { describe, expect, it } from "vitest";
import {
  distanceForElapsedTime,
  samplePoseAtDistance,
} from "../components/analysis/pose3dSampler";
import {
  buildSmoothSvgSplinePath,
  buildTrackSurfacePolygonPath,
  sample2DRacingLineAtDistance,
} from "../components/analysis/racingLineSpline";
import { compute3DRoadsideSigns } from "../components/analysis/roadsideSigns3d";
import {
  createGtCarRig,
  LAYER_REF,
  LAYER_TARGET,
  setCarRigGhostMode,
} from "../components/analysis/track3dSceneBuilder";
import {
  build2DProjector,
  buildTrackSegments2D,
  ensureTrackRibbon,
} from "../components/analysis/track2dProjection";
import type {
  AlignedTraceBin,
  CornerLossInsight,
  TrackSegmentAnalysis,
} from "../types/engineer";

function buildOvalBins(): AlignedTraceBin[] {
  const bins: AlignedTraceBin[] = [];
  const count = 80;
  for (let i = 0; i < count; i += 1) {
    const theta = (i / count) * Math.PI * 2;
    const dist = i * 10;
    const x = Math.cos(theta) * 140;
    const z = Math.sin(theta) * 260;
    const y = Math.sin(theta) * 12;
    bins.push({
      distance_m: dist,
      delta_ms: i * 5,
      target_lap_time_ms: i * 250,
      ref_lap_time_ms: i * 245,
      target_speed_kmh: 150 + 40 * Math.cos(theta * 2),
      ref_speed_kmh: 154 + 40 * Math.cos(theta * 2),
      target_gas: 0.8,
      ref_gas: 0.85,
      target_brake: i % 20 < 4 ? 0.85 : 0,
      ref_brake: i % 20 < 3 ? 0.9 : 0,
      target_steer: 0.2 * Math.sin(theta),
      ref_steer: 0.18 * Math.sin(theta),
      target_g_lat: 1.1 * Math.sin(theta),
      target_g_lon: 0.1,
      target_x: x + 0.6,
      target_y: y,
      target_z: z,
      ref_x: x,
      ref_y: y,
      ref_z: z,
      handling: "NEUTRAL",
    });
  }
  return bins;
}

const sampleCorners: CornerLossInsight[] = [
  {
    corner_index: 1,
    label: "Curva 1",
    direction: "Derecha",
    start_m: 160,
    apex_m: 210,
    end_m: 260,
    time_loss_ms: 210,
    brake_before_apex_target_m: 115,
    brake_before_apex_ref_m: 98,
    brake_diff_m: 17,
    min_speed_target_kmh: 92,
    min_speed_ref_kmh: 98,
    min_speed_diff_kmh: -6,
    throttle_diff_m: 8,
    handling_issue: "UNDERSTEER",
    handling_severity_pct: 42,
    diagnosis: "Frenaste 17 m antes.",
  },
  {
    corner_index: 2,
    label: "Curva 2",
    direction: "Izquierda",
    start_m: 540,
    apex_m: 600,
    end_m: 650,
    time_loss_ms: -45,
    brake_before_apex_target_m: 90,
    brake_before_apex_ref_m: 95,
    brake_diff_m: -5,
    min_speed_target_kmh: 114,
    min_speed_ref_kmh: 110,
    min_speed_diff_kmh: 4,
    throttle_diff_m: -3,
    handling_issue: "NEUTRAL",
    handling_severity_pct: 0,
    diagnosis: "Buen vértice.",
  },
];

describe("2D & 3D Track Geometry, Segment Bounding Frames, and Roadside Signage Engine", () => {
  it("preserves right-handed chirality (positive determinant, never mirror-flipped) in 2D projection", () => {
    const bins = buildOvalBins();
    const coords = bins.map((b) => ({ x: b.ref_x, z: b.ref_z }));
    const proj = build2DProjector(coords, 760, 340, 80, 48, true);

    expect(proj.rotated90).toBe(true);

    const o = proj.project(0, 0);
    const ex = proj.project(10, 0);
    const ez = proj.project(0, 10);
    const det = (ex.px - o.px) * (ez.py - o.py) - (ex.py - o.py) * (ez.px - o.px);
    expect(det).toBeGreaterThan(0);
  });

  it("builds numbered 2D segments with green bounding boxes and 3D roadside braking boards (150m/100m/50m)", () => {
    const bins = buildOvalBins();
    const ribbon = ensureTrackRibbon(bins);
    expect(ribbon.length).toBe(bins.length);

    const proj = build2DProjector(
      ribbon.map((r) => ({ x: r.center_x, z: r.center_z })),
      760,
      340,
      80,
      48,
    );

    const canonical: TrackSegmentAnalysis[] = [
      {
        segment_index: 1,
        label: "Segmento 1",
        corner_index: 1,
        corner_label: "Curva 1",
        direction: "Derecha",
        start_m: 0,
        end_m: 400,
        anchor_m: 210,
        target_time_ms: 9800,
        ref_time_ms: 9590,
        delta_ms: 210,
        target_entry_speed_kmh: 190,
        ref_entry_speed_kmh: 192,
        target_min_speed_kmh: 92,
        ref_min_speed_kmh: 98,
        target_exit_speed_kmh: 175,
        ref_exit_speed_kmh: 180,
        best_lap_number: 1,
      },
      {
        segment_index: 2,
        label: "Segmento 2",
        corner_index: 2,
        corner_label: "Curva 2",
        direction: "Izquierda",
        start_m: 400,
        end_m: 800,
        anchor_m: 600,
        target_time_ms: 10155,
        ref_time_ms: 10200,
        delta_ms: -45,
        target_entry_speed_kmh: 175,
        ref_entry_speed_kmh: 180,
        target_min_speed_kmh: 114,
        ref_min_speed_kmh: 110,
        target_exit_speed_kmh: 188,
        ref_exit_speed_kmh: 186,
        best_lap_number: 2,
      },
    ];

    const segments = buildTrackSegments2D(
      bins,
      ribbon,
      sampleCorners,
      800,
      proj,
      8.5,
      28,
      canonical,
    );
    expect(segments).toHaveLength(2);
    expect(segments[0].index).toBe(1);
    expect(segments[0].deltaSec).toBeCloseTo(0.21, 2);
    expect(segments[0].bestLapNumber).toBe(1);
    expect(segments[0].boundsBox.width).toBeGreaterThan(34);
    expect(segments[0].boundsBox.height).toBeGreaterThan(34);
    expect(segments[1].index).toBe(2);
    expect(segments[1].bestLapNumber).toBe(2);

    const signs = compute3DRoadsideSigns(ribbon, sampleCorners, 800);
    const titles = signs.map((s) => s.title);
    expect(titles).toContain("150");
    expect(titles).toContain("100");
    expect(titles).toContain("50");
    expect(titles).toContain("CURVA 1");
    expect(titles).toContain("CURVA 2");
    expect(titles).toContain("FRENO TÚ");
    expect(titles).toContain("FRENO REF");

    const targetBrake = signs.find((s) => s.kind === "brake_target");
    const refBrake = signs.find((s) => s.kind === "brake_ref");
    const distBoard = signs.find((s) => s.kind === "distance_board");
    expect(distBoard?.layer).toBe(0);
    expect(targetBrake?.layer).toBe(1);
    expect(refBrake?.layer).toBe(2);
  });

  it("interpolates C1-continuous Catmull-Rom 3D car poses without bin-boundary yaw snaps", () => {
    const bins = buildOvalBins();
    const pose = samplePoseAtDistance(bins, 195, "target");
    expect(pose).not.toBeNull();
    expect(pose!.distanceM).toBeCloseTo(195, 1);
    expect(Math.abs(pose!.y)).toBeGreaterThan(1);
    expect(pose!.wheelSpinRad).toBeGreaterThan(100);

    // Verify zero yaw discontinuity across the 200m bin boundary (199.98m -> 200.02m)
    const beforeBin = samplePoseAtDistance(bins, 199.98, "target")!;
    const afterBin = samplePoseAtDistance(bins, 200.02, "target")!;
    expect(Math.abs(afterBin.yawRad - beforeBin.yawRad)).toBeLessThan(0.002);

    // Clamping at exact terminal distance stays at terminal bin instead of wrapping back to 0m
    const endPose = samplePoseAtDistance(bins, 790, "target");
    expect(endPose!.distanceM).toBeCloseTo(790, 1);

    const distAtHalfTime = distanceForElapsedTime(bins, 9800, 20000, "target");
    expect(distAtHalfTime).toBeGreaterThan(350);
    expect(distAtHalfTime).toBeLessThan(430);
  });

  it("computes smooth Catmull-Rom racing splines, calibrated lateral offsets, and dual Three.js ghost rigs", () => {
    const bins = buildOvalBins();
    // At bin 0 (theta = 0, moving +Z), +X is pure lateral: widen by 12.5m to verify envelope expansion
    bins[0].target_x += 12.5;
    const ribbon = ensureTrackRibbon(bins);
    const width0 = Math.hypot(
      ribbon[0].right_x - ribbon[0].left_x,
      ribbon[0].right_z - ribbon[0].left_z,
    );
    expect(width0).toBeGreaterThan(14.5);

    const sampled = sample2DRacingLineAtDistance(bins, 0);
    expect(sampled).not.toBeNull();
    expect(sampled!.totalGapM).toBeGreaterThan(8.0);
    expect(Math.abs(sampled!.lateralDiffM)).toBeGreaterThan(1.0);

    const spline = buildSmoothSvgSplinePath(
      [
        { px: 10, py: 20 },
        { px: 40, py: 25 },
        { px: 75, py: 60 },
        { px: 110, py: 90 },
      ],
      false,
    );
    expect(spline).toContain("C");

    const surface = buildTrackSurfacePolygonPath(
      [
        { px: 0, py: 0 },
        { px: 50, py: 0 },
        { px: 100, py: 10 },
      ],
      [
        { px: 0, py: 20 },
        { px: 50, py: 20 },
        { px: 100, py: 30 },
      ],
      false,
    );
    expect(surface).toContain("Z");

    // Verify full-rig ghost hologram materials on both Three.js GT3 cars
    const targetRig = createGtCarRig("#F97316", LAYER_TARGET);
    const refRig = createGtCarRig("#38BDF8", LAYER_REF);
    setCarRigGhostMode(targetRig, true, 0.5, 12);
    setCarRigGhostMode(refRig, true, 0.47, 11);

    expect(targetRig.isGhostActive).toBe(true);
    expect(refRig.isGhostActive).toBe(true);
    expect(targetRig.bodyMaterial.transparent).toBe(true);
    expect(targetRig.bodyMaterial.depthWrite).toBe(false);
    expect(targetRig.bodyMaterial.opacity).toBeCloseTo(0.5, 2);
    expect(refRig.bodyMaterial.transparent).toBe(true);
    expect(refRig.bodyMaterial.opacity).toBeCloseTo(0.47, 2);

    // Restoring opaque mode resets transparency & depthWrite cleanly
    setCarRigGhostMode(targetRig, false);
    expect(targetRig.bodyMaterial.transparent).toBe(false);
    expect(targetRig.bodyMaterial.depthWrite).toBe(true);
    expect(targetRig.bodyMaterial.opacity).toBe(1.0);
  });
});
