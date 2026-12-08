import * as THREE from 'three';
import { RoomEnvironment } from 'three/examples/jsm/environments/RoomEnvironment.js';
import { Atmosphere } from '../../world/Sky';
import { Rain } from '../../world/Rain';
import { SeasonalParticles } from '../../world/SeasonalParticles';
import { SeasonalWorldDecor } from '../../world/SeasonalWorldDecor';
import { WalkRings } from '../../world/WalkRings';
import { BRAND } from '../../config/materials';
import { TIERS, type Tier } from '../../config/quality';
import type { RoomCode } from '../../config/site';
import { NO_WEATHER, type Look } from '../../atmosphere';
import {
  intensityScaleFor,
  SEASONS,
  type Season,
  type SeasonIntensity,
} from '../../atmosphere/season';
import type { Trading } from '../../atmosphere/hours';
import { decodeChunk } from '../../cooked/decode';
import { unpackWebGlMeshFast } from '../../cooked/sscnWasm';
import { preloadSalimWasm } from '../splat/spzWasm';
import { RoomController } from '../../cooked/RoomController';
import {
  CLOSED_DUSK,
  CLOUD_ALT,
  DOOR_OPEN,
  OPEN_LIGHT,
  ROOM_FAR,
  SEASONAL_MOOD_RGB,
  duskAt,
  seenAt,
  yieldToMain,
  ZONE_SEEN,
} from '../../cooked/constants';
import { ROOM_HEIGHT, Z_FACADE } from '../../interiors/roomLayouts';
import {
  clamp,
  lerp,
  mat4PrincipalProjection,
  smootherstep,
  smoothstep,
  transformPoint,
  v3Dist,
  v3DistSq,
  type Vec3Like,
} from '../../math/math';
import { sceneEdits, type FrameKey } from '../../experience/FrameKey';
import { fetchArrayBufferWithProgress, KNOWN_ASSET_BYTES } from '../../utils/fetchProgress';
import { CookedShaderUniforms, createCookedMaterial } from './cookedShaders';
import { CookedPost } from './CookedPost';
import type { EngineCameraState, EngineStats, FilmEngine } from '../FilmEngine';
import {
  FLAG_SHARED_GEO,
  type CookedCameraChapter,
  type CookedChunkData,
  type CookedInstancedData,
  type CookedManifest,
  type CookedMaterialDesc,
  type CookedMeshData,
  type CookedTextureDesc,
} from '../../cooked/types';

const LOOK_KEYS = Object.keys(NO_WEATHER) as (keyof Look)[];
const TRADE_KEYS: (keyof Trading)[] = ['hotel', 'mart', 'shops'];
const skySignature = (l: Look) =>
  [l.day, l.night, l.cloud, l.rain, l.storm].map((v) => v.toFixed(2)).join(',');
const ramp = (p: number, a: number, b: number) => smoothstep(p, a, b);

const HOTSPOT_VERTEX = /* glsl */ `
  varying vec2 vUv; varying float vRim;
  void main(){
    vUv = uv;
    vec3 n = normalize(normalMatrix * normal);
    vec4 mv = modelViewMatrix * vec4(position, 1.0);
    vRim = abs(dot(n, normalize(-mv.xyz)));
    gl_Position = projectionMatrix * mv;
  }`;
const HOTSPOT_FRAG = /* glsl */ `
  uniform vec3 uColor; uniform float uOpacity; varying vec2 vUv; varying float vRim;
  void main(){
    float a = smoothstep(0.0, 0.3, vUv.y) * pow(max(1e-4, 1.0 - vUv.y), 1.4) * (vRim * vRim) * uOpacity;
    gl_FragColor = vec4(uColor * 1.8, a);
  }`;

interface LightHandle {
  group: 'lobby' | 'corridor' | 'stair' | 'roomSpot' | 'roomFill';
  baseIntensity: number;
  light: THREE.PointLight | THREE.SpotLight;
  target?: THREE.Object3D;
}

interface CurtainHandles {
  group: THREE.Group;
  panels: [THREE.Object3D | null, THREE.Object3D | null];
}

export class WebGlEngine implements FilmEngine {
  readonly backend = 'webgl2' as const;

  private renderer!: THREE.WebGLRenderer;
  private readonly scene = new THREE.Scene();
  private camera!: THREE.PerspectiveCamera;
  private post: CookedPost | null = null;
  private readonly noPost = new URLSearchParams(location.search).get('post') === '0';

  private manifest!: CookedManifest;
  private uniforms = new CookedShaderUniforms();
  private texMap = new Map<number, THREE.Texture>();
  private transformedTexCache = new Map<string, THREE.Texture>();
  private matCache = new Map<string, THREE.Material>();
  private pendingBitmaps = new Set<ImageBitmap>();

  private atmosphere!: Atmosphere;
  private roomEnv: THREE.Texture | null = null;
  private roomEnvRt: THREE.WebGLRenderTarget | null = null;
  private bakedSky = '';
  private readonly skyRead = new Float64Array(5).fill(NaN);

  private rain!: Rain;
  private seasonalParticles!: SeasonalParticles;
  private seasonalDecor!: SeasonalWorldDecor;
  private walkRings!: WalkRings;
  private hotspotGroup = new THREE.Group();
  private hotspotRings: THREE.Mesh[] = [];
  private hotspotBeam!: THREE.Mesh;

  private pvsMeshes: Array<{ obj: THREE.Object3D; pvsIndex: number; zone: string }> = [];
  private zoneGroups = new Map<string, THREE.Group>();
  private aloftHidden: THREE.Object3D[] = [];
  private aloft = false;
  private inside = false;
  private interiorRoot = new THREE.Group();
  private interiorReady = false;

  // Dynamic entrance doors & veil
  private salimFrameGroup = new THREE.Group();
  private doorLGroup = new THREE.Group();
  private doorRGroup = new THREE.Group();
  private entranceVeil: THREE.Object3D | null = null;

  // Dynamic lobby / corridor nodes
  private keyCardPivots: Array<{ pivot: THREE.Group; baseX: number }> = [];
  private corridorFrontWalls: THREE.Object3D[] = [];

  // Room configurator dynamic hierarchy
  private roomController!: RoomController;
  private roomGroup = new THREE.Group();
  private roomLeftWallGroup = new THREE.Group();
  private roomDoorGroup = new THREE.Group();
  private roomShutterGroup = new THREE.Group();
  private roomScaledObjs: THREE.Object3D[] = [];
  private roomFittings: THREE.Object3D[] = [];
  private roomCurtains: Record<'navy' | 'sage', CurtainHandles> = {
    navy: { group: new THREE.Group(), panels: [null, null] },
    sage: { group: new THREE.Group(), panels: [null, null] },
  };
  private roomTaggedObjs: Array<{ nodeTag: string; obj: THREE.Object3D }> = [];
  private roomProps = new Map<string, THREE.Group>();
  private initialRoomCode: RoomCode = 'DLX';

  // Dynamic material buckets
  private salimSigns: Array<{ mat: THREE.MeshStandardMaterial; base: number }> = [];
  private rowsSignsMats: THREE.MeshStandardMaterial[] = [];
  private martWingsMats: THREE.MeshStandardMaterial[] = [];
  private lampHeadMats: THREE.MeshStandardMaterial[] = [];
  private lampPoolsObjs: THREE.Object3D[] = [];
  private lobbyLit: Array<{ mat: THREE.MeshBasicMaterial; base: THREE.Color }> = [];
  private corridorLit: Array<{ mat: THREE.MeshBasicMaterial; base: THREE.Color }> = [];
  private roomFittingLit: Array<{ mat: THREE.MeshBasicMaterial; base: THREE.Color }> = [];
  private indoorLights: LightHandle[] = [];

  // Look / trading / season state
  private look: Look = { ...NO_WEATHER };
  private lookTarget: Look = { ...NO_WEATHER };
  private trading: Trading = { hotel: 1, mart: 1, shops: 1 };
  private tradingTarget: Trading = { hotel: 1, mart: 1, shops: 1 };
  private activeSeason: Season = 'normal';
  private seasonEffects = true;
  private seasonIntensity: SeasonIntensity = 'standard';
  private duskOverride: number | null = null;
  private downOn = 0;
  private downlightCount = 18;
  private tierDensityScale = 1;

  private width = 1;
  private height = 1;
  private dpr = 1;
  private aspect = 16 / 9;
  private maxAniso = 8;
  private hasRenderedOnce = false;
  private readonly tmpVec = new THREE.Vector3();
  private roomCentrePos: Vec3Like = { x: 0, y: 0, z: 0 };

  async init(
    canvas: HTMLCanvasElement,
    tier: Tier,
    dpr: number,
    width: number,
    height: number,
    onStep: (label: string, fraction: number) => Promise<void>,
  ): Promise<void> {
    this.width = Math.max(1, width);
    this.height = Math.max(1, height);
    this.dpr = dpr;
    this.aspect = this.width / this.height;

    this.renderer = new THREE.WebGLRenderer({
      canvas,
      antialias: false,
      alpha: false,
      stencil: false,
      depth: this.noPost,
      powerPreference: 'high-performance',
      preserveDrawingBuffer: false,
    });
    const gl = this.renderer;
    gl.outputColorSpace = THREE.SRGBColorSpace;
    gl.toneMapping = THREE.NoToneMapping;
    gl.toneMappingExposure = 0.9;
    gl.shadowMap.enabled = false;
    gl.info.autoReset = false;
    gl.debug.checkShaderErrors =
      import.meta.env.DEV && new URLSearchParams(location.search).has('debug');

    this.maxAniso = Math.min(16, gl.capabilities.getMaxAnisotropy());
    this.camera = new THREE.PerspectiveCamera(45, this.aspect, 0.15, 20000);
    if (!this.noPost) {
      const isMobile = /Mobi|Android|iPhone|iPad|iPod/i.test(navigator.userAgent);
      const multisampling =
        tier.name === 'low' || (isMobile && tier.name === 'medium') ? 0 : undefined;
      this.post = new CookedPost(gl, this.scene, this.camera, { multisampling });
    }
    this.resize(tier, dpr, width, height);

    await onStep('charting', 0.06);
    const [manRes, extBuf] = await Promise.all([
      fetch('/salim-inn/cooked/manifest.json'),
      fetchArrayBufferWithProgress('/salim-inn/cooked/exterior.bin', {
        expectedBytes: KNOWN_ASSET_BYTES.exteriorBin,
        onProgress: (_loaded, _total, frac) => {
          void onStep('world', 0.08 + frac * 0.44);
        },
      }),
      preloadSalimWasm(),
    ]);
    if (!manRes.ok) {
      throw new Error(`Cooked asset fetch failed (${manRes.status})`);
    }
    this.manifest = (await manRes.json()) as CookedManifest;
    const extChunk = decodeChunk(extBuf);
    this.downlightCount = this.manifest.downlightWash.positions.length;

    // Bind cooked shader constants from manifest
    const gs = this.manifest.groundShadow;
    this.uniforms.uGroundBounds.value.set(
      gs.minX,
      gs.minZ,
      1 / (gs.maxX - gs.minX),
      1 / (gs.maxZ - gs.minZ),
    );
    this.uniforms.uSunDir.value.set(...this.manifest.sunDir);
    this.uniforms.uDL.value = this.manifest.downlightWash.positions.map(
      (p) => new THREE.Vector3(p[0], p[1], p[2]),
    );
    this.uniforms.uDLToLocal.value.fromArray(this.manifest.downlightWash.toLocal);
    this.uniforms.uDLBox.value.set(...this.manifest.downlightWash.box);
    this.uniforms.uDLK.value = this.manifest.downlightWash.intensity;

    await onStep('textures', 0.52);
    const neededTexIds = new Set<number>([this.manifest.groundShadow.textureId]);
    for (const m of [...extChunk.meshes, ...extChunk.instanced]) {
      const desc = this.manifest.materials[m.materialId];
      if (!desc) continue;
      if (desc.mapId >= 0) neededTexIds.add(desc.mapId);
      if (desc.normalMapId >= 0) neededTexIds.add(desc.normalMapId);
      if (desc.roughnessMapId >= 0) neededTexIds.add(desc.roughnessMapId);
    }
    await this.loadTextures([...neededTexIds], (f) => {
      void onStep('textures', 0.52 + f * 0.26);
    });
    this.uniforms.uGroundShadowMap.value =
      this.texMap.get(this.manifest.groundShadow.textureId) ?? null;

    await onStep('geometry', 0.80);
    this.atmosphere = new Atmosphere(this.scene);
    this.atmosphere.sun.castShadow = false;
    this.roomCentrePos = {
      x: this.manifest.rooms.roomOrigin[0],
      y: this.manifest.rooms.roomOrigin[1],
      z: this.manifest.rooms.roomOrigin[2],
    };
    const rf = new THREE.Matrix4().fromArray(this.manifest.salimFrame.matrix);
    const rcV = new THREE.Vector3(
      this.manifest.rooms.roomOrigin[0],
      this.manifest.rooms.roomOrigin[1],
      this.manifest.rooms.roomOrigin[2],
    ).applyMatrix4(rf);
    this.roomCentrePos = { x: rcV.x, y: rcV.y, z: rcV.z };

    this.buildOverlays();
    const still = typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;
    this.rain = new Rain(still ? 0 : tier.name === 'high' ? 6000 : tier.name === 'medium' ? 3500 : 0);
    this.scene.add(this.rain.lines);
    this.seasonalParticles = new SeasonalParticles(
      still ? 0 : tier.name === 'high' ? 2400 : tier.name === 'medium' ? 1200 : 0,
    );
    this.scene.add(this.seasonalParticles.points);
    const salimMat4 = new THREE.Matrix4().fromArray(this.manifest.salimFrame.matrix);
    this.seasonalDecor = new SeasonalWorldDecor(
      still ? 0 : tier.name === 'high' ? 1 : tier.name === 'medium' ? 0.65 : 0,
      (x, y, z) => new THREE.Vector3(x, y, z).applyMatrix4(salimMat4),
      this.manifest.salimWidth,
    );
    this.scene.add(this.seasonalDecor.group);

    this.salimFrameGroup.name = 'salim-dynamic-doors';
    this.salimFrameGroup.matrixAutoUpdate = false;
    this.salimFrameGroup.matrix.fromArray(this.manifest.salimFrame.matrix);
    this.doorLGroup.position.set(...this.manifest.doors.left.hingePos);
    this.doorRGroup.position.set(...this.manifest.doors.right.hingePos);
    this.salimFrameGroup.add(this.doorLGroup, this.doorRGroup);
    this.scene.add(this.salimFrameGroup);

    this.mountExteriorChunk(extChunk);
    this.interiorRoot.name = 'interiors';
    this.interiorRoot.visible = false;
    this.scene.add(this.interiorRoot);

    this.atmosphere.bakeEnvironment(gl);
    this.bakedSky = skySignature(this.look);
    this.applyTier(tier, dpr);

    await onStep('tuning', 0.90);
    await gl.compileAsync(this.scene, this.camera);
  }

  private buildOverlays(): void {
    const base = this.manifest.points.guestBay;
    const gold = new THREE.Color(BRAND.gold);
    for (let i = 0; i < 3; i++) {
      const r = new THREE.Mesh(
        new THREE.RingGeometry(2.2 + i * 1.6, 2.5 + i * 1.6, 96).rotateX(-Math.PI / 2),
        new THREE.MeshBasicMaterial({
          color: gold.clone().multiplyScalar(2.2),
          transparent: true,
          opacity: 0.6,
          depthWrite: false,
          toneMapped: false,
        }),
      );
      r.position.set(base[0], 0.22, base[2]);
      r.userData.o = 0.75 - i * 0.2;
      r.renderOrder = 6;
      this.hotspotRings.push(r);
      this.hotspotGroup.add(r);
    }
    this.hotspotBeam = new THREE.Mesh(
      new THREE.CylinderGeometry(0.07, 0.42, 34, 20, 1, true).translate(0, 17, 0),
      new THREE.ShaderMaterial({
        transparent: true,
        depthWrite: false,
        blending: THREE.AdditiveBlending,
        side: THREE.DoubleSide,
        uniforms: { uColor: { value: gold.clone() }, uOpacity: { value: 0.5 } },
        vertexShader: HOTSPOT_VERTEX,
        fragmentShader: HOTSPOT_FRAG,
      }),
    );
    this.hotspotBeam.position.set(base[0], 0, base[2]);
    this.hotspotBeam.renderOrder = 7;
    this.hotspotGroup.add(this.hotspotBeam);
    this.hotspotGroup.visible = false;
    this.scene.add(this.hotspotGroup);

    const doorV = new THREE.Vector3(...this.manifest.points.lobbyDoor);
    this.walkRings = new WalkRings(doorV);
    this.scene.add(this.walkRings.group);
  }

  private async loadTextures(
    ids: number[],
    onProgress?: (fraction: number) => void,
  ): Promise<void> {
    const missing = ids.filter((id) => id >= 0 && !this.texMap.has(id));
    if (!missing.length) {
      onProgress?.(1);
      return;
    }
    const gsId = this.manifest.groundShadow.textureId;
    let completed = 0;
    const reportOne = () => {
      completed++;
      onProgress?.(completed / missing.length);
    };
    await Promise.all(
      missing.map(async (id) => {
        const desc: CookedTextureDesc | undefined = this.manifest.textures[id];
        if (!desc) {
          reportOne();
          return;
        }
        const resp = await fetch(desc.url);
        if (!resp.ok) throw new Error(`Texture fetch failed ${desc.url}: ${resp.status}`);
        const blob = await resp.blob();
        const isGs = id === gsId;
        const bitmap = await createImageBitmap(blob, {
          imageOrientation: isGs ? 'none' : 'flipY',
        });
        this.pendingBitmaps.add(bitmap);
        const tex = new THREE.Texture(bitmap);
        tex.onUpdate = () => {
          this.pendingBitmaps.delete(bitmap);
          bitmap.close();
          tex.onUpdate = null;
        };
        tex.flipY = false; // Handled via createImageBitmap
        tex.colorSpace = desc.srgb ? THREE.SRGBColorSpace : THREE.NoColorSpace;
        if (isGs) {
          tex.generateMipmaps = false;
          tex.minFilter = THREE.LinearFilter;
          tex.magFilter = THREE.LinearFilter;
          tex.wrapS = THREE.ClampToEdgeWrapping;
          tex.wrapT = THREE.ClampToEdgeWrapping;
        } else {
          tex.wrapS = desc.repeat ? THREE.RepeatWrapping : THREE.ClampToEdgeWrapping;
          tex.wrapT = desc.repeat ? THREE.RepeatWrapping : THREE.ClampToEdgeWrapping;
          tex.generateMipmaps = desc.mipmaps;
          tex.minFilter = desc.mipmaps ? THREE.LinearMipmapLinearFilter : THREE.LinearFilter;
          tex.magFilter = THREE.LinearFilter;
          tex.anisotropy = desc.mipmaps ? this.maxAniso : 1;
        }
        tex.needsUpdate = true;
        this.texMap.set(id, tex);
        reportOne();
      }),
    );
  }

  private getMaterial(materialId: number, isInstancedAo: boolean): THREE.Material {
    const key = `${materialId}|${isInstancedAo ? 1 : 0}`;
    const cached = this.matCache.get(key);
    if (cached) return cached;
    const desc: CookedMaterialDesc = this.manifest.materials[materialId];
    const mat = createCookedMaterial(
      desc,
      this.texMap,
      this.uniforms,
      isInstancedAo,
      this.downlightCount,
      this.transformedTexCache,
    );
    this.matCache.set(key, mat);

    if (desc.emissiveGroup === 'salimSign' && mat instanceof THREE.MeshStandardMaterial) {
      this.salimSigns.push({ mat, base: desc.emissiveIntensity });
    } else if (desc.emissiveGroup === 'lampHead' && mat instanceof THREE.MeshStandardMaterial) {
      this.lampHeadMats.push(mat);
    } else if (desc.emissiveGroup === 'lobby' && mat instanceof THREE.MeshBasicMaterial) {
      this.lobbyLit.push({ mat, base: new THREE.Color(desc.color[0], desc.color[1], desc.color[2]) });
    } else if (desc.emissiveGroup === 'corridor' && mat instanceof THREE.MeshBasicMaterial) {
      this.corridorLit.push({ mat, base: new THREE.Color(desc.color[0], desc.color[1], desc.color[2]) });
    } else if (desc.emissiveGroup === 'room' && mat instanceof THREE.MeshBasicMaterial) {
      this.roomFittingLit.push({ mat, base: new THREE.Color(desc.color[0], desc.color[1], desc.color[2]) });
    }
    if (desc.name === 'rows-signs' && mat instanceof THREE.MeshStandardMaterial) {
      this.rowsSignsMats.push(mat);
    }
    if (desc.name === 'mart-wings' && mat instanceof THREE.MeshStandardMaterial) {
      this.martWingsMats.push(mat);
    }
    return mat;
  }

  private buildBufferGeometry(
    m: CookedMeshData,
    needsVertexColors: boolean,
  ): THREE.BufferGeometry {
    const geo = new THREE.BufferGeometry();
    const vCount = m.vertexCount;
    const { positions, normals, uvs, aoSun, rgb } = unpackWebGlMeshFast(m, needsVertexColors);
    geo.setAttribute('position', new THREE.BufferAttribute(positions, 3));
    geo.setAttribute('normal', new THREE.BufferAttribute(normals, 3));
    if (uvs) {
      geo.setAttribute('uv', new THREE.BufferAttribute(uvs, 2));
    }
    if (rgb) {
      geo.setAttribute('color', new THREE.BufferAttribute(rgb, 3, true));
    }
    geo.setAttribute('aAoSun', new THREE.BufferAttribute(aoSun, 2, true));

    if (m.winAttrs) {
      const aWin = new Float32Array(vCount * 2);
      const aSeed = new Float32Array(vCount);
      const aTan = new Float32Array(vCount * 3);
      for (let i = 0; i < vCount; i++) {
        aWin[i * 2] = m.winAttrs[i * 6];
        aWin[i * 2 + 1] = m.winAttrs[i * 6 + 1];
        aSeed[i] = m.winAttrs[i * 6 + 2];
        aTan[i * 3] = m.winAttrs[i * 6 + 3];
        aTan[i * 3 + 1] = m.winAttrs[i * 6 + 4];
        aTan[i * 3 + 2] = m.winAttrs[i * 6 + 5];
      }
      geo.setAttribute('aWin', new THREE.BufferAttribute(aWin, 2));
      geo.setAttribute('aSeed', new THREE.BufferAttribute(aSeed, 1));
      geo.setAttribute('aTan', new THREE.BufferAttribute(aTan, 3));
    }

    if (m.carKind) {
      const kF = new Float32Array(vCount);
      for (let i = 0; i < vCount; i++) kF[i] = m.carKind[i];
      geo.setAttribute('aKind', new THREE.BufferAttribute(kF, 1));
    }

    if (m.indexCount > 0 && m.indices.length > 0) {
      const copiedIndices = m.indices.slice();
      geo.setIndex(new THREE.BufferAttribute(copiedIndices, 1));
    }
    return geo;
  }

  private createSingleMeshFromCache(
    m: CookedMeshData,
    index: number,
    cache: Map<string, THREE.BufferGeometry>,
  ): THREE.Mesh {
    const desc = this.manifest.materials[m.materialId];
    const vcKey = desc.vertexColors ? 1 : 0;
    let geo: THREE.BufferGeometry | undefined;
    if ((m.flags & FLAG_SHARED_GEO) && m.geoRef !== undefined) {
      geo = cache.get(`${m.geoRef}:${vcKey}`);
    }
    if (!geo) {
      geo = this.buildBufferGeometry(m, desc.vertexColors);
      cache.set(`${index}:${vcKey}`, geo);
      if ((m.flags & FLAG_SHARED_GEO) && m.geoRef !== undefined) {
        cache.set(`${m.geoRef}:${vcKey}`, geo);
      }
    }
    return this.createSingleMesh(m, geo);
  }

  private createSingleMesh(m: CookedMeshData, geoOverride?: THREE.BufferGeometry): THREE.Mesh {
    const desc = this.manifest.materials[m.materialId];
    const mat = this.getMaterial(m.materialId, false);
    const geo = geoOverride ?? this.buildBufferGeometry(m, desc.vertexColors);
    const mesh = new THREE.Mesh(geo, mat);
    mesh.name = m.name;
    mesh.renderOrder = desc.renderOrder || 0;
    mesh.matrixAutoUpdate = false;
    mesh.matrix.fromArray(m.worldMatrix);
    mesh.frustumCulled = false;
    return mesh;
  }

  private createInstancedMesh(im: CookedInstancedData): THREE.InstancedMesh {
    const desc = this.manifest.materials[im.materialId];
    const mat = this.getMaterial(im.materialId, im.hasInstanceAoSun);
    const geo = this.buildBufferGeometry(im, desc.vertexColors);
    if (im.hasInstanceAoSun && im.instanceAoSun) {
      geo.setAttribute('aInstAoSun', new THREE.InstancedBufferAttribute(im.instanceAoSun, 2, true));
    }
    const inst = new THREE.InstancedMesh(geo, mat, im.instanceCount);
    inst.name = im.name;
    inst.renderOrder = desc.renderOrder || 0;
    inst.frustumCulled = false;

    const m4 = new THREE.Matrix4();
    const c = new THREE.Color();
    for (let i = 0; i < im.instanceCount; i++) {
      m4.fromArray(im.instanceMatrices, i * 16);
      inst.setMatrixAt(i, m4);
      if (im.hasInstanceColors && im.instanceColors) {
        c.setRGB(
          im.instanceColors[i * 4] / 255,
          im.instanceColors[i * 4 + 1] / 255,
          im.instanceColors[i * 4 + 2] / 255,
        );
        inst.setColorAt(i, c);
      }
    }
    inst.instanceMatrix.needsUpdate = true;
    if (inst.instanceColor) inst.instanceColor.needsUpdate = true;
    return inst;
  }

  private getOrCreateZone(zone: string): THREE.Group {
    let g = this.zoneGroups.get(zone);
    if (!g) {
      g = new THREE.Group();
      g.name = `zone-${zone}`;
      this.zoneGroups.set(zone, g);
      this.scene.add(g);
    }
    return g;
  }

  private mountExteriorChunk(chunk: CookedChunkData): void {
    for (const m of chunk.meshes) {
      const obj = this.createSingleMesh(m);
      if (m.nodeTag === 'entranceDoorL') {
        this.doorLGroup.add(obj);
      } else if (m.nodeTag === 'entranceDoorR') {
        this.doorRGroup.add(obj);
      } else {
        if (m.nodeTag === 'entranceVeil') this.entranceVeil = obj;
        if (m.nodeTag === 'aloftHidden') this.aloftHidden.push(obj);
        if (m.pvsIndex >= 0) this.pvsMeshes.push({ obj, pvsIndex: m.pvsIndex, zone: m.zone });
        this.getOrCreateZone(m.zone).add(obj);
      }
    }
    for (const im of chunk.instanced) {
      const obj = this.createInstancedMesh(im);
      const desc = this.manifest.materials[im.materialId];
      if (desc.kind === 'lampPool') this.lampPoolsObjs.push(obj);
      if (im.nodeTag === 'aloftHidden') this.aloftHidden.push(obj);
      if (im.pvsIndex >= 0) this.pvsMeshes.push({ obj, pvsIndex: im.pvsIndex, zone: im.zone });
      this.getOrCreateZone(im.zone).add(obj);
    }
  }

  async loadInterior(onUrgent: () => boolean): Promise<void> {
    if (this.interiorReady) return;
    const envPmrem = new THREE.PMREMGenerator(this.renderer);
    const roomEnvScene = new RoomEnvironment();
    const rt = envPmrem.fromScene(roomEnvScene, 0.04);
    this.roomEnvRt = rt;
    this.roomEnv = rt.texture;
    roomEnvScene.dispose();
    envPmrem.dispose();

    const [intRes, roomsRes] = await Promise.all([
      fetch('/salim-inn/cooked/interior.bin'),
      fetch('/salim-inn/cooked/rooms.bin'),
    ]);
    if (!intRes.ok || !roomsRes.ok) {
      throw new Error(`Interior chunk fetch failed (${intRes.status}, ${roomsRes.status})`);
    }
    const [intBuf, roomsBuf] = await Promise.all([intRes.arrayBuffer(), roomsRes.arrayBuffer()]);
    if (!onUrgent()) await yieldToMain();
    const intChunk = decodeChunk(intBuf);
    const roomsChunk = decodeChunk(roomsBuf);

    // Load any interior/room textures not yet fetched
    const intTexIds = new Set<number>();
    for (const m of [...intChunk.meshes, ...roomsChunk.meshes]) {
      const d = this.manifest.materials[m.materialId];
      if (!d) continue;
      if (d.mapId >= 0) intTexIds.add(d.mapId);
      if (d.normalMapId >= 0) intTexIds.add(d.normalMapId);
      if (d.roughnessMapId >= 0) intTexIds.add(d.roughnessMapId);
    }
    await this.loadTextures([...intTexIds]);
    if (!onUrgent()) await yieldToMain();

    // Place permanent indoor lights directly in scene
    for (const l of this.manifest.indoorLights) {
      if (l.kind === 'spot') {
        const spl = new THREE.SpotLight(
          new THREE.Color(...l.color),
          0,
          l.distance,
          l.angle ?? 1,
          l.penumbra ?? 0.8,
          l.decay,
        );
        spl.position.set(...l.position);
        if (l.target) spl.target.position.set(...l.target);
        this.scene.add(spl, spl.target);
        this.indoorLights.push({ group: l.group, baseIntensity: l.baseIntensity, light: spl, target: spl.target });
      } else {
        const pl = new THREE.PointLight(
          new THREE.Color(...l.color),
          0,
          l.distance,
          l.decay,
        );
        pl.position.set(...l.position);
        this.scene.add(pl);
        this.indoorLights.push({ group: l.group, baseIntensity: l.baseIntensity, light: pl });
      }
    }

    // Key-card stack hierarchy for lobby counter fan
    const keysParent = new THREE.Group();
    keysParent.name = 'lobby-keycard-stack';
    if (this.manifest.keyCardParentMatrix) {
      keysParent.matrixAutoUpdate = false;
      keysParent.matrix.fromArray(this.manifest.keyCardParentMatrix);
    }
    const keyPivots: THREE.Group[] = [];
    for (let i = 0; i < 3; i++) {
      const pivot = new THREE.Group();
      const base = this.manifest.keyCardBasePos?.[i] ?? [0.004, 0.0045 + i * 0.0011, 0.062];
      pivot.position.set(base[0], base[1], base[2]);
      keyPivots.push(pivot);
      keysParent.add(pivot);
      this.keyCardPivots.push({ pivot, baseX: base[0] });
    }

    const lobbyZone = new THREE.Group();
    lobbyZone.name = 'zone-lobby';
    lobbyZone.add(keysParent);
    const corridorZone = new THREE.Group();
    corridorZone.name = 'zone-corridor';
    this.zoneGroups.set('lobby', lobbyZone);
    this.zoneGroups.set('corridor', corridorZone);
    this.interiorRoot.add(lobbyZone, corridorZone);

    const intSharedGeo = new Map<string, THREE.BufferGeometry>();
    for (let i = 0; i < intChunk.meshes.length; i++) {
      const m = intChunk.meshes[i];
      const obj = this.createSingleMeshFromCache(m, i, intSharedGeo);
      if (m.nodeTag.startsWith('keyCard:')) {
        const idx = Number(m.nodeTag.split(':')[1] ?? '0');
        (keyPivots[idx] ?? lobbyZone).add(obj);
      } else {
        if (m.nodeTag === 'corridorFrontWall') this.corridorFrontWalls.push(obj);
        if (m.pvsIndex >= 0) this.pvsMeshes.push({ obj, pvsIndex: m.pvsIndex, zone: m.zone });
        (m.zone === 'lobby' ? lobbyZone : corridorZone).add(obj);
      }
    }

    // Mount room configurator hierarchy
    this.roomController = new RoomController(
      this.manifest.salimFrame.matrix,
      this.manifest.rooms.roomOrigin,
      this.manifest.rooms.railBase,
      this.manifest.rooms.railX1,
      this.initialRoomCode,
    );
    this.roomGroup.name = 'zone-room';
    this.roomGroup.matrixAutoUpdate = false;
    this.roomGroup.matrix.fromArray(this.roomController.roomWorldMatrix);
    this.zoneGroups.set('room', this.roomGroup);
    this.interiorRoot.add(this.roomGroup);

    this.roomLeftWallGroup.matrixAutoUpdate = false;
    this.roomDoorGroup.matrixAutoUpdate = false;
    this.roomShutterGroup.matrixAutoUpdate = false;
    this.roomGroup.add(this.roomLeftWallGroup, this.roomDoorGroup, this.roomShutterGroup);

    for (const tone of ['navy', 'sage'] as const) {
      const cg = this.roomCurtains[tone].group;
      cg.position.set(this.manifest.rooms.railX1, 0, Z_FACADE - 0.015);
      cg.rotation.y = Math.PI;
      this.roomGroup.add(cg);
    }

    const propGroupsBase = new Map<string, THREE.Group>();
    const propMeshesSrc = new Map<string, Array<{ mesh: THREE.Mesh; m: CookedMeshData }>>();
    const roomsSharedGeo = new Map<string, THREE.BufferGeometry>();

    for (let i = 0; i < roomsChunk.meshes.length; i++) {
      const m = roomsChunk.meshes[i];
      const tag = m.nodeTag;
      if (tag.startsWith('roomProp:')) {
        const poolKey = tag.slice('roomProp:'.length);
        let grp = propGroupsBase.get(poolKey);
        if (!grp) {
          grp = new THREE.Group();
          grp.matrixAutoUpdate = false;
          propGroupsBase.set(poolKey, grp);
          propMeshesSrc.set(poolKey, []);
          this.roomGroup.add(grp);
          this.roomProps.set(poolKey, grp);
        }
        const obj = this.createSingleMeshFromCache(m, i, roomsSharedGeo);
        grp.add(obj);
        propMeshesSrc.get(poolKey)!.push({ mesh: obj, m });
        continue;
      }

      const obj = this.createSingleMeshFromCache(m, i, roomsSharedGeo);
      this.roomTaggedObjs.push({ nodeTag: tag, obj });

      if (tag === 'roomLeftWall' || tag === 'roomLeftWallMesh' || tag === 'roomBath' || tag.startsWith('roomShower')) {
        this.roomLeftWallGroup.add(obj);
      } else if (tag === 'roomDoor') {
        this.roomDoorGroup.add(obj);
      } else if (tag === 'roomShutter') {
        this.roomShutterGroup.add(obj);
      } else if (tag.startsWith('roomScaled:')) {
        this.roomScaledObjs.push(obj);
        this.roomGroup.add(obj);
      } else if (tag.startsWith('roomFitting:')) {
        obj.matrixAutoUpdate = true;
        this.roomFittings.push(obj);
        this.roomGroup.add(obj);
      } else if (tag.startsWith('roomCurtainRail:') || tag.startsWith('roomCurtainPanel:')) {
        const parts = tag.split(':');
        const tone = parts[1] as 'navy' | 'sage';
        this.roomCurtains[tone].group.add(obj);
        if (tag.startsWith('roomCurtainPanel:')) {
          const idx = Number(parts[2] ?? '0');
          obj.matrixAutoUpdate = true;
          this.roomCurtains[tone].panels[idx] = obj;
        }
      } else {
        this.roomGroup.add(obj);
      }
    }

    // Create lightweight `#in` twin wrappers sharing base GPU geometries & materials
    for (const [poolKey, list] of propMeshesSrc) {
      const twin = new THREE.Group();
      twin.matrixAutoUpdate = false;
      twin.visible = false;
      for (const item of list) {
        const clone = new THREE.Mesh(item.mesh.geometry, item.mesh.material);
        clone.name = `${item.m.name}#in`;
        clone.renderOrder = item.mesh.renderOrder;
        clone.matrixAutoUpdate = false;
        clone.matrix.fromArray(item.m.worldMatrix);
        clone.frustumCulled = false;
        twin.add(clone);
      }
      this.roomGroup.add(twin);
      this.roomProps.set(`${poolKey}#in`, twin);
    }

    // Sync initial room transforms before pre-compiling
    this.syncRoomHierarchy();

    if (!onUrgent()) await yieldToMain();
    this.interiorReady = true;
    const prevInt = this.interiorRoot.visible;
    this.interiorRoot.visible = true;
    await this.renderer.compileAsync(this.interiorRoot, this.camera, this.scene);
    this.interiorRoot.visible = prevInt;
    sceneEdits.bump();
  }

  async warmDeferredInterior(): Promise<void> {
    // Textures and shaders are already loaded & compiled in loadInterior;
    // render a 1x1 warmup pass if not in noPost mode to bind VAOs cleanly.
    if (!this.interiorReady) return;
    const wasVis = this.interiorRoot.visible;
    this.interiorRoot.visible = true;
    this.renderer.compile(this.scene, this.camera);
    this.interiorRoot.visible = wasVis;
  }

  resize(tier: Tier, dpr: number, width: number, height: number): void {
    this.width = Math.max(1, width);
    this.height = Math.max(1, height);
    this.dpr = dpr;
    this.aspect = this.width / this.height;
    this.hasRenderedOnce = false;
    this.renderer.setPixelRatio(this.dpr);
    this.renderer.setSize(this.width, this.height, false);
    this.post?.setSize(this.width, this.height);
    this.applyTier(tier, dpr);
  }

  applyTier(tier: Tier, dpr: number): void {
    const dprChanged = this.dpr !== dpr;
    this.dpr = dpr;
    this.hasRenderedOnce = false;
    this.renderer.setPixelRatio(dpr);
    if (dprChanged && this.width > 0 && this.height > 0) {
      this.renderer.setSize(this.width, this.height, false);
      this.post?.setSize(this.width, this.height);
    }
    this.tierDensityScale = tier.name === 'high' ? 1 : tier.name === 'medium' ? 0.65 : 0;
    if (this.rain) this.rain.enabled = tier.name !== 'low';
    if (this.seasonalParticles) this.seasonalParticles.enabled = tier.name !== 'low';
    if (this.seasonalDecor) this.seasonalDecor.enabled = tier.name !== 'low';
    this.post?.applyTier(tier);
    const upscale = clamp(tier.dprCap / Math.max(0.5, dpr), 1, 2);
    this.post?.setSharpen(upscale);
    sceneEdits.bump();
  }

  setAtmosphere(target: Look, snap = false): void {
    Object.assign(this.lookTarget, target);
    if (snap) {
      Object.assign(this.look, target);
      sceneEdits.bump();
    }
  }

  setTrading(target: Trading, snap = false): void {
    Object.assign(this.tradingTarget, target);
    if (snap) {
      Object.assign(this.trading, target);
      sceneEdits.bump();
    }
  }

  setSeason(season: Season, effectsEnabled: boolean, intensity: SeasonIntensity): void {
    this.activeSeason = season;
    this.seasonEffects = effectsEnabled;
    this.seasonIntensity = intensity;
    this.seasonalParticles?.setSeason(season, effectsEnabled);
    this.seasonalDecor?.setSeason(season, effectsEnabled);
    sceneEdits.bump();
  }

  triggerSeasonalBurst(ndcX: number, ndcY: number): boolean {
    if (this.inside || !this.seasonEffects || this.activeSeason === 'normal') return false;
    const triggered = this.seasonalDecor.triggerBurstAt(ndcX, ndcY, this.camera);
    if (triggered) sceneEdits.bump();
    return triggered;
  }

  setDuskOverride(v: number | null): void {
    this.duskOverride = v;
    sceneEdits.bump();
  }

  selectRoom(code: RoomCode, instant = false): void {
    this.initialRoomCode = code;
    this.roomController?.select(code, instant);
  }

  getRoomCode(): RoomCode {
    return this.roomController?.code ?? this.initialRoomCode;
  }

  isRoomTransitioning(): boolean {
    return this.roomController?.transitioning ?? false;
  }

  isRoomWindowed(): boolean {
    return this.roomController?.current.window ?? true;
  }

  getRoomCurrentWidth(): number {
    return this.roomController?.currentWidth ?? 3.6;
  }

  getRoomBedCentre(): Vec3Like | null {
    return this.roomController?.bedCentre() ?? null;
  }

  getRoomWorldMatrix(): Float32Array {
    return this.roomController?.roomWorldMatrix ?? new Float32Array(this.manifest?.salimFrame.matrix ?? 16);
  }

  cutawayRoomFor(localPos: Vec3Like | null): void {
    this.roomController?.cutawayFor(localPos);
  }

  private syncRoomHierarchy(): void {
    if (!this.roomController) return;
    const rc = this.roomController;
    this.roomLeftWallGroup.matrix.fromArray(rc.leftWallMatrix);
    this.roomDoorGroup.matrix.fromArray(rc.doorMatrix);
    this.roomShutterGroup.matrix.fromArray(rc.shutterMatrix);
    for (const s of this.roomScaledObjs) s.matrix.fromArray(rc.scaledMatrix);

    const w = rc.currentWidth;
    const f0 = this.roomFittings[0];
    if (f0) f0.position.set(rc.lightLocalPos[0], ROOM_HEIGHT - 0.02, rc.lightLocalPos[2]);
    const f1 = this.roomFittings[1];
    if (f1) f1.position.set(rc.fillLocalPos[0], ROOM_HEIGHT - 0.02, rc.fillLocalPos[2]);

    for (const tone of ['navy', 'sage'] as const) {
      const st = rc.getCurtainState(tone);
      const ch = this.roomCurtains[tone];
      ch.group.visible = st.visible;
      if (st.visible) {
        ch.group.scale.set(st.scaleX, st.scaleY, 1);
        const [p0, p1] = ch.panels;
        if (p0) {
          p0.scale.set(st.panelScaleX, 1, 1);
          p0.position.set(0, 0, 0);
        }
        if (p1) {
          p1.scale.set(st.panelScaleX, 1, 1);
          p1.position.set(st.panel1OffsetX, 0, 0);
        }
      }
    }

    for (const item of this.roomTaggedObjs) {
      item.obj.visible = rc.isTagVisible(item.nodeTag);
    }

    for (const [poolKey, grp] of this.roomProps) {
      const t = rc.getActivePropTransform(poolKey);
      grp.visible = t.visible;
      if (t.visible) grp.matrix.fromArray(t.matrix);
    }

    // Update dynamic room SpotLight positions
    const wm = rc.roomWorldMatrix;
    for (const lh of this.indoorLights) {
      if (lh.group === 'roomSpot' && lh.light instanceof THREE.SpotLight) {
        const wp = transformPoint(wm, rc.lightLocalPos[0], rc.lightLocalPos[1], rc.lightLocalPos[2]);
        const wt = transformPoint(wm, -w / 2, 0, rc.lightLocalPos[2]);
        lh.light.position.set(wp.x, wp.y, wp.z);
        lh.target?.position.set(wt.x, wt.y, wt.z);
      } else if (lh.group === 'roomFill' && lh.light instanceof THREE.SpotLight) {
        const wp = transformPoint(wm, rc.fillLocalPos[0], rc.fillLocalPos[1], rc.fillLocalPos[2]);
        const wt = transformPoint(wm, -w / 2, 0.8, Z_FACADE - 2.2);
        lh.light.position.set(wp.x, wp.y, wp.z);
        lh.target?.position.set(wt.x, wt.y, wt.z);
      }
    }
  }

  private applyPvs(p: number): void {
    const spansMap = this.aspect >= 1 ? this.manifest.pvs.landscape : this.manifest.pvs.portrait;
    for (const entry of this.pvsMeshes) {
      const spans = spansMap[String(entry.pvsIndex)];
      if (!spans) continue;
      entry.obj.visible = seenAt(spans, p);
    }
  }

  update(
    p: number,
    dt: number,
    cam: EngineCameraState,
    tier: Tier,
    exposure: number,
    dofWeight: number,
    gradeSplit: number,
  ): void {
    // 1. Update camera & principal-point projection
    const c = this.camera;
    c.position.set(cam.position.x, cam.position.y, cam.position.z);
    c.up.set(0, 1, 0);
    c.lookAt(cam.target.x, cam.target.y, cam.target.z);
    if (Math.abs(cam.rollRad) > 1e-4) c.rotateZ(cam.rollRad);
    c.near = cam.near;
    c.far = cam.far;
    c.fov = (2 * Math.atan(this.height / (2 * cam.scaleK)) * 180) / Math.PI;
    c.aspect = this.aspect;
    const projArr = mat4PrincipalProjection(
      cam.principalX,
      cam.principalY,
      cam.scaleK,
      this.width,
      this.height,
      cam.near,
      cam.far,
      false,
    );
    c.projectionMatrix.fromArray(projArr);
    c.projectionMatrixInverse.copy(c.projectionMatrix).invert();
    c.updateMatrixWorld(true);

    // 2. Ease atmosphere & trading looks
    const ease = 1 - Math.exp(-dt / 0.9);
    for (const k of LOOK_KEYS) {
      this.look[k] += (this.lookTarget[k] - this.look[k]) * ease;
      if (Math.abs(this.lookTarget[k] - this.look[k]) < 1e-3) this.look[k] = this.lookTarget[k];
    }
    for (const k of TRADE_KEYS) {
      this.trading[k] += (this.tradingTarget[k] - this.trading[k]) * ease;
      if (Math.abs(this.tradingTarget[k] - this.trading[k]) < 1e-3) this.trading[k] = this.tradingTarget[k];
    }

    // Rebake sky PMREM once settled
    let skyCanBake = true;
    for (const k of LOOK_KEYS) {
      if (Math.abs(this.lookTarget[k] - this.look[k]) > 0.02) {
        skyCanBake = false;
        break;
      }
    }
    if (skyCanBake) {
      const l = this.look;
      const r = this.skyRead;
      if (r[0] !== l.day || r[1] !== l.night || r[2] !== l.cloud || r[3] !== l.rain || r[4] !== l.storm) {
        r[0] = l.day; r[1] = l.night; r[2] = l.cloud; r[3] = l.rain; r[4] = l.storm;
        const sig = skySignature(l);
        if (sig !== this.bakedSky) {
          this.bakedSky = sig;
          this.atmosphere.bakeEnvironment(this.renderer);
          sceneEdits.bump();
        }
      }
    }

    // 3. Aloft visibility (poles / trim when camera y > 250 m on reduced tiers)
    const aloft = tier.lodScale < 1 && c.position.y > 250;
    if (aloft !== this.aloft) {
      this.aloft = aloft;
      for (const o of this.aloftHidden) o.visible = !aloft;
    }

    // 4. Overlays (Ch 3 hotspot pin + rings, Ch 7 walk rings)
    const hotRev = ramp(p, 0.355, 0.4) * (1 - ramp(p, 0.49, 0.53));
    this.hotspotGroup.visible = hotRev > 0.002;
    if (this.hotspotGroup.visible) {
      for (const r of this.hotspotRings) {
        (r.material as THREE.MeshBasicMaterial).opacity = (r.userData.o as number) * hotRev;
      }
      (this.hotspotBeam.material as THREE.ShaderMaterial).uniforms.uOpacity.value = 0.5 * hotRev;
    }
    this.walkRings.setProgress(p);

    // 5. Dusk & global cooked shader uniforms
    const d = lerp(this.duskOverride ?? duskAt(p), this.look.duskTo, this.look.pin);
    const { day, night } = this.look;
    const lightsVal = clamp(0.2 + d * 1.35, 0, 1) * (1 - day);
    const cityVal = Math.max(night, 0.8 * ramp(d, 0.62, 0.84)) * (1 - day);
    const wetVal = Math.min(1, this.look.rain * 1.3);

    this.uniforms.uDusk.value = d;
    this.uniforms.uLights.value = lightsVal;
    this.uniforms.uCity.value = cityVal;
    this.uniforms.uWet.value = wetVal;
    this.uniforms.uTime.value += dt;

    this.tmpVec.set(cam.target.x, cam.target.y, cam.target.z);
    this.atmosphere.update(dt, c, this.tmpVec);
    this.atmosphere.setDusk(d);
    this.atmosphere.setWeather(this.look);
    this.uniforms.uSunDir.value.copy(this.atmosphere.sunDir);
    this.uniforms.uShadowStrength.value = 1 - 0.7 * Math.min(1, this.look.cloud + 0.2 * this.look.rain);

    const indoors = ramp(p, 0.556, 0.582) * (1 - ramp(p, 0.878, 0.9));
    if (this.activeSeason !== 'normal' && this.seasonEffects) {
      const mood = SEASONAL_MOOD_RGB[this.activeSeason];
      const w = mood.blend * (1 - indoors);
      if (w > 0.001) {
        this.atmosphere.fog.color.lerp(new THREE.Color(...mood.fog), w);
        this.atmosphere.hemi.color.lerp(new THREE.Color(...mood.sky), w);
        this.atmosphere.hemi.groundColor.lerp(new THREE.Color(...mood.ground), w);
      }
    }

    const belowCloud = 1 - ramp(c.position.y, CLOUD_ALT - 300, CLOUD_ALT - 50);
    this.rain.update(dt, c, this.look.rain * (1 - indoors) * belowCloud);
    const seasonScale = intensityScaleFor(this.seasonIntensity) * this.tierDensityScale;
    this.seasonalParticles.update(dt, c, (1 - indoors) * belowCloud * seasonScale);
    this.seasonalDecor.update(dt, (1 - indoors) * belowCloud, d, seasonScale);
    this.atmosphere.sun.intensity *= 1 - (0.85 + 0.15 * ramp(p, 0.72, 0.75)) * indoors;

    // 6. Environment map blend (dusk sky vs room reflection probe)
    const envIn = ramp(p, 0.574, 0.586) * (1 - ramp(p, 0.884, 0.896));
    const envOut = 1 - ramp(p, 0.562, 0.574) + ramp(p, 0.896, 0.908);
    if (envIn > 0 && this.roomEnv) {
      this.scene.environment = this.roomEnv;
      this.scene.environmentIntensity = envIn * lerp(0.46, 0.55, ramp(p, 0.758, 0.79));
    } else {
      this.scene.environment = this.atmosphere.envMap;
      this.scene.environmentIntensity *= Math.min(1, envOut);
    }

    // 7. Signage, downlights, lamp poles/pools, business windows
    const signMul = Math.max(ramp(p, 0.37, 0.43), night);
    for (const s of this.salimSigns) s.mat.emissiveIntensity = s.base * signMul;
    this.uniforms.uLevelOn.value = lerp(-1, 13, Math.max(ramp(p, 0.4, 0.465), night));
    if (p > 0.49) this.downOn = Math.min(this.downlightCount + 1, this.downOn + dt / 0.04);
    else if (p < 0.47) this.downOn = 0;
    this.uniforms.uDLOn.value = this.downOn;

    const blocksLightVal = lightsVal * Math.max(ramp(p, 0.2, 0.45), night);
    for (const rm of this.rowsSignsMats) rm.emissiveIntensity = 1.3 * blocksLightVal;
    for (const mw of this.martWingsMats) mw.emissiveIntensity = 0.35 * lightsVal;

    const lampOn = ramp(d, 0.18, 0.5);
    for (const hm of this.lampHeadMats) hm.emissiveIntensity = 6 * lampOn;
    for (const po of this.lampPoolsObjs) po.visible = lightsVal > 0.02;

    const { hotel, mart, shops } = this.trading;
    this.uniforms.windows.blocksShop.open.value = shops * OPEN_LIGHT.shops;
    this.uniforms.windows.blocksShop.dusk.value = lerp(CLOSED_DUSK, 1, shops);
    this.uniforms.windows.blocksUpper.open.value = shops * OPEN_LIGHT.upper;
    this.uniforms.windows.blocksUpper.dusk.value = lerp(1, 1, shops);
    this.uniforms.windows.salimCafe.open.value = shops * OPEN_LIGHT.shops;
    this.uniforms.windows.salimCafe.dusk.value = lerp(CLOSED_DUSK, 1, shops);
    this.uniforms.windows.salimLobby.open.value = hotel * OPEN_LIGHT.lobby;
    this.uniforms.windows.salimLobby.dusk.value = lerp(CLOSED_DUSK, 1, hotel);
    this.uniforms.windows.salimRoom.open.value = hotel * OPEN_LIGHT.rooms;
    this.uniforms.windows.salimRoom.dusk.value = lerp(1, 1, hotel);
    this.uniforms.windows.mart.open.value = mart * OPEN_LIGHT.shops;
    this.uniforms.windows.mart.dusk.value = lerp(CLOSED_DUSK, 1, mart);

    // 8. Entrance glass doors
    const doorOpen = ramp(p, 0.545, 0.572) * (1 - ramp(p, 0.9, 0.95));
    const doorEase = doorOpen * doorOpen * (3 - 2 * doorOpen);
    this.doorLGroup.rotation.y = this.manifest.doors.left.swingRad * doorEase;
    this.doorRGroup.rotation.y = this.manifest.doors.right.swingRad * doorEase;

    // 9. Interior lights, keycards, corridor, room controller
    const inLight = ramp(p, 0.52, 0.56) * (1 - ramp(p, 0.915, 0.945));
    const lobbyV = inLight * (1 - ramp(p, 0.763, 0.7766));
    const corridorV = p < 0.9 ? inLight : 0;
    const roomV = inLight;

    this.interiorRoot.visible = this.interiorReady && p > 0.47 && p < 0.96;
    if (this.interiorReady) {
      for (const lh of this.indoorLights) {
        if (lh.group === 'lobby') lh.light.intensity = lh.baseIntensity * lobbyV;
        else if (lh.group === 'corridor' || lh.group === 'stair') lh.light.intensity = lh.baseIntensity * corridorV;
        else lh.light.intensity = lh.baseIntensity * roomV;
      }
      for (const x of this.lobbyLit) x.mat.color.copy(x.base).multiplyScalar(lobbyV);
      for (const x of this.corridorLit) x.mat.color.copy(x.base).multiplyScalar(corridorV);
      for (const x of this.roomFittingLit) x.mat.color.copy(x.base).multiplyScalar(roomV);

      const fanE = smootherstep(ramp(p, 0.655, 0.7), 0, 1);
      this.keyCardPivots.forEach((kp, i) => {
        kp.pivot.rotation.y = fanE * (0.28 - i * 0.26);
        kp.pivot.position.x = kp.baseX + fanE * i * 0.012;
      });

      this.roomController.update(dt);
      this.roomController.setDoor(ramp(p, DOOR_OPEN[0], DOOR_OPEN[1]) * (1 - ramp(p, 0.95, 0.96)));
      this.roomController.openCurtainsForExit(ramp(p, 0.874, 0.89));
      const street = p < 0.56 || p > 0.905;
      this.roomController.setStreetView(street);
      this.roomController.setFar(
        street && v3DistSq(cam.position, this.roomCentrePos) > ROOM_FAR * ROOM_FAR,
      );
      this.syncRoomHierarchy();

      for (const fw of this.corridorFrontWalls) {
        fw.visible = this.roomController.corridorWallVisible;
      }
    }

    // 10. Zone visibility & PVS
    for (const [zoneName, grp] of this.zoneGroups) {
      const spans = ZONE_SEEN[zoneName];
      if (spans) grp.visible = seenAt(spans, p);
    }
    this.inside = p > 0.585 && p < 0.892;
    if (this.entranceVeil) {
      const lobbyShown = this.interiorRoot.visible && (this.zoneGroups.get('lobby')?.visible ?? false);
      this.entranceVeil.visible = !lobbyShown;
    }
    this.applyPvs(p);

    // 11. Exposure & Post parameters
    this.renderer.toneMappingExposure = exposure;
    if (this.post) {
      this.post.setDof(dofWeight, cam.focusDistance);
      this.post.setSplit(gradeSplit);
      this.post.setWeather(this.look.cloud, this.look.rain, this.look.night);
    }
  }

  render(dt: number, settled: boolean): void {
    if (settled && this.hasRenderedOnce) return;
    this.hasRenderedOnce = true;
    this.renderer.info.reset();
    if (!this.post) {
      this.renderer.render(this.scene, this.camera);
    } else {
      this.post.render(dt);
    }
  }

  getPlaceAnchor(name: string): Vec3Like | null {
    const p = this.manifest.placeAnchors[name];
    return p ? { x: p[0], y: p[1], z: p[2] } : null;
  }

  getHotspotCentroids(): Record<'hotel' | 'groceries' | 'food' | 'health' | 'services', Vec3Like> {
    const h = this.manifest.hotspotCentroids;
    return {
      hotel: { x: h.hotel[0], y: h.hotel[1], z: h.hotel[2] },
      groceries: { x: h.groceries[0], y: h.groceries[1], z: h.groceries[2] },
      food: { x: h.food[0], y: h.food[1], z: h.food[2] },
      health: { x: h.health[0], y: h.health[1], z: h.health[2] },
      services: { x: h.services[0], y: h.services[1], z: h.services[2] },
    };
  }

  getWalkRingRadii(): readonly number[] {
    return this.walkRings?.radii ?? [0, 0, 0];
  }

  getRoomSubject(p: number): Vec3Like | null {
    if (!this.interiorReady || p <= DOOR_OPEN[1] || p >= 0.9) return null;
    return this.roomController.bedCentre();
  }

  getExposureScale(): number {
    return 1 - 0.18 * this.look.day;
  }

  getLookState(): Readonly<Look> {
    return this.look;
  }

  getDownlightCount(): number {
    return this.downlightCount;
  }

  getCameraPath(): CookedCameraChapter[] {
    return this.manifest.cameraPath ?? [];
  }

  getPoints(): { hotelCentre: Vec3Like; lobbyDoor: Vec3Like; pin: Vec3Like; guestBay: Vec3Like } {
    const p = this.manifest.points;
    return {
      hotelCentre: { x: p.hotelCentre[0], y: p.hotelCentre[1], z: p.hotelCentre[2] },
      lobbyDoor: { x: p.lobbyDoor[0], y: p.lobbyDoor[1], z: p.lobbyDoor[2] },
      pin: { x: p.pin[0], y: p.pin[1], z: p.pin[2] },
      guestBay: { x: p.guestBay[0], y: p.guestBay[1], z: p.guestBay[2] },
    };
  }

  getSalimFrameMatrix(): Float32Array {
    return new Float32Array(this.manifest.salimFrame.matrix);
  }

  animating(): boolean {
    return (
      this.atmosphere?.clouds.visible ||
      this.rain?.lines.visible ||
      this.seasonalParticles?.points.visible ||
      this.seasonalDecor?.isAnimating() ||
      this.roomController?.transitioning === true
    );
  }

  hasPendingEase(p: number): boolean {
    for (const k of LOOK_KEYS) if (this.look[k] !== this.lookTarget[k]) return true;
    for (const k of TRADE_KEYS) if (this.trading[k] !== this.tradingTarget[k]) return true;
    if (this.bakedSky !== skySignature(this.look)) return true;
    if (p > 0.49 && this.downOn < this.downlightCount + 1) return true;
    return false;
  }

  settleKey(key: FrameKey): void {
    for (const k of LOOK_KEYS) key.add(this.look[k]);
    for (const k of TRADE_KEYS) key.add(this.trading[k]);
    key.add(SEASONS.indexOf(this.activeSeason)).add(this.seasonEffects ? 1 : 0).add(intensityScaleFor(this.seasonIntensity));
    key.add(this.downOn);
    key.add(this.uniforms.uDusk.value).add(this.uniforms.uLights.value).add(this.uniforms.uCity.value).add(this.uniforms.uWet.value);
    const { sun, sunDir, hemi, fog } = this.atmosphere;
    key.add(sunDir.x).add(sunDir.y).add(sunDir.z).add(sun.intensity);
    key.add(sun.color.r).add(sun.color.g).add(sun.color.b).add(hemi.intensity);
    key.add(hemi.color.r).add(hemi.color.g).add(hemi.color.b).add(hemi.groundColor.r).add(hemi.groundColor.g).add(hemi.groundColor.b);
    key.add(fog.density).add(fog.color.r).add(fog.color.g).add(fog.color.b).add(this.scene.environmentIntensity);
  }

  bench(n: number): number {
    const ctx = this.renderer.getContext();
    const renderOne = () => (this.post ? this.post.render(0.016) : this.renderer.render(this.scene, this.camera));
    renderOne();
    ctx.finish();
    const t0 = performance.now();
    for (let i = 0; i < n; i++) renderOne();
    ctx.finish();
    return (performance.now() - t0) / n;
  }

  getStats(): EngineStats {
    const info = this.renderer.info;
    return {
      backend: 'webgl2',
      calls: info.render.calls,
      triangles: info.render.triangles,
      programs: info.programs?.length ?? 0,
      textures: info.memory.textures,
    };
  }

  dispose(): void {
    this.post?.dispose();
    const geos = new Set<THREE.BufferGeometry>();
    const mats = new Set<THREE.Material>();
    this.scene.traverse((obj) => {
      const candidate = obj as THREE.Object3D & {
        geometry?: THREE.BufferGeometry;
        material?: THREE.Material | THREE.Material[];
      };
      if (candidate.geometry) geos.add(candidate.geometry);
      if (Array.isArray(candidate.material)) {
        for (const m of candidate.material) mats.add(m);
      } else if (candidate.material) {
        mats.add(candidate.material);
      }
    });
    for (const g of geos) g.dispose();
    for (const m of mats) m.dispose();
    this.atmosphere?.dispose();
    for (const bmp of this.pendingBitmaps) bmp.close();
    this.pendingBitmaps.clear();
    for (const t of this.texMap.values()) t.dispose();
    for (const t of this.transformedTexCache.values()) t.dispose();
    for (const m of this.matCache.values()) m.dispose();
    this.roomEnvRt?.dispose();
    this.roomEnvRt = null;
    this.roomEnv?.dispose();
    this.roomEnv = null;
    this.renderer.dispose();
  }
}

export { clamp, v3Dist };
export const TIER_TABLE = TIERS;
