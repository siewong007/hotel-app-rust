// Builds and owns everything in the scene, and maps the master timeline onto
// scene state (pin, dusk and night lights, weather, door, interior lights,
// culling).
import * as THREE from 'three';
import { RoomEnvironment } from 'three/examples/jsm/environments/RoomEnvironment.js';
import { Atmosphere, CLOUD_ALT } from './Sky';
import { Ground } from './Ground';
import { Roads } from './Roads';
import { FarleyBlocks } from './FarleyBlocks';
import { PLAN, SalimInnBuilding, acUnitGeometry } from './SalimInnBuilding';
import { FarleySupermarket } from './FarleySupermarket';
import { Parking } from './Parking';
import { Vegetation, treeTableRows } from './Vegetation';
import { carModelMakers, type CarModel } from './cars';
import { FarField } from './FarField';
import { Hotspots } from './Hotspots';
import { StreetLights } from './StreetLights';
import { CornerCanopy } from './CornerCanopy';
import { WalkRings } from './WalkRings';
import { Rain } from './Rain';
import { SeasonalParticles } from './SeasonalParticles';
import { SeasonalWorldDecor } from './SeasonalWorldDecor';
import { NO_WEATHER, type Look } from '../atmosphere';
import {
  intensityScaleFor,
  SEASONS,
  type Season,
  type SeasonIntensity,
} from '../atmosphere/season';
import type { Trading } from '../atmosphere/hours';
import { Lobby } from '../interiors/Lobby';
import { ReservationCounter } from '../interiors/ReservationCounter';
import { Corridor } from '../interiors/Corridor';
import { RoomBuilder } from '../interiors/RoomBuilder';
import { POINTS, SALIM_WIDTH, salimFrame, salimLocal } from './layout';
import { DOOR_OPEN, yieldToMain } from '../cooked/constants';
export { DOOR_OPEN, yieldToMain };
import type { Tier } from '../config/quality';
import { GLOBAL, type WindowLights } from './shaders';
import { setTextureLimits } from './textures';
import { bakeShadowCasters } from './ShadowCasters';
import { mergeStatic, packGroups } from './geom';
import { CULLED_LAYER, Visibility, pvsMeshes } from './Visibility';
import { coreInteriorMaterials, deferredRoomMaterials } from '../interiors/prepare';
import { ROOM_ORDER } from '../interiors/roomLayouts';
import { sceneEdits, type FrameKey } from '../experience/FrameKey';

const ramp = (p: number, a: number, b: number) => THREE.MathUtils.smoothstep(p, a, b);

/** Golden hour (0) → blue hour (1) across the film. */
const DUSK_KEYS: [number, number][] = [[0, 0.06], [0.35, 0.3], [0.48, 0.52], [0.58, 0.6], [0.9, 0.72], [1, 0.84]];
export function duskAt(p: number): number {
  for (let i = 0; i < DUSK_KEYS.length - 1; i++) {
    const [a, va] = DUSK_KEYS[i], [b, vb] = DUSK_KEYS[i + 1];
    if (p <= b) return va + (vb - va) * THREE.MathUtils.smoothstep(p, a, b);
  }
  return DUSK_KEYS[DUSK_KEYS.length - 1][1];
}

export type Step = (label: string, fraction: number) => Promise<void>;

/** Seasonal particles count scale etc. */

/** Where each part can be seen at all — measured, not guessed: perf/probe.ts
 *  `audit` renders the film with and without each part (every zoned part
 *  shown, so a span cannot hide what it is measuring), at desktop and phone
 *  framing, every 0.0025 of the timeline and from every room type's
 *  configurator view. Outside these spans a part adds draw calls and no
 *  pixels, so it is hidden (the lobby from the street, the room from the
 *  counter, the street from the stairs…). Spans carry a 0.01 margin, as the
 *  look target lags the path in playback; retake the audit after moving the
 *  camera path. Trees and cars cast live shadows, so they stay until the
 *  shadow map freezes indoors (0.6; see film.ts). */
const SEEN: Record<string, [number, number][]> = {
  ground: [[0, 0.5725], [0.79, 1]],
  roads: [[0, 0.5625], [0.79, 1]],
  'farley-blocks': [[0, 0.5725], [0.895, 1]],
  mart: [[0, 0.5325], [0.9, 1]],
  parking: [[0, 0.6], [0.8875, 1]],
  'far-field': [[0, 0.5525], [0.79, 1]],
  // (0.8 … 0.885 for the Family Room's configurator view)
  'street-lights': [[0, 0.5525], [0.8, 1]],
  trees: [[0, 0.6], [0.79, 1]],
  lobby: [[0.46, 0.765]],
  // the stair is the corridor's: seen across the lobby as the camera comes
  // in, then climbed
  corridor: [[0.5125, 0.63], [0.7225, 0.8075]],
  room: [[0.46, 0.56], [0.78, 0.97]],
};
/** (a plain loop: it runs for every zoned part every frame) */
function seenAt(spans: [number, number][], p: number): boolean {
  for (let i = 0; i < spans.length; i++) if (p >= spans[i][0] && p <= spans[i][1]) return true;
  return false;
}
const SEASONAL_MOOD: Record<Exclude<Season, 'normal'>, { fog: THREE.Color; sky: THREE.Color; ground: THREE.Color; blend: number }> = {
  christmas: {
    fog: new THREE.Color(0x162a42),
    sky: new THREE.Color(0x6da6d4),
    ground: new THREE.Color(0x28384a),
    blend: 0.16,
  },
  hari_raya: {
    fog: new THREE.Color(0x0f2a20),
    sky: new THREE.Color(0x52a882),
    ground: new THREE.Color(0x3a3220),
    blend: 0.16,
  },
  chinese_new_year: {
    fog: new THREE.Color(0x2b1216),
    sky: new THREE.Color(0xd17e58),
    ground: new THREE.Color(0x4a261e),
    blend: 0.16,
  },
  deepavali: {
    fog: new THREE.Color(0x211232),
    sky: new THREE.Color(0xa674cc),
    ground: new THREE.Color(0x4a3220),
    blend: 0.16,
  },
  new_year: {
    fog: new THREE.Color(0x111521),
    sky: new THREE.Color(0x8fa3cf),
    ground: new THREE.Color(0x3a3220),
    blend: 0.16,
  },
  merdeka: {
    fog: new THREE.Color(0x101c3a),
    sky: new THREE.Color(0x6b96e8),
    ground: new THREE.Color(0x2c3248),
    blend: 0.16,
  },
};

const LOOK_KEYS = Object.keys(NO_WEATHER) as (keyof Look)[];
/** What the sky's baked reflections depend on (World.rebakeSky). */
const skySignature = (l: Look) => [l.day, l.night, l.cloud, l.rain, l.storm].map((v) => v.toFixed(2)).join(',');
/** The window light a business keeps on while it trades, whatever hour the
 *  film shows (shaders.WindowLights): the shops and the supermarket fully lit,
 *  a share of the offices over them, the hotel's lobby always and its guest
 *  rooms partly (chapter 3's floor-by-floor switch-on brings them up to the
 *  dusk's level). Once a shop has closed, a fifth of its dusk lights stay. */
const OPEN_LIGHT = { shops: 0.8, upper: 0.45, lobby: 0.9, rooms: 0.5 };
const CLOSED_DUSK = 0.2;
const TRADE_KEYS: (keyof Trading)[] = ['hotel', 'mart', 'shops'];
/** A business's windows while it trades (`open` 0–1) at its share of light. */
function trade(l: WindowLights, open: number, level: number, closedDusk = CLOSED_DUSK): void {
  l.open.value = open * level;
  l.dusk.value = THREE.MathUtils.lerp(closedDusk, 1, open);
}
/** Beyond this (metres from the room's centre) the room seen from outside
 *  drops its en-suite and beds (RoomBuilder.setFar). */
const ROOM_FAR = 30;

/** Move a group's children, except its lights, into a new child group: hiding
 *  that one hides the meshes and leaves the lights in the scene. */
function contentOf(group: THREE.Group): THREE.Group {
  const content = new THREE.Group();
  content.name = `${group.name}-content`;
  for (const c of [...group.children]) if (!(c as THREE.Light).isLight) content.add(c);
  group.add(content);
  return content;
}

/** A slicer for work done while the film runs: call it between steps; once
 *  `budget` ms have gone since the last pause it waits for the next frame to
 *  be drawn (rAF, then a task after it), so the work fills the gaps between
 *  frames. While `urgent()` it never waits. */
export function slicer(budget: number, urgent: () => boolean): () => Promise<void> {
  let t0 = performance.now();
  return async () => {
    if (urgent() || performance.now() - t0 < budget) return;
    await new Promise<void>((r) => requestAnimationFrame(() => setTimeout(r, 0)));
    t0 = performance.now();
  };
}

const hasLight = (o: THREE.Object3D) => {
  let found = false;
  o.traverse((c) => { found ||= (c as THREE.Light).isLight === true; });
  return found;
};

function isLitMaterial(m: THREE.Material): boolean {
  return Boolean(
    (m as THREE.MeshStandardMaterial).isMeshStandardMaterial
    || (m as THREE.MeshLambertMaterial).isMeshLambertMaterial
    || (m as THREE.MeshPhongMaterial).isMeshPhongMaterial
    || (m as THREE.MeshToonMaterial).isMeshToonMaterial
    || (m as THREE.ShaderMaterial).lights === true,
  );
}

/** True when `root` contains any layer-0 mesh/object whose shader depends on scene lights. */
export function hasLitMaterial(root: THREE.Object3D): boolean {
  let found = false;
  root.traverse((o) => {
    if (found || !o.layers.isEnabled(0)) return;
    const mat = (o as THREE.Mesh).material;
    if (!mat) return;
    for (const m of Array.isArray(mat) ? mat : [mat]) {
      if (m && isLitMaterial(m)) {
        found = true;
        return;
      }
    }
  });
  return found;
}

/** Guards `renderer.compileAsync` against hangs (e.g. context loss or three's
 *  `program.isReady() === null` edge case on deleted programs). */
export function compileWithGuard(
  promise: Promise<unknown>,
  gl: Pick<WebGLRenderingContext, 'isContextLost'> & { canvas?: EventTarget },
  timeoutMs = 4000,
): Promise<void> {
  if (gl.isContextLost()) return Promise.resolve();
  return new Promise<void>((resolve) => {
    let settled = false;
    const finish = () => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      gl.canvas?.removeEventListener('webglcontextlost', finish);
      resolve();
    };
    const timer = setTimeout(finish, timeoutMs);
    gl.canvas?.addEventListener('webglcontextlost', finish, { once: true });
    promise.then(finish, finish);
  });
}

export class World {
  readonly scene = new THREE.Scene();
  atmosphere!: Atmosphere;
  ground!: Ground;
  roads!: Roads;
  blocks!: FarleyBlocks;
  salim!: SalimInnBuilding;
  mart!: FarleySupermarket;
  parking!: Parking;
  trees!: Vegetation;
  far!: FarField;
  lamps!: StreetLights;
  hotspots!: Hotspots;
  walkRings!: WalkRings;
  interior = new THREE.Group();
  /** The interior is built after the first frame (buildInterior); these are
   *  null until then. */
  lobby: Lobby | null = null;
  corridor: Corridor | null = null;
  room: RoomBuilder | null = null;
  /** True once the interior is built, compiled and warmed. */
  interiorReady = false;
  private lobbyContent: THREE.Group | null = null;
  private corridorContent: THREE.Group | null = null;
  private roomContent: THREE.Group | null = null;
  private exteriorRoots: THREE.Object3D[] = [];
  /** Parts shown only where they can be seen (SEEN). */
  private zoned: [THREE.Object3D, [number, number][]][] = [];
  /** Each mesh drawn only where it reaches the screen (Visibility.ts). */
  visibility!: Visibility;
  /** Solid meshes the camera must never touch (clip check). */
  readonly solids: THREE.Object3D[] = [];
  private inside = false;
  /** The window's shape for the visibility spans, read on resize: read in
   *  every frame, it forced the frame's style and layout pass early in each
   *  frame of a touch scroll (ui/Chapters.ts measures the story likewise). */
  private aspect = innerWidth / innerHeight;
  private roomEnv: THREE.Texture | null = null;
  private downOn = 0;
  /** Debug/calibration: force the time of day (0 golden hour … 1 blue hour). */
  duskOverride: number | null = null;
  /** The atmosphere as drawn, eased toward `lookTarget` (setAtmosphere). */
  readonly look: Look = { ...NO_WEATHER };
  private lookTarget: Look = { ...NO_WEATHER };
  /** The sky the reflections were last baked from (rebakeSky). */
  private bakedSky = '';
  /** Who is open (atmosphere/hours.ts), eased toward `tradingTarget`. */
  private readonly trading: Trading = { hotel: 1, mart: 1, shops: 1 };
  private readonly tradingTarget: Trading = { hotel: 1, mart: 1, shops: 1 };
  rain!: Rain;
  seasonalParticles!: SeasonalParticles;
  seasonalDecor!: SeasonalWorldDecor;
  private activeSeason: Season = 'normal';
  private seasonEffects = true;
  private seasonIntensity: SeasonIntensity = 'standard';
  private tierDensityScale = 1;
  /** World-y threshold below which the hero's windows are lit. */
  readonly salimLevels = { value: 99 };

  async build(renderer: THREE.WebGLRenderer, tier: Tier, step: Step): Promise<void> {
    const s = this.scene;
    addEventListener('resize', () => { this.aspect = innerWidth / innerHeight; }, { passive: true });
    if (tier.name === 'high') setTextureLimits(2048, 1024);
    else setTextureLimits(1024, 512);
    s.background = new THREE.Color(0x2b3346);
    this.atmosphere = new Atmosphere(s);
    this.atmosphere.bakeEnvironment(renderer);
    this.bakedSky = skySignature(this.look); // (rebakeSky: only for a new look)
    this.atmosphere.setShadowResolution(tier.shadowMap);
    await step('Sky and light', 0.12);

    this.ground = new Ground(Math.min(8, renderer.capabilities.getMaxAnisotropy()));
    mergeStatic(this.ground.group); // the rivers: five meshes, one material
    s.add(this.ground.group);
    await step('Ground and rivers', 0.22);

    this.roads = new Roads();
    s.add(this.roads.group);
    await step('Roads', 0.32);

    this.salim = new SalimInnBuilding(this.salimLevels);
    await yieldToMain();
    this.blocks = new FarleyBlocks(acUnitGeometry(true));
    await yieldToMain();
    this.mart = new FarleySupermarket();
    const canopy = new CornerCanopy().group;
    s.add(this.blocks.group, this.salim.group, this.mart.group, canopy);
    await step('Farley Commercial Centre', 0.46);

    this.salim.applyWash([this.ground.paved.material as THREE.MeshStandardMaterial]);
    // the car models and the trees' geometry a piece a task: each whole was a
    // 40–50 ms task here, 160–200 ms on a phone's CPU (Lighthouse ×4)
    const models: CarModel[] = [];
    for (const make of carModelMakers()) {
      models.push(make());
      await yieldToMain();
    }
    this.parking = new Parking(models);
    s.add(this.parking.group);
    await step('Car parks', 0.54);

    this.far = new FarField(tier.farDensity);
    s.add(this.far.group);
    await step('Sibu', 0.66);

    const rows: THREE.BufferGeometry[][] = [];
    for (const make of treeTableRows()) {
      rows.push(make());
      await yieldToMain();
    }
    this.trees = new Vegetation(tier.farTrees ? 1 : 0.6, this.atmosphere.sunDir.clone(), rows);
    await yieldToMain();
    this.lamps = new StreetLights();
    s.add(this.lamps.group);
    this.trees.setFarVisible(tier.farTrees);
    this.trees.setLodScale(tier.lodScale);
    this.parking.setLodScale(tier.lodScale);
    s.add(this.trees.group);
    this.aloftHidden = [this.lamps.poles, this.blocks.group.getObjectByName('rows-trim')].filter((o): o is THREE.Object3D => !!o);
    await step('Trees', 0.74);

    // every static exterior caster, merged into the shadow pass's own meshes
    s.add(bakeShadowCasters([this.blocks.group, this.salim.group, this.mart.group, canopy, this.parking.group, this.far.group, this.lamps.group, this.trees.group]));
    await yieldToMain();

    this.hotspots = new Hotspots();
    this.walkRings = new WalkRings(POINTS.lobbyDoor);
    s.add(this.hotspots.group, this.walkRings.group);
    // rain for the atmosphere: none on the low tier or under reduced motion
    // (the overcast light carries the weather there); a line set, so it is
    // outside the measured visibility (only meshes are)
    const still = typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;
    this.rain = new Rain(still ? 0 : tier.name === 'high' ? 6000 : tier.name === 'medium' ? 3500 : 0);
    s.add(this.rain.lines);
    this.seasonalParticles = new SeasonalParticles(
      still ? 0 : tier.name === 'high' ? 2400 : tier.name === 'medium' ? 1200 : 0,
    );
    s.add(this.seasonalParticles.points);
    this.seasonalDecor = new SeasonalWorldDecor(
      still ? 0 : tier.name === 'high' ? 1 : tier.name === 'medium' ? 0.65 : 0,
      (x, y, z) => salimLocal(x, y, z),
      SALIM_WIDTH,
    );
    s.add(this.seasonalDecor.group);

    // The interior's frame: built after the first frame (buildInterior), but
    // placed now, last in the scene, so its meshes come after the exterior's
    // in scene order (the order Visibility's audit measured them in).
    this.interior.position.copy(salimFrame.position);
    this.interior.rotation.copy(salimFrame.rotation);
    this.interior.name = 'interiors';
    this.interior.visible = false;
    s.add(this.interior);

    await yieldToMain();
    s.traverse((o) => { if ((o as THREE.Mesh).isMesh) packGroups(o as THREE.Mesh); });
    this.solids.push(this.blocks.group, this.salim.group, this.mart.group, this.parking.group, this.trees.group, this.far.osm);
    // names for the debug overlay and perf/ breakdowns
    const named: [THREE.Object3D, string][] = [[this.ground.group, 'ground'], [this.roads.group, 'roads'], [this.blocks.group, 'farley-blocks'], [this.mart.group, 'mart'], [canopy, 'corner-canopy'], [this.parking.group, 'parking'], [this.far.group, 'far-field'], [this.lamps.group, 'street-lights'], [this.trees.group, 'trees'], [this.hotspots.group, 'hotspots'], [this.walkRings.group, 'walk-rings']];
    for (const [o, n] of named) if (!o.name) o.name = n;
    this.zoned = named.filter(([, n]) => SEEN[n]).map(([o, n]) => [o, SEEN[n]] as [THREE.Object3D, [number, number][]]);
    this.exteriorRoots = s.children.filter((o) => o !== this.interior && !hasLight(o));
    // after every merge, so the mesh list is the one the audit measured
    this.visibility = new Visibility(pvsMeshes(s, this.pvsSkip()), 'exterior');
  }

  /** Left out of the measured visibility: the room's walls move with its
   *  type (it keeps its own zoning), and the sky dome and clouds. */
  private pvsSkip(): THREE.Object3D[] {
    return [this.atmosphere.sky, this.atmosphere.clouds, ...(this.room ? [this.room.group] : [])];
  }

  /** The lobby, corridor and showcase room (brief §4.6: "interior
   *  (lazy-loaded during chapter 2–3 in the background)"): built after the
   *  first frame in slices that fill the gaps between frames — materials and
   *  their textures one at a time (the costly part), then each part — and
   *  then compiled, uploaded and drawn once off screen the same way, so the
   *  camera never meets a first use. `urgent()` true (the camera is nearly
   *  at the door): the rest runs without waiting for frames. */
  async buildInterior(renderer: THREE.WebGLRenderer, camera: THREE.Camera, target: THREE.WebGLRenderTarget, urgent: () => boolean): Promise<void> {
    const slice = slicer(8, urgent);
    const mark = (step: string) => performance.mark(`salim:interior:${step}`); // perf/load.ts
    // interiors reflect a neutral room, not the dusk sky (brief §5)
    mark('environment');
    const pmrem = new THREE.PMREMGenerator(renderer);
    this.roomEnv = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
    pmrem.dispose();
    await slice();
    mark('materials');
    for (const make of coreInteriorMaterials()) {
      make();
      await slice();
    }
    mark('lobby');
    const counter = new ReservationCounter();
    await slice();
    const lobby = new Lobby(counter, false);
    lobby.group.position.y = PLAN.floor; // level with the raised five-foot way
    await slice();
    lobby.merge();
    await slice();
    mark('corridor');
    const corridor = new Corridor();
    await slice();
    mark('room');
    const room = new RoomBuilder('DLX');
    room.corridorFace.push(corridor.frontWall);
    await slice();
    mark('assemble');

    // Only the sun casts shadows, and indoors it is dimmed to a sliver (see
    // update); interior pieces casting into its map doubled their draw calls
    // for nothing. They still receive the building's shadows.
    const parts = new THREE.Group();
    parts.add(lobby.group, corridor.group, room.group);
    parts.traverse((o) => { if ((o as THREE.Mesh).isMesh) { o.castShadow = false; packGroups(o as THREE.Mesh); } });
    // Each part's meshes go in a child group of their own, so a part can be
    // hidden while its lights stay in the scene (see update)
    this.lobbyContent = contentOf(lobby.group);
    this.corridorContent = contentOf(corridor.group);
    this.roomContent = contentOf(room.group);
    this.interior.add(lobby.group, corridor.group, room.group);
    this.lobby = lobby;
    this.corridor = corridor;
    this.room = room;
    new THREE.Box3().setFromObject(room.group).getCenter(this.roomCentre);
    this.solids.push(lobby.group, corridor.group, room.group);
    this.zoned.push([this.lobbyContent, SEEN.lobby], [this.corridorContent, SEEN.corridor], [this.roomContent, SEEN.room]);
    this.visibility.reset();
    this.visibility = new Visibility(pvsMeshes(this.scene, this.pvsSkip()), 'full');
    await slice();

    // Priority compile & warm-up for the interior parts and facade shell so the
    // visitor sees the complete lobby, stairs, and Deluxe King room right away;
    // remaining lit exterior roots and alternate room types warm in background.
    mark('compile');
    const priorityRoots: THREE.Object3D[] = [this.lobbyContent, this.corridorContent, this.roomContent, this.salim.group];
    const pending: Promise<unknown>[] = [];
    for (const root of priorityRoots) {
      pending.push(this.compileRoot(renderer, camera, target, root, true));
      if (!urgent()) await slice();
    }
    await Promise.all(pending);
    mark('upload');
    await this.uploadTextures(renderer, 6, slice, priorityRoots);
    mark('warm');
    for (const root of priorityRoots) {
      this.warmDraw(renderer, camera, target, root, true);
      await slice();
    }
    this.interiorReady = true;
    sceneEdits.bump();
  }

  /** Background warm-up after `interiorReady` becomes true: compiles lit
   *  exterior roots for the 6-light indoor set and prebuilds/warms the
   *  remaining room configurator variants without mutating visible scene state. */
  async warmDeferredInterior(renderer: THREE.WebGLRenderer, camera: THREE.Camera, target: THREE.WebGLRenderTarget): Promise<void> {
    if (!this.room) return;
    const slice = slicer(6, () => false);
    const gl = renderer.getContext();

    // 1. Remaining lit exterior roots under the 6-light interior set
    const deferredExt = this.exteriorRoots.filter((o) => o !== this.salim.group && hasLitMaterial(o));
    for (let i = 0; i < deferredExt.length; i += 4) {
      if (gl.isContextLost()) return;
      const batch = deferredExt.slice(i, i + 4);
      await Promise.all(batch.map((root) => this.compileRoot(renderer, camera, target, root, true)));
      for (const root of batch) {
        this.warmDraw(renderer, camera, target, root, true);
        await slice();
      }
    }

    // 2. Remaining room configurator materials & variants (STDQ, SUP, FR, FS)
    for (const make of deferredRoomMaterials()) {
      make();
      await slice();
    }
    const spare: THREE.Object3D[] = [];
    for (const code of ROOM_ORDER) {
      if (code === this.room.code) continue;
      spare.push(...this.room.prebuild(code));
      await slice();
    }
    if (spare.length === 0 || gl.isContextLost()) return;
    const spareGroup = new THREE.Group();
    spareGroup.position.copy(this.room.group.position);
    spareGroup.add(...spare);
    await this.compileRoot(renderer, camera, target, spareGroup, true);
    await this.uploadTextures(renderer, 6, slice, [spareGroup]);
    this.warmDraw(renderer, camera, target, spareGroup, true);
    spareGroup.clear();
  }

  /** Compile one root's materials for the light set the film shows it under
   *  (the interior's lights in the scene or not). The film draws into the
   *  post chain's buffer (linear), not the screen (sRGB): a shader compiled
   *  for the screen is a different program and would be compiled again on
   *  first use. Roots holding lights would count them twice: pass lightless
   *  roots (the exterior's, the interior parts' content groups). */
  private compileRoot(renderer: THREE.WebGLRenderer, camera: THREE.Camera, target: THREE.WebGLRenderTarget, root: THREE.Object3D, interiorLights: boolean): Promise<void> {
    const was = this.interior.visible, raining = this.rain.lines.visible, seasonal = this.seasonalParticles.points.visible, decor = this.seasonalDecor.group.visible;
    renderer.setRenderTarget(target);
    this.interior.visible = interiorLights;
    this.rain.lines.visible = true; // compiled with the rest, though it may never fall
    this.seasonalParticles.points.visible = true;
    this.seasonalDecor.group.visible = true;
    const done = renderer.compileAsync(root, camera, this.scene);
    this.interior.visible = was;
    this.rain.lines.visible = raining;
    this.seasonalParticles.points.visible = seasonal;
    this.seasonalDecor.group.visible = decor;
    renderer.setRenderTarget(null);
    return compileWithGuard(done, renderer.getContext());
  }

  /** Before the first frame: the exterior's materials, without the interior
   *  (it is built later, with its lights; see buildInterior), a root per
   *  task — compile() does its own share of work on the main thread. */
  async precompile(renderer: THREE.WebGLRenderer, camera: THREE.Camera, target: THREE.WebGLRenderTarget): Promise<void> {
    const pending: Promise<void>[] = [];
    for (const o of this.exteriorRoots) {
      pending.push(this.compileRoot(renderer, camera, target, o, false));
      await yieldToMain();
    }
    await Promise.all(pending);
  }

  /** Upload every texture before its first frame, a few milliseconds at a
   *  time: a first use uploads (and mipmaps) it inside that frame, and the
   *  interior's first frame carried fifty of them. */
  async uploadTextures(renderer: THREE.WebGLRenderer, yieldEvery = 8, slice?: () => Promise<void>, roots: THREE.Object3D[] = [this.scene]): Promise<void> {
    const textures = new Set<THREE.Texture>();
    const add = (v: unknown) => { if ((v as THREE.Texture)?.isTexture && !(v as THREE.Texture & { isRenderTargetTexture?: boolean }).isRenderTargetTexture) textures.add(v as THREE.Texture); };
    for (const root of roots) {
      root.traverse((o) => {
        const m = (o as THREE.Mesh).material;
        for (const mat of Array.isArray(m) ? m : m ? [m] : []) {
          for (const v of Object.values(mat)) add(v);
          const u = (mat as THREE.ShaderMaterial).uniforms;
          if (u) for (const x of Object.values(u)) add(x?.value);
        }
      });
    }
    // every mipmapped texture filtered at the GPU's best anisotropy (16× on
    // an iPhone and most desktops): signage, the mural and the facade read
    // sharp at the film's grazing angles, at almost no cost
    const aniso = renderer.capabilities.getMaxAnisotropy();
    for (const t of textures) {
      const mipped = t.generateMipmaps || t.mipmaps.length > 1 || (t as THREE.CompressedTexture).isCompressedTexture;
      if (mipped && !(t as THREE.DataTexture).isDataTexture && t.anisotropy < aniso) {
        t.anisotropy = aniso;
        // already marked for upload: re-mark so the new filtering is set
        // (an image still loading is marked by its own onload)
        const img = t.image as { complete?: boolean } | null;
        if (t.version > 0 && img && img.complete !== false) t.needsUpdate = true;
      }
    }
    let t0 = performance.now();
    for (const t of textures) {
      renderer.initTexture(t); // (a texture already on the GPU is skipped)
      if (slice) await slice();
      else if (performance.now() - t0 > yieldEvery) {
        await yieldToMain();
        t0 = performance.now();
      }
    }
  }

  /** Draw one root's objects once, off screen (a 1 px scissor into the post
   *  chain's own buffer, culling off), under the given light set, and put
   *  everything back before returning — the film may be running. A mesh's
   *  first draw uploads its geometry, looks up its program's uniforms and has
   *  the GPU build its pipeline state; left to the film, that landed in the
   *  frame where the interior came into view and stalled it for half a
   *  second. */
  private warmDraw(renderer: THREE.WebGLRenderer, camera: THREE.Camera, target: THREE.WebGLRenderTarget, root: THREE.Object3D, interiorLights: boolean): void {
    const attached = !root.parent && root !== this.scene;
    if (attached) this.interior.add(root);
    const saved: [THREE.Object3D, boolean, boolean][] = [];
    this.scene.traverse((o) => saved.push([o, o.visible, o.frustumCulled]));
    const scissor = [target.scissorTest, target.scissor.clone()] as const;
    const shadows = renderer.shadowMap.autoUpdate;
    try {
      for (const o of this.exteriorRoots) o.visible = false;
      this.interior.visible = interiorLights;
      for (const c of [this.lobbyContent, this.corridorContent, this.roomContent]) if (c) c.visible = false;
      root.traverse((o) => { o.visible = true; o.frustumCulled = false; });
      for (let p = root.parent; p && p !== this.scene; p = p.parent) p.visible = true;
      camera.layers.enable(CULLED_LAYER); // meshes culled this frame are warmed too
      renderer.shadowMap.autoUpdate = false; // the map stays the film's
      target.scissorTest = true;
      target.scissor.set(0, 0, 1, 1);
      renderer.setRenderTarget(target);
      renderer.render(this.scene, camera);
      renderer.setRenderTarget(null);
    } finally {
      for (const [o, v, f] of saved) { o.visible = v; o.frustumCulled = f; }
      if (attached) this.interior.remove(root);
      target.scissorTest = scissor[0];
      target.scissor.copy(scissor[1]);
      camera.layers.disable(CULLED_LAYER);
      renderer.shadowMap.autoUpdate = shadows;
    }
  }

  /** Before the first frame: each exterior root drawn once (warmDraw). */
  async warmUp(renderer: THREE.WebGLRenderer, camera: THREE.Camera, target: THREE.WebGLRenderTarget): Promise<void> {
    for (const root of this.exteriorRoots) {
      this.warmDraw(renderer, camera, target, root, false);
      await yieldToMain();
    }
  }

  applyTier(t: Tier): void {
    this.atmosphere.setShadowResolution(t.shadowMap);
    this.rain.enabled = t.name !== 'low';
    this.seasonalParticles.enabled = t.name !== 'low';
    this.seasonalDecor.enabled = t.name !== 'low';
    this.tierDensityScale = t.name === 'high' ? 1 : t.name === 'medium' ? 0.65 : 0;
    this.trees.setFarVisible(t.farTrees && !this.inside);
    this.trees.setLodScale(t.lodScale);
    this.parking.setLodScale(t.lodScale);
    sceneEdits.bump();
  }

  /** Something on screen moves by itself: the cloud deck drifts, rain falls,
   *  a room type is changing over. No frame is settled then (film.ts). */
  animating(): boolean {
    return this.atmosphere.clouds.visible || this.rain.lines.visible || this.seasonalParticles.points.visible || this.seasonalDecor.isAnimating() || this.room?.transitioning === true;
  }

  /** True while eased world state (atmosphere look, trading hours, sky PMREM
   *  rebake, or canopy downlight ripple) is still converging. */
  hasPendingEase(p: number): boolean {
    for (const k of LOOK_KEYS) if (this.look[k] !== this.lookTarget[k]) return true;
    for (const k of TRADE_KEYS) if (this.trading[k] !== this.tradingTarget[k]) return true;
    if (this.bakedSky !== skySignature(this.look)) return true;
    if (p > 0.49 && this.downOn < this.salim.downlightCount + 1) return true;
    return false;
  }

  /** What the scene draws beyond the timeline and the camera, for a settled
   *  frame's key (experience/FrameKey.ts): the eased atmosphere and opening
   *  hours, the downlights' switch-on, the global uniforms (a debug dusk
   *  override), the lights and haze as set — not only what sets them: the
   *  sun is placed (Atmosphere.update) before the look turns it (setDusk), so
   *  it follows a new look a frame late — and, while its map is redrawn every
   *  frame (`shadowsLive`), the sun's shadow frustum, which eases toward the
   *  camera's subject. A map that is held (indoors, the low tier) draws
   *  nothing new from it. */
  settleKey(key: FrameKey, shadowsLive: boolean): void {
    for (const k of LOOK_KEYS) key.add(this.look[k]);
    for (const k of TRADE_KEYS) key.add(this.trading[k]);
    key.add(SEASONS.indexOf(this.activeSeason)).add(this.seasonEffects ? 1 : 0).add(intensityScaleFor(this.seasonIntensity));
    key.add(this.downOn).add(shadowsLive ? 1 : 0);
    key.add(GLOBAL.uDusk.value).add(GLOBAL.uLights.value).add(GLOBAL.uCity.value).add(GLOBAL.uWet.value);
    const { sun, sunDir, hemi, fog } = this.atmosphere;
    key.add(sunDir.x).add(sunDir.y).add(sunDir.z).add(sun.intensity).add(sun.shadow.intensity);
    key.add(sun.color.r).add(sun.color.g).add(sun.color.b).add(hemi.intensity);
    key.add(hemi.color.r).add(hemi.color.g).add(hemi.color.b).add(hemi.groundColor.r).add(hemi.groundColor.g).add(hemi.groundColor.b);
    key.add(fog.density).add(fog.color.r).add(fog.color.g).add(fog.color.b).add(this.scene.environmentIntensity);
    if (shadowsLive) key.add(sun.position.x).add(sun.position.y).add(sun.position.z).add(sun.shadow.camera.right);
  }

  /** Under a pixel from high above the town, and 55k triangles between them
   *  (brief §8, phones): the lamp posts (their lamps stay) and the shop rows'
   *  trim. Tiers below high leave them out above 250 m. */
  private aloftHidden: THREE.Object3D[] = [];
  private aloft = false;

  private readonly subjectAt = new THREE.Vector3();
  private readonly roomCentre = new THREE.Vector3();
  /** Depth of field's subject where it is not the camera's aim (null):
   *  from the room door to the window, the beds (CameraRig.subject). */
  subject(p: number): THREE.Vector3 | null {
    return this.room && p > DOOR_OPEN[1] && p < 0.9 ? this.room.bedCentre(this.subjectAt) : null;
  }

  /** Active hotel-wide seasonal theme, local device effects preference, and intensity tier. */
  setSeason(season: Season, effectsEnabled: boolean, intensity: SeasonIntensity = 'standard'): void {
    this.activeSeason = season;
    this.seasonEffects = effectsEnabled;
    this.seasonIntensity = intensity;
    this.seasonalParticles.setSeason(season, effectsEnabled);
    this.seasonalDecor.setSeason(season, effectsEnabled);
    sceneEdits.bump();
  }

  /** Launches a celebratory 3D firework burst when the visitor clicks the outdoor sky. */
  triggerSeasonalBurst(ndcX: number, ndcY: number, camera: THREE.Camera): boolean {
    if (this.inside || !this.seasonEffects || this.activeSeason === 'normal') return false;
    const triggered = this.seasonalDecor.triggerBurstAt(ndcX, ndcY, camera);
    if (triggered) sceneEdits.bump();
    return triggered;
  }

  /** The atmosphere to draw (atmosphere/index.ts). It is eased in over a few
   *  seconds, so weather and mode changes never cut; `snap` takes it at once
   *  (the first frame). */
  setAtmosphere(target: Look, snap = false): void {
    Object.assign(this.lookTarget, target);
    if (snap) {
      Object.assign(this.look, target);
      sceneEdits.bump();
    }
  }

  /** Who is open on Sibu's clock (atmosphere/hours.ts): eased in like the
   *  look, so a shop closing at the hour fades its windows out. */
  setTrading(target: Trading, snap = false): void {
    Object.assign(this.tradingTarget, target);
    if (snap) {
      Object.assign(this.trading, target);
      sceneEdits.bump();
    }
  }

  /** Daylight is brighter than the dusk the chapters' exposures were set for. */
  exposureScale(): number {
    return 1 - 0.18 * this.look.day;
  }

  /** Re-bakes the sky's reflections once the atmosphere has settled on a new
   *  sky: a few milliseconds, a handful of times a visit at most. True when
   *  it did (the sun may have moved: DAY lifts it). */
  rebakeSky(renderer: THREE.WebGLRenderer): boolean {
    const t = this.lookTarget, l = this.look;
    for (const k of LOOK_KEYS) if (Math.abs(t[k] - l[k]) > 0.02) return false;
    // a look at rest gives the same signature: no new string every frame
    const r = this.skyRead;
    if (r[0] === l.day && r[1] === l.night && r[2] === l.cloud && r[3] === l.rain && r[4] === l.storm) return false;
    r[0] = l.day; r[1] = l.night; r[2] = l.cloud; r[3] = l.rain; r[4] = l.storm;
    const sky = skySignature(l);
    if (sky === this.bakedSky) return false;
    this.bakedSky = sky;
    this.atmosphere.bakeEnvironment(renderer);
    sceneEdits.bump();
    return true;
  }

  /** The sky's values rebakeSky last read (skySignature's inputs). */
  private readonly skyRead = new Float64Array(5).fill(NaN);

  /** Scene state for timeline progress p. */
  update(p: number, dt: number, camera: THREE.PerspectiveCamera, focus: THREE.Vector3, tier: Tier): void {
    const ease = 1 - Math.exp(-dt / 0.9); // ~95 % in under 3 s
    // (the last 0.001 % in one step: a look at rest is exactly at rest, which
    // lets the film reuse a settled frame, experience/FrameKey.ts)
    for (const k of LOOK_KEYS) {
      this.look[k] += (this.lookTarget[k] - this.look[k]) * ease;
      if (Math.abs(this.lookTarget[k] - this.look[k]) < 1e-5) this.look[k] = this.lookTarget[k];
    }
    for (const k of TRADE_KEYS) {
      this.trading[k] += (this.tradingTarget[k] - this.trading[k]) * ease;
      if (Math.abs(this.tradingTarget[k] - this.trading[k]) < 1e-5) this.trading[k] = this.tradingTarget[k];
    }
    this.atmosphere.update(dt, camera, focus);
    this.parking.update(camera.position);
    this.trees.update(camera.position);
    const aloft = tier.lodScale < 1 && camera.position.y > 250;
    if (aloft !== this.aloft) {
      this.aloft = aloft;
      for (const o of this.aloftHidden) o.visible = !aloft;
    }

    // chapter 3: pin + rings lock on; fade as we land
    this.hotspots.setReveal(ramp(p, 0.355, 0.4) * (1 - ramp(p, 0.49, 0.53)));
    this.hotspots.update();
    // chapter 7: walking-time rings from the hotel door
    this.walkRings.setProgress(p);

    // dusk: the film runs from golden hour to blue hour, unless a manual
    // atmosphere pins the hour (DAY, SUNSET, NIGHT); then the weather on top
    const d = THREE.MathUtils.lerp(this.duskOverride ?? duskAt(p), this.look.duskTo, this.look.pin);
    const { day, night } = this.look;
    GLOBAL.uDusk.value = d;
    // practical lights follow the dusk, and stay off in DAY's sunshine
    GLOBAL.uLights.value = THREE.MathUtils.clamp(0.2 + d * 1.35, 0, 1) * (1 - day);
    // the town's windows: from deep in the blue hour (the film's last
    // chapters), and all of NIGHT
    GLOBAL.uCity.value = Math.max(night, 0.8 * ramp(d, 0.62, 0.84)) * (1 - day);
    // rain wets the roads (and they dry as the look eases out of it)
    GLOBAL.uWet.value = Math.min(1, this.look.rain * 1.3);
    GLOBAL.uTime.value += dt;
    this.atmosphere.setDusk(d);
    this.atmosphere.setWeather(this.look);
    const indoors = ramp(p, 0.556, 0.582) * (1 - ramp(p, 0.878, 0.9));
    if (this.activeSeason !== 'normal' && this.seasonEffects) {
      const mood = SEASONAL_MOOD[this.activeSeason];
      const w = mood.blend * (1 - indoors);
      if (w > 0.001) {
        this.atmosphere.fog.color.lerp(mood.fog, w);
        this.atmosphere.hemi.color.lerp(mood.sky, w);
        this.atmosphere.hemi.groundColor.lerp(mood.ground, w);
      }
    }
    // indoors the low sun through the entrance glazing drew a hard, bright
    // patch across the lobby wall; the interior is lit by its own lamps.
    // Upstairs it goes out: nothing indoors casts into its map (buildInterior)
    // and the map is held from the lobby door (film.ts), so its sliver came
    // through the room window unshadowed and lit the wardrobe's chrome pull
    // like a lamp
    // rain falls from the cloud deck down: none round the camera above it
    // (the opening looks down on the deck), thinning out as it climbs to it
    const belowCloud = 1 - ramp(camera.position.y, CLOUD_ALT - 300, CLOUD_ALT - 50);
    this.rain.update(dt, camera, this.look.rain * (1 - indoors) * belowCloud);
    const seasonScale = intensityScaleFor(this.seasonIntensity) * this.tierDensityScale;
    this.seasonalParticles.update(dt, camera, (1 - indoors) * belowCloud * seasonScale);
    this.seasonalDecor.update(dt, (1 - indoors) * belowCloud, GLOBAL.uDusk.value, seasonScale);
    this.atmosphere.sun.intensity *= 1 - (0.85 + 0.15 * ramp(p, 0.72, 0.75)) * indoors;
    // doorway (ch. 4 → 5) and window (ch. 7): the environment dips to nothing,
    // swaps between the dusk sky and the room, and comes back up
    const envIn = ramp(p, 0.574, 0.586) * (1 - ramp(p, 0.884, 0.896));
    const envOut = (1 - ramp(p, 0.562, 0.574)) + ramp(p, 0.896, 0.908);
    const sc = this.scene;
    if (envIn > 0 && this.roomEnv) {
      sc.environment = this.roomEnv;
      // the lobby keeps a little less ambient than the rooms, so its
      // downlights and scallops carry the light
      sc.environmentIntensity = envIn * THREE.MathUtils.lerp(0.46, 0.55, ramp(p, 0.758, 0.79));
    } else {
      sc.environment = this.atmosphere.envMap;
      sc.environmentIntensity *= Math.min(1, envOut);
    }
    // chapter 3: the roof sign lights up, then the windows floor by floor (at
    // NIGHT they are lit from the start)
    const sign = Math.max(ramp(p, 0.37, 0.43), night);
    this.salimLevels.value = THREE.MathUtils.lerp(-1, 13, Math.max(ramp(p, 0.4, 0.465), night));
    // chapter 4: canopy downlights switch on one after another, 40 ms apart
    if (p > 0.49) this.downOn = Math.min(this.salim.downlightCount + 1, this.downOn + dt / 0.04);
    else if (p < 0.47) this.downOn = 0;
    this.salim.setDusk(sign, this.downOn);
    this.blocks.setDusk(GLOBAL.uLights.value * Math.max(ramp(p, 0.2, 0.45), night));
    this.lamps.update(ramp(d, 0.18, 0.5));
    this.mart.setDusk(GLOBAL.uLights.value);
    // windows lit in opening hours, whatever hour the film shows
    const { hotel, mart, shops } = this.trading;
    trade(this.blocks.shopLights, shops, OPEN_LIGHT.shops);
    trade(this.blocks.upperLights, shops, OPEN_LIGHT.upper, 1); // homes upstairs light up at dusk anyway
    trade(this.salim.cafeLights, shops, OPEN_LIGHT.shops);
    trade(this.salim.lobbyLights, hotel, OPEN_LIGHT.lobby);
    trade(this.salim.roomLights, hotel, OPEN_LIGHT.rooms, 1);
    trade(this.mart.lights, mart, OPEN_LIGHT.shops);

    // chapter 4: the middle pair of glass doors swings in as we reach it
    this.salim.setDoor(ramp(p, 0.545, 0.572) * (1 - ramp(p, 0.9, 0.95)));

    // Interior lights only while we can see them. Each lit material carries
    // one compiled shader per count of lights in view, so the six interior
    // lights enter and leave the scene together, once each way (with the
    // interior, at 0.47 and 0.96; both variants are compiled before either is
    // needed: the exterior's before the first frame, the rest with the
    // interior in buildInterior). Between those points a part that drops out hides its meshes and
    // turns its lights down, but its lights stay: taking the lobby's out as
    // the camera went upstairs recompiled every shader in view — a 300 ms stall.
    const inLight = ramp(p, 0.52, 0.56) * (1 - ramp(p, 0.915, 0.945));
    this.interior.visible = this.interiorReady && p > 0.47 && p < 0.96;
    if (this.lobby && this.corridor && this.room) {
      // the lobby fades out as the camera climbs the long flight (its fill
      // reaches the stair and the corridor's back wall, so a switch would
      // show there);
      // the corridor drops out once the camera has left through the room window
      const corridorOn = p < 0.9;
      this.lobby.setLights(inLight * (1 - ramp(p, 0.763, 0.7766)));
      this.lobby.update();
      // chapter 5: the key cards fan out of their sleeve as we reach the counter
      this.lobby.counter.setFan(ramp(p, 0.655, 0.7));
      this.corridor.setLights(corridorOn ? inLight : 0);
      this.room.setLights(inLight);
      this.room.update(dt);
      // chapter 6: the door swings open as the camera reaches it; chapter 7:
      // the curtains draw back for the exit through the window
      this.room.setDoor(ramp(p, DOOR_OPEN[0], DOOR_OPEN[1]) * (1 - ramp(p, 0.95, 0.96)));
      this.room.openCurtainsForExit(ramp(p, 0.874, 0.89));
      const street = p < 0.56 || p > 0.905;
      this.room.setStreetView(street);
      this.room.setFar(street && camera.position.distanceToSquared(this.roomCentre) > ROOM_FAR * ROOM_FAR);
    }

    // culling: each part only where it can be seen, and the far trees'
    // canopy layer off while inside the block
    for (let i = 0; i < this.zoned.length; i++) this.zoned[i][0].visible = seenAt(this.zoned[i][1], p);
    // the entrance glass: the real lobby once it is drawn, the lit veil before
    this.salim.setLobbyShown(this.interior.visible && this.lobbyContent?.visible === true);
    this.visibility.update(p, this.aspect);
    const inside = p > 0.585 && p < 0.892;
    if (inside !== this.inside) {
      this.inside = inside;
      this.trees.setFarVisible(!inside && tier.farTrees);
    }

    // near/far planes follow altitude. Depth precision scales with the near
    // distance, and at h / 250 (what this was) a 4 cm step between two
    // surfaces 800 m away fell inside one depth step: paving, window panes and
    // roofs took turns with what lay behind them, flickering as the camera
    // moved. Nothing near the path stands taller than ~20 m, so from above
    // that the near plane sits at a tenth of the height left over; low down
    // and indoors it stays at 0.15 m (the path's closest approach is 0.32 m,
    // Debug.ts clip check). perf/near.ts checks it against the depth the
    // camera actually sees along the whole path.
    const h = Math.max(0.5, camera.position.y);
    const near = THREE.MathUtils.clamp((h - 20) * 0.1, 0.15, 500);
    const far = THREE.MathUtils.clamp(2600 + h * 26, 2600, 52000);
    if (Math.abs(camera.near - near) > 1e-3 || Math.abs(camera.far - far) > 1) {
      camera.near = near;
      camera.far = far;
      camera.updateProjectionMatrix();
    }
  }
}
