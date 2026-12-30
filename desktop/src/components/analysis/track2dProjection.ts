import type {
  AlignedTraceBin,
  CornerLossInsight,
  TrackRibbonPoint,
  TrackSegmentAnalysis,
} from "../../types/engineer";

export interface ScreenPoint {
  px: number;
  py: number;
}

export interface Projector2D {
  project: (x: number, z: number) => ScreenPoint;
  scale: number;
  rotated90: boolean;
  rotationRad: number;
  svgWidth: number;
  svgHeight: number;
}

export interface SegmentBoundingBox2D {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface TrackSegment2D {
  index: number;
  startM: number;
  endM: number;
  anchorM: number;
  deltaSec: number;
  bestLapNumber: number | null;
  corner: CornerLossInsight | null;
  dividerA: ScreenPoint;
  dividerB: ScreenPoint;
  badgePos: ScreenPoint;
  trackAnchor: ScreenPoint;
  labelAlign: "left" | "right";
  boundsBox: SegmentBoundingBox2D;
}

const DEFAULT_HALF_WIDTH_M = 6.5;

/**
 * Pure right-handed 2D projector (determinant +1, NEVER mirror-reflecting).
 * Searches pure 2D rotation angles (`det = cos^2 + sin^2 = +1`) to maximize how large
 * the circuit or isolated segment fills the SVG viewport (`availW x availH`).
 */
export function build2DProjector(
  coords: ReadonlyArray<{ x: number; z: number }>,
  svgWidth: number,
  svgHeight: number,
  padX: number,
  padY = padX,
  allowLandscapeRotation = true,
): Projector2D {
  if (coords.length === 0) {
    return {
      project: () => ({ px: svgWidth / 2, py: svgHeight / 2 }),
      scale: 1,
      rotated90: false,
      rotationRad: 0,
      svgWidth,
      svgHeight,
    };
  }

  let rawMinX = Infinity;
  let rawMaxX = -Infinity;
  let rawMinZ = Infinity;
  let rawMaxZ = -Infinity;
  for (const pt of coords) {
    if (pt.x < rawMinX) rawMinX = pt.x;
    if (pt.x > rawMaxX) rawMaxX = pt.x;
    if (pt.z < rawMinZ) rawMinZ = pt.z;
    if (pt.z > rawMaxZ) rawMaxZ = pt.z;
  }

  const rotated90 =
    allowLandscapeRotation && rawMaxZ - rawMinZ > (rawMaxX - rawMinX) * 1.12;

  const availW = Math.max(40, svgWidth - padX * 2);
  const availH = Math.max(40, svgHeight - padY * 2);

  // Downsample up to 240 boundary points for instant O(1) optimal-fit rotation search
  const stride = Math.max(1, Math.floor(coords.length / 240));
  const candidatesRad: number[] = [];
  if (allowLandscapeRotation) {
    // 12 angles (every 15 deg from 0 to 165 deg) find the tightest bounding box to fill the panel!
    for (let deg = 0; deg < 180; deg += 15) {
      candidatesRad.push((deg * Math.PI) / 180);
    }
  } else {
    candidatesRad.push(0);
  }

  let bestAngle = rotated90 ? Math.PI / 2 : 0;
  let bestScale = -1;

  for (const angle of candidatesRad) {
    const c = Math.cos(angle);
    const s = Math.sin(angle);
    let minU = Infinity;
    let maxU = -Infinity;
    let minV = Infinity;
    let maxV = -Infinity;
    for (let i = 0; i < coords.length; i += stride) {
      const pt = coords[i];
      // Pure right-handed 2D rotation (det = c*c + s*s = +1)
      const u = pt.x * c - pt.z * s;
      const v = pt.x * s + pt.z * c;
      if (u < minU) minU = u;
      if (u > maxU) maxU = u;
      if (v < minV) minV = v;
      if (v > maxV) maxV = v;
    }
    const sc = Math.min(
      availW / Math.max(8, maxU - minU),
      availH / Math.max(8, maxV - minV),
    );
    if (sc > bestScale * 1.015) {
      bestScale = sc;
      bestAngle = angle;
    }
  }

  const cosA = Math.cos(bestAngle);
  const sinA = Math.sin(bestAngle);
  const toUV = (x: number, z: number): { u: number; v: number } => ({
    u: x * cosA - z * sinA,
    v: x * sinA + z * cosA,
  });

  let minU = Infinity;
  let maxU = -Infinity;
  let minV = Infinity;
  let maxV = -Infinity;
  for (const pt of coords) {
    const { u, v } = toUV(pt.x, pt.z);
    if (u < minU) minU = u;
    if (u > maxU) maxU = u;
    if (v < minV) minV = v;
    if (v > maxV) maxV = v;
  }

  const spanU = Math.max(8, maxU - minU);
  const spanV = Math.max(8, maxV - minV);
  const scale = Math.min(availW / spanU, availH / spanV);
  const offsetX = (svgWidth - spanU * scale) / 2;
  const offsetY = (svgHeight - spanV * scale) / 2;

  return {
    scale,
    rotated90,
    rotationRad: bestAngle,
    svgWidth,
    svgHeight,
    project: (x: number, z: number) => {
      const { u, v } = toUV(x, z);
      return {
        px: offsetX + (u - minU) * scale,
        py: offsetY + (v - minV) * scale,
      };
    },
  };
}

/** Synthesizes a calibrated dual-line envelope ribbon when `track_ribbon` was omitted. */
export function ensureTrackRibbon(
  bins: ReadonlyArray<AlignedTraceBin>,
  trackRibbon?: ReadonlyArray<TrackRibbonPoint>,
): TrackRibbonPoint[] {
  if (trackRibbon && trackRibbon.length >= 4) {
    return [...trackRibbon];
  }
  const n = bins.length;
  if (n < 2) return [];

  const first = bins[0];
  const last = bins[n - 1];
  const closed = Math.hypot(first.ref_x - last.ref_x, first.ref_z - last.ref_z) < 80;

  const out: TrackRibbonPoint[] = [];
  for (let i = 0; i < n; i += 1) {
    const prev = bins[i > 0 ? i - 1 : closed ? n - 1 : 0];
    const next = bins[i + 1 < n ? i + 1 : closed ? 0 : n - 1];
    const cur = bins[i];

    const midX = (cur.ref_x + cur.target_x) * 0.5;
    const midY = ((cur.ref_y ?? 0) + (cur.target_y ?? 0)) * 0.5;
    const midZ = (cur.ref_z + cur.target_z) * 0.5;

    const prevMidX = (prev.ref_x + prev.target_x) * 0.5;
    const prevMidZ = (prev.ref_z + prev.target_z) * 0.5;
    const nextMidX = (next.ref_x + next.target_x) * 0.5;
    const nextMidZ = (next.ref_z + next.target_z) * 0.5;

    let fx = nextMidX - prevMidX;
    let fz = nextMidZ - prevMidZ;
    const fl = Math.hypot(fx, fz) || 1;
    fx /= fl;
    fz /= fl;

    const rx = -fz;
    const rz = fx;

    const latRef = (cur.ref_x - midX) * rx + (cur.ref_z - midZ) * rz;
    const latTgt = (cur.target_x - midX) * rx + (cur.target_z - midZ) * rz;
    const halfLeft = Math.max(DEFAULT_HALF_WIDTH_M, -Math.min(latRef, latTgt) + 1.35);
    const halfRight = Math.max(DEFAULT_HALF_WIDTH_M, Math.max(latRef, latTgt) + 1.35);

    const lx = midX - rx * halfLeft;
    const lz = midZ - rz * halfLeft;
    const rgtX = midX + rx * halfRight;
    const rgtZ = midZ + rz * halfRight;

    out.push({
      distance_m: cur.distance_m,
      left_x: lx,
      left_y: midY,
      left_z: lz,
      right_x: rgtX,
      right_y: midY,
      right_z: rgtZ,
      center_x: (lx + rgtX) * 0.5,
      center_y: midY,
      center_z: (lz + rgtZ) * 0.5,
    });
  }
  return out;
}

export function findIndexByDistance<T extends { distance_m: number }>(
  items: ReadonlyArray<T>,
  distanceM: number,
): number {
  const n = items.length;
  if (n === 0) return 0;
  let lo = 0;
  let hi = n - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (items[mid].distance_m < distanceM) {
      lo = mid + 1;
    } else {
      hi = mid;
    }
  }
  if (
    lo > 0 &&
    Math.abs(items[lo - 1].distance_m - distanceM) <
      Math.abs(items[lo].distance_m - distanceM)
  ) {
    return lo - 1;
  }
  return lo;
}

function computeSegmentScreenBox(
  ribbon: ReadonlyArray<TrackRibbonPoint>,
  startM: number,
  endM: number,
  projector: Projector2D,
  padPx = 14,
): SegmentBoundingBox2D {
  const inSpan = ribbon.filter((r) =>
    endM >= startM
      ? r.distance_m >= startM && r.distance_m <= endM
      : r.distance_m >= startM || r.distance_m <= endM,
  );
  const pts =
    inSpan.length >= 2
      ? inSpan
      : [ribbon[findIndexByDistance(ribbon, (startM + endM) * 0.5)]];

  let minX = Infinity;
  let maxX = -Infinity;
  let minY = Infinity;
  let maxY = -Infinity;

  for (const r of pts) {
    for (const [wx, wz] of [
      [r.left_x, r.left_z],
      [r.right_x, r.right_z],
      [r.center_x, r.center_z],
    ] as const) {
      const p = projector.project(wx, wz);
      if (p.px < minX) minX = p.px;
      if (p.px > maxX) maxX = p.px;
      if (p.py < minY) minY = p.py;
      if (p.py > maxY) maxY = p.py;
    }
  }

  if (!Number.isFinite(minX)) {
    return { x: 0, y: 0, width: 40, height: 40 };
  }

  const width = Math.max(34, maxX - minX + padPx * 2);
  const height = Math.max(34, maxY - minY + padPx * 2);
  const cx = (minX + maxX) * 0.5;
  const cy = (minY + maxY) * 0.5;

  return {
    x: cx - width * 0.5,
    y: cy - height * 0.5,
    width,
    height,
  };
}

/**
 * Builds contiguous numbered circuit segments (1..N) with white perpendicular divider
 * coordinates, green selection bounding boxes, and collision-free outward badge positions.
 */
export function buildTrackSegments2D(
  bins: ReadonlyArray<AlignedTraceBin>,
  ribbon: ReadonlyArray<TrackRibbonPoint>,
  corners: ReadonlyArray<CornerLossInsight>,
  trackLengthM: number,
  projector: Projector2D,
  dividerHalfPx = 8.5,
  badgeOffsetPx = 28,
  canonicalSegments?: ReadonlyArray<TrackSegmentAnalysis>,
): TrackSegment2D[] {
  if (bins.length < 4 || ribbon.length < 4) return [];

  const totalLen = Math.max(
    trackLengthM,
    bins[bins.length - 1].distance_m,
    ribbon[ribbon.length - 1].distance_m,
    100,
  );

  const cornersByIndex = new Map<number, CornerLossInsight>();
  for (const c of corners) {
    cornersByIndex.set(c.corner_index, c);
  }
  const sortedCorners = [...corners].sort((a, b) => a.apex_m - b.apex_m);

  interface RawDef {
    index: number;
    startM: number;
    endM: number;
    anchorM: number;
    deltaSec: number | null;
    bestLapNumber: number | null;
    corner: CornerLossInsight | null;
  }

  const rawDefs: RawDef[] = [];

  if (canonicalSegments && canonicalSegments.length > 0) {
    for (const seg of canonicalSegments) {
      const matchedCorner =
        (seg.corner_index != null ? cornersByIndex.get(seg.corner_index) : undefined) ??
        sortedCorners.find((c) => c.apex_m >= seg.start_m && c.apex_m <= seg.end_m) ??
        null;
      rawDefs.push({
        index: seg.segment_index,
        startM: seg.start_m,
        endM: seg.end_m,
        anchorM: seg.anchor_m,
        deltaSec: seg.delta_ms / 1000,
        bestLapNumber: seg.best_lap_number ?? null,
        corner: matchedCorner,
      });
    }
  } else if (sortedCorners.length >= 2) {
    const k = sortedCorners.length;
    const boundaries: number[] = [0];
    for (let i = 1; i < k; i += 1) {
      boundaries.push((sortedCorners[i - 1].apex_m + sortedCorners[i].apex_m) * 0.5);
    }
    boundaries.push(totalLen);

    for (let i = 0; i < k; i += 1) {
      const cur = sortedCorners[i];
      rawDefs.push({
        index: i + 1,
        startM: boundaries[i],
        endM: boundaries[i + 1],
        anchorM: cur.apex_m,
        deltaSec: cur.time_loss_ms / 1000,
        bestLapNumber: null,
        corner: cur,
      });
    }
  } else {
    const count = sortedCorners.length === 1 ? 3 : 8;
    const step = totalLen / count;
    for (let i = 0; i < count; i += 1) {
      const startM = i * step;
      const endM = (i + 1) * step;
      const matchCorner =
        sortedCorners.find((c) => c.apex_m >= startM && c.apex_m <= endM) ?? null;
      rawDefs.push({
        index: i + 1,
        startM,
        endM,
        anchorM: matchCorner ? matchCorner.apex_m : startM + step * 0.5,
        deltaSec: matchCorner ? matchCorner.time_loss_ms / 1000 : null,
        bestLapNumber: null,
        corner: matchCorner,
      });
    }
  }

  const sampleStep = Math.max(1, Math.floor(ribbon.length / 160));
  const trackScreenPts: ScreenPoint[] = [];
  for (let i = 0; i < ribbon.length; i += sampleStep) {
    trackScreenPts.push(projector.project(ribbon[i].center_x, ribbon[i].center_z));
  }

  let centroidX = 0;
  let centroidY = 0;
  for (const pt of trackScreenPts) {
    centroidX += pt.px;
    centroidY += pt.py;
  }
  centroidX /= Math.max(1, trackScreenPts.length);
  centroidY /= Math.max(1, trackScreenPts.length);

  const minClearanceSq = (cand: ScreenPoint): number => {
    let best = Infinity;
    for (const tp of trackScreenPts) {
      const d2 = (cand.px - tp.px) ** 2 + (cand.py - tp.py) ** 2;
      if (d2 < best) best = d2;
    }
    return best;
  };

  const screenNormalAt = (
    distM: number,
  ): { pt: ScreenPoint; nx: number; ny: number } => {
    const idx = findIndexByDistance(ribbon, distM);
    const prev = ribbon[(idx + ribbon.length - 1) % ribbon.length];
    const next = ribbon[(idx + 1) % ribbon.length];
    const cur = ribbon[idx];
    const pCur = projector.project(cur.center_x, cur.center_z);
    const pPrev = projector.project(prev.center_x, prev.center_z);
    const pNext = projector.project(next.center_x, next.center_z);
    let tx = pNext.px - pPrev.px;
    let ty = pNext.py - pPrev.py;
    const tl = Math.hypot(tx, ty) || 1;
    tx /= tl;
    ty /= tl;
    return { pt: pCur, nx: -ty, ny: tx };
  };

  const segments: TrackSegment2D[] = rawDefs.map((def) => {
    const div = screenNormalAt(def.startM);
    const anc = screenNormalAt(def.anchorM);

    const candA: ScreenPoint = {
      px: anc.pt.px + anc.nx * badgeOffsetPx,
      py: anc.pt.py + anc.ny * badgeOffsetPx,
    };
    const candB: ScreenPoint = {
      px: anc.pt.px - anc.nx * badgeOffsetPx,
      py: anc.pt.py - anc.ny * badgeOffsetPx,
    };

    const clearA = minClearanceSq(candA);
    const clearB = minClearanceSq(candB);
    const outDotA =
      (candA.px - centroidX) * anc.nx + (candA.py - centroidY) * anc.ny;
    const pickA =
      Math.abs(clearA - clearB) > 36 ? clearA > clearB : outDotA >= 0;
    const chosen = pickA ? candA : candB;
    const sign = pickA ? 1 : -1;

    let deltaSec = def.deltaSec ?? 0;
    if (def.deltaSec === null) {
      const startBin = bins[findIndexByDistance(bins, def.startM)];
      const endBin = bins[findIndexByDistance(bins, def.endM)];
      if (def.endM >= def.startM) {
        deltaSec = (endBin.delta_ms - startBin.delta_ms) / 1000;
      }
    }

    return {
      index: def.index,
      startM: def.startM,
      endM: def.endM,
      anchorM: def.anchorM,
      deltaSec,
      bestLapNumber: def.bestLapNumber,
      corner: def.corner,
      dividerA: {
        px: div.pt.px - div.nx * dividerHalfPx,
        py: div.pt.py - div.ny * dividerHalfPx,
      },
      dividerB: {
        px: div.pt.px + div.nx * dividerHalfPx,
        py: div.pt.py + div.ny * dividerHalfPx,
      },
      badgePos: chosen,
      trackAnchor: anc.pt,
      labelAlign: anc.nx * sign >= -0.25 ? "right" : "left",
      boundsBox: computeSegmentScreenBox(
        ribbon,
        def.startM,
        def.endM,
        projector,
      ),
    };
  });

  for (let i = 0; i < segments.length; i += 1) {
    for (let j = i + 1; j < segments.length; j += 1) {
      const dx = segments[j].badgePos.px - segments[i].badgePos.px;
      const dy = segments[j].badgePos.py - segments[i].badgePos.py;
      const dist = Math.hypot(dx, dy);
      if (dist < 34 && dist > 0.1) {
        const push = (34 - dist) * 0.5;
        const ux = dx / dist;
        const uy = dy / dist;
        segments[i].badgePos.px -= ux * push;
        segments[i].badgePos.py -= uy * push;
        segments[j].badgePos.px += ux * push;
        segments[j].badgePos.py += uy * push;
      }
    }
  }

  // Clamp badge positions safely inside the SVG viewport so tight track margins never clip labels
  const marginX = 52;
  const marginY = 22;
  for (const seg of segments) {
    seg.badgePos.px = Math.max(
      marginX,
      Math.min(projector.svgWidth - marginX, seg.badgePos.px),
    );
    seg.badgePos.py = Math.max(
      marginY,
      Math.min(projector.svgHeight - marginY, seg.badgePos.py),
    );
  }

  return segments;
}
