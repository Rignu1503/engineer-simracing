import type { AlignedTraceBin } from "../../types/engineer";
import { findIndexByDistance, type ScreenPoint } from "./track2dProjection";

export interface Sampled2DRacingState {
  distanceM: number;
  targetX: number;
  targetZ: number;
  refX: number;
  refZ: number;
  headingRad: number;
  /** Signed lateral separation in meters (+ = target to the right of ref, - = target to the left of ref). */
  lateralDiffM: number;
  totalGapM: number;
  deltaMs: number;
}

function catmullRom1D(p0: number, p1: number, p2: number, p3: number, t: number): number {
  const v0 = (p2 - p0) * 0.5;
  const v1 = (p3 - p1) * 0.5;
  const t2 = t * t;
  const t3 = t2 * t;
  return (
    (2 * p1 - 2 * p2 + v0 + v1) * t3 +
    (-3 * p1 + 3 * p2 - 2 * v0 - v1) * t2 +
    v0 * t +
    p1
  );
}

/**
 * Converts an ordered polyline of 2D screen coordinates into a smooth C1 Catmull-Rom
 * cubic Bézier SVG path (`M ... C ...`), eliminating polygonal kinks at high zoom.
 */
export function buildSmoothSvgSplinePath(
  pts: ReadonlyArray<ScreenPoint>,
  closed = false,
  tension = 1.0,
): string {
  const n = pts.length;
  if (n === 0) return "";
  if (n === 1) return `M${pts[0].px.toFixed(2)},${pts[0].py.toFixed(2)}`;
  if (n === 2) {
    return `M${pts[0].px.toFixed(2)},${pts[0].py.toFixed(2)} L${pts[1].px.toFixed(2)},${pts[1].py.toFixed(2)}`;
  }

  const count = closed ? n : n - 1;
  const at = (i: number): ScreenPoint => {
    if (closed) {
      return pts[((i % n) + n) % n];
    }
    return pts[Math.max(0, Math.min(n - 1, i))];
  };

  const factor = tension / 6;
  const cmds: string[] = [`M${pts[0].px.toFixed(2)},${pts[0].py.toFixed(2)}`];

  for (let i = 0; i < count; i += 1) {
    const p0 = at(i - 1);
    const p1 = at(i);
    const p2 = at(i + 1);
    const p3 = at(i + 2);

    const segLen = Math.hypot(p2.px - p1.px, p2.py - p1.py);
    if (segLen > 180) {
      cmds.push(`L${p2.px.toFixed(2)},${p2.py.toFixed(2)}`);
      continue;
    }

    const c1x = p1.px + (p2.px - p0.px) * factor;
    const c1y = p1.py + (p2.py - p0.py) * factor;
    const c2x = p2.px - (p3.px - p1.px) * factor;
    const c2y = p2.py - (p3.py - p1.py) * factor;

    cmds.push(
      `C${c1x.toFixed(2)},${c1y.toFixed(2)} ${c2x.toFixed(2)},${c2y.toFixed(2)} ${p2.px.toFixed(2)},${p2.py.toFixed(2)}`,
    );
  }

  if (closed) {
    cmds.push("Z");
  }
  return cmds.join(" ");
}

/**
 * Builds a filled SVG polygon path representing the physical variable-width asphalt surface
 * between the left track boundary and the reversed right track boundary.
 */
export function buildTrackSurfacePolygonPath(
  leftPts: ReadonlyArray<ScreenPoint>,
  rightPts: ReadonlyArray<ScreenPoint>,
  closed = false,
): string {
  const n = Math.min(leftPts.length, rightPts.length);
  if (n < 2) return "";

  if (closed) {
    const outer = buildSmoothSvgSplinePath(leftPts, true);
    const inner = buildSmoothSvgSplinePath([...rightPts].reverse(), true);
    return `${outer} ${inner}`;
  }

  const forwardLeft = buildSmoothSvgSplinePath(leftPts, false);
  const reverseRight = [...rightPts].reverse();
  const backRight = buildSmoothSvgSplinePath(reverseRight, false).replace(/^M/, "L");
  return `${forwardLeft} ${backRight} Z`;
}

/**
 * Sub-meter Catmull-Rom interpolation of 2D target & reference positions, forward heading angle,
 * and signed lateral racing-line divergence in meters at `distanceM`.
 */
export function sample2DRacingLineAtDistance(
  bins: ReadonlyArray<AlignedTraceBin>,
  distanceM: number,
): Sampled2DRacingState | null {
  const n = bins.length;
  if (n === 0) return null;
  if (n === 1) {
    const b = bins[0];
    const dx = b.target_x - b.ref_x;
    const dz = b.target_z - b.ref_z;
    return {
      distanceM: b.distance_m,
      targetX: b.target_x,
      targetZ: b.target_z,
      refX: b.ref_x,
      refZ: b.ref_z,
      headingRad: 0,
      lateralDiffM: 0,
      totalGapM: Math.hypot(dx, dz),
      deltaMs: b.delta_ms,
    };
  }

  const minD = bins[0].distance_m;
  const maxD = bins[n - 1].distance_m;
  const clampedD = Math.max(minD, Math.min(maxD, distanceM));
  const isClosed =
    n >= 16 &&
    Math.hypot(bins[0].ref_x - bins[n - 1].ref_x, bins[0].ref_z - bins[n - 1].ref_z) < 75;

  const idxAt = (idx: number): number => {
    if (isClosed) {
      const ringN =
        Math.hypot(bins[0].ref_x - bins[n - 1].ref_x, bins[0].ref_z - bins[n - 1].ref_z) < 2.5 &&
        n > 4
          ? n - 1
          : n;
      return ((idx % ringN) + ringN) % ringN;
    }
    return Math.max(0, Math.min(n - 1, idx));
  };

  let lo = findIndexByDistance(bins, clampedD);
  if (lo > 0 && bins[lo].distance_m > clampedD) {
    lo -= 1;
  }
  const hi = Math.min(n - 1, lo + 1);
  const a = bins[lo];
  const b = bins[hi];
  const span = Math.max(1e-4, b.distance_m - a.distance_m);
  const t = hi === lo ? 0 : Math.max(0, Math.min(1, (clampedD - a.distance_m) / span));

  const b0 = bins[idxAt(lo - 1)];
  const b3 = bins[idxAt(hi + 1)];
  const useSpline = Math.hypot(b.ref_x - a.ref_x, b.ref_z - a.ref_z) < 35;

  const targetX = useSpline
    ? catmullRom1D(b0.target_x, a.target_x, b.target_x, b3.target_x, t)
    : a.target_x + (b.target_x - a.target_x) * t;
  const targetZ = useSpline
    ? catmullRom1D(b0.target_z, a.target_z, b.target_z, b3.target_z, t)
    : a.target_z + (b.target_z - a.target_z) * t;

  const refX = useSpline
    ? catmullRom1D(b0.ref_x, a.ref_x, b.ref_x, b3.ref_x, t)
    : a.ref_x + (b.ref_x - a.ref_x) * t;
  const refZ = useSpline
    ? catmullRom1D(b0.ref_z, a.ref_z, b.ref_z, b3.ref_z, t)
    : a.ref_z + (b.ref_z - a.ref_z) * t;

  const back = bins[idxAt(lo - 2)];
  const ahead = bins[idxAt(hi + 2)];
  let fwdX = ahead.ref_x - back.ref_x;
  let fwdZ = ahead.ref_z - back.ref_z;
  const fLen = Math.hypot(fwdX, fwdZ) || 1;
  fwdX /= fLen;
  fwdZ /= fLen;

  const headingRad = Math.atan2(fwdX, fwdZ);
  // Right-hand unit vector in world XZ (Y-up: cross(fwd, +Y) = (-fwdZ, +fwdX))
  const rightX = -fwdZ;
  const rightZ = fwdX;

  const dx = targetX - refX;
  const dz = targetZ - refZ;
  const lateralDiffM = dx * rightX + dz * rightZ;

  return {
    distanceM: clampedD,
    targetX,
    targetZ,
    refX,
    refZ,
    headingRad,
    lateralDiffM,
    totalGapM: Math.hypot(dx, dz),
    deltaMs: a.delta_ms + (b.delta_ms - a.delta_ms) * t,
  };
}
