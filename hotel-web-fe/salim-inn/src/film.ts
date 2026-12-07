// Salim Inn · From Skyview to Stay — the film (loaded by main.ts once the
// poster has painted). One pinned canvas, HTML chapters above it; smoothed
// scroll → one master timeline → camera rig + scene state + DOM.
import { filmViewport } from './experience/viewport';
import Lenis from 'lenis';
import { Timeline, CHAPTERS, chapterAt } from './experience/Timeline';
import { DemandLoop } from './experience/DemandLoop';
import { Preloader, nextFrame, resolvePreloaderLabel } from './experience/Preloader';
import { detectTier, FpsGovernor, higherTier, lowerTier, planCalibrationStep } from './experience/Quality';
import { FrameKey, sceneEdits } from './experience/FrameKey';
import { DPR_FLOOR_HIDPI, MOBILE_DPR_CAP, TIERS, isMobileLike, type Tier } from './config/quality';
import type { RoomCode } from './config/site';
import { copy } from './content';
import { roomLayouts } from './interiors/roomLayouts';
import { ROOM_VIEWS, viewToWorldLite } from './interiors/roomViewsData';
import { dishes, neighbourhoodTitle, places, type Place } from './data/neighbourhood';
import { atmosphere, type Mode, type Sky } from './atmosphere';
import { seasonController, type Season } from './atmosphere/season';
import { seasonalAudio } from './atmosphere/seasonalAudio';
import { tradingAt, type Trading } from './atmosphere/hours';
import { DOOR_OPEN, LOOK_CONSTANTS, yieldToMain } from './cooked/constants';
import { CameraRigLite } from './cooked/CameraRigLite';
import {
  clamp,
  damp,
  mat4CameraWorld,
  mat4Invert,
  mat4Multiply,
  mat4PrincipalProjection,
  smoothstep,
  transformPoint,
} from './math/math';
import { Chapters } from './ui/Chapters';
import { Configurator, type ConfiguratorRoomTarget } from './ui/Configurator';
import { BookingPanel } from './ui/BookingPanel';
import { Neighbourhood } from './ui/Neighbourhood';
import { startFallback } from './ui/Fallback';
import { wireBookingCtas } from './ui/StickyCta';
import type { FilmEngine } from './engine/FilmEngine';
import type { CookedManifest } from './cooked/types';

const SKIES: readonly Sky[] = ['clear', 'partly', 'overcast', 'fog', 'lightRain', 'rain', 'heavyRain', 'thunder', 'other'];
const ORDER_RANK: Record<Tier['name'], number> = { high: 0, medium: 1, low: 2 };

const params = new URLSearchParams(location.search);
const DEBUG = params.has('debug');
const NO_POST = params.get('post') === '0';
const NO_GOVERNOR = params.get('governor') === '0';
const SETTLE = params.get('settle') !== '0' && !NO_POST;
const FORCED_QUALITY = params.has('quality') || params.has('dpr');

const rawForcedDpr = import.meta.env.DEV ? Number(params.get('dpr')) || 0 : 0;
const FORCE_DPR = rawForcedDpr > 0 ? Math.min(Math.max(rawForcedDpr, 0.5), 3) : 0;

const dofWeight = (p: number) =>
  smoothstep(p, 0.635, 0.665) * (1 - smoothstep(p, 0.725, 0.745))
  + smoothstep(p, 0.81, 0.83) * (1 - smoothstep(p, 0.865, 0.88));

const gradeSplit = (p: number) =>
  1 - 0.8 * smoothstep(p, 0.565, 0.585) * (1 - smoothstep(p, DOOR_OPEN[0], DOOR_OPEN[1] + 0.012));

const REDUCED = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
const FORCE_FALLBACK = params.get('fallback') === '1';
const PREVIEW_PLACES = DEBUG && params.get('places') === 'all';
if (params.get('ui') === '0') document.documentElement.classList.add('no-ui');

function webglAvailable(): boolean {
  try {
    const c = document.createElement('canvas');
    const gl = c.getContext('webgl2');
    if (!gl) return false;
    gl.getExtension('WEBGL_lose_context')?.loseContext();
    return true;
  } catch {
    return false;
  }
}

function computeDpr(tier: Tier, maxDpr: number): number {
  const cap = Math.min(tier.dprCap, isMobileLike() ? MOBILE_DPR_CAP : tier.dprCap);
  return FORCE_DPR || Math.min(window.devicePixelRatio || 1, cap, maxDpr);
}

let toStill: ((why: string) => void) | null = null;

async function boot(): Promise<void> {
  const pre = new Preloader();
  const chapters = new Chapters();
  pre.set(0.05, copy.preloader.phases.charting);
  await yieldToMain();

  const el = (id: string) => document.getElementById(id)!;
  const placeList = places({ includeUnverified: PREVIEW_PLACES });
  const dishList = dishes({ includeUnverified: PREVIEW_PLACES });
  const panel = new BookingPanel(el('book'));

  let nb: Neighbourhood | null = null;
  const initNeighbourhoodFromCoords = (
    door: { x: number; y: number; z: number },
    hotel: { x: number; y: number; z: number },
    anchorOf: (p: Place) => { x: number; y: number; z: number } | null,
  ) => {
    if (nb) return nb;
    nb = new Neighbourhood(
      placeList,
      { ch2: el('nb-ch2'), ch7: el('nb-ch7'), ch2Title: el('chapter-2-title') },
      {
        door,
        hotel,
        anchorOf,
        titleFor: PREVIEW_PLACES ? (list) => neighbourhoodTitle(list, copy.neighbourhood) : undefined,
      },
      dishList,
    );
    return nb;
  };

  const still = (why: string) => {
    void (async () => {
      try {
        const res = await fetch('/salim-inn/cooked/manifest.json');
        if (res.ok) {
          const m = (await res.json()) as CookedManifest;
          initNeighbourhoodFromCoords(
            { x: m.points.lobbyDoor[0], y: m.points.lobbyDoor[1], z: m.points.lobbyDoor[2] },
            { x: m.points.pin[0], y: m.points.pin[1], z: m.points.pin[2] },
            (p) => {
              const a = m.placeAnchors[p.name];
              return a ? { x: a[0], y: a[1], z: a[2] } : null;
            },
          );
        }
      } catch {
        // Fallback continues cleanly even without manifest
      }
    })();
    startFallback(chapters, (code) => panel.preselect(code, true));
    wireBookingCtas(
      (room) => {
        if (room) panel.preselect(room, true);
        el('book').scrollIntoView({ behavior: REDUCED ? 'auto' : 'smooth', block: 'center' });
        panel.focus();
        panel.seen();
      },
      () => panel.read().room,
    );
    document.documentElement.dataset.still = why;
    pre.done();
  };
  toStill = still;

  const memory = (navigator as Navigator & { deviceMemory?: number }).deviceMemory;
  const conn = (navigator as unknown as { connection?: { saveData?: boolean; effectiveType?: string } }).connection;
  const engineParam = params.get('engine');
  const wantCssTier6 =
    engineParam === 'css' ||
    (!engineParam && (Boolean(conn?.saveData) || conn?.effectiveType === '2g' || conn?.effectiveType === 'slow-2g'));

  if (wantCssTier6) {
    const { startTier6Compositor } = await import('./ui/Tier6Compositor');
    startTier6Compositor(chapters, (code) => panel.preselect(code, true));
    wireBookingCtas(
      (room) => {
        if (room) panel.preselect(room, true);
        el('book').scrollIntoView({ behavior: REDUCED ? 'auto' : 'smooth', block: 'center' });
        panel.focus();
        panel.seen();
      },
      () => panel.read().room,
    );
    document.documentElement.dataset.backend = 'css';
    pre.done();
    return;
  }

  if (FORCE_FALLBACK || !webglAvailable() || (memory !== undefined && memory <= 1)) {
    still(FORCE_FALLBACK ? 'url' : !webglAvailable() ? 'no-webgl2' : 'low-memory');
    return;
  }

  const { tier: detected, gpu, reason, blocked } = await detectTier();
  if (blocked) {
    still('gpu-blocklisted');
    return;
  }

  let tier: Tier = detected;
  let maxDpr = Infinity;
  let dpr = computeDpr(tier, maxDpr);
  let view = filmViewport();
  let canvas = document.getElementById('scene') as HTMLCanvasElement;
  const timeline = new Timeline();

  // Dynamic engine routing: Cinema (?engine=cinema | low+WebCodecs+WebGPU) -> WebGPU Worker -> Main WebGPU -> WebGL2 -> poster
  let engine: FilmEngine | null = null;
  const forceWebgl = engineParam === 'webgl';
  const forceSplat = engineParam === 'splat';
  const forceCinema = engineParam === 'cinema';
  const wantCinemaAuto =
    !engineParam &&
    tier.name === 'low' &&
    typeof VideoDecoder !== 'undefined';
  const forceMainGpu = params.get('worker') === '0';
  const replaceCanvas = () => {
    const fresh = canvas.cloneNode(false) as HTMLCanvasElement;
    canvas.parentNode?.replaceChild(fresh, canvas);
    canvas = fresh;
  };
  const onEngineStep = async (label: string, f: number) => {
    performance.mark(`salim:build:${label}`);
    pre.set(0.06 + f * 0.82, resolvePreloaderLabel(label, copy));
  };
  if (!forceWebgl && typeof navigator !== 'undefined' && 'gpu' in navigator) {
    if (forceSplat) {
      try {
        const { SplatEngine } = await import('./engine/splat/SplatEngine');
        const splatEngine = new SplatEngine();
        await splatEngine.init(canvas, tier, dpr, view.w, view.h, onEngineStep);
        engine = splatEngine;
      } catch (splatErr) {
        console.warn('[salim-inn] Splat engine init failed, falling back to WebGPU:', splatErr);
        replaceCanvas();
      }
    }
    if (!engine && (forceCinema || wantCinemaAuto)) {
      try {
        const { CinemaEngine } = await import('./engine/cinema/CinemaEngine');
        const cinEngine = new CinemaEngine();
        await cinEngine.init(canvas, tier, dpr, view.w, view.h, onEngineStep);
        engine = cinEngine;
      } catch (cinErr) {
        console.warn('[salim-inn] Cinema engine init failed, falling back to WebGPU:', cinErr);
        replaceCanvas();
      }
    }
    if (!engine && !forceMainGpu && typeof Worker !== 'undefined' && typeof canvas.transferControlToOffscreen === 'function') {
      try {
        const { WebGpuWorkerEngine } = await import('./engine/webgpu/WebGpuWorkerEngine');
        const workerEngine = new WebGpuWorkerEngine();
        await workerEngine.init(canvas, tier, dpr, view.w, view.h, onEngineStep);
        engine = workerEngine;
      } catch (workerErr) {
        console.warn('[salim-inn] WebGPU Worker init failed, falling back to main thread:', workerErr);
        // transferControlToOffscreen locks the original canvas; replace before main-thread attach
        replaceCanvas();
      }
    }
    if (!engine) {
      try {
        const { WebGpuEngine } = await import('./engine/webgpu/WebGpuEngine');
        const gpuEngine = new WebGpuEngine();
        await gpuEngine.init(canvas, tier, dpr, view.w, view.h, onEngineStep);
        engine = gpuEngine;
      } catch (gpuErr) {
        console.warn('[salim-inn] WebGPU init failed, falling back to WebGL2:', gpuErr);
        // Replace canvas because getContext('webgpu') locks canvas against getContext('webgl2')
        replaceCanvas();
      }
    }
  }

  if (!engine) {
    const { WebGlEngine } = await import('./engine/webgl/WebGlEngine');
    const glEngine = new WebGlEngine();
    performance.mark('salim:build-start');
    await glEngine.init(canvas, tier, dpr, view.w, view.h, onEngineStep);
    engine = glEngine;
  }
  const activeEngine: FilmEngine = engine;
  void activeEngine;

  const pts = engine.getPoints();
  const neighbourhood = initNeighbourhoodFromCoords(
    pts.lobbyDoor,
    pts.pin,
    (p) => engine.getPlaceAnchor(p.name),
  );

  const cameraPath = engine.getCameraPath();
  const rig = new CameraRigLite(cameraPath);
  rig.setViewport(view.w, view.h);

  let cfg: Configurator | null = null;
  let demand: DemandLoop | null = null;

  const lenis = new Lenis({
    lerp: REDUCED ? 1 : 0.085,
    smoothWheel: !REDUCED,
    wheelMultiplier: 0.9,
    touchMultiplier: 1.2,
  });

  const progressFromScroll = () => {
    const y = lenis.animatedScroll - chapters.storyTop;
    return Math.min(1, Math.max(0, y / chapters.scrollLength));
  };
  const scrollForProgress = (p: number) => chapters.storyTop + p * chapters.scrollLength;

  const ease = (t: number) => 1 - Math.pow(1 - t, 4);
  chapters.onJump = (p) => lenis.scrollTo(scrollForProgress(p), { duration: 2.4, easing: ease, immediate: REDUCED });
  const c8 = CHAPTERS[CHAPTERS.length - 1];

  const playBtn = document.getElementById('play') as HTMLButtonElement;
  let playing = false;
  const setPlaying = (v: boolean) => {
    playing = v;
    playBtn.textContent = v ? copy.nav.pause : timeline.progress > 0.99 ? copy.nav.replay : copy.nav.play;
    playBtn.setAttribute('aria-pressed', String(v));
  };
  const pause = () => {
    lenis.stop();
    lenis.start();
    setPlaying(false);
  };
  playBtn.addEventListener('click', () => {
    if (playing) {
      pause();
      return;
    }
    const from = timeline.progress > 0.99 ? 0 : timeline.progress;
    if (from === 0) lenis.scrollTo(scrollForProgress(0), { immediate: true });
    setPlaying(true);
    lenis.scrollTo(scrollForProgress(1), {
      duration: 60 * (1 - from),
      easing: (t) => t,
      lock: false,
      onComplete: () => setPlaying(false),
    });
  });
  window.addEventListener('wheel', () => playing && setPlaying(false), { passive: true });
  window.addEventListener(
    'touchstart',
    (e) => {
      if (playing && !playBtn.contains(e.target as Node)) pause();
    },
    { passive: true },
  );

  const onResize = () => {
    const next = filmViewport();
    if (next.w === view.w && next.h === view.h) return;
    view = next;
    dpr = computeDpr(tier, maxDpr);
    engine.resize(tier, dpr, view.w, view.h);
    rig.setViewport(view.w, view.h);
    chapters.layout();
    lenis.resize();
    demand?.wake();
  };
  window.addEventListener('resize', onResize, { passive: true });

  const governor = new FpsGovernor(tier);
  const applyTier = (t: Tier) => {
    tier = t;
    dpr = computeDpr(tier, maxDpr);
    engine.resize(tier, dpr, view.w, view.h);
  };
  const startTier = (): Tier => governorStart.tier;
  const governorStart = { tier, dpr };
  const dprFloor = () => ((window.devicePixelRatio || 1) >= 2 ? DPR_FLOOR_HIDPI : 1);
  const setDpr = (d: number) => {
    maxDpr = d;
    dpr = computeDpr(tier, maxDpr);
    engine.resize(tier, dpr, view.w, view.h);
  };
  const setTierLive = (t: Tier) => {
    tier = t;
    governor.tier = t;
    dpr = computeDpr(tier, maxDpr);
    engine.applyTier(tier, dpr);
  };
  const quarterDown = (d: number) => Math.round((d - 0.25) * 4) / 4;
  governor.onSlow = (dire) => {
    const floor = dprFloor();
    if (dpr > floor + 1e-3) { setDpr(Math.max(floor, quarterDown(dpr))); return true; }
    if (tier.name === 'high') { setTierLive(TIERS.medium); return true; }
    if (!dire) return false;
    const down = lowerTier(tier);
    if (down) { setTierLive(down); return true; }
    if (dpr > 1 + 1e-3) { setDpr(Math.max(1, quarterDown(dpr))); return true; }
    return false;
  };
  governor.onFast = () => {
    const floor = dprFloor();
    if (dpr < floor - 1e-3) { setDpr(Math.min(floor, dpr + 0.25)); return true; }
    const up = higherTier(tier);
    if (up && ORDER_RANK[up.name] >= ORDER_RANK[startTier().name]) { setTierLive(up); return true; }
    if (dpr < governorStart.dpr - 1e-3) { setDpr(Math.min(governorStart.dpr, dpr + 0.25)); return true; }
    return false;
  };

  const lookAs = DEBUG ? params.get('wxlook') : null;
  if (lookAs && SKIES.includes(lookAs as Sky)) atmosphere.lookAs = lookAs as Sky;
  engine.setAtmosphere(atmosphere.look(), true);

  const hoursAs = DEBUG ? params.get('hours') : null;
  const trading = (now: number): Trading =>
    hoursAs === 'open'
      ? { hotel: 1, mart: 1, shops: 1 }
      : hoursAs === 'closed'
        ? { hotel: 1, mart: 0, shops: 0 }
        : tradingAt(now);
  engine.setTrading(trading(Date.now()), true);
  atmosphere.subscribe((s) => {
    engine.setAtmosphere(s.look);
    engine.setTrading(trading(s.now));
    demand?.wake();
  });
  engine.setSeason(seasonController.season, seasonController.effectsEnabled, seasonController.intensity);
  seasonalAudio.sync(seasonController.season, seasonController.effectsEnabled && seasonController.audioEnabled);
  seasonController.subscribe((s) => {
    engine.setSeason(s.season, s.effectsEnabled, s.intensity);
    seasonalAudio.sync(s.season, s.effectsEnabled && s.audioEnabled);
    demand?.wake();
  });

  const stateAt = (p: number) => {
    timeline.set(p);
    rig.snap();
    rig.subject = engine.getRoomSubject(p);
    const out = rig.update(p, 1 / 60);
    const h = Math.max(0.5, out.pos.y);
    const near = clamp((h - 20) * 0.1, 0.15, 500);
    const far = clamp(2600 + h * 26, 2600, 52000);
    const exp = timeline.exposure() * engine.getExposureScale();
    engine.update(
      p,
      1 / 60,
      {
        position: out.pos,
        target: out.target,
        rollRad: out.rollRad,
        principalX: out.principalX,
        principalY: out.principalY,
        scaleK: out.scaleK,
        near,
        far,
        focusDistance: out.focusDistance,
      },
      tier,
      exp,
      dofWeight(p),
      gradeSplit(p),
    );
  };

  pre.set(0.90, copy.preloader.phases.tuning);
  const calibration: string[] = [];
  const CAL_KEY = 'salim-inn:quality:v6';
  const calId = `${engine.backend}|${gpu}|${reason}|${window.devicePixelRatio}|${innerWidth >= 760 ? 'wide' : 'narrow'}`;
  const applyCalibrated = (name: Tier['name'], nextDpr: number) => {
    while (tier.name !== name && lowerTier(tier)) applyTier(lowerTier(tier)!);
    if (nextDpr < dpr) setDpr(nextDpr);
  };
  let stored: { id: string; tier: Tier['name']; dpr: number } | null = null;
  try { stored = JSON.parse(localStorage.getItem(CAL_KEY) ?? 'null'); } catch { stored = null; }
  if (!FORCED_QUALITY && stored?.id === calId) {
    applyCalibrated(stored.tier, stored.dpr);
    calibration.push(`kept ${stored.tier}@${stored.dpr}`);
  } else if (!FORCED_QUALITY) {
    const budget = isMobileLike() ? 14 : 11;
    const timeAt = async (p: number) => {
      stateAt(p);
      if (engine.benchWall) {
        await engine.benchWall(2);
        const r = await engine.benchWall(4);
        return r.gpuWallMs;
      }
      engine.bench(2);
      await nextFrame();
      const ms = engine.bench(4);
      await nextFrame();
      return ms;
    };
    for (let step = 0; step < 4; step++) {
      const ms = Math.max(await timeAt(0.26), await timeAt(0.94));
      calibration.push(`${tier.name}@${dpr.toFixed(2)} ${ms.toFixed(1)} ms`);
      const decision = planCalibrationStep({ tier, dpr, floor: dprFloor(), budget, estMs: ms });
      if (decision.action === 'keep') break;
      if (decision.action === 'dpr') {
        setDpr(decision.nextDpr);
        calibration.push(`dpr ${dpr.toFixed(2)}`);
        break;
      }
      applyTier(decision.nextTier);
      await nextFrame();
    }
    try { localStorage.setItem(CAL_KEY, JSON.stringify({ id: calId, tier: tier.name, dpr })); } catch { /* ignore */ }
  }
  governor.tier = tier;
  governorStart.tier = tier;
  governorStart.dpr = dpr;
  stateAt(0);
  performance.mark('salim:ui');

  let booking = false;
  let held = 1;
  let cutting = false;
  let last = performance.now();
  let interiorLoaded = false;
  const frameCalls = { calls: 0, triangles: 0, programs: 0, textures: 0, gpuMs: undefined as number | undefined };
  const key = new FrameKey();
  const frames = { drawn: 0, settled: 0 };
  const interiorHint = document.createElement('div');
  interiorHint.className = 'interior-loading';
  interiorHint.setAttribute('role', 'status');
  interiorHint.setAttribute('aria-live', 'polite');
  const svgNs = 'http://www.w3.org/2000/svg';
  const hintIcon = document.createElementNS(svgNs, 'svg');
  hintIcon.setAttribute('viewBox', '0 0 64 64');
  hintIcon.setAttribute('width', '16');
  hintIcon.setAttribute('height', '16');
  hintIcon.setAttribute('aria-hidden', 'true');
  const hintRoof = document.createElementNS(svgNs, 'path');
  hintRoof.setAttribute('d', 'M10 34 32 16l22 18');
  hintRoof.setAttribute('fill', 'none');
  hintRoof.setAttribute('stroke', 'currentColor');
  hintRoof.setAttribute('stroke-width', '5');
  hintRoof.setAttribute('stroke-linecap', 'round');
  hintRoof.setAttribute('stroke-linejoin', 'round');
  const hintBase = document.createElementNS(svgNs, 'path');
  hintBase.setAttribute('d', 'M14 48h36');
  hintBase.setAttribute('fill', 'none');
  hintBase.setAttribute('stroke', 'currentColor');
  hintBase.setAttribute('stroke-width', '4.5');
  hintBase.setAttribute('stroke-linecap', 'round');
  hintIcon.append(hintRoof, hintBase);
  const hintText = document.createElement('span');
  hintText.className = 'interior-loading__text';
  hintText.textContent = copy.preloader.interiorLoading;
  interiorHint.append(hintIcon, hintText);
  document.body.appendChild(interiorHint);
  canvas.addEventListener('webglcontextrestored', () => sceneEdits.bump());

  let downX = 0;
  let downY = 0;
  let downTime = 0;
  canvas.addEventListener('pointerdown', (e) => {
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    downX = e.clientX;
    downY = e.clientY;
    downTime = performance.now();
  });
  canvas.addEventListener('pointerup', (e) => {
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    if (REDUCED || seasonController.season === 'normal' || !seasonController.effectsEnabled) return;
    const dx = e.clientX - downX;
    const dy = e.clientY - downY;
    if (dx * dx + dy * dy > 36 || performance.now() - downTime > 500) return;
    const rect = canvas.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    const ndcX = ((e.clientX - rect.left) / rect.width) * 2 - 1;
    const ndcY = -(((e.clientY - rect.top) / rect.height) * 2 - 1);
    if (ndcY <= 0.15) return;
    if (engine.triggerSeasonalBurst(ndcX, ndcY)) {
      seasonalAudio.playBurst(seasonController.season);
    }
  });

  let filmPast = false;
  let ticks = 0;
  let camP = 0;
  let camPrimed = false;
  const CAM_DAMP = 14;
  const mobileCta = document.getElementById('mobile-cta');
  let ctaShown: boolean | null = null;
  const viewProjScratch = new Float32Array(16);

  const tick = (now = performance.now()): boolean => {
    ticks++;
    const dt = Math.min(0.1, (now - last) / 1000);
    last = now;
    lenis.raf(now);

    const past = lenis.animatedScroll >= chapters.storyTop + chapters.storyHeight - 2;
    if (past !== filmPast) {
      filmPast = past;
      document.documentElement.classList.toggle('film-past', past);
    }
    if (past) return ticks < 2 || Boolean(lenis.isScrolling) || playing;

    const pScroll = progressFromScroll();
    const reading = chapterAt(pScroll);
    chapters.setActive(reading.id);
    if (document.documentElement.dataset.chapter !== String(reading.id)) {
      document.documentElement.dataset.chapter = String(reading.id);
    }
    const lookState = engine.getLookState();
    const lookTag = lookState.day > 0.5 ? 'day' : lookState.night > 0.5 ? 'night' : lookState.cloud > 0.5 ? 'grey' : 'dusk';
    if (document.documentElement.dataset.look !== lookTag) {
      document.documentElement.dataset.look = lookTag;
    }
    if ((pScroll < 0.95) !== ctaShown) {
      ctaShown = pScroll < 0.95;
      mobileCta?.classList.toggle('is-visible', ctaShown);
    }
    if ((reading.id === 8) !== booking) {
      booking = reading.id === 8;
      document.documentElement.classList.toggle('is-booking', booking);
      if (booking) panel.seen();
    }

    let p = pScroll;
    if (REDUCED) {
      if (reading.id !== held && !cutting) {
        cutting = true;
        canvas.classList.add('is-cut');
        window.setTimeout(() => {
          held = chapterAt(progressFromScroll()).id;
          rig.snap();
          canvas.classList.remove('is-cut');
          cutting = false;
        }, 200);
      }
      p = CHAPTERS.find((c) => c.id === held)!.settle;
    }

    if (REDUCED || !camPrimed) camP = p;
    else camP = damp(camP, p, CAM_DAMP, dt);
    if (Math.abs(camP - p) < 1e-5) camP = p;
    camPrimed = true;
    p = camP;
    timeline.set(p);

    const cfgW = cfg && interiorLoaded
      ? smoothstep(p, 0.815, 0.835) * (1 - smoothstep(p, 0.872, 0.884))
      : 0;
    if (cfg && interiorLoaded) {
      cfg.setActive(cfgW > 0.02);
      cfg.update(dt);
      if (p > 0.874 && !engine.isRoomWindowed() && !engine.isRoomTransitioning()) {
        cfg.select(cfg.lastWindowed);
      }
    }
    rig.view = cfg && interiorLoaded && cfgW > 0
      ? cfg.worldView(engine.getRoomWorldMatrix(), view.w, view.h)
      : null;
    rig.viewWeight = cfgW;

    if (document.documentElement.dataset.tier !== tier.name) {
      document.documentElement.dataset.tier = tier.name;
    }

    const idle = REDUCED ? 0 : smoothstep(p, 0.965, 1);
    rig.subject = engine.getRoomSubject(p);
    const camOut = rig.update(p, dt, idle);

    const h = Math.max(0.5, camOut.pos.y);
    const near = clamp((h - 20) * 0.1, 0.15, 500);
    const far = clamp(2600 + h * 26, 2600, 52000);
    const exp = timeline.exposure() * engine.getExposureScale();
    const dofW = dofWeight(p);
    const gSplit = gradeSplit(p);

    engine.update(
      p,
      dt,
      {
        position: camOut.pos,
        target: camOut.target,
        rollRad: camOut.rollRad,
        principalX: camOut.principalX,
        principalY: camOut.principalY,
        scaleK: camOut.scaleK,
        near,
        far,
        focusDistance: camOut.focusDistance,
      },
      tier,
      exp,
      dofW,
      gSplit,
    );

    const camWorld = mat4CameraWorld(camOut.pos, camOut.target, camOut.rollRad);
    const camView = mat4Invert(camWorld);
    const camProj = mat4PrincipalProjection(
      camOut.principalX,
      camOut.principalY,
      camOut.scaleK,
      view.w,
      view.h,
      near,
      far,
      false,
    );
    mat4Multiply(camProj, camView, viewProjScratch);
    neighbourhood.update(viewProjScratch, p, view.w, view.h, {
      centre: pts.lobbyDoor,
      radii: engine.getWalkRingRadii(),
      look: rig.lookTarget,
    });

    key.begin()
      .addAll(camWorld)
      .addAll(camProj)
      .add(p)
      .add(dofW > 0.001 && tier.dof ? camOut.focusDistance : -1)
      .add(exp)
      .add(view.w)
      .add(view.h)
      .add(dpr)
      .add(sceneEdits.count);
    engine.settleKey(key);

    const settled = SETTLE && !engine.animating() && key.matches();
    const loadingInterior = !interiorLoaded && p > 0.48 && p < 0.94;
    if (loadingInterior) document.documentElement.dataset.interior = 'loading';
    else if (document.documentElement.dataset.interior) delete document.documentElement.dataset.interior;

    engine.render(dt, settled);
    const stats = engine.getStats();
    if (settled) frames.settled++;
    else {
      key.commit();
      frames.drawn++;
      frameCalls.calls = stats.calls;
      frameCalls.triangles = stats.triangles;
      frameCalls.programs = stats.programs;
      frameCalls.textures = stats.textures;
      frameCalls.gpuMs = stats.gpuMs;
    }

    if (!NO_GOVERNOR && !settled) governor.frame(dt);

    const idleNow = ticks >= 2
      && settled
      && !playing
      && !cutting
      && !lenis.isScrolling
      && Math.abs(camP - pScroll) < 1e-5
      && !engine.animating()
      && !engine.hasPendingEase(p)
      && (!cfg || !cfg.isTransitioning)
      && idle === 0;
    return !idleNow;
  };

  demand = new DemandLoop({
    settleFrames: 2,
    onWake: () => { last = performance.now(); },
    onTick: (now) => tick(now),
  });
  const wake = () => demand?.wake();
  lenis.on('scroll', wake);
  sceneEdits.onBump(wake);
  for (const ev of ['scroll', 'wheel', 'touchstart', 'touchmove', 'keydown', 'focus'] as const) {
    window.addEventListener(ev, wake, { passive: true });
  }
  canvas.addEventListener('pointerdown', wake, { passive: true });
  canvas.addEventListener('pointerup', wake, { passive: true });
  chapters.onJump = (p) => {
    wake();
    lenis.scrollTo(scrollForProgress(p), { duration: 2.4, easing: ease, immediate: REDUCED });
  };
  wireBookingCtas(
    (room?: RoomCode) => {
      wake();
      panel.preselect(room ?? engine.getRoomCode() ?? 'DLX', !!room);
      lenis.scrollTo(scrollForProgress(c8.settle), {
        duration: 3.2,
        easing: ease,
        immediate: REDUCED,
        onComplete: () => panel.focus(),
      });
      if (REDUCED) panel.focus();
    },
    () => engine.getRoomCode() ?? 'DLX',
  );
  playBtn.addEventListener('click', wake);
  performance.mark('salim:loop');
  demand.wake();

  while (ticks < 2) await nextFrame();
  canvas.classList.add('is-live');
  performance.mark('salim:first-frame');
  pre.done();

  if (progressFromScroll() <= 0.08) {
    await new Promise<void>((resolve) => {
      const events = ['scroll', 'wheel', 'touchstart', 'pointerdown', 'keydown'] as const;
      let idleId: number | null = null;
      let fallbackTimer: number | null = null;
      const go = () => {
        if (idleId !== null && typeof window.cancelIdleCallback === 'function') {
          window.cancelIdleCallback(idleId);
        }
        if (fallbackTimer !== null) window.clearTimeout(fallbackTimer);
        for (const e of events) window.removeEventListener(e, go);
        resolve();
      };
      for (const e of events) window.addEventListener(e, go, { passive: true });
      const conn = (navigator as unknown as {
        connection?: { saveData?: boolean; effectiveType?: string };
      }).connection;
      const allowIdlePrefetch = !conn?.saveData && (!conn?.effectiveType || conn.effectiveType === '4g');
      if (allowIdlePrefetch) {
        if (typeof window.requestIdleCallback === 'function') {
          idleId = window.requestIdleCallback(go, { timeout: 1200 });
        } else {
          fallbackTimer = window.setTimeout(go, 1200);
        }
      }
    });
  }

  governor.hold(true);
  try {
    await engine.loadInterior(() => timeline.progress > 0.35 || progressFromScroll() > 0.35);
    interiorLoaded = true;
  } finally {
    governor.hold(false);
    if (interiorLoaded) {
      delete document.documentElement.dataset.interior;
      interiorHint.remove();
    }
  }
  performance.mark('salim:interior');

  const roomLayoutsMap = roomLayouts();
  const roomTarget: ConfiguratorRoomTarget = {
    get code() { return engine!.getRoomCode(); },
    get current() { return roomLayoutsMap[engine!.getRoomCode()]; },
    layouts: roomLayoutsMap,
    get transitioning() { return engine!.isRoomTransitioning(); },
    onChange: null,
    select(code, instant) {
      engine!.selectRoom(code, instant);
      this.onChange?.(code);
    },
    cutawayFor(local) {
      engine!.cutawayRoomFor(local);
    },
  };

  const configuratorHost = document.getElementById('configurator')!;
  configuratorHost.addEventListener('click', wake);
  const configurator = new Configurator(roomTarget, configuratorHost);
  configurator.onPick = (code) => {
    wake();
    panel.preselect(code);
  };
  cfg = configurator;
  void engine.warmDeferredInterior().catch((err) => {
    console.error('[salim-inn] deferred interior warmup failed', err);
  });

  (window as unknown as Record<string, unknown>).__salim = {
    goto: async (p: number, framesToWait = 45) => {
      wake();
      lenis.scrollTo(scrollForProgress(p), { immediate: true, force: true });
      camP = p;
      camPrimed = false;
      rig.snap();
      for (let i = 0; i < framesToWait; i++) await nextFrame();
      return {
        progress: timeline.progress,
        chapter: timeline.chapter.id,
        calls: frameCalls.calls,
        triangles: frameCalls.triangles,
        backend: engine.backend,
      };
    },
    info: () => ({
      backend: engine.backend,
      tier: tier.name,
      gpu,
      reason,
      calibration: calibration.join(' → '),
      dpr,
      progress: timeline.progress,
      ...frameCalls,
      frames: { ...frames },
      idle: !(demand?.isRunning ?? false),
      ticks: demand?.ticks ?? ticks,
      sleeps: demand?.sleeps ?? 0,
    }),
    bench: (n = 24) => engine.bench(n),
    benchWall: (n = 24) => engine.benchWall ? engine.benchWall(n) : Promise.resolve({ cpuMs: engine.bench(n), gpuWallMs: engine.bench(n) }),
    calibration,
    play: (seconds = 60) =>
      new Promise<void>((resolve) => {
        wake();
        lenis.scrollTo(scrollForProgress(0), { immediate: true, force: true });
        rig.snap();
        lenis.scrollTo(scrollForProgress(1), {
          duration: seconds,
          easing: (t) => t,
          force: true,
          onComplete: () => resolve(),
        });
      }),
    ...(DEBUG
      ? {
          engine,
          rig,
          stepDown: () => {
            wake();
            const t = lowerTier(tier);
            if (t) setTierLive(t);
            return tier.name;
          },
          setCameraLocal: async (pos: number[], target: number[], fov: number, nFrames = 20) => {
            wake();
            const m = engine.getSalimFrameMatrix();
            rig.override = {
              pos: transformPoint(m, pos[0], pos[1], pos[2]),
              target: transformPoint(m, target[0], target[1], target[2]),
              fov,
              noShift: true,
            };
            for (let i = 0; i < nFrames; i++) await nextFrame();
          },
          clearCamera: () => {
            wake();
            rig.override = null;
          },
          pAtPoint: (c: number, k: number) => {
            let idx = 0;
            for (const ch of cameraPath) {
              if (ch.id === c) {
                idx += k;
                break;
              }
              idx += ch.points.length;
            }
            const t = idx / (rig.posCurve.points.length - 1);
            const def = CHAPTERS.find((d) => d.id === c)!;
            let best = def.p0;
            let bd = Infinity;
            for (let i = 0; i <= 4000; i++) {
              const p = def.p0 + ((def.p1 - def.p0) * i) / 4000;
              const d = Math.abs(rig.paramAt(p) - t);
              if (d < bd) {
                bd = d;
                best = p;
              }
            }
            return best;
          },
          setDusk: (d: number | null) => {
            wake();
            engine.setDuskOverride(d);
          },
          atmo: (mode: string) => {
            wake();
            const m = mode.toLowerCase();
            atmosphere.setMode((m === 'live' || m === 'auto' ? 'auto' : m) as Mode);
            engine.setAtmosphere(atmosphere.look(), true);
          },
          season: (s: string, fx = true) => {
            wake();
            engine.setSeason(s as Season, fx, seasonController.intensity);
          },
          room: (code: string, instant = true) => {
            wake();
            if (instant) configurator.jump(code as RoomCode);
            else configurator.select(code as RoomCode);
          },
          roomShot: async (code: string, nFrames = 50) => {
            wake();
            configurator.jump(code as RoomCode);
            const v = ROOM_VIEWS[code as keyof typeof ROOM_VIEWS];
            const w = viewToWorldLite(v, engine.getRoomWorldMatrix());
            rig.override = { pos: w.pos, target: w.target, fov: v.vfov, noShift: true, roll: v.roll };
            for (let i = 0; i < nFrames; i++) await nextFrame();
            return { fov: v.vfov, roll: v.roll };
          },
          configurator,
          look: LOOK_CONSTANTS,
          chapters: CHAPTERS,
        }
      : {}),
    ready: true,
  };
}

boot().catch((err) => {
  console.error(err);
  if (toStill) toStill('error');
  else document.getElementById('preloader')?.classList.add('is-revealing', 'is-done');
});
