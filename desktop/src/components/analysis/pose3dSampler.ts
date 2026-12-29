import type { AlignedTraceBin } from "../../types/engineer";

export interface CarPose3D {
  distanceM: number;
  x: number;
  y: number;
  z: number;
  fwdX: number;
  fwdY: number;
  fwdZ: number;
  yawRad: number;
  pitchRad: number;
  rollRad: number;
  wheelSpinRad: number;
  frontSteerRad: number;
  speedKmh: number;
  gas: number;
  brake: number;
  steer: number;
  lapTimeMs: number;
  deltaMs: number;
}

const WHEEL_RADIUS_M = 0.35;

/** Standard Catmull-Rom cubic spline value at `t` in `[0, 1]`. */
function catmullRom(p0: number, p1: number, p2: number, p3: number, t: number): number {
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

/** Smooth C1 cubic Hermite interpolation between node values `v1` and `v2` at `t` in `[0, 1]`. */
function smoothLerp(v0: number, v1: number, t: number): number {
  const s = t * t * (3 - 2 * t);
  return v0 + (v1 - v0) * s;
}

function getSidePos(
  b: AlignedTraceBin,
  side: "target" | "ref",
): { x: number; y: number; z: number } {
  return side === "target"
    ? { x: b.target_x, y: b.target_y ?? 0, z: b.target_z }
    : { x: b.ref_x, y: b.ref_y ?? 0, z: b.ref_z };
}

/**
 * Smoothly interpolates 3D car position, C1-continuous spline heading, wheel rotation,
 * and suspension attitude at arbitrary `distanceM` with zero 5-meter polygonal stepping.
 */
export function samplePoseAtDistance(
  bins: ReadonlyArray<AlignedTraceBin>,
  distanceM: number,
  side: "target" | "ref",
): CarPose3D | null {
  const n = bins.length;
  if (n === 0) return null;
  if (n === 1) {
    const b = bins[0];
    const p = getSidePos(b, side);
    const steer = side === "target" ? b.target_steer : b.ref_steer;
    return {
      distanceM: b.distance_m,
      x: p.x,
      y: p.y,
      z: p.z,
      fwdX: 0,
      fwdY: 0,
      fwdZ: 1,
      yawRad: 0,
      pitchRad: 0,
      rollRad: 0,
      wheelSpinRad: b.distance_m / WHEEL_RADIUS_M,
      frontSteerRad: Math.max(-0.45, Math.min(0.45, -steer * 0.42)),
      speedKmh: side === "target" ? b.target_speed_kmh : b.ref_speed_kmh,
      gas: side === "target" ? b.target_gas : b.ref_gas,
      brake: side === "target" ? b.target_brake : b.ref_brake,
      steer,
      lapTimeMs:
        (side === "target" ? b.target_lap_time_ms : b.ref_lap_time_ms) ?? 0,
      deltaMs: b.delta_ms,
    };
  }

  const minD = bins[0].distance_m;
  const maxD = Math.max(minD + 1e-3, bins[n - 1].distance_m);
  const clampedD = Math.max(minD, Math.min(maxD, distanceM));

  const firstPos = getSidePos(bins[0], side);
  const lastPos = getSidePos(bins[n - 1], side);
  const isClosedLoop =
    n >= 16 &&
    Math.hypot(firstPos.x - lastPos.x, firstPos.z - lastPos.z) < 60;

  const idxAt = (idx: number): number => {
    if (isClosedLoop) {
      // Avoid duplicating identical start/end point if bins[0] ~= bins[n-1]
      const ringN =
        Math.hypot(firstPos.x - lastPos.x, firstPos.z - lastPos.z) < 2.5 && n > 4
          ? n - 1
          : n;
      return ((idx % ringN) + ringN) % ringN;
    }
    return Math.max(0, Math.min(n - 1, idx));
  };

  let lo = 0;
  let hi = n - 1;
  while (lo + 1 < hi) {
    const mid = (lo + hi) >> 1;
    if (bins[mid].distance_m <= clampedD) {
      lo = mid;
    } else {
      hi = mid;
    }
  }

  const a = bins[lo];
  const b = bins[hi];
  const span = Math.max(1e-3, b.distance_m - a.distance_m);
  const t = Math.max(0, Math.min(1, (clampedD - a.distance_m) / span));

  const p0 = getSidePos(bins[idxAt(lo - 1)], side);
  const p1 = getSidePos(a, side);
  const p2 = getSidePos(b, side);
  const p3 = getSidePos(bins[idxAt(hi + 1)], side);

  // Guard against rare spatial teleport (>35m gap between adjacent 5m bins)
  const segDist = Math.hypot(p2.x - p1.x, p2.z - p1.z);
  const useSpline =
    segDist < 35 &&
    Math.hypot(p1.x - p0.x, p1.z - p0.z) < 35 &&
    Math.hypot(p3.x - p2.x, p3.z - p2.z) < 35;

  const lerp = (v0: number, v1: number) => v0 + (v1 - v0) * t;

  const x = useSpline ? catmullRom(p0.x, p1.x, p2.x, p3.x, t) : lerp(p1.x, p2.x);
  const y = useSpline ? catmullRom(p0.y, p1.y, p2.y, p3.y, t) : lerp(p1.y, p2.y);
  const z = useSpline ? catmullRom(p0.z, p1.z, p2.z, p3.z, t) : lerp(p1.z, p2.z);

  // C0/C1-continuous wide-window heading:
  // Node tangent at bin `k` is `pos(k+2) - pos(k-2)` (~20m window), and we smoothly blend
  // between node tangent at `lo` (t=0) and node tangent at `hi` (t=1) so T_old(1) === T_new(0)!
  const nodeTangent = (k: number) => {
    const back = getSidePos(bins[idxAt(k - 2)], side);
    const ahead = getSidePos(bins[idxAt(k + 2)], side);
    let tx = ahead.x - back.x;
    let ty = ahead.y - back.y;
    let tz = ahead.z - back.z;
    const len = Math.hypot(tx, ty, tz);
    if (len < 1e-4) {
      return { x: 0, y: 0, z: 1 };
    }
    tx /= len;
    ty /= len;
    tz /= len;
    return { x: tx, y: ty, z: tz };
  };

  const tanA = nodeTangent(lo);
  const tanB = nodeTangent(hi);
  let fwdX = smoothLerp(tanA.x, tanB.x, t);
  let fwdY = smoothLerp(tanA.y, tanB.y, t);
  let fwdZ = smoothLerp(tanA.z, tanB.z, t);
  const fLen = Math.hypot(fwdX, fwdY, fwdZ) || 1;
  fwdX /= fLen;
  fwdY /= fLen;
  fwdZ /= fLen;

  const horizLen = Math.hypot(fwdX, fwdZ) || 1;
  const yawRad = Math.atan2(fwdX, fwdZ);
  const roadPitchRad = Math.atan2(fwdY, horizLen);

  const gas = lerp(
    side === "target" ? a.target_gas : a.ref_gas,
    side === "target" ? b.target_gas : b.ref_gas,
  );
  const brake = lerp(
    side === "target" ? a.target_brake : a.ref_brake,
    side === "target" ? b.target_brake : b.ref_brake,
  );
  const steer = smoothLerp(
    side === "target" ? a.target_steer : a.ref_steer,
    side === "target" ? b.target_steer : b.ref_steer,
    t,
  );

  // Subtle suspension brake dive & throttle squat + smooth cornering body roll
  const suspensionDiveRad = brake * 0.016 - gas * 0.007;
  const pitchRad = roadPitchRad - suspensionDiveRad;
  const gLat = smoothLerp(a.target_g_lat, b.target_g_lat, t);
  const rollRad =
    side === "target"
      ? Math.max(-0.065, Math.min(0.065, gLat * 0.02))
      : Math.max(-0.05, Math.min(0.05, steer * 0.06));

  const aTime =
    (side === "target" ? a.target_lap_time_ms : a.ref_lap_time_ms) ??
    Math.round((a.distance_m / Math.max(1, maxD)) * 90000);
  const bTime =
    (side === "target" ? b.target_lap_time_ms : b.ref_lap_time_ms) ??
    Math.round((b.distance_m / Math.max(1, maxD)) * 90000);

  return {
    distanceM: clampedD,
    x,
    y,
    z,
    fwdX,
    fwdY,
    fwdZ,
    yawRad,
    pitchRad,
    rollRad,
    wheelSpinRad: clampedD / WHEEL_RADIUS_M,
    frontSteerRad: Math.max(-0.45, Math.min(0.45, -steer * 0.42)),
    speedKmh: lerp(
      side === "target" ? a.target_speed_kmh : a.ref_speed_kmh,
      side === "target" ? b.target_speed_kmh : b.ref_speed_kmh,
    ),
    gas,
    brake,
    steer,
    lapTimeMs: Math.round(lerp(aTime, bTime)),
    deltaMs: lerp(a.delta_ms, b.delta_ms),
  };
}

/** Converts an elapsed `lapTimeMs` into `distanceM` for Time-Sync 3D replay mode. */
export function distanceForElapsedTime(
  bins: ReadonlyArray<AlignedTraceBin>,
  elapsedMs: number,
  totalLapMs: number,
  side: "target" | "ref",
): number {
  const n = bins.length;
  if (n === 0) return 0;
  const maxD = Math.max(1, bins[n - 1].distance_m);
  const getTime = (b: AlignedTraceBin): number => {
    const raw = side === "target" ? b.target_lap_time_ms : b.ref_lap_time_ms;
    if (raw !== undefined && raw > 0) return raw;
    return (b.distance_m / maxD) * Math.max(1000, totalLapMs);
  };

  if (elapsedMs <= getTime(bins[0])) return bins[0].distance_m;
  if (elapsedMs >= getTime(bins[n - 1])) return bins[n - 1].distance_m;

  let lo = 0;
  let hi = n - 1;
  while (lo + 1 < hi) {
    const mid = (lo + hi) >> 1;
    if (getTime(bins[mid]) <= elapsedMs) {
      lo = mid;
    } else {
      hi = mid;
    }
  }
  const t0 = getTime(bins[lo]);
  const t1 = getTime(bins[hi]);
  const frac = Math.max(0, Math.min(1, (elapsedMs - t0) / Math.max(1, t1 - t0)));
  return bins[lo].distance_m + (bins[hi].distance_m - bins[lo].distance_m) * frac;
}
