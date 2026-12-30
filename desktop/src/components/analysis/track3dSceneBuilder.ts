import {
  BoxGeometry,
  BufferAttribute,
  BufferGeometry,
  CanvasTexture,
  Color,
  CylinderGeometry,
  DataTexture,
  DoubleSide,
  ExtrudeGeometry,
  Group,
  LinearMipmapLinearFilter,
  type Material,
  Mesh,
  MeshBasicMaterial,
  MeshStandardMaterial,
  NearestFilter,
  type Object3D,
  type PerspectiveCamera,
  RepeatWrapping,
  RGBAFormat,
  type Scene,
  Shape,
  SRGBColorSpace,
  Texture,
  Vector3,
} from "three";
import type {
  AlignedTraceBin,
  CornerLossInsight,
  TrackRibbonPoint,
} from "../../types/engineer";
import type { CarPose3D } from "./pose3dSampler";
import { compute3DRoadsideSigns, type RoadsideSign3D } from "./roadsideSigns3d";

export type CameraPreset3D = "chase" | "top_down" | "aerial" | "hood";
export type ViewportSplit3D = "dual" | "ghost";
export type SyncAxis3D = "distance" | "time";
export type LineColorMode3D = "solid" | "pedals";

export const LAYER_WORLD = 0;
export const LAYER_TARGET = 1;
export const LAYER_REF = 2;

export interface GtCarRig {
  group: Group;
  bodyMaterial: MeshStandardMaterial;
  brakeLightMaterial: MeshBasicMaterial;
  shadowMaterial: MeshBasicMaterial;
  shellMaterials: MeshStandardMaterial[];
  accentMaterials: Array<MeshStandardMaterial | MeshBasicMaterial>;
  baseHexColor: string;
  isGhostActive: boolean;
  frontSteerPivots: [Group, Group];
  wheelSpinNodes: Group[];
}

export interface CameraFollowHeading {
  dirX: number;
  dirY: number;
  dirZ: number;
  initialized: boolean;
}

export interface BuiltTrackWorld3D {
  group: Group;
  signsGroup: Group;
  dispose: () => void;
}

export interface BuildTrackWorldParams {
  ribbon: ReadonlyArray<TrackRibbonPoint>;
  bins: ReadonlyArray<AlignedTraceBin>;
  corners: ReadonlyArray<CornerLossInsight>;
  trackLengthM: number;
  lineColorMode: LineColorMode3D;
  initialShowSigns: boolean;
}

function setObjectLayerRecursive(obj: Object3D, layer: number): void {
  obj.layers.set(layer);
  for (const child of obj.children) {
    setObjectLayerRecursive(child, layer);
  }
}

function createAsphaltTexture(): DataTexture {
  const size = 64;
  const data = new Uint8Array(size * size * 4);
  for (let y = 0; y < size; y += 1) {
    for (let x = 0; x < size; x += 1) {
      const cell = ((x >> 3) + (y >> 3)) & 1;
      const hash = ((x * 37 + y * 91) & 15) - 7;
      const base = (cell ? 56 : 48) + Math.trunc(hash * 0.5);
      const idx = (y * size + x) * 4;
      data[idx] = base;
      data[idx + 1] = base + 2;
      data[idx + 2] = base + 6;
      data[idx + 3] = 255;
    }
  }
  const tex = new DataTexture(data, size, size, RGBAFormat);
  tex.wrapS = RepeatWrapping;
  tex.wrapT = RepeatWrapping;
  tex.magFilter = NearestFilter;
  tex.minFilter = LinearMipmapLinearFilter;
  tex.generateMipmaps = true;
  tex.colorSpace = SRGBColorSpace;
  tex.needsUpdate = true;
  return tex;
}

function createSignboardTexture(sign: RoadsideSign3D): Texture {
  if (typeof document === "undefined") {
    return new Texture();
  }
  const canvas = document.createElement("canvas");
  canvas.width = 512;
  canvas.height = 288;
  const ctx = canvas.getContext("2d");
  if (!ctx) {
    return new Texture();
  }

  ctx.fillStyle = sign.bgColor;
  ctx.fillRect(0, 0, canvas.width, canvas.height);

  ctx.strokeStyle = sign.borderColor;
  ctx.lineWidth = sign.kind === "distance_board" ? 18 : 14;
  ctx.strokeRect(12, 12, canvas.width - 24, canvas.height - 24);

  if (sign.kind !== "distance_board") {
    ctx.fillStyle = sign.borderColor;
    ctx.fillRect(18, 18, canvas.width - 36, 26);
  }

  ctx.textAlign = "center";
  ctx.textBaseline = "middle";

  if (sign.kind === "distance_board") {
    ctx.fillStyle = sign.textColor;
    ctx.font = "800 152px Inter, Arial, sans-serif";
    ctx.fillText(sign.title, canvas.width / 2, 128);
    if (sign.subtitle) {
      ctx.fillStyle = "#A8A8A8";
      ctx.font = "700 38px JetBrains Mono, Consolas, monospace";
      ctx.fillText(sign.subtitle, canvas.width / 2, 228);
    }
  } else {
    ctx.fillStyle = "#FFFFFF";
    ctx.font = "800 64px Inter, Arial, sans-serif";
    ctx.fillText(sign.title, canvas.width / 2, 114);
    if (sign.subtitle) {
      ctx.fillStyle = sign.textColor;
      ctx.font = "700 72px JetBrains Mono, Consolas, monospace";
      ctx.fillText(sign.subtitle, canvas.width / 2, 206);
    }
  }

  const tex = new CanvasTexture(canvas);
  tex.anisotropy = 4;
  tex.colorSpace = SRGBColorSpace;
  tex.needsUpdate = true;
  return tex;
}

function appendRibbonQuadIndices(ringCount: number): number[] {
  const indices: number[] = [];
  for (let i = 0; i < ringCount - 1; i += 1) {
    const a = i * 2;
    const b = a + 1;
    const c = a + 2;
    const d = a + 3;
    indices.push(a, c, b, b, c, d);
  }
  return indices;
}

function buildRoadSurfaceGeometry(
  ribbon: ReadonlyArray<TrackRibbonPoint>,
  closed: boolean,
): BufferGeometry {
  const count = ribbon.length;
  const ringCount = closed ? count + 1 : count;
  const positions = new Float32Array(ringCount * 2 * 3);
  const uvs = new Float32Array(ringCount * 2 * 2);

  for (let i = 0; i < ringCount; i += 1) {
    const r = ribbon[i % count];
    const vOff = i * 6;
    positions[vOff] = r.left_x;
    positions[vOff + 1] = r.left_y;
    positions[vOff + 2] = r.left_z;

    positions[vOff + 3] = r.right_x;
    positions[vOff + 4] = r.right_y;
    positions[vOff + 5] = r.right_z;

    const uOff = i * 4;
    const vCoord =
      (closed && i === count ? ribbon[count - 1].distance_m + 5 : r.distance_m) / 4.0;
    uvs[uOff] = 0;
    uvs[uOff + 1] = vCoord;
    uvs[uOff + 2] = 2.5;
    uvs[uOff + 3] = vCoord;
  }

  const geo = new BufferGeometry();
  geo.setAttribute("position", new BufferAttribute(positions, 3));
  geo.setAttribute("uv", new BufferAttribute(uvs, 2));
  geo.setIndex(appendRibbonQuadIndices(ringCount));
  geo.computeVertexNormals();
  return geo;
}

function buildVergeGeometry(
  ribbon: ReadonlyArray<TrackRibbonPoint>,
  side: "left" | "right",
  vergeWidthM: number,
  closed: boolean,
): BufferGeometry {
  const count = ribbon.length;
  const ringCount = closed ? count + 1 : count;
  const positions = new Float32Array(ringCount * 2 * 3);

  for (let i = 0; i < ringCount; i += 1) {
    const r = ribbon[i % count];
    const ex = side === "left" ? r.left_x : r.right_x;
    const ey = (side === "left" ? r.left_y : r.right_y) - 0.015;
    const ez = side === "left" ? r.left_z : r.right_z;

    let ox = ex - r.center_x;
    let oz = ez - r.center_z;
    const ol = Math.hypot(ox, oz) || 1;
    ox = (ox / ol) * vergeWidthM;
    oz = (oz / ol) * vergeWidthM;

    const off = i * 6;
    positions[off] = ex;
    positions[off + 1] = ey;
    positions[off + 2] = ez;

    positions[off + 3] = ex + ox;
    positions[off + 4] = ey - 0.06;
    positions[off + 5] = ez + oz;
  }

  const geo = new BufferGeometry();
  geo.setAttribute("position", new BufferAttribute(positions, 3));
  geo.setIndex(appendRibbonQuadIndices(ringCount));
  geo.computeVertexNormals();
  return geo;
}

function buildEdgeLineGeometry(
  ribbon: ReadonlyArray<TrackRibbonPoint>,
  side: "left" | "right",
  lineWidthM: number,
  liftY: number,
  closed: boolean,
): BufferGeometry {
  const count = ribbon.length;
  const ringCount = closed ? count + 1 : count;
  const positions = new Float32Array(ringCount * 2 * 3);

  for (let i = 0; i < ringCount; i += 1) {
    const r = ribbon[i % count];
    const ex = side === "left" ? r.left_x : r.right_x;
    const ey = (side === "left" ? r.left_y : r.right_y) + liftY;
    const ez = side === "left" ? r.left_z : r.right_z;

    let ix = r.center_x - ex;
    let iz = r.center_z - ez;
    const il = Math.hypot(ix, iz) || 1;
    ix = (ix / il) * lineWidthM;
    iz = (iz / il) * lineWidthM;

    const off = i * 6;
    positions[off] = ex;
    positions[off + 1] = ey;
    positions[off + 2] = ez;

    positions[off + 3] = ex + ix;
    positions[off + 4] = ey;
    positions[off + 5] = ez + iz;
  }

  const geo = new BufferGeometry();
  geo.setAttribute("position", new BufferAttribute(positions, 3));
  geo.setIndex(appendRibbonQuadIndices(ringCount));
  geo.computeVertexNormals();
  return geo;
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

function buildRacingLineRibbonGeometry(
  bins: ReadonlyArray<AlignedTraceBin>,
  side: "target" | "ref",
  colorMode: LineColorMode3D,
  closed: boolean,
): BufferGeometry {
  const count = bins.length;
  // Subdivide each 5m interval in 2 Catmull-Rom sub-steps (2.5m) so curves look silky smooth
  const subSteps = 2;
  const baseSegments = closed ? count : Math.max(1, count - 1);
  const sampleCount = baseSegments * subSteps + 1;

  const getPt = (rawIdx: number) => {
    const idx = closed
      ? ((rawIdx % count) + count) % count
      : Math.max(0, Math.min(count - 1, rawIdx));
    const b = bins[idx];
    return {
      x: side === "target" ? b.target_x : b.ref_x,
      y: (side === "target" ? b.target_y : b.ref_y) ?? 0,
      z: side === "target" ? b.target_z : b.ref_z,
      gas: side === "target" ? b.target_gas : b.ref_gas,
      brake: side === "target" ? b.target_brake : b.ref_brake,
    };
  };

  const smoothPts: Array<{ x: number; y: number; z: number; gas: number; brake: number }> =
    new Array(sampleCount);

  for (let seg = 0; seg < baseSegments; seg += 1) {
    const p0 = getPt(seg - 1);
    const p1 = getPt(seg);
    const p2 = getPt(seg + 1);
    const p3 = getPt(seg + 2);
    const useCurve = Math.hypot(p2.x - p1.x, p2.z - p1.z) < 35;

    for (let s = 0; s < subSteps; s += 1) {
      const t = s / subSteps;
      smoothPts[seg * subSteps + s] = {
        x: useCurve ? catmullRom1D(p0.x, p1.x, p2.x, p3.x, t) : p1.x + (p2.x - p1.x) * t,
        y: useCurve ? catmullRom1D(p0.y, p1.y, p2.y, p3.y, t) : p1.y + (p2.y - p1.y) * t,
        z: useCurve ? catmullRom1D(p0.z, p1.z, p2.z, p3.z, t) : p1.z + (p2.z - p1.z) * t,
        gas: p1.gas + (p2.gas - p1.gas) * t,
        brake: p1.brake + (p2.brake - p1.brake) * t,
      };
    }
  }
  smoothPts[sampleCount - 1] = getPt(baseSegments);

  const halfW = 0.22;
  const liftY = side === "target" ? 0.036 : 0.026;
  const positions = new Float32Array(sampleCount * 2 * 3);
  const colors = new Float32Array(sampleCount * 2 * 3);

  const solidColor = side === "target" ? new Color("#F97316") : new Color("#38BDF8");
  const gasColor = new Color("#10B981");
  const brakeColor = new Color("#E10600");
  const coastColor = new Color("#F59E0B");
  const tmpColor = new Color();

  for (let i = 0; i < sampleCount; i += 1) {
    const prev = smoothPts[Math.max(0, i - 1)];
    const next = smoothPts[Math.min(sampleCount - 1, i + 1)];
    const cur = smoothPts[i];

    let fx = next.x - prev.x;
    let fz = next.z - prev.z;
    const fl = Math.hypot(fx, fz) || 1;
    fx /= fl;
    fz /= fl;

    const rx = -fz * halfW;
    const rz = fx * halfW;

    const cy = cur.y + liftY;
    const pOff = i * 6;
    positions[pOff] = cur.x - rx;
    positions[pOff + 1] = cy;
    positions[pOff + 2] = cur.z - rz;
    positions[pOff + 3] = cur.x + rx;
    positions[pOff + 4] = cy;
    positions[pOff + 5] = cur.z + rz;

    if (colorMode === "solid") {
      tmpColor.copy(solidColor);
    } else if (cur.brake > 0.08) {
      tmpColor.copy(coastColor).lerp(brakeColor, Math.min(1, cur.brake * 1.25));
    } else if (cur.gas > 0.15) {
      tmpColor.copy(coastColor).lerp(gasColor, Math.min(1, cur.gas));
    } else {
      tmpColor.copy(coastColor);
    }

    colors[pOff] = tmpColor.r;
    colors[pOff + 1] = tmpColor.g;
    colors[pOff + 2] = tmpColor.b;
    colors[pOff + 3] = tmpColor.r;
    colors[pOff + 4] = tmpColor.g;
    colors[pOff + 5] = tmpColor.b;
  }

  const geo = new BufferGeometry();
  geo.setAttribute("position", new BufferAttribute(positions, 3));
  geo.setAttribute("color", new BufferAttribute(colors, 3));
  geo.setIndex(appendRibbonQuadIndices(sampleCount));
  return geo;
}

function createRoadsideSignsGroup(signs: ReadonlyArray<RoadsideSign3D>): {
  group: Group;
  dispose: () => void;
} {
  const group = new Group();
  const geometries: BufferGeometry[] = [];
  const materials: Material[] = [];
  const textures: Texture[] = [];

  const postMat = new MeshStandardMaterial({
    color: new Color("#52525B"),
    roughness: 0.6,
    metalness: 0.4,
  });
  const backMat = new MeshStandardMaterial({
    color: new Color("#181A20"),
    roughness: 0.75,
    metalness: 0.2,
  });
  materials.push(postMat, backMat);

  for (const sign of signs) {
    const holder = new Group();
    holder.position.set(sign.x, sign.y, sign.z);

    const lookTarget = new Vector3(
      sign.x + sign.facingX,
      sign.y,
      sign.z + sign.facingZ,
    );
    holder.lookAt(lookTarget);

    const postHeight = sign.elevationM + sign.heightM * 0.35;
    const postGeo = new BoxGeometry(0.09, postHeight, 0.09);
    geometries.push(postGeo);

    for (const px of [-sign.widthM * 0.34, sign.widthM * 0.34]) {
      const post = new Mesh(postGeo, postMat);
      post.position.set(px, postHeight * 0.5 - 0.15, -0.06);
      holder.add(post);
    }

    const tex = createSignboardTexture(sign);
    textures.push(tex);
    const frontMat = new MeshBasicMaterial({ map: tex });
    materials.push(frontMat);

    const boardGeo = new BoxGeometry(sign.widthM, sign.heightM, 0.07);
    geometries.push(boardGeo);
    const board = new Mesh(boardGeo, [
      backMat,
      backMat,
      backMat,
      backMat,
      frontMat,
      backMat,
    ]);
    board.position.set(0, sign.elevationM + sign.heightM * 0.5, 0.02);
    holder.add(board);

    setObjectLayerRecursive(holder, sign.layer);
    group.add(holder);
  }

  return {
    group,
    dispose: () => {
      for (const g of geometries) g.dispose();
      for (const m of materials) m.dispose();
      for (const t of textures) t.dispose();
    },
  };
}

/** Builds a smooth beveled aerodynamic GT3 side-profile extrusion centered along X and Z (+Z forward). */
function buildSculptedGtBodyGeometry(): BufferGeometry {
  const shape = new Shape();
  // Side silhouette in (z = X-in-2D, y = Y-in-2D): rear (-2.18) to front (+2.24)
  shape.moveTo(-2.16, 0.24);
  shape.lineTo(2.22, 0.2); // low front splitter chin
  shape.quadraticCurveTo(2.28, 0.42, 2.04, 0.52); // curved front bumper nose
  shape.quadraticCurveTo(1.5, 0.68, 0.95, 0.74); // sloped aero hood
  shape.lineTo(0.85, 0.74);
  shape.lineTo(-1.35, 0.78); // beltline
  shape.quadraticCurveTo(-1.95, 0.8, -2.16, 0.68); // rear deck tail
  shape.lineTo(-2.16, 0.24);

  const extrude = new ExtrudeGeometry(shape, {
    depth: 1.72,
    bevelEnabled: true,
    bevelThickness: 0.11,
    bevelSize: 0.08,
    bevelSegments: 3,
    curveSegments: 8,
  });
  // ExtrudeGeometry extrudes along +Z from 0..depth; rotate Y -90° so 2D X->+Z (forward) and extrusion->X (width)
  extrude.translate(0, 0, -1.72 * 0.5);
  extrude.rotateY(-Math.PI / 2);
  extrude.computeVertexNormals();
  return extrude;
}

function buildSculptedCanopyGeometry(): BufferGeometry {
  const shape = new Shape();
  shape.moveTo(-1.42, 0.74);
  shape.lineTo(0.84, 0.72); // windshield base
  shape.quadraticCurveTo(0.45, 1.12, -0.05, 1.15); // raked windshield & curved roofline
  shape.quadraticCurveTo(-0.82, 1.14, -1.42, 0.78); // fastback rear window
  shape.lineTo(-1.42, 0.74);

  const extrude = new ExtrudeGeometry(shape, {
    depth: 1.24,
    bevelEnabled: true,
    bevelThickness: 0.1,
    bevelSize: 0.07,
    bevelSegments: 3,
    curveSegments: 8,
  });
  extrude.translate(0, 0, -1.24 * 0.5);
  extrude.rotateY(-Math.PI / 2);
  extrude.computeVertexNormals();
  return extrude;
}

export function createGtCarRig(hexColor: string, layer: number): GtCarRig {
  const group = new Group();

  const bodyMat = new MeshStandardMaterial({
    color: new Color(hexColor),
    roughness: 0.26,
    metalness: 0.32,
  });
  const stripeMat = new MeshStandardMaterial({
    color: new Color("#F8FAFC"),
    roughness: 0.32,
    metalness: 0.12,
  });
  const darkTrimMat = new MeshStandardMaterial({
    color: new Color("#121419"),
    roughness: 0.72,
    metalness: 0.18,
  });
  const rimMat = new MeshStandardMaterial({
    color: new Color("#CBD5E1"),
    roughness: 0.3,
    metalness: 0.7,
  });
  const spokeMat = new MeshStandardMaterial({
    color: new Color("#334155"),
    roughness: 0.4,
    metalness: 0.5,
  });
  const glassMat = new MeshStandardMaterial({
    color: new Color("#0B101B"),
    roughness: 0.1,
    metalness: 0.72,
  });
  const headlightMat = new MeshBasicMaterial({
    color: new Color("#FEF9C3"),
  });
  const brakeLightMat = new MeshBasicMaterial({
    color: new Color("#6B1212"),
  });
  const shadowMat = new MeshBasicMaterial({
    color: new Color("#050608"),
    transparent: true,
    opacity: 0.65,
  });

  const shadowPlate = new Mesh(new BoxGeometry(2.14, 0.015, 4.72), shadowMat);
  shadowPlate.position.set(0, 0.025, 0.02);
  group.add(shadowPlate);

  // Aero carbon splitter & rear diffuser
  const floor = new Mesh(new BoxGeometry(2.02, 0.11, 4.66), darkTrimMat);
  floor.position.set(0, 0.18, 0.03);
  group.add(floor);

  // Smooth sculpted GT3 aerodynamic body + fastback teardrop canopy
  const bodyMesh = new Mesh(buildSculptedGtBodyGeometry(), bodyMat);
  group.add(bodyMesh);

  const canopyMesh = new Mesh(buildSculptedCanopyGeometry(), glassMat);
  group.add(canopyMesh);

  // Painted roof panel & center motorsport stripe
  const roofCap = new Mesh(new BoxGeometry(1.14, 0.045, 0.96), bodyMat);
  roofCap.position.set(0, 1.155, -0.2);
  group.add(roofCap);

  const roofStripe = new Mesh(new BoxGeometry(0.22, 0.055, 0.98), stripeMat);
  roofStripe.position.set(0, 1.16, -0.2);
  group.add(roofStripe);

  const hoodStripe = new Mesh(new BoxGeometry(0.24, 0.02, 1.25), stripeMat);
  hoodStripe.position.set(0, 0.69, 1.46);
  hoodStripe.rotation.x = 0.16;
  group.add(hoodStripe);

  const deckStripe = new Mesh(new BoxGeometry(0.24, 0.02, 0.72), stripeMat);
  deckStripe.position.set(0, 0.81, -1.75);
  deckStripe.rotation.x = -0.11;
  group.add(deckStripe);

  // Swan-neck GT3 rear wing + white endplates
  const wingBlade = new Mesh(new BoxGeometry(1.9, 0.05, 0.34), darkTrimMat);
  wingBlade.position.set(0, 1.17, -2.02);
  wingBlade.rotation.x = 0.08;
  group.add(wingBlade);

  for (const ex of [-0.95, 0.95]) {
    const endplate = new Mesh(new BoxGeometry(0.035, 0.23, 0.4), stripeMat);
    endplate.position.set(ex, 1.15, -2.02);
    group.add(endplate);
  }

  for (const sx of [-0.54, 0.54]) {
    const strut = new Mesh(new BoxGeometry(0.05, 0.38, 0.16), darkTrimMat);
    strut.position.set(sx, 0.96, -1.94);
    group.add(strut);
  }

  // Front LED headlights (+Z) & full-width rear LED brake bar (-Z)
  for (const hx of [-0.66, 0.66]) {
    const lamp = new Mesh(new BoxGeometry(0.32, 0.08, 0.06), headlightMat);
    lamp.position.set(hx, 0.49, 2.24);
    group.add(lamp);
  }

  const brakeBar = new Mesh(new BoxGeometry(1.74, 0.11, 0.08), brakeLightMat);
  brakeBar.position.set(0, 0.62, -2.21);
  group.add(brakeBar);

  // 4 Cylindrical smooth tires (24 radial segments) with rotating spoke hubs & steerable front knuckles
  const tireGeo = new CylinderGeometry(0.35, 0.35, 0.31, 24);
  tireGeo.rotateZ(Math.PI / 2);
  const rimGeo = new CylinderGeometry(0.225, 0.225, 0.325, 20);
  rimGeo.rotateZ(Math.PI / 2);
  const spokeCrossGeo = new BoxGeometry(0.335, 0.4, 0.055);

  const buildWheelSpinNode = (): Group => {
    const spinNode = new Group();
    spinNode.add(new Mesh(tireGeo, darkTrimMat));
    spinNode.add(new Mesh(rimGeo, rimMat));
    const spokeA = new Mesh(spokeCrossGeo, spokeMat);
    const spokeB = new Mesh(spokeCrossGeo, spokeMat);
    spokeB.rotation.x = Math.PI / 2;
    spinNode.add(spokeA, spokeB);
    return spinNode;
  };

  const frontLeftPivot = new Group();
  frontLeftPivot.position.set(-0.92, 0.35, 1.38);
  const flSpin = buildWheelSpinNode();
  frontLeftPivot.add(flSpin);
  group.add(frontLeftPivot);

  const frontRightPivot = new Group();
  frontRightPivot.position.set(0.92, 0.35, 1.38);
  const frSpin = buildWheelSpinNode();
  frontRightPivot.add(frSpin);
  group.add(frontRightPivot);

  const rlSpin = buildWheelSpinNode();
  rlSpin.position.set(-0.94, 0.36, -1.36);
  group.add(rlSpin);

  const rrSpin = buildWheelSpinNode();
  rrSpin.position.set(0.94, 0.36, -1.36);
  group.add(rrSpin);

  setObjectLayerRecursive(group, layer);
  return {
    group,
    bodyMaterial: bodyMat,
    brakeLightMaterial: brakeLightMat,
    shadowMaterial: shadowMat,
    shellMaterials: [bodyMat, darkTrimMat, glassMat, rimMat, spokeMat],
    accentMaterials: [stripeMat, headlightMat, brakeLightMat],
    baseHexColor: hexColor,
    isGhostActive: false,
    frontSteerPivots: [frontLeftPivot, frontRightPivot],
    wheelSpinNodes: [flSpin, frSpin, rlSpin, rrSpin],
  };
}

/**
 * Toggles full-rig translucent hologram ghost rendering across ALL meshes of a GT3 car
 * (body, canopy, carbon aero, wheels, rims, and stripes) with subtle emissive rim contrast
 * and clean depth sorting so two overlapping ghost cars remain 100% visible simultaneously.
 */
export function setCarRigGhostMode(
  rig: GtCarRig,
  isGhost: boolean,
  opacity = 0.48,
  renderOrderBase = 10,
): void {
  if (rig.isGhostActive === isGhost && (!isGhost || Math.abs(rig.bodyMaterial.opacity - opacity) < 0.01)) {
    return;
  }
  rig.isGhostActive = isGhost;

  const glow = new Color(rig.baseHexColor);
  for (const mat of rig.shellMaterials) {
    mat.transparent = isGhost;
    mat.opacity = isGhost ? opacity : 1.0;
    mat.depthWrite = !isGhost;
    if (mat === rig.bodyMaterial) {
      mat.emissive.copy(isGhost ? glow : new Color("#000000"));
      mat.emissiveIntensity = isGhost ? 0.34 : 0.0;
    } else {
      mat.emissive.copy(isGhost ? glow : new Color("#000000"));
      mat.emissiveIntensity = isGhost ? 0.14 : 0.0;
    }
    mat.needsUpdate = true;
  }

  for (const mat of rig.accentMaterials) {
    mat.transparent = isGhost;
    mat.opacity = isGhost ? Math.min(0.84, opacity + 0.24) : 1.0;
    mat.depthWrite = !isGhost;
    mat.needsUpdate = true;
  }

  rig.shadowMaterial.opacity = isGhost ? 0.22 : 0.65;
  rig.shadowMaterial.depthWrite = false;

  rig.group.traverse((obj) => {
    if (obj instanceof Mesh) {
      obj.renderOrder = isGhost ? renderOrderBase : 0;
    }
  });
}

export function applyPoseToCarRig(rig: GtCarRig, pose: CarPose3D, isRef = false): void {
  rig.group.position.set(pose.x, pose.y, pose.z);
  rig.group.rotation.set(
    -pose.pitchRad,
    pose.yawRad,
    isRef ? pose.rollRad * 0.6 : pose.rollRad,
    "YXZ",
  );
  rig.brakeLightMaterial.color.set(pose.brake > 0.06 ? "#FF1E1E" : "#6B1212");

  rig.frontSteerPivots[0].rotation.y = pose.frontSteerRad;
  rig.frontSteerPivots[1].rotation.y = pose.frontSteerRad;

  for (const wheel of rig.wheelSpinNodes) {
    wheel.rotation.x = pose.wheelSpinRad;
  }
}

export function buildTrackWorldGroup(params: BuildTrackWorldParams): BuiltTrackWorld3D {
  const { ribbon, bins, corners, trackLengthM, lineColorMode, initialShowSigns } = params;
  const first = ribbon[0];
  const last = ribbon[ribbon.length - 1];
  const closed =
    Math.hypot(first.center_x - last.center_x, first.center_z - last.center_z) < 95;

  const trackGroup = new Group();
  const disposables: Array<{ dispose: () => void }> = [];

  const vergeMat = new MeshStandardMaterial({
    color: new Color("#15181F"),
    roughness: 0.96,
    metalness: 0.02,
    side: DoubleSide,
  });
  disposables.push(vergeMat);
  for (const vergeSide of ["left", "right"] as const) {
    const vergeGeo = buildVergeGeometry(ribbon, vergeSide, 4.8, closed);
    disposables.push(vergeGeo);
    const vergeMesh = new Mesh(vergeGeo, vergeMat);
    vergeMesh.layers.set(LAYER_WORLD);
    trackGroup.add(vergeMesh);
  }

  const asphaltTex = createAsphaltTexture();
  disposables.push(asphaltTex);
  const roadGeo = buildRoadSurfaceGeometry(ribbon, closed);
  const roadMat = new MeshStandardMaterial({
    map: asphaltTex,
    roughness: 0.88,
    metalness: 0.06,
    side: DoubleSide,
  });
  disposables.push(roadGeo, roadMat);
  const roadMesh = new Mesh(roadGeo, roadMat);
  roadMesh.layers.set(LAYER_WORLD);
  trackGroup.add(roadMesh);

  const edgeMat = new MeshBasicMaterial({
    color: new Color("#E5E7EB"),
    side: DoubleSide,
  });
  disposables.push(edgeMat);
  for (const edgeSide of ["left", "right"] as const) {
    const edgeGeo = buildEdgeLineGeometry(ribbon, edgeSide, 0.24, 0.022, closed);
    disposables.push(edgeGeo);
    const edgeMesh = new Mesh(edgeGeo, edgeMat);
    edgeMesh.layers.set(LAYER_WORLD);
    trackGroup.add(edgeMesh);
  }

  const targetLineGeo = buildRacingLineRibbonGeometry(
    bins,
    "target",
    lineColorMode,
    closed,
  );
  const refLineGeo = buildRacingLineRibbonGeometry(
    bins,
    "ref",
    lineColorMode,
    closed,
  );
  const lineMat = new MeshBasicMaterial({
    vertexColors: true,
    side: DoubleSide,
    polygonOffset: true,
    polygonOffsetFactor: -2,
    polygonOffsetUnits: -2,
  });
  disposables.push(targetLineGeo, refLineGeo, lineMat);

  const targetLineMesh = new Mesh(targetLineGeo, lineMat);
  targetLineMesh.layers.set(LAYER_TARGET);
  trackGroup.add(targetLineMesh);

  const refLineMesh = new Mesh(refLineGeo, lineMat);
  refLineMesh.layers.set(LAYER_REF);
  trackGroup.add(refLineMesh);

  const signs = compute3DRoadsideSigns(ribbon, corners, trackLengthM);
  const builtSigns = createRoadsideSignsGroup(signs);
  builtSigns.group.visible = initialShowSigns;
  trackGroup.add(builtSigns.group);

  return {
    group: trackGroup,
    signsGroup: builtSigns.group,
    dispose: () => {
      builtSigns.dispose();
      for (const d of disposables) d.dispose();
    },
  };
}

export function stepCameraFollowHeading(
  state: CameraFollowHeading,
  pose: CarPose3D,
  dtSec: number,
): void {
  if (!state.initialized || dtSec <= 0 || dtSec > 0.25) {
    state.dirX = pose.fwdX;
    state.dirY = pose.fwdY;
    state.dirZ = pose.fwdZ;
    state.initialized = true;
    return;
  }
  // Frame-rate-independent exponential spring (tau ~ 70ms) for silky chase-cam tracking
  const alpha = 1 - Math.exp(-dtSec * 14.5);
  let nx = state.dirX + (pose.fwdX - state.dirX) * alpha;
  let ny = state.dirY + (pose.fwdY - state.dirY) * alpha;
  let nz = state.dirZ + (pose.fwdZ - state.dirZ) * alpha;
  const len = Math.hypot(nx, ny, nz) || 1;
  nx /= len;
  ny /= len;
  nz /= len;
  state.dirX = nx;
  state.dirY = ny;
  state.dirZ = nz;
}

export function positionCameraForPose(
  camera: PerspectiveCamera,
  pose: CarPose3D,
  preset: CameraPreset3D,
  zoom: number,
  orbitYawOffset: number,
  orbitPitchOffset: number,
  follow?: CameraFollowHeading,
): void {
  const baseFwdX = follow?.initialized ? follow.dirX : pose.fwdX;
  const baseFwdY = follow?.initialized ? follow.dirY : pose.fwdY;
  const baseFwdZ = follow?.initialized ? follow.dirZ : pose.fwdZ;

  const cosY = Math.cos(orbitYawOffset);
  const sinY = Math.sin(orbitYawOffset);
  const dirX = baseFwdX * cosY - baseFwdZ * sinY;
  const dirZ = baseFwdX * sinY + baseFwdZ * cosY;

  if (preset === "hood") {
    camera.position.set(
      pose.x - pose.fwdX * 0.15,
      pose.y + 1.32,
      pose.z - pose.fwdZ * 0.15,
    );
    camera.lookAt(
      pose.x + dirX * 28,
      pose.y + 1.15 + pose.fwdY * 22 + orbitPitchOffset * 8,
      pose.z + dirZ * 28,
    );
    return;
  }

  if (preset === "top_down") {
    const height = 27.5 * zoom;
    const backOffset = 3.2 * zoom;
    camera.position.set(
      pose.x - dirX * backOffset,
      pose.y + height,
      pose.z - dirZ * backOffset,
    );
    camera.lookAt(
      pose.x + dirX * 5.5,
      pose.y + baseFwdY * 5.5,
      pose.z + dirZ * 5.5,
    );
    return;
  }

  const isAerial = preset === "aerial";
  const backDist = (isAerial ? 18.5 : 7.4) * zoom;
  const upHeight =
    (isAerial ? 14.5 : 2.45) * zoom + orbitPitchOffset * (isAerial ? 7 : 5.2);
  const lookAhead = isAerial ? 13.5 : 8.5;

  camera.position.set(
    pose.x - dirX * backDist,
    Math.max(pose.y + 0.95, pose.y + upHeight - baseFwdY * backDist * 0.65),
    pose.z - dirZ * backDist,
  );
  camera.lookAt(
    pose.x + baseFwdX * lookAhead,
    pose.y + (isAerial ? 0.9 : 0.82) + baseFwdY * lookAhead,
    pose.z + baseFwdZ * lookAhead,
  );
}

export function disposeThreeScene(scene: Scene): void {
  const geometries = new Set<BufferGeometry>();
  const materials = new Set<Material>();
  scene.traverse((obj) => {
    if (obj instanceof Mesh) {
      geometries.add(obj.geometry);
      if (Array.isArray(obj.material)) {
        for (const m of obj.material) materials.add(m);
      } else {
        materials.add(obj.material);
      }
    }
  });
  for (const g of geometries) g.dispose();
  for (const m of materials) m.dispose();
}
