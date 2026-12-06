export const SSCN_MAGIC = 0x4e435353; // 'SSCN' little-endian
export const SSCN_VERSION = 1;

export const FLAG_UV = 1 << 0;
export const FLAG_COLOR_AO = 1 << 1;
export const FLAG_SUN_VIS = 1 << 2;
export const FLAG_WIN_ATTRS = 1 << 3;
export const FLAG_CAR_KIND = 1 << 4;
export const FLAG_INDEX_U32 = 1 << 5;
export const FLAG_CAST_SHADOW = 1 << 6;
export const FLAG_LOD1 = 1 << 7;
export const FLAG_SHARED_GEO = 1 << 8;

export type CookedMaterialKind = 'standard' | 'physical' | 'basic' | 'additiveGlow' | 'lampPool';

export type CookedShaderTag =
  | 'standard'
  | 'asphalt'
  | 'groundBase'
  | 'plaster'
  | 'grass'
  | 'wornPaint'
  | 'foliage'
  | 'corrugated'
  | 'interiorWindows'
  | 'cityWindows'
  | 'signBoards'
  | 'carBody'
  | 'lampPool';

export type CookedEmissiveGroup = 'none' | 'salimSign' | 'downlight' | 'lampHead' | 'lobby' | 'corridor' | 'room';
export type CookedWindowGroup = 'none' | 'blocksShop' | 'blocksUpper' | 'salimCafe' | 'salimLobby' | 'salimRoom' | 'mart';

export interface CookedTextureDesc {
  id: number;
  label: string;
  url: string;
  srgb: boolean;
  repeat: boolean;
  mipmaps: boolean;
  width: number;
  height: number;
}

export interface CookedShaderParams {
  scale?: number;
  amount?: number;
  pitch?: number;
  baseColor?: [number, number, number];
  depth?: number;
  litShare?: number;
  warm?: [number, number, number];
  size?: [number, number];
  usesLevels?: boolean;
  floor?: number;
  bay?: number;
  share?: number;
}

export interface CookedMaterialDesc {
  id: number;
  name: string;
  kind: CookedMaterialKind;
  color: [number, number, number];
  emissive: [number, number, number];
  emissiveIntensity: number;
  roughness: number;
  metalness: number;
  clearcoat: number;
  clearcoatRoughness: number;
  sheen: number;
  sheenRoughness: number;
  sheenColor: [number, number, number];
  opacity: number;
  transparent: boolean;
  alphaTest: number;
  side: 0 | 1 | 2;
  depthWrite: boolean;
  blending: 'normal' | 'additive';
  envMapIntensity: number;
  vertexColors: boolean;
  toneMapped: boolean;
  renderOrder: number;
  mapId: number;
  normalMapId: number;
  normalScale: [number, number];
  roughnessMapId: number;
  mapRepeat: [number, number];
  mapRotation?: number;
  shaderTag: CookedShaderTag;
  downlightWash: boolean;
  emissiveGroup: CookedEmissiveGroup;
  downlightIndex?: number;
  windowGroup: CookedWindowGroup;
  shaderParams: CookedShaderParams;
}

export interface CookedPoiAnchor {
  key?: string;
  name: string;
  pos: [number, number, number];
}

export interface CookedMeshMeta {
  id: number;
  name: string;
  materialId: number;
  zone: string;
  nodeTag: string;
  flags: number;
  aabbMin: [number, number, number];
  aabbMax: [number, number, number];
  uvMin: [number, number];
  uvMax: [number, number];
  worldMatrix: number[];
  pvsIndex: number;
  vertexCount: number;
  indexCount: number;
  geoRef?: number;
  lod1IndexCount?: number;
  lod1FlagU32?: boolean;
  boundSphere?: [number, number, number, number];
}

export interface CookedInstancedMeta extends CookedMeshMeta {
  instanceCount: number;
  hasInstanceColors: boolean;
  hasInstanceAoSun: boolean;
}

export interface CookedMeshData extends CookedMeshMeta {
  positions: Uint16Array;
  normals: Int8Array;
  uvs: Uint16Array | null;
  colorAo: Uint8Array | null;
  sunVis: Uint8Array | null;
  winAttrs: Float32Array | null;
  carKind: Uint8Array | null;
  indices: Uint16Array | Uint32Array;
  lod1Indices?: Uint16Array | Uint32Array | null;
}

export interface CookedInstancedData extends CookedInstancedMeta {
  positions: Uint16Array;
  normals: Int8Array;
  uvs: Uint16Array | null;
  colorAo: Uint8Array | null;
  sunVis: Uint8Array | null;
  winAttrs: Float32Array | null;
  carKind: Uint8Array | null;
  indices: Uint16Array | Uint32Array;
  lod1Indices?: Uint16Array | Uint32Array | null;
  instanceMatrices: Float32Array;
  instanceColors: Uint8Array | null;
  instanceAoSun: Uint8Array | null;
}

export interface CookedChunkData {
  meshes: CookedMeshData[];
  instanced: CookedInstancedData[];
}

export interface CookedChunkMetaFile {
  meshes: CookedMeshMeta[];
  instanced: CookedInstancedMeta[];
}

export interface CookedPvsSpanMap {
  landscape: Record<string, [number, number][]>;
  portrait: Record<string, [number, number][]>;
}

export interface CookedDownlightMeta {
  positions: [number, number, number][];
  toLocal: number[];
  box: [number, number, number, number];
  intensity: number;
}

export interface CookedDynamicDoorMeta {
  hingePos: [number, number, number];
  swingRad: number;
}

export interface CookedRoomMeta {
  railBase: number;
  railX1: number;
  roomOrigin: [number, number, number];
  fittingsLocal: [number, number, number][];
  lightLocal: [number, number, number];
  fillLocal: [number, number, number];
}

export interface CookedIndoorLight {
  group: 'lobby' | 'corridor' | 'stair' | 'roomSpot' | 'roomFill';
  kind: 'point' | 'spot';
  color: [number, number, number];
  baseIntensity: number;
  distance: number;
  decay: number;
  angle?: number;
  penumbra?: number;
  position: [number, number, number];
  target?: [number, number, number];
}

export interface CookedCameraPoint {
  pos: [number, number, number];
  target: [number, number, number];
  fov: number;
  roll: number;
}

export interface CookedCameraChapter {
  id: number;
  weight: 'altitude' | 'even';
  points: CookedCameraPoint[];
}

export interface CookedManifest {
  version: number;
  hash: string;
  extent: number;
  salimWidth: number;
  salimFrame: {
    position: [number, number, number];
    rotationY: number;
    matrix: number[];
  };
  points: {
    hotelCentre: [number, number, number];
    lobbyDoor: [number, number, number];
    pin: [number, number, number];
    guestBay: [number, number, number];
  };
  hotspotCentroids: {
    hotel: [number, number, number];
    groceries: [number, number, number];
    food: [number, number, number];
    health: [number, number, number];
    services: [number, number, number];
  };
  placeAnchors: Record<string, [number, number, number]>;
  groundShadow: {
    minX: number;
    maxX: number;
    minZ: number;
    maxZ: number;
    textureId: number;
  };
  downlightWash: CookedDownlightMeta;
  doors: {
    left: CookedDynamicDoorMeta;
    right: CookedDynamicDoorMeta;
  };
  rooms: CookedRoomMeta;
  indoorLights: CookedIndoorLight[];
  keyCardParentMatrix?: number[];
  keyCardBasePos?: [number, number, number][];
  cameraPath?: CookedCameraChapter[];
  sunDir: [number, number, number];
  textures: CookedTextureDesc[];
  materials: CookedMaterialDesc[];
  chunks: {
    exterior: string;
    interior: string;
    rooms: string;
  };
  ktx2?: {
    bc7: boolean;
    astc: boolean;
    pack?: boolean;
    splitPacks?: boolean;
    zstd?: boolean;
  };
  pvs: CookedPvsSpanMap;
}
