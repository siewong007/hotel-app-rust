import * as THREE from 'three';
import { TIERS } from '../config/quality';
import { SITE } from '../config/site';
import { ROOM_ORDER } from '../interiors/roomLayouts';
import { deferredRoomMaterials } from '../interiors/prepare';
import { places } from '../data/neighbourhood';
import { site } from '../data/site';
import { placeAnchor } from '../world/placeAnchors';
import { POINTS, salimFrame, SALIM_WIDTH } from '../world/layout';
import { PATH } from '../experience/cameraPath';
import { World } from '../world/World';
import { pvsMeshes } from '../world/Visibility';
import pvsData from '../config/visibility.json';
import { encodeChunk, quantizeNormals, quantizePositions, quantizeUvs } from './encode';
import { deduplicateChunkMeshes, weldCookedMesh } from './optimize';
import { attachMeshoptLod1, initMeshopt } from './lodOptimize';
import { bakeGroundShadowCanvas, bakeVertexAoAndSun, buildCombinedBvh, subdivideLargeTriangles } from './bvhBake';
import {
  FLAG_CAR_KIND,
  FLAG_CAST_SHADOW,
  FLAG_COLOR_AO,
  FLAG_INDEX_U32,
  FLAG_SUN_VIS,
  FLAG_UV,
  FLAG_WIN_ATTRS,
  type CookedEmissiveGroup,
  type CookedIndoorLight,
  type CookedInstancedData,
  type CookedManifest,
  type CookedMaterialDesc,
  type CookedMaterialKind,
  type CookedMeshData,
  type CookedShaderParams,
  type CookedShaderTag,
  type CookedTextureDesc,
  type CookedWindowGroup,
} from './types';

declare global {
  interface Window {
    __cookBridge?: {
      emitTexture: (key: string, pngBase64: string, lossyQ: number) => Promise<void>;
      emitChunk: (name: string, binBase64: string) => Promise<void>;
      emitManifest: (json: string) => Promise<void>;
      log: (msg: string) => Promise<void>;
    };
  }
}

function uint8ToBase64(bytes: Uint8Array): string {
  const CHUNK = 0x8000;
  const parts: string[] = [];
  for (let i = 0; i < bytes.length; i += CHUNK) {
    parts.push(String.fromCharCode(...bytes.subarray(i, Math.min(bytes.length, i + CHUNK))));
  }
  return btoa(parts.join(''));
}

function hashBytes(data: Uint8ClampedArray): string {
  let h1 = 0x811c9dc5;
  let h2 = 0x9e3779b9;
  const step = Math.max(1, Math.floor(data.length / 4096));
  for (let i = 0; i < data.length; i += step) {
    h1 = ((h1 ^ data[i]) * 16777619) >>> 0;
    h2 = ((h2 ^ (data[i] + i)) * 2246822519) >>> 0;
  }
  return `${data.length}-${h1.toString(36)}-${h2.toString(36)}`;
}

function waitImageLoaded(img: HTMLImageElement): Promise<void> {
  if (img.complete && img.naturalWidth > 0) return Promise.resolve();
  return new Promise((resolve) => {
    img.addEventListener('load', () => resolve(), { once: true });
    img.addEventListener('error', () => resolve(), { once: true });
  });
}

function toCanvasAndPng(tex: THREE.Texture): { canvas: HTMLCanvasElement; hash: string; w: number; h: number } | null {
  const img = tex.image as HTMLCanvasElement | HTMLImageElement | ImageBitmap | OffscreenCanvas | undefined;
  if (!img) return null;
  let c: HTMLCanvasElement;
  if (typeof HTMLCanvasElement !== 'undefined' && img instanceof HTMLCanvasElement) {
    c = img;
  } else {
    const w = (img as HTMLImageElement).naturalWidth || (img as { width: number }).width || 0;
    const h = (img as HTMLImageElement).naturalHeight || (img as { height: number }).height || 0;
    if (!w || !h) return null;
    c = document.createElement('canvas');
    c.width = w;
    c.height = h;
    const g = c.getContext('2d')!;
    g.drawImage(img as CanvasImageSource, 0, 0, w, h);
  }
  const g = c.getContext('2d', { willReadFrequently: true });
  if (!g) return null;
  const imgData = g.getImageData(0, 0, c.width, c.height);
  const hash = hashBytes(imgData.data);
  return { canvas: c, hash, w: c.width, h: c.height };
}

function compactIndexedGeometry(
  geo: THREE.BufferGeometry,
  start: number,
  count: number,
): THREE.BufferGeometry {
  const idx = geo.index;
  const posAttr = geo.getAttribute('position');
  const normAttr = geo.getAttribute('normal');
  const uvAttr = geo.getAttribute('uv');
  const colAttr = geo.getAttribute('color');
  const winAttr = geo.getAttribute('aWin');
  const seedAttr = geo.getAttribute('aSeed');
  const tanAttr = geo.getAttribute('aTan');
  const kindAttr = geo.getAttribute('aKind');

  const usedMap = new Map<number, number>();
  const oldIndices: number[] = [];
  const newIndices: number[] = [];

  for (let i = start; i < start + count; i++) {
    const oldV = idx ? idx.getX(i) : i;
    let newV = usedMap.get(oldV);
    if (newV === undefined) {
      newV = oldIndices.length;
      usedMap.set(oldV, newV);
      oldIndices.push(oldV);
    }
    newIndices.push(newV);
  }

  const nVerts = oldIndices.length;
  const copyAttr = (attr: THREE.BufferAttribute | THREE.InterleavedBufferAttribute, itemSize: number) => {
    const out = new Float32Array(nVerts * itemSize);
    for (let i = 0; i < nVerts; i++) {
      const ov = oldIndices[i];
      for (let k = 0; k < itemSize; k++) {
        out[i * itemSize + k] = k === 0 ? attr.getX(ov) : k === 1 ? attr.getY(ov) : k === 2 ? attr.getZ(ov) : attr.getW(ov);
      }
    }
    return new THREE.BufferAttribute(out, itemSize);
  };

  const outGeo = new THREE.BufferGeometry();
  outGeo.setAttribute('position', copyAttr(posAttr, 3));
  if (normAttr) outGeo.setAttribute('normal', copyAttr(normAttr, 3));
  else outGeo.computeVertexNormals();
  if (uvAttr) outGeo.setAttribute('uv', copyAttr(uvAttr, 2));
  if (colAttr) outGeo.setAttribute('color', copyAttr(colAttr, 3));
  if (winAttr) outGeo.setAttribute('aWin', copyAttr(winAttr, 2));
  if (seedAttr) outGeo.setAttribute('aSeed', copyAttr(seedAttr, 1));
  if (tanAttr) outGeo.setAttribute('aTan', copyAttr(tanAttr, 3));
  if (kindAttr) outGeo.setAttribute('aKind', copyAttr(kindAttr, 1));
  outGeo.setIndex(newIndices);
  return outGeo;
}

function splitMultiMaterialMesh(mesh: THREE.Mesh): Array<{ geometry: THREE.BufferGeometry; material: THREE.Material }> {
  const mat = mesh.material;
  if (!Array.isArray(mat)) {
    return [{ geometry: mesh.geometry, material: mat }];
  }
  const groups = mesh.geometry.groups;
  if (!groups.length) {
    return [{ geometry: mesh.geometry, material: mat[0] }];
  }
  const byMatIdx = new Map<number, Array<{ start: number; count: number }>>();
  for (const g of groups) {
    const mi = g.materialIndex ?? 0;
    const list = byMatIdx.get(mi) ?? [];
    list.push({ start: g.start, count: g.count });
    byMatIdx.set(mi, list);
  }
  const out: Array<{ geometry: THREE.BufferGeometry; material: THREE.Material }> = [];
  for (const [mi, ranges] of byMatIdx) {
    if (ranges.length === 1) {
      out.push({ geometry: compactIndexedGeometry(mesh.geometry, ranges[0].start, ranges[0].count), material: mat[mi] ?? mat[0] });
    } else {
      // Combine ranges belonging to the same material index
      const parts = ranges.map((r) => compactIndexedGeometry(mesh.geometry, r.start, r.count).toNonIndexed());
      const merged = new THREE.BufferGeometry();
      const first = parts[0];
      for (const attrName of Object.keys(first.attributes)) {
        const itemSize = first.attributes[attrName].itemSize;
        const total = parts.reduce((acc, p) => acc + p.attributes[attrName].count, 0);
        const arr = new Float32Array(total * itemSize);
        let offset = 0;
        for (const p of parts) {
          const a = p.attributes[attrName];
          for (let i = 0; i < a.count; i++) {
            for (let k = 0; k < itemSize; k++) {
              arr[offset++] = k === 0 ? a.getX(i) : k === 1 ? a.getY(i) : k === 2 ? a.getZ(i) : a.getW(i);
            }
          }
        }
        merged.setAttribute(attrName, new THREE.BufferAttribute(arr, itemSize));
      }
      out.push({ geometry: merged, material: mat[mi] ?? mat[0] });
    }
  }
  return out;
}

function sliceBatchedGeometry(batched: THREE.BatchedMesh, geoId: number): THREE.BufferGeometry {
  const range = batched.getGeometryRangeAt(geoId);
  const src = batched.geometry;
  const start = range.vertexStart ?? 0;
  const count = range.vertexCount ?? 0;
  const out = new THREE.BufferGeometry();
  for (const attrName of Object.keys(src.attributes)) {
    const attr = src.getAttribute(attrName);
    const itemSize = attr.itemSize;
    const arr = new Float32Array(count * itemSize);
    for (let i = 0; i < count; i++) {
      const ov = start + i;
      for (let k = 0; k < itemSize; k++) {
        arr[i * itemSize + k] = k === 0 ? attr.getX(ov) : k === 1 ? attr.getY(ov) : k === 2 ? attr.getZ(ov) : attr.getW(ov);
      }
    }
    out.setAttribute(attrName, new THREE.BufferAttribute(arr, itemSize));
  }
  if (src.index && range.count) {
    const idxStart = range.start;
    const idxCount = range.count;
    const idxArr = new Uint32Array(idxCount);
    for (let i = 0; i < idxCount; i++) {
      idxArr[i] = src.index.getX(idxStart + i) - start;
    }
    out.setIndex(new THREE.BufferAttribute(idxArr, 1));
  }
  if (!out.getAttribute('normal')) out.computeVertexNormals();
  return out;
}

export async function runCook(): Promise<void> {
  const bridge = window.__cookBridge!;
  const log = (msg: string) => bridge.log(msg);
  await log('Initializing Three.js scene for cooking...');

  const canvas = document.getElementById('c') as HTMLCanvasElement;
  canvas.width = 256;
  canvas.height = 256;
  await initMeshopt();
  const renderer = new THREE.WebGLRenderer({ canvas, antialias: false });
  const world = new World();
  await world.build(renderer, TIERS.high, async (label) => { await log(`build: ${label}`); });

  // Build interior + prebuild all 5 room layouts
  const cam = new THREE.PerspectiveCamera(50, 16 / 9, 0.1, 1000);
  const rt = new THREE.WebGLRenderTarget(8, 8);
  await log('Building interior...');
  await world.buildInterior(renderer, cam, rt, () => true);
  for (const fn of deferredRoomMaterials()) fn();
  for (const code of ROOM_ORDER) world.room!.prebuild(code);
  world.room!.select('DLX', true);
  // Turn interior lights to full intensity so lit materials export true base colors
  world.lobby!.setLights(1);
  world.corridor!.setLights(1);
  world.room!.setLights(1);

  // Set car park and trees LOD near hero camera so baked instances carry crisp detail
  world.parking.setLodScale(1);
  world.parking.update(POINTS.hotelCentre);
  world.trees.setLodScale(1);
  world.trees.update(POINTS.hotelCentre);
  world.scene.updateMatrixWorld(true);

  // Map original PVS indices BEFORE modifying geometry
  const pvsFull = pvsMeshes(world.scene, [world.atmosphere.sky, world.atmosphere.clouds, world.room!.group]);
  const pvsIndexMap = new Map<THREE.Mesh, number>();
  pvsFull.forEach((m, i) => pvsIndexMap.set(m, i));
  await log(`PVS full mesh count: ${pvsFull.length}`);

  // Wait for any HTMLImageElement textures (e.g. reception mural)
  const pendingImgs: Promise<void>[] = [];
  world.scene.traverse((o) => {
    const m = (o as THREE.Mesh).material;
    if (!m) return;
    for (const mat of Array.isArray(m) ? m : [m]) {
      for (const prop of [
        (mat as THREE.MeshStandardMaterial).map,
        (mat as THREE.MeshStandardMaterial).normalMap,
        (mat as THREE.MeshStandardMaterial).roughnessMap,
        (mat as THREE.MeshStandardMaterial).emissiveMap,
      ]) {
        if (prop && prop.image instanceof HTMLImageElement) pendingImgs.push(waitImageLoaded(prop.image));
      }
    }
  });
  await Promise.all(pendingImgs);

  // Texture deduplication & PNG export
  const textures: CookedTextureDesc[] = [];
  const texByHash = new Map<string, number>();
  const texByObj = new Map<THREE.Texture, number>();

  const registerTexture = async (tex: THREE.Texture, hintKey: string, lossyQ = 85): Promise<number> => {
    const existing = texByObj.get(tex);
    if (existing !== undefined) return existing;
    const conv = toCanvasAndPng(tex);
    if (!conv) return -1;
    const hashKey = `${conv.hash}|${tex.colorSpace}`;
    const same = texByHash.get(hashKey);
    if (same !== undefined) {
      texByObj.set(tex, same);
      return same;
    }
    const id = textures.length;
    const safeKey = hintKey.replace(/[^a-z0-9_-]/gi, '_').toLowerCase() + `_${id}`;
    const url = `/salim-inn/cooked/textures/${safeKey}.webp`;
    textures.push({
      id,
      label: safeKey,
      url,
      srgb: tex.colorSpace === THREE.SRGBColorSpace,
      repeat: tex.wrapS === THREE.RepeatWrapping || tex.wrapT === THREE.RepeatWrapping,
      mipmaps: tex.generateMipmaps !== false,
      width: conv.w,
      height: conv.h,
    });
    texByHash.set(hashKey, id);
    texByObj.set(tex, id);
    const dataUrl = conv.canvas.toDataURL('image/png');
    const pngBase64 = dataUrl.slice(dataUrl.indexOf(',') + 1);
    await bridge.emitTexture(safeKey, pngBase64, lossyQ);
    return id;
  };

  // Identify semantic material groups
  const salimSignMats = new Set<THREE.Material>([
    world.salim.sign.material as THREE.Material,
    world.salim.signLetters.material as THREE.Material,
    world.salim.wallLetters.material as THREE.Material,
    world.salim.cafeLetters.material as THREE.Material,
  ]);
  const lobbyLitMats = new Set<THREE.Material>(
    (world.lobby as unknown as { lit?: THREE.Material[] }).lit ?? [],
  );
  const corridorLitMats = new Set<THREE.Material>(
    ((world.corridor as unknown as { lit?: Array<{ m: THREE.Material }> }).lit ?? []).map((x) => x.m),
  );
  const roomFittingMats = new Set<THREE.Material>();
  world.room!.group.traverse((o) => {
    const m = (o as THREE.Mesh).material;
    if (!m || Array.isArray(m)) return;
    if ((m as THREE.MeshBasicMaterial).isMeshBasicMaterial && (m as THREE.MeshBasicMaterial).color.r > 1.2) {
      roomFittingMats.add(m);
    }
  });

  // Collect materials across scene + prebuilt room items
  const materials: CookedMaterialDesc[] = [];
  const matIdMap = new Map<THREE.Material, number>();
  const matSignatureMap = new Map<string, number>();

  const registerMaterial = async (
    mat: THREE.Material,
    meshName: string,
    meshObj: THREE.Object3D,
  ): Promise<number> => {
    const cached = matIdMap.get(mat);
    if (cached !== undefined) return cached;

    const std = mat as THREE.MeshStandardMaterial & THREE.MeshPhysicalMaterial & THREE.MeshBasicMaterial;
    const ckey = mat.customProgramCacheKey?.() ?? '';
    let kind: CookedMaterialKind = 'standard';
    if (std.isMeshBasicMaterial) {
      kind = std.blending === THREE.AdditiveBlending ? 'additiveGlow' : 'basic';
    } else if (std.isMeshPhysicalMaterial) {
      kind = 'physical';
    } else if ((mat as THREE.ShaderMaterial).isShaderMaterial) {
      kind = 'lampPool';
    }

    let shaderTag: CookedShaderTag = 'standard';
    const shaderParams: CookedShaderParams = {};
    if (ckey.includes('car-body')) shaderTag = 'carBody';
    else if (ckey.includes('asphalt')) {
      shaderTag = 'asphalt';
      const m = ckey.match(/asphalt([0-9.]+)/);
      shaderParams.scale = m ? Number(m[1]) : 1;
    } else if (ckey.includes('plaster')) {
      shaderTag = 'plaster';
      const m = ckey.match(/plaster([0-9.]+)/);
      shaderParams.amount = m ? Number(m[1]) : 1;
    } else if (ckey.includes('grass')) {
      shaderTag = meshObj === world.ground.base ? 'groundBase' : 'grass';
    } else if (ckey.includes('wornPaint')) {
      shaderTag = 'wornPaint';
      shaderParams.baseColor = [new THREE.Color(0x4f5254).r, new THREE.Color(0x4f5254).g, new THREE.Color(0x4f5254).b];
    } else if (ckey.includes('foliage')) {
      shaderTag = 'foliage';
    } else if (ckey.includes('corr')) {
      shaderTag = 'corrugated';
      const m = ckey.match(/corr([0-9.]+)/);
      shaderParams.pitch = m ? Number(m[1]) : 0.076;
    } else if (ckey.includes('interior')) {
      shaderTag = 'interiorWindows';
      const m = ckey.match(/interior([0-9.]+)/);
      shaderParams.depth = m ? Number(m[1]) : 3.2;
      if (meshName === 'rows-windows') {
        shaderParams.litShare = 0.5;
        shaderParams.warm = [new THREE.Color(0xffc98e).r, new THREE.Color(0xffc98e).g, new THREE.Color(0xffc98e).b];
        shaderParams.size = [2.4, 1.35];
      } else if (meshName === 'rows-shopfronts') {
        shaderParams.litShare = 0.9;
        shaderParams.warm = [new THREE.Color(0xfff0d8).r, new THREE.Color(0xfff0d8).g, new THREE.Color(0xfff0d8).b];
        shaderParams.size = [5.6, 3.0];
      } else if (meshName === 'mart-entrances') {
        shaderParams.litShare = 1;
        shaderParams.warm = [new THREE.Color(0xf4fff0).r, new THREE.Color(0xf4fff0).g, new THREE.Color(0xf4fff0).b];
        shaderParams.size = [4.2, 3.6];
      } else if (meshObj === world.salim.cafeLetters || meshName.includes('cafe')) {
        shaderParams.litShare = 0.92;
        shaderParams.warm = [new THREE.Color(0xffeed4).r, new THREE.Color(0xffeed4).g, new THREE.Color(0xffeed4).b];
        shaderParams.size = [2.2, 2.4];
      } else if (meshName.includes('lobby')) {
        shaderParams.litShare = 1;
        shaderParams.warm = [new THREE.Color(0xffdfb8).r, new THREE.Color(0xffdfb8).g, new THREE.Color(0xffdfb8).b];
        shaderParams.size = [3.0, 2.6];
      } else {
        shaderParams.litShare = 0.62;
        shaderParams.warm = [new THREE.Color(0xffc98e).r, new THREE.Color(0xffc98e).g, new THREE.Color(0xffc98e).b];
        shaderParams.size = [2.8, 1.5];
        shaderParams.usesLevels = true;
      }
    } else if (ckey.includes('cityWin')) {
      shaderTag = 'cityWindows';
      shaderParams.floor = 3.2;
      shaderParams.bay = 3.0;
      shaderParams.share = meshName.startsWith('osm-buildings') ? 0.36 : 0.42;
    } else if (ckey.includes('signboards')) {
      shaderTag = 'signBoards';
    } else if (kind === 'lampPool') {
      shaderTag = 'lampPool';
    }

    const downlightWash = ckey.includes('wash');

    let windowGroup: CookedWindowGroup = 'none';
    if (shaderTag === 'interiorWindows') {
      if (meshName === 'rows-shopfronts') windowGroup = 'blocksShop';
      else if (meshName === 'rows-windows') windowGroup = 'blocksUpper';
      else if (meshName === 'mart-entrances') windowGroup = 'mart';
      else if (meshName.includes('cafe')) windowGroup = 'salimCafe';
      else if (meshName.includes('lobby')) windowGroup = 'salimLobby';
      else windowGroup = 'salimRoom';
    }

    let emissiveGroup: CookedEmissiveGroup = 'none';
    if (salimSignMats.has(mat)) emissiveGroup = 'salimSign';
    else if (ckey.includes('downlights')) emissiveGroup = 'downlight';
    else if (mat === world.lamps.heads.material) emissiveGroup = 'lampHead';
    else if (lobbyLitMats.has(mat)) emissiveGroup = 'lobby';
    else if (corridorLitMats.has(mat)) emissiveGroup = 'corridor';
    else if (roomFittingMats.has(mat)) emissiveGroup = 'room';

    const mapTex = std.map ?? null;
    const normTex = std.normalMap ?? null;
    const roughTex = std.roughnessMap ?? null;

    const isHeroTex = meshObj === world.ground.base || meshName.includes('mural') || meshName.includes('card') || meshName.includes('notice') || meshName.includes('sign');
    const mapId = mapTex ? await registerTexture(mapTex, meshName || 'map', isHeroTex ? 92 : 85) : -1;
    const normalMapId = normTex ? await registerTexture(normTex, (meshName || 'norm') + '_n', 92) : -1;
    const roughnessMapId = roughTex ? await registerTexture(roughTex, (meshName || 'rough') + '_r', 90) : -1;

    const color = std.color ? ([std.color.r, std.color.g, std.color.b] as [number, number, number]) : ([1, 1, 1] as [number, number, number]);
    const emissive = std.emissive ? ([std.emissive.r, std.emissive.g, std.emissive.b] as [number, number, number]) : ([0, 0, 0] as [number, number, number]);
    let emissiveIntensity = std.emissiveIntensity ?? 0;
    if (emissiveGroup === 'salimSign') {
      if (meshName === 'salim-sign') emissiveIntensity = 0.55;
      else if (meshName === 'salim-sign-letters') emissiveIntensity = 5.5;
      else if (meshName === 'salim-wall-letters') emissiveIntensity = 3.2;
      else if (meshName === 'cafe-letters') emissiveIntensity = 0.9;
    } else if (emissiveGroup === 'lampHead') {
      emissiveIntensity = 6.0;
    }

    const desc: CookedMaterialDesc = {
      id: -1,
      name: mat.name || meshName || 'mat',
      kind,
      color,
      emissive,
      emissiveIntensity,
      roughness: std.roughness ?? 0.8,
      metalness: std.metalness ?? 0,
      clearcoat: std.clearcoat ?? 0,
      clearcoatRoughness: std.clearcoatRoughness ?? 0.1,
      sheen: std.sheen ?? 0,
      sheenRoughness: std.sheenRoughness ?? 0.5,
      sheenColor: std.sheenColor ? [std.sheenColor.r, std.sheenColor.g, std.sheenColor.b] : [0, 0, 0],
      opacity: std.opacity ?? 1,
      transparent: std.transparent ?? false,
      alphaTest: std.alphaTest ?? 0,
      side: (std.side === THREE.BackSide ? 1 : std.side === THREE.DoubleSide ? 2 : 0),
      depthWrite: std.depthWrite !== false,
      blending: std.blending === THREE.AdditiveBlending ? 'additive' : 'normal',
      envMapIntensity: std.envMapIntensity ?? 1,
      vertexColors: Boolean(std.vertexColors),
      toneMapped: std.toneMapped !== false,
      renderOrder: meshObj.renderOrder || 0,
      mapId,
      normalMapId,
      normalScale: std.normalScale ? [std.normalScale.x, std.normalScale.y] : [1, 1],
      roughnessMapId,
      mapRepeat: mapTex ? [mapTex.repeat.x, mapTex.repeat.y] : [1, 1],
      mapRotation: mapTex?.rotation ? mapTex.rotation : 0,
      shaderTag,
      downlightWash,
      emissiveGroup,
      windowGroup,
      shaderParams,
    };

    const sig = JSON.stringify({ ...desc, id: 0 });
    const dupId = matSignatureMap.get(sig);
    if (dupId !== undefined) {
      matIdMap.set(mat, dupId);
      return dupId;
    }

    const newId = materials.length;
    desc.id = newId;
    materials.push(desc);
    matSignatureMap.set(sig, newId);
    matIdMap.set(mat, newId);
    return newId;
  };

  // Helper to convert geometry + BVH bake into CookedMeshData
  const packMesh = async (
    id: number,
    name: string,
    geoSrc: THREE.BufferGeometry,
    mat: THREE.Material,
    matOwner: THREE.Object3D,
    zone: string,
    nodeTag: string,
    worldMatrix: THREE.Matrix4,
    pvsIndex: number,
    castShadow: boolean,
    bakeOpts: Parameters<typeof bakeVertexAoAndSun>[1] | null,
    analyticalSunAo: boolean,
    subdivideEdge = 0,
  ): Promise<CookedMeshData> => {
    const materialId = await registerMaterial(mat, name, matOwner);
    const geo = subdivideEdge > 0 ? subdivideLargeTriangles(geoSrc, subdivideEdge, 1, 24000) : geoSrc;
    if (!geo.getAttribute('normal')) geo.computeVertexNormals();
    const posAttr = geo.getAttribute('position');
    const normAttr = geo.getAttribute('normal');
    const vCount = posAttr.count;

    // Keep index buffer only when actually indexed; non-indexed meshes use indexCount=0
    const indices: Uint16Array | Uint32Array = geo.index
      ? (vCount > 65535 ? new Uint32Array(geo.index.array) : new Uint16Array(geo.index.array))
      : new Uint16Array(0);

    const posFloat = new Float32Array(vCount * 3);
    const normFloat = new Float32Array(vCount * 3);
    for (let i = 0; i < vCount; i++) {
      posFloat[i * 3] = posAttr.getX(i);
      posFloat[i * 3 + 1] = posAttr.getY(i);
      posFloat[i * 3 + 2] = posAttr.getZ(i);
      normFloat[i * 3] = normAttr.getX(i);
      normFloat[i * 3 + 1] = normAttr.getY(i);
      normFloat[i * 3 + 2] = normAttr.getZ(i);
    }

    const pq = quantizePositions(posFloat, vCount);
    const nq = quantizeNormals(normFloat, vCount);

    let flags = FLAG_COLOR_AO;
    if (indices instanceof Uint32Array) flags |= FLAG_INDEX_U32;
    if (castShadow) flags |= FLAG_CAST_SHADOW;

    let uvs: Uint16Array | null = null;
    let uvMin: [number, number] = [0, 0];
    let uvMax: [number, number] = [0, 0];
    const uvAttr = geo.getAttribute('uv');
    if (uvAttr) {
      const uvF = new Float32Array(vCount * 2);
      for (let i = 0; i < vCount; i++) {
        uvF[i * 2] = uvAttr.getX(i);
        uvF[i * 2 + 1] = uvAttr.getY(i);
      }
      const uvq = quantizeUvs(uvF, vCount);
      uvs = uvq.q;
      uvMin = uvq.min;
      uvMax = uvq.max;
      flags |= FLAG_UV;
    }

    const colAttr = geo.getAttribute('color');
    const colorAo = new Uint8Array(vCount * 4);
    let sunVis: Uint8Array | null = null;

    let aoBytes: Uint8Array | null = null;
    if (bakeOpts) {
      const baked = bakeVertexAoAndSun(geo, { ...bakeOpts, worldMatrix });
      aoBytes = baked.ao;
      sunVis = baked.sunVis;
    } else if (analyticalSunAo) {
      aoBytes = new Uint8Array(vCount);
      sunVis = new Uint8Array(vCount);
      const nm = new THREE.Matrix3().getNormalMatrix(worldMatrix);
      const wp = new THREE.Vector3();
      const wn = new THREE.Vector3();
      const sdir = world.atmosphere.sunDir;
      for (let i = 0; i < vCount; i++) {
        wp.fromBufferAttribute(posAttr, i).applyMatrix4(worldMatrix);
        wn.fromBufferAttribute(normAttr, i).applyMatrix3(nm).normalize();
        const a = Math.max(0.45, Math.min(1, 0.45 + wp.y * 0.08));
        const sv = Math.max(0.25, Math.min(1, wn.dot(sdir) * 1.4 + 0.55));
        aoBytes[i] = Math.round(a * 255);
        sunVis[i] = Math.round(sv * 255);
      }
    }

    for (let i = 0; i < vCount; i++) {
      colorAo[i * 4] = colAttr ? Math.round(Math.max(0, Math.min(1, colAttr.getX(i))) * 255) : 255;
      colorAo[i * 4 + 1] = colAttr ? Math.round(Math.max(0, Math.min(1, colAttr.getY(i))) * 255) : 255;
      colorAo[i * 4 + 2] = colAttr ? Math.round(Math.max(0, Math.min(1, colAttr.getZ(i))) * 255) : 255;
      colorAo[i * 4 + 3] = aoBytes ? aoBytes[i] : 255;
    }
    if (sunVis) flags |= FLAG_SUN_VIS;

    let winAttrs: Float32Array | null = null;
    const aWin = geo.getAttribute('aWin');
    const aSeed = geo.getAttribute('aSeed');
    const aTan = geo.getAttribute('aTan');
    if (aWin && aSeed && aTan) {
      winAttrs = new Float32Array(vCount * 6);
      for (let i = 0; i < vCount; i++) {
        winAttrs[i * 6] = aWin.getX(i);
        winAttrs[i * 6 + 1] = aWin.getY(i);
        winAttrs[i * 6 + 2] = aSeed.getX(i);
        winAttrs[i * 6 + 3] = aTan.getX(i);
        winAttrs[i * 6 + 4] = aTan.getY(i);
        winAttrs[i * 6 + 5] = aTan.getZ(i);
      }
      flags |= FLAG_WIN_ATTRS;
    }

    let carKind: Uint8Array | null = null;
    const aKind = geo.getAttribute('aKind');
    if (aKind) {
      carKind = new Uint8Array(vCount);
      for (let i = 0; i < vCount; i++) carKind[i] = Math.round(aKind.getX(i));
      flags |= FLAG_CAR_KIND;
    }

    return weldCookedMesh({
      id,
      name,
      materialId,
      zone,
      nodeTag,
      flags,
      aabbMin: pq.min,
      aabbMax: pq.max,
      uvMin,
      uvMax,
      worldMatrix: Array.from(worldMatrix.elements),
      pvsIndex,
      vertexCount: vCount,
      indexCount: indices.length,
      positions: pq.q,
      normals: nq,
      uvs,
      colorAo,
      sunVis,
      winAttrs,
      carKind,
      indices,
    });
  };

  // Step 1: Build Exterior Occluder BVH (excluding ground, roads, shadow-casters, transparent panes, sky)
  await log('Building exterior BVH occluder...');
  const extBvhSources: Array<{ geometry: THREE.BufferGeometry; matrix: THREE.Matrix4 }> = [];
  const collectOccluder = (root: THREE.Object3D) => {
    root.traverse((o) => {
      if ((o as THREE.BatchedMesh).isBatchedMesh) {
        const bm = o as THREE.BatchedMesh;
        const m4 = new THREE.Matrix4();
        const wm = new THREE.Matrix4();
        for (let i = 0; i < bm.instanceCount; i++) {
          const gid = bm.getGeometryIdAt(i);
          bm.getMatrixAt(i, m4);
          wm.multiplyMatrices(bm.matrixWorld, m4);
          // Skip full far trees from heavy ray soup; keep near cars + trees + buildings
          if (bm === world.trees.near) {
            extBvhSources.push({ geometry: sliceBatchedGeometry(bm, gid), matrix: wm.clone() });
          } else {
            extBvhSources.push({ geometry: sliceBatchedGeometry(bm, gid), matrix: wm.clone() });
          }
        }
        return;
      }
      const mesh = o as THREE.Mesh;
      if (!mesh.isMesh) return;
      const mat = Array.isArray(mesh.material) ? mesh.material[0] : mesh.material;
      if ((mat as THREE.Material)?.transparent) return;
      if ((mesh as THREE.InstancedMesh).isInstancedMesh) {
        const im = mesh as THREE.InstancedMesh;
        const m4 = new THREE.Matrix4();
        const wm = new THREE.Matrix4();
        for (let i = 0; i < im.count; i++) {
          im.getMatrixAt(i, m4);
          wm.multiplyMatrices(im.matrixWorld, m4);
          extBvhSources.push({ geometry: im.geometry, matrix: wm.clone() });
        }
        return;
      }
      extBvhSources.push({ geometry: mesh.geometry, matrix: mesh.matrixWorld.clone() });
    });
  };
  collectOccluder(world.blocks.group);
  collectOccluder(world.salim.group);
  collectOccluder(world.mart.group);
  collectOccluder(world.parking.group);
  collectOccluder(world.trees.near);
  collectOccluder(world.lamps.poles);
  const extBvh = buildCombinedBvh(extBvhSources);

  // Bake 1024x1024 ground shadow & AO map over Farley + Salim Inn ring
  await log('Baking 1024x1024 BVH ground shadow + AO texture...');
  const groundBounds = { minX: -95, maxX: 195, minZ: -195, maxZ: 95 };
  const gsCanvas = bakeGroundShadowCanvas(extBvh, world.atmosphere.sunDir, groundBounds, 1024);
  const gsTex = new THREE.CanvasTexture(gsCanvas);
  gsTex.colorSpace = THREE.NoColorSpace;
  gsTex.wrapS = gsTex.wrapT = THREE.ClampToEdgeWrapping;
  gsTex.generateMipmaps = false;
  const groundShadowTexId = await registerTexture(gsTex, 'ground-shadow-ao', 92);

  // Sample ground shadow/AO texel helper for instanced cars & trees
  const gsCtx = gsCanvas.getContext('2d', { willReadFrequently: true })!;
  const gsPixels = gsCtx.getImageData(0, 0, gsCanvas.width, gsCanvas.height).data;
  const sampleGs = (wx: number, wz: number): [number, number] => {
    const u = (wx - groundBounds.minX) / (groundBounds.maxX - groundBounds.minX);
    const v = (wz - groundBounds.minZ) / (groundBounds.maxZ - groundBounds.minZ);
    if (u < 0 || u > 1 || v < 0 || v > 1) return [255, 255];
    const px = Math.min(gsCanvas.width - 1, Math.max(0, Math.floor(u * gsCanvas.width)));
    const py = Math.min(gsCanvas.height - 1, Math.max(0, Math.floor(v * gsCanvas.height)));
    const idx = (py * gsCanvas.width + px) * 4;
    return [gsPixels[idx + 1], gsPixels[idx]]; // [ao, sunVis]
  };

  // Step 2: Export Exterior Chunk
  await log('Cooking exterior chunk...');
  const extMeshes: CookedMeshData[] = [];
  const extInstanced: CookedInstancedData[] = [];
  const skipExt = new Set<THREE.Object3D>([
    world.atmosphere.sky,
    world.atmosphere.clouds,
    world.rain.lines,
    world.seasonalParticles.points,
    world.seasonalDecor.group,
    world.hotspots.group,
    world.walkRings.group,
    world.interior,
  ]);
  for (const ch of world.scene.children) {
    if (ch.name === 'shadow-casters') skipExt.add(ch);
  }

  const doorLSet = new Set<THREE.Object3D>();
  world.salim.doorLeaves[0].traverse((o) => doorLSet.add(o));
  const doorRSet = new Set<THREE.Object3D>();
  world.salim.doorLeaves[1].traverse((o) => doorRSet.add(o));

  const zoneForRoot = (root: THREE.Object3D): string => {
    if (root === world.ground.group) return 'ground';
    if (root === world.roads.group) return 'roads';
    if (root === world.blocks.group) return 'farley-blocks';
    if (root === world.salim.group) return 'salim-inn';
    if (root === world.mart.group) return 'mart';
    if (root === world.parking.group) return 'parking';
    if (root === world.far.group) return 'far-field';
    if (root === world.lamps.group) return 'street-lights';
    if (root === world.trees.group) return 'trees';
    return root.name || 'exterior';
  };

  for (const root of world.scene.children) {
    if (skipExt.has(root) || (root as THREE.Light).isLight) continue;
    const zone = zoneForRoot(root);
    const meshesInRoot: THREE.Object3D[] = [];
    root.traverse((o) => {
      if ((o as THREE.BatchedMesh).isBatchedMesh || (o as THREE.InstancedMesh).isInstancedMesh || (o as THREE.Mesh).isMesh) {
        meshesInRoot.push(o);
      }
    });

    for (const o of meshesInRoot) {
      if ((o as THREE.BatchedMesh).isBatchedMesh) {
        const bm = o as THREE.BatchedMesh;
        const mat = Array.isArray(bm.material) ? bm.material[0] : bm.material;
        const byGeo = new Map<number, { matrices: number[]; colors: number[]; aoSun: number[] }>();
        const m4 = new THREE.Matrix4();
        const wm = new THREE.Matrix4();
        const col = new THREE.Color();
        const pos = new THREE.Vector3();
        for (let i = 0; i < bm.instanceCount; i++) {
          if (!bm.getVisibleAt(i)) continue;
          const gid = bm.getGeometryIdAt(i);
          bm.getMatrixAt(i, m4);
          wm.multiplyMatrices(bm.matrixWorld, m4);
          bm.getColorAt(i, col);
          pos.setFromMatrixPosition(wm);
          const [aoByte, sunByte] = sampleGs(pos.x, pos.z);
          const bucket = byGeo.get(gid) ?? { matrices: [], colors: [], aoSun: [] };
          bucket.matrices.push(...wm.elements);
          bucket.colors.push(
            Math.round(Math.max(0, Math.min(1, col.r)) * 255),
            Math.round(Math.max(0, Math.min(1, col.g)) * 255),
            Math.round(Math.max(0, Math.min(1, col.b)) * 255),
            255,
          );
          bucket.aoSun.push(aoByte, sunByte);
          byGeo.set(gid, bucket);
        }
        for (const [gid, bucket] of byGeo) {
          const geo = sliceBatchedGeometry(bm, gid);
          const packed = await packMesh(
            extInstanced.length,
            `${bm.name}-g${gid}`,
            geo,
            mat,
            bm,
            zone,
            bm.name,
            new THREE.Matrix4(),
            -1,
            bm.castShadow,
            null,
            false,
          );
          extInstanced.push({
            ...packed,
            instanceCount: bucket.matrices.length / 16,
            hasInstanceColors: true,
            hasInstanceAoSun: true,
            instanceMatrices: new Float32Array(bucket.matrices),
            instanceColors: new Uint8Array(bucket.colors),
            instanceAoSun: new Uint8Array(bucket.aoSun),
          });
        }
        continue;
      }

      if ((o as THREE.InstancedMesh).isInstancedMesh) {
        const im = o as THREE.InstancedMesh;
        const mat = Array.isArray(im.material) ? im.material[0] : im.material;
        let nodeTag = '';
        if (im === world.lamps.poles) nodeTag = 'aloftHidden';
        else if (im === world.salim.downlights) nodeTag = 'salim-downlights';
        else if (im.name.startsWith('trees-far') || zone === 'trees') nodeTag = 'trees-far';

        const n = im.count;
        const matrices = new Float32Array(n * 16);
        const hasColors = Boolean(im.instanceColor);
        const colors = hasColors ? new Uint8Array(n * 4) : null;
        const aoSun = new Uint8Array(n * 2);
        const m4 = new THREE.Matrix4();
        const wm = new THREE.Matrix4();
        const col = new THREE.Color();
        const pos = new THREE.Vector3();
        for (let i = 0; i < n; i++) {
          im.getMatrixAt(i, m4);
          wm.multiplyMatrices(im.matrixWorld, m4);
          matrices.set(wm.elements, i * 16);
          if (hasColors && colors) {
            im.getColorAt(i, col);
            colors[i * 4] = Math.round(Math.max(0, Math.min(1, col.r)) * 255);
            colors[i * 4 + 1] = Math.round(Math.max(0, Math.min(1, col.g)) * 255);
            colors[i * 4 + 2] = Math.round(Math.max(0, Math.min(1, col.b)) * 255);
            colors[i * 4 + 3] = 255;
          }
          pos.setFromMatrixPosition(wm);
          const [aoByte, sunByte] = sampleGs(pos.x, pos.z);
          aoSun[i * 2] = aoByte;
          aoSun[i * 2 + 1] = sunByte;
        }
        const packed = await packMesh(
          extInstanced.length,
          im.name || 'instanced',
          im.geometry,
          mat,
          im,
          zone,
          nodeTag,
          new THREE.Matrix4(),
          pvsIndexMap.get(im) ?? -1,
          im.castShadow,
          null,
          false,
        );
        extInstanced.push({
          ...packed,
          instanceCount: n,
          hasInstanceColors: hasColors,
          hasInstanceAoSun: true,
          instanceMatrices: matrices,
          instanceColors: colors,
          instanceAoSun: aoSun,
        });
        continue;
      }

      const mesh = o as THREE.Mesh;
      if (!mesh.isMesh) continue;
      let nodeTag = '';
      let meshMatrix = mesh.matrixWorld.clone();
      if (doorLSet.has(mesh)) {
        nodeTag = 'entranceDoorL';
        meshMatrix = mesh.matrix.clone();
      } else if (doorRSet.has(mesh)) {
        nodeTag = 'entranceDoorR';
        meshMatrix = mesh.matrix.clone();
      } else if (mesh === world.salim.lobbyVeil) {
        nodeTag = 'entranceVeil';
      } else if (mesh.name === 'rows-trim') {
        nodeTag = 'aloftHidden';
      }

      const splits = splitMultiMaterialMesh(mesh);
      const isFarField = zone === 'far-field';
      const isSkipBake = isFarField || zone === 'ground' || zone === 'roads' || nodeTag === 'entranceDoorL' || nodeTag === 'entranceDoorR' || nodeTag === 'entranceVeil';
      const isSalimHero = zone === 'salim-inn';
      const subEdge = isSalimHero ? 4.5 : 0;

      for (const sp of splits) {
        const transparent = sp.material.transparent;
        const bakeOpts = !isSkipBake && !transparent
          ? {
              bvh: extBvh,
              worldMatrix: mesh.matrixWorld,
              sunDir: world.atmosphere.sunDir,
              aoRays: isSalimHero ? 12 : 8,
              aoRadius: 4.5,
              aoStrength: 0.72,
              aoFloor: 0.34,
              sunRays: isSalimHero ? 4 : 2,
            }
          : null;
        const packed = await packMesh(
          extMeshes.length,
          mesh.name || 'mesh',
          sp.geometry,
          sp.material,
          mesh,
          zone,
          nodeTag,
          meshMatrix,
          pvsIndexMap.get(mesh) ?? -1,
          mesh.castShadow,
          bakeOpts,
          isFarField && !transparent,
          subEdge,
        );
        extMeshes.push(packed);
      }
    }
  }

  // Step 3: Build Interior Occluder BVH and Export Interior Chunk (Lobby + Corridor)
  await log('Building interior BVH & cooking interior chunk...');
  const intBvhSources: Array<{ geometry: THREE.BufferGeometry; matrix: THREE.Matrix4 }> = [];
  const keyCardMeshes = new Map<THREE.Object3D, number>();
  world.lobby!.counter.dynamic.forEach((pivot, cardIdx) => {
    pivot.traverse((c) => keyCardMeshes.set(c, cardIdx));
  });
  const corridorFrontSet = new Set<THREE.Object3D>();
  world.corridor!.frontWall.traverse((c) => corridorFrontSet.add(c));

  for (const root of [world.salim.group, world.lobby!.group, world.corridor!.group]) {
    root.traverse((o) => {
      const mesh = o as THREE.Mesh;
      if (!mesh.isMesh || (o as THREE.InstancedMesh).isInstancedMesh || (o as THREE.BatchedMesh).isBatchedMesh) return;
      if (doorLSet.has(mesh) || doorRSet.has(mesh) || mesh === world.salim.lobbyVeil) return;
      const mat = Array.isArray(mesh.material) ? mesh.material[0] : mesh.material;
      if ((mat as THREE.Material)?.transparent) return;
      intBvhSources.push({ geometry: mesh.geometry, matrix: mesh.matrixWorld.clone() });
    });
  }
  const intBvh = buildCombinedBvh(intBvhSources);

  const intMeshes: CookedMeshData[] = [];
  const keysRestMat = Array.from(world.lobby!.counter.dynamic[0]?.parent?.matrixWorld.elements ?? new THREE.Matrix4().elements);

  for (const [zone, root] of [['lobby', world.lobby!.group], ['corridor', world.corridor!.group]] as const) {
    root.traverse((o) => { /* ensure deterministic order below via recursive walk */ void o; });
    const list: THREE.Mesh[] = [];
    root.traverse((o) => {
      const m = o as THREE.Mesh;
      if (m.isMesh && !(o as THREE.InstancedMesh).isInstancedMesh) list.push(m);
    });
    for (const mesh of list) {
      const kcIdx = keyCardMeshes.get(mesh);
      const isKeyCard = kcIdx !== undefined;
      const isFrontWall = corridorFrontSet.has(mesh);
      const nodeTag = isKeyCard ? `keyCard:${kcIdx}` : isFrontWall ? 'corridorFrontWall' : '';
      const meshMatrix = isKeyCard ? new THREE.Matrix4() : mesh.matrixWorld.clone();

      const splits = splitMultiMaterialMesh(mesh);
      for (const sp of splits) {
        const mat = sp.material;
        const skipBake = mat.transparent || mat.blending === THREE.AdditiveBlending || (mat as THREE.MeshBasicMaterial).isMeshBasicMaterial || isKeyCard;
        const bakeOpts = !skipBake
          ? {
              bvh: intBvh,
              worldMatrix: mesh.matrixWorld,
              sunDir: null,
              aoRays: 12,
              aoRadius: 1.5,
              aoStrength: 0.72,
              aoFloor: 0.28,
              sunRays: 0,
            }
          : null;
        const subEdge = !skipBake && (mesh.name.includes('floor') || mesh.name.includes('wall') || mesh.name.includes('ceiling') || mesh.name.includes('stair')) ? 2.2 : 0;
        const packed = await packMesh(
          intMeshes.length,
          mesh.name || zone,
          sp.geometry,
          mat,
          mesh,
          zone,
          nodeTag,
          meshMatrix,
          pvsIndexMap.get(mesh) ?? -1,
          mesh.castShadow,
          bakeOpts,
          false,
          subEdge,
        );
        intMeshes.push(packed);
      }
    }
  }

  // Step 4: Cook RoomBuilder (`rooms.bin`) in room-local space!
  await log('Cooking 5-room configurator assets (`rooms.bin`)...');
  const rb = world.room!;
  rb.select('DLX', true);
  rb.setDoor(0);
  rb.group.updateMatrixWorld(true);

  const roomGroupInv = rb.group.matrixWorld.clone().invert();
  const roomBvhSources: Array<{ geometry: THREE.BufferGeometry; matrix: THREE.Matrix4 }> = [];
  rb.group.traverse((o) => {
    const m = o as THREE.Mesh;
    if (!m.isMesh || o.parent === rb.furniture || o.name.includes('shower')) return;
    const mat = Array.isArray(m.material) ? m.material[0] : m.material;
    if ((mat as THREE.Material)?.transparent) return;
    const rel = new THREE.Matrix4().multiplyMatrices(roomGroupInv, m.matrixWorld);
    roomBvhSources.push({ geometry: m.geometry, matrix: rel });
  });
  const roomBvh = buildCombinedBvh(roomBvhSources);

  const roomMeshes: CookedMeshData[] = [];
  const leftWallGroup = rb.group.getObjectByName('room-wall-left')!.parent!;
  const bathGroup = leftWallGroup.getObjectByName('ensuite')!;
  const shutterMesh = rb.group.getObjectByName('window-panel')!;
  const doorGroup = rb.group.getObjectByName('room-door')!;
  const curtainNavyGroup = rb.group.getObjectByName('curtains-navy')!;
  const curtainSageGroup = rb.group.getObjectByName('curtains-sage')!;
  const scaledNames = new Set(['bulk-facade', 'bulk-corridor', 'skirt-facade', 'skirt-corridor']);
  const streetKeepNames = new Set(['window-panel', 'room-floor', 'room-ceiling', 'room-wall-right', 'room-wall-left', 'room-wall-corridor', 'room-lining', 'bulk-corridor', '', '?', 'merged']);

  let fittingCounter = 0;
  const collectRoomShell = async (obj: THREE.Object3D, tagResolver: (m: THREE.Mesh) => string, skipObj?: Set<THREE.Object3D>) => {
    const list: THREE.Mesh[] = [];
    const visit = (o: THREE.Object3D) => {
      if (skipObj?.has(o)) return;
      if ((o as THREE.Mesh).isMesh) list.push(o as THREE.Mesh);
      for (const ch of o.children) visit(ch);
    };
    visit(obj);
    for (const m of list) {
      const nodeTag = tagResolver(m);
      const isLeft = nodeTag.startsWith('roomLeftWall') || nodeTag.startsWith('roomBath') || nodeTag.startsWith('roomShower');
      const isShutter = nodeTag === 'roomShutter';
      const isDoor = nodeTag === 'roomDoor';
      const isCurtain = nodeTag.startsWith('roomCurtain');
      const isFitting = nodeTag.startsWith('roomFitting:');
      const isScaled = nodeTag.startsWith('roomScaled:');
      let relMatrix = new THREE.Matrix4().multiplyMatrices(roomGroupInv, m.matrixWorld);
      if (isLeft) relMatrix = new THREE.Matrix4().multiplyMatrices(leftWallGroup.matrixWorld.clone().invert(), m.matrixWorld);
      else if (isShutter || isCurtain || isFitting || isScaled) relMatrix = new THREE.Matrix4();
      else if (isDoor) relMatrix = new THREE.Matrix4().multiplyMatrices(doorGroup.matrixWorld.clone().invert(), m.matrixWorld);

      const splits = splitMultiMaterialMesh(m);
      for (const sp of splits) {
        const skipBake = sp.material.transparent || (sp.material as THREE.MeshBasicMaterial).isMeshBasicMaterial || isShutter || isCurtain || isScaled;
        const bakeRel = new THREE.Matrix4().multiplyMatrices(roomGroupInv, m.matrixWorld);
        const bakeOpts = !skipBake
          ? {
              bvh: roomBvh,
              worldMatrix: bakeRel,
              sunDir: null,
              aoRays: 12,
              aoRadius: 1.4,
              aoStrength: 0.72,
              aoFloor: 0.3,
              sunRays: 0,
            }
          : null;
        const subEdge = !skipBake && (m.name.includes('floor') || m.name.includes('wall') || m.name.includes('ceiling') || m.name.includes('lining')) ? 2.2 : 0;
        const packed = await packMesh(
          roomMeshes.length,
          m.name || nodeTag,
          sp.geometry,
          sp.material,
          m,
          'room',
          nodeTag,
          relMatrix,
          -1,
          m.castShadow,
          bakeOpts,
          false,
          subEdge,
        );
        roomMeshes.push(packed);
      }
    }
  };

  await collectRoomShell(
    rb.group,
    (m) => {
      if (m === shutterMesh) return 'roomShutter';
      if (m.parent === doorGroup || doorGroup.children.includes(m)) return 'roomDoor';
      if (m.parent === curtainNavyGroup) {
        if (m.name === 'curtain-rail') return 'roomCurtainRail:navy';
        const idx = curtainNavyGroup.children.filter((x) => x.name === 'curtain-panel').indexOf(m);
        return `roomCurtainPanel:navy:${idx}`;
      }
      if (m.parent === curtainSageGroup) {
        if (m.name === 'curtain-rail') return 'roomCurtainRail:sage';
        const idx = curtainSageGroup.children.filter((x) => x.name === 'curtain-panel').indexOf(m);
        return `roomCurtainPanel:sage:${idx}`;
      }
      if (scaledNames.has(m.name)) return `roomScaled:${m.name}`;
      if (m.name === 'room-wall-corridor') return 'roomCorridorWall';
      if ((m.material as THREE.MeshBasicMaterial)?.isMeshBasicMaterial && !m.name) return `roomFitting:${fittingCounter++}`;
      return streetKeepNames.has(m.name) ? 'roomShell' : 'roomStreetHidden';
    },
    new Set([rb.furniture, leftWallGroup]),
  );

  await collectRoomShell(leftWallGroup, (m) => {
    if (m.name === 'shower-blue') return 'roomShowerBlue';
    if (m.name === 'shower-white') return 'roomShowerWhite';
    if (m.name === 'room-wall-left') return 'roomLeftWallMesh';
    let cur: THREE.Object3D | null = m;
    while (cur && cur !== leftWallGroup) {
      if (cur === bathGroup) return 'roomBath';
      cur = cur.parent;
    }
    return 'roomLeftWall';
  });

  // Collect all pooled room props cleanly (skip `#in` duplicates; runtime shares buffers)
  const allPool = (rb as unknown as { pool: Map<string, THREE.Object3D> }).pool;
  for (const [poolKey, obj] of allPool) {
    if (poolKey.endsWith('#in')) continue;
    obj.position.set(0, 0, 0);
    obj.rotation.set(0, 0, 0);
    obj.scale.set(1, 1, 1);
    obj.updateMatrixWorld(true);
    const objInv = obj.matrixWorld.clone().invert();
    const propBvh = buildCombinedBvh(
      (() => {
        const src: Array<{ geometry: THREE.BufferGeometry; matrix: THREE.Matrix4 }> = [];
        obj.traverse((c) => {
          const cm = c as THREE.Mesh;
          if (cm.isMesh && !(cm.material as THREE.Material).transparent) {
            src.push({ geometry: cm.geometry, matrix: new THREE.Matrix4().multiplyMatrices(objInv, cm.matrixWorld) });
          }
        });
        return src;
      })(),
    );
    const list: THREE.Mesh[] = [];
    obj.traverse((c) => { if ((c as THREE.Mesh).isMesh) list.push(c as THREE.Mesh); });
    for (const m of list) {
      const mRel = new THREE.Matrix4().multiplyMatrices(objInv, m.matrixWorld);
      const splits = splitMultiMaterialMesh(m);
      for (const sp of splits) {
        const skipBake = sp.material.transparent;
        const bakeOpts = !skipBake
          ? { bvh: propBvh, worldMatrix: mRel, sunDir: null, aoRays: 16, aoRadius: 0.85, aoStrength: 0.65, aoFloor: 0.35, sunRays: 0 }
          : null;
        const packed = await packMesh(
          roomMeshes.length,
          m.name || poolKey,
          sp.geometry,
          sp.material,
          m,
          'room',
          `roomProp:${poolKey}`,
          mRel,
          -1,
          false,
          bakeOpts,
          false,
        );
        roomMeshes.push(packed);
      }
    }
  }

  // Optimize geometry: Meshopt LOD1 on heavy exterior batches + chunk-wide deduplication
  await log('Generating Meshopt LOD1 & deduplicating shared geometries...');
  for (const m of extMeshes) attachMeshoptLod1(m, { minTris: 1500, ratio: 0.32, maxError: 0.015 });
  for (const im of extInstanced) attachMeshoptLod1(im, { minTris: 600, ratio: 0.35, maxError: 0.018 });
  const savedExt = deduplicateChunkMeshes(extMeshes);
  const savedInt = deduplicateChunkMeshes(intMeshes);
  const savedRooms = deduplicateChunkMeshes(roomMeshes);
  await log(`Deduplicated shared geometries: ext=${savedExt}, int=${savedInt}, rooms=${savedRooms}`);

  // Encode chunks
  await log(`Encoding SSCN binaries (ext: ${extMeshes.length}m/${extInstanced.length}i, int: ${intMeshes.length}m, rooms: ${roomMeshes.length}m)...`);
  const extBin = encodeChunk({ meshes: extMeshes, instanced: extInstanced });
  const intBin = encodeChunk({ meshes: intMeshes, instanced: [] });
  const roomsBin = encodeChunk({ meshes: roomMeshes, instanced: [] });

  await bridge.emitChunk('exterior.bin', uint8ToBase64(extBin));
  await bridge.emitChunk('interior.bin', uint8ToBase64(intBin));
  await bridge.emitChunk('rooms.bin', uint8ToBase64(roomsBin));

  // Build Manifest
  const placeAnchorsMap: Record<string, [number, number, number]> = {};
  for (const p of places({ includeUnverified: true })) {
    const a = placeAnchor(p);
    if (a) placeAnchorsMap[p.name] = [a.x, a.y, a.z];
  }

  const hotCentroids = Object.fromEntries(
    world.hotspots.anchors.map((a) => [a.key, [a.world.x, a.world.y, a.world.z]]),
  ) as CookedManifest['hotspotCentroids'];

  world.salim.group.updateMatrixWorld(true);
  const dlWorld = ((world.salim as unknown as { downlightLocal: THREE.Vector3[] }).downlightLocal ?? []).map((p) => {
    const w = p.clone().applyMatrix4(world.salim.group.matrixWorld);
    return [w.x, w.y, w.z] as [number, number, number];
  });

  const leftLeaf = world.salim.doorLeaves[0];
  const rightLeaf = world.salim.doorLeaves[1];

  const indoorLights: CookedIndoorLight[] = [];
  for (const l of world.lobby!.lights) {
    const wp = new THREE.Vector3();
    l.getWorldPosition(wp);
    if (l instanceof THREE.SpotLight) {
      const wt = new THREE.Vector3();
      l.target.getWorldPosition(wt);
      indoorLights.push({
        group: 'lobby', kind: 'spot', color: [l.color.r, l.color.g, l.color.b], baseIntensity: 26,
        distance: l.distance, decay: l.decay, angle: l.angle, penumbra: l.penumbra,
        position: [wp.x, wp.y, wp.z], target: [wt.x, wt.y, wt.z],
      });
    } else if (l instanceof THREE.PointLight) {
      indoorLights.push({
        group: 'lobby', kind: 'point', color: [l.color.r, l.color.g, l.color.b], baseIntensity: 9,
        distance: l.distance, decay: l.decay, position: [wp.x, wp.y, wp.z],
      });
    }
  }
  world.corridor!.group.traverse((o) => {
    if (o instanceof THREE.PointLight) {
      const wp = new THREE.Vector3();
      o.getWorldPosition(wp);
      const isMain = o === world.corridor!.light;
      indoorLights.push({
        group: isMain ? 'corridor' : 'stair', kind: 'point', color: [o.color.r, o.color.g, o.color.b],
        baseIntensity: isMain ? 2.2 : 2.7, distance: o.distance, decay: o.decay,
        position: [wp.x, wp.y, wp.z],
      });
    }
  });
  for (const [grp, spl] of [['roomSpot', rb.light], ['roomFill', rb.fill]] as const) {
    const wp = new THREE.Vector3();
    const wt = new THREE.Vector3();
    spl.getWorldPosition(wp);
    spl.target.getWorldPosition(wt);
    indoorLights.push({
      group: grp, kind: 'spot', color: [spl.color.r, spl.color.g, spl.color.b],
      baseIntensity: grp === 'roomSpot' ? 26 : 14, distance: spl.distance, decay: spl.decay,
      angle: spl.angle, penumbra: spl.penumbra, position: [wp.x, wp.y, wp.z], target: [wt.x, wt.y, wt.z],
    });
  }

  const pvsRaw = pvsData as unknown as { spans: { landscape: Record<string, [number, number][]>; portrait: Record<string, [number, number][]> } };

  const manifest: CookedManifest = {
    version: 1,
    hash: `v1-${Date.now().toString(36)}`,
    extent: site.extent,
    salimWidth: SALIM_WIDTH,
    salimFrame: {
      position: [salimFrame.position.x, salimFrame.position.y, salimFrame.position.z],
      rotationY: salimFrame.rotation.y,
      matrix: Array.from(salimFrame.matrixWorld.elements),
    },
    points: {
      hotelCentre: [POINTS.hotelCentre.x, POINTS.hotelCentre.y, POINTS.hotelCentre.z],
      lobbyDoor: [POINTS.lobbyDoor.x, POINTS.lobbyDoor.y, POINTS.lobbyDoor.z],
      pin: [POINTS.pin.x, POINTS.pin.y, POINTS.pin.z],
      guestBay: [POINTS.guestBay.x, POINTS.guestBay.y, POINTS.guestBay.z],
    },
    hotspotCentroids: hotCentroids,
    placeAnchors: placeAnchorsMap,
    groundShadow: { ...groundBounds, textureId: groundShadowTexId },
    downlightWash: {
      positions: dlWorld,
      toLocal: Array.from(world.salim.group.matrixWorld.clone().invert().elements),
      box: [-5.5, SALIM_WIDTH + 1.5, -5.5, 7.5],
      intensity: 20,
    },
    doors: {
      left: { hingePos: [leftLeaf.position.x, leftLeaf.position.y, leftLeaf.position.z], swingRad: 0.51 * Math.PI },
      right: { hingePos: [rightLeaf.position.x, rightLeaf.position.y, rightLeaf.position.z], swingRad: -0.51 * Math.PI },
    },
    rooms: {
      railBase: (rb as unknown as { railBase: number }).railBase,
      railX1: (rb as unknown as { railX1: number }).railX1,
      roomOrigin: [rb.group.position.x, rb.group.position.y, rb.group.position.z],
      fittingsLocal: [[0, 0, 0], [0, 0, 0]],
      lightLocal: [0, 0, 0],
      fillLocal: [0, 0, 0],
    },
    indoorLights,
    keyCardParentMatrix: keysRestMat,
    keyCardBasePos: world.lobby!.counter.dynamic.map((d) => [d.position.x, d.position.y, d.position.z]),
    cameraPath: PATH.map((ch) => ({
      id: ch.id,
      weight: ch.weight,
      points: ch.points.map((pt) => ({
        pos: [pt.pos.x, pt.pos.y, pt.pos.z],
        target: [pt.target.x, pt.target.y, pt.target.z],
        fov: pt.fov,
        roll: pt.roll ?? 0,
      })),
    })),
    sunDir: [world.atmosphere.sunDir.x, world.atmosphere.sunDir.y, world.atmosphere.sunDir.z],
    textures,
    materials,
    chunks: {
      exterior: '/salim-inn/cooked/exterior.bin',
      interior: '/salim-inn/cooked/interior.bin',
      rooms: '/salim-inn/cooked/rooms.bin',
    },
    pvs: pvsRaw.spans,
  };

  await bridge.emitManifest(JSON.stringify(manifest));
  await log(`Cook complete (${SITE.name}): ${textures.length} textures, ${materials.length} materials`);
  renderer.dispose();
}

void runCook().catch((err) => {
  console.error('[cookEntry] failed:', err);
  (window as unknown as { __cookError?: string }).__cookError = String(err?.stack ?? err);
});
