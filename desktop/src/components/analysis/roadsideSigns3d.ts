import type { CornerLossInsight, TrackRibbonPoint } from "../../types/engineer";
import { findIndexByDistance } from "./track2dProjection";

export interface RoadsideSign3D {
  id: string;
  kind: "distance_board" | "corner_sign" | "brake_target" | "brake_ref";
  layer: 0 | 1 | 2;
  title: string;
  subtitle?: string;
  bgColor: string;
  borderColor: string;
  textColor: string;
  x: number;
  y: number;
  z: number;
  facingX: number;
  facingZ: number;
  widthM: number;
  heightM: number;
  elevationM: number;
}

/**
 * Generates real motorsport 3D trackside boards:
 * - `150m`, `100m`, `50m` braking marker boards on the OUTSIDE entry edge of each corner
 * - Corner identification sign (`CURVA N · +0.24s`) near each apex
 * - Driver braking point signs (`FRENO TÚ` on Layer 1, `FRENO REF` on Layer 2)
 */
export function compute3DRoadsideSigns(
  ribbon: ReadonlyArray<TrackRibbonPoint>,
  corners: ReadonlyArray<CornerLossInsight>,
  trackLengthM: number,
): RoadsideSign3D[] {
  if (ribbon.length < 4 || corners.length === 0) return [];

  const totalLen = Math.max(
    trackLengthM,
    ribbon[ribbon.length - 1].distance_m,
    100,
  );
  const sorted = [...corners].sort((a, b) => a.apex_m - b.apex_m);
  const signs: RoadsideSign3D[] = [];

  const placeAtEdge = (
    distM: number,
    useRightEdge: boolean,
    outwardExtraM: number,
  ): { x: number; y: number; z: number; facingX: number; facingZ: number } => {
    const wrapped = ((distM % totalLen) + totalLen) % totalLen;
    const idx = findIndexByDistance(ribbon, wrapped);
    const prev = ribbon[(idx + ribbon.length - 1) % ribbon.length];
    const next = ribbon[(idx + 1) % ribbon.length];
    const cur = ribbon[idx];

    let fx = next.center_x - prev.center_x;
    let fz = next.center_z - prev.center_z;
    const fl = Math.hypot(fx, fz) || 1;
    fx /= fl;
    fz /= fl;

    const edgeX = useRightEdge ? cur.right_x : cur.left_x;
    const edgeY = useRightEdge ? cur.right_y : cur.left_y;
    const edgeZ = useRightEdge ? cur.right_z : cur.left_z;

    let outX = edgeX - cur.center_x;
    let outZ = edgeZ - cur.center_z;
    const ol = Math.hypot(outX, outZ) || 1;
    outX /= ol;
    outZ /= ol;

    return {
      x: edgeX + outX * outwardExtraM,
      y: edgeY,
      z: edgeZ + outZ * outwardExtraM,
      facingX: -fx,
      facingZ: -fz,
    };
  };

  for (let ci = 0; ci < sorted.length; ci += 1) {
    const corner = sorted[ci];
    const prevCorner = sorted[(ci + sorted.length - 1) % sorted.length];
    const approachSpan =
      ci === 0
        ? totalLen - prevCorner.end_m + corner.apex_m
        : corner.apex_m - prevCorner.end_m;

    const startR = ribbon[findIndexByDistance(ribbon, corner.start_m)];
    const apexR = ribbon[findIndexByDistance(ribbon, corner.apex_m)];
    const endR = ribbon[findIndexByDistance(ribbon, corner.end_m)];
    const inX = apexR.center_x - startR.center_x;
    const inZ = apexR.center_z - startR.center_z;
    const inLen = Math.hypot(inX, inZ);
    const outX = endR.center_x - apexR.center_x;
    const outZ = endR.center_z - apexR.center_z;
    const outLen = Math.hypot(outX, outZ);

    let outsideIsRight: boolean;
    if (inLen > 1 && outLen > 1) {
      const fx = inX / inLen;
      const fz = inZ / inLen;
      const rightDot = (outX / outLen) * -fz + (outZ / outLen) * fx;
      if (Math.abs(rightDot) > 0.04) {
        outsideIsRight = rightDot < 0;
      } else {
        outsideIsRight = corner.direction.trim().toLowerCase().startsWith("iz");
      }
    } else {
      outsideIsRight = corner.direction.trim().toLowerCase().startsWith("iz");
    }

    for (const meters of [150, 100, 50]) {
      if (meters + 25 > approachSpan) continue;
      const pos = placeAtEdge(corner.apex_m - meters, outsideIsRight, 1.45);
      signs.push({
        id: `c${corner.corner_index}-m${meters}`,
        kind: "distance_board",
        layer: 0,
        title: `${meters}`,
        subtitle: "METROS",
        bgColor: "#111317",
        borderColor: "#FFFFFF",
        textColor: "#FFFFFF",
        x: pos.x,
        y: pos.y,
        z: pos.z,
        facingX: pos.facingX,
        facingZ: pos.facingZ,
        widthM: 1.85,
        heightM: 1.25,
        elevationM: 1.1,
      });
    }

    const deltaSec = corner.time_loss_ms / 1000;
    const deltaText = `${deltaSec >= 0 ? "+" : ""}${deltaSec.toFixed(2)}s`;
    const isLosing = corner.time_loss_ms > 25;
    const apexPos = placeAtEdge(corner.apex_m, outsideIsRight, 2.2);
    signs.push({
      id: `c${corner.corner_index}-apex`,
      kind: "corner_sign",
      layer: 0,
      title: `CURVA ${corner.corner_index}`,
      subtitle: deltaText,
      bgColor: "#161616",
      borderColor: isLosing ? "#E10600" : "#10B981",
      textColor: isLosing ? "#FCA5A5" : "#6EE7B7",
      x: apexPos.x,
      y: apexPos.y,
      z: apexPos.z,
      facingX: apexPos.facingX,
      facingZ: apexPos.facingZ,
      widthM: 2.8,
      heightM: 1.35,
      elevationM: 2.1,
    });

    if (
      corner.brake_before_apex_target_m !== null &&
      corner.brake_before_apex_target_m > 8
    ) {
      const bPos = placeAtEdge(
        corner.apex_m - corner.brake_before_apex_target_m,
        outsideIsRight,
        2.6,
      );
      signs.push({
        id: `c${corner.corner_index}-brake-target`,
        kind: "brake_target",
        layer: 1,
        title: "FRENO TÚ",
        subtitle: `-${corner.brake_before_apex_target_m.toFixed(0)} m`,
        bgColor: "#3B1206",
        borderColor: "#F97316",
        textColor: "#FDBA74",
        x: bPos.x,
        y: bPos.y,
        z: bPos.z,
        facingX: bPos.facingX,
        facingZ: bPos.facingZ,
        widthM: 2.35,
        heightM: 1.15,
        elevationM: 1.65,
      });
    }

    if (
      corner.brake_before_apex_ref_m !== null &&
      corner.brake_before_apex_ref_m > 8
    ) {
      const rPos = placeAtEdge(
        corner.apex_m - corner.brake_before_apex_ref_m,
        !outsideIsRight,
        1.7,
      );
      signs.push({
        id: `c${corner.corner_index}-brake-ref`,
        kind: "brake_ref",
        layer: 2,
        title: "FRENO REF",
        subtitle: `-${corner.brake_before_apex_ref_m.toFixed(0)} m`,
        bgColor: "#082438",
        borderColor: "#38BDF8",
        textColor: "#BAE6FD",
        x: rPos.x,
        y: rPos.y,
        z: rPos.z,
        facingX: rPos.facingX,
        facingZ: rPos.facingZ,
        widthM: 2.35,
        heightM: 1.15,
        elevationM: 1.65,
      });
    }
  }

  return signs;
}
