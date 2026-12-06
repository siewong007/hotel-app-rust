// 3D facade festival lights, catenary garlands, hanging lanterns/icicles/diyas,
// and high-sky willow fireworks mounted in Salim Inn world space.
// Uses ONLY THREE.Points and THREE.LineSegments (zero THREE.Mesh) so
// Visibility.ts pvsMeshes() stays bit-identical to the baked PVS signature.
import * as THREE from 'three';
import type { Season } from '../atmosphere/season';
import { DIM, FLOOR_Y } from '../config/dimensions';

const LIGHT_VERT = /* glsl */ `
  attribute float aPhase;
  attribute float aRole; // 0 = canopy bulb, 1 = parapet/crest, 2 = hanging ornament drop, 3 = doorway/diya/hilal
  uniform float uTime;
  uniform float uScale;
  uniform float uSeasonIdx; // 0 xmas, 1 raya, 2 cny, 3 deepavali
  varying float vPhase;
  varying float vRole;
  varying float vTwinkle;
  void main() {
    vec3 p = position;
    if (aRole > 1.5 && aRole < 2.5) {
      p.x += sin(uTime * 1.45 + aPhase * 6.2831) * 0.06;
      p.y += cos(uTime * 1.1 + aPhase * 6.2831) * 0.025;
    }
    vec4 view = modelViewMatrix * vec4(p, 1.0);
    gl_Position = projectionMatrix * view;
    float baseSize = aRole > 1.5 && aRole < 2.5 ? (uSeasonIdx > 1.5 && uSeasonIdx < 2.5 ? 86.0 : 48.0)
                   : aRole > 2.5 ? 58.0
                   : 38.0;
    vPhase = aPhase;
    vRole = aRole;
    vTwinkle = 0.68 + 0.32 * sin(uTime * 2.6 + aPhase * 6.2831);
    gl_PointSize = clamp((baseSize * uScale) / max(1.0, -view.z), 2.5, 36.0);
  }`;

const LIGHT_FRAG = /* glsl */ `
  uniform vec3 uColorA;
  uniform vec3 uColorB;
  uniform vec3 uColorC;
  uniform float uIntensity;
  uniform float uSeasonIdx;
  varying float vPhase;
  varying float vRole;
  varying float vTwinkle;
  void main() {
    vec2 uv = (gl_PointCoord - vec2(0.5)) * 2.0;
    float r = length(uv);
    if (r > 1.0) discard;

    // Role 3 doorway diyas only belong in Deepavali (seasonIdx == 3).
    if (vRole > 2.5 && (uSeasonIdx < 2.5 || uSeasonIdx > 3.5)) discard;

    vec3 col = mod(floor(vPhase * 12.0), 3.0) < 0.5 ? uColorA
             : mod(floor(vPhase * 12.0), 3.0) < 1.5 ? uColorB
             : uColorC;

    float core = exp(-r * r * 10.0);
    float halo = exp(-r * r * 3.1) * 0.65;
    float shape = core + halo;
    col = mix(col, vec3(1.0, 0.98, 0.92), core * 0.72);

    // Role 2 hanging canopy motifs styled per festival
    if (vRole > 1.5 && vRole < 2.5) {
      if (uSeasonIdx < 0.5) {
        // Christmas: frosted crystal icicle drops beneath canopy
        float icicle = smoothstep(0.42, 0.0, abs(uv.x) + max(0.0, -uv.y) * 0.44);
        shape = max(icicle, halo * 0.75);
      } else if (uSeasonIdx < 1.5) {
        // Hari Raya: soft geometric pelita diamond glow
        float diamond = smoothstep(0.75, 0.18, abs(uv.x) * 1.15 + abs(uv.y) * 0.85);
        shape = max(diamond, halo * 0.75);
      } else if (uSeasonIdx < 2.5) {
        // CNY hanging lanterns: crimson silk lantern globes with warm candle heart
        float body = smoothstep(0.95, 0.52, length(vec2(uv.x * 1.15, uv.y * 0.85)));
        float cap = step(0.68, abs(uv.y)) * smoothstep(0.6, 0.2, abs(uv.x));
        col = mix(vec3(0.92, 0.14, 0.18), vec3(0.98, 0.82, 0.42), cap + smoothstep(0.36, 0.0, r) * 0.8);
        shape = max(body, halo * 0.85);
      } else if (uSeasonIdx > 3.5 && uSeasonIdx < 4.5) {
        // New Year: champagne crystal drop
        float drop = smoothstep(0.62, 0.08, length(vec2(uv.x * 1.4, uv.y * 0.95)));
        shape = max(drop, halo * 0.8);
      } else if (uSeasonIdx > 4.5) {
        // Merdeka: subtle gold star pendant
        float star = pow(max(0.0, cos(atan(uv.y, uv.x) * 3.5)), 6.0) * smoothstep(1.0, 0.15, r);
        shape = max(core + star * 0.7, halo * 0.7);
      }
    }

    gl_FragColor = vec4(col * (0.95 + 0.55 * vTwinkle), min(1.0, uIntensity * shape * (0.68 + 0.32 * vTwinkle)));
    #include <colorspace_fragment>
  }`;

const FIREWORK_VERT = /* glsl */ `
  attribute vec3 aDir;
  attribute vec4 aMeta; // burstIndex (0..3), radialFactor (0..1), colorSlot (0..1), tailStep (0..3 encoded in 0..1)
  uniform float uTime;
  uniform float uScale;
  uniform vec3 uBurstCenters[4];
  uniform vec4 uBurstTimeOffsets;
  varying float vAlpha;
  varying float vColorSlot;
  varying float vTailFade;
  void main() {
    float cycleLen = 6.6;
    float idx = aMeta.x;
    int slot = int(clamp(idx, 0.0, 3.0));
    float offset = slot == 0 ? uBurstTimeOffsets.x : slot == 1 ? uBurstTimeOffsets.y : slot == 2 ? uBurstTimeOffsets.z : uBurstTimeOffsets.w;
    float localT = mod(uTime + idx * 1.65 + offset, cycleLen);
    float burstStart = 1.05;
    vec3 center = uBurstCenters[slot];

    float tailStep = floor(aMeta.w * 3.99); // 0 = bright head, 1..3 = willow trail samples
    float tailLag = tailStep * 0.052;
    vTailFade = 1.0 - tailStep * 0.24;

    vec3 worldPos;
    float alpha = 0.0;
    float size = 0.0;

    if (localT < burstStart) {
      // Rising glowing ascent spark
      if (aMeta.z < 0.28) {
        float climb = max(0.0, (localT - tailLag) / burstStart);
        worldPos = center - vec3(0.0, (1.0 - climb * climb) * 24.0, 0.0);
        alpha = 0.88 * vTailFade;
        size = 56.0 * vTailFade;
      } else {
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        gl_PointSize = 0.0;
        vAlpha = 0.0;
        vColorSlot = 0.0;
        return;
      }
    } else {
      float age = localT - burstStart - tailLag;
      float duration = 2.85;
      if (age <= 0.0 || age > duration) {
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        gl_PointSize = 0.0;
        vAlpha = 0.0;
        vColorSlot = 0.0;
        return;
      }
      float prog = age / duration;
      float expand = (1.0 - pow(1.0 - min(1.0, prog * 1.4), 2.5)) * (8.5 + 8.0 * aMeta.y);
      float gravityDrop = 4.2 * age * age;
      worldPos = center + aDir * expand + vec3(0.0, -gravityDrop, 0.0);
      float twinkle = 0.65 + 0.35 * sin(uTime * 19.0 + aMeta.y * 28.0);
      alpha = smoothstep(0.0, 0.07, prog) * (1.0 - smoothstep(0.42, 1.0, prog)) * twinkle * vTailFade;
      size = mix(72.0, 24.0, prog) * vTailFade;
    }

    vec4 view = modelViewMatrix * vec4(worldPos, 1.0);
    gl_Position = projectionMatrix * view;
    vAlpha = alpha;
    vColorSlot = aMeta.z;
    gl_PointSize = clamp((size * uScale) / max(4.0, -view.z), 1.5, 16.0);
  }`;

const FIREWORK_FRAG = /* glsl */ `
  uniform vec3 uFwA;
  uniform vec3 uFwB;
  uniform vec3 uFwC;
  uniform float uFwIntensity;
  varying float vAlpha;
  varying float vColorSlot;
  varying float vTailFade;
  void main() {
    if (vAlpha <= 0.01) discard;
    vec2 uv = (gl_PointCoord - vec2(0.5)) * 2.0;
    float r = length(uv);
    if (r > 1.0) discard;
    float core = exp(-r * r * 4.8);
    vec3 col = vColorSlot < 0.34 ? uFwA : (vColorSlot < 0.68 ? uFwB : uFwC);
    col = mix(col, vec3(1.0, 0.96, 0.86), vTailFade * 0.45 * core);
    gl_FragColor = vec4(col * 1.4, vAlpha * core * uFwIntensity);
    #include <colorspace_fragment>
  }`;

const AMBIENCE_VERT = /* glsl */ `
  attribute vec4 aSeed; // x spread, y height, z depth, phase
  uniform float uTime;
  uniform float uScale;
  uniform float uMode; // 0 aurora curtain (christmas), 1 rising lanterns
  varying float vAlpha;
  varying float vMix;
  void main() {
    float t = uTime;
    vec3 p = position;
    float alpha = 0.0;
    float size = 60.0;
    if (uMode < 0.5) {
      // Drifting translucent aurora curtain particles high over sky
      p.x += sin(t * 0.25 + aSeed.w * 6.2831 + aSeed.z * 2.0) * 6.5;
      p.y += sin(t * 0.35 + aSeed.x * 6.2831) * 3.2;
      alpha = (0.35 + 0.35 * sin(t * 0.9 + aSeed.w * 6.2831)) * 0.42;
      size = 180.0;
    } else {
      // Rising luminous sky lanterns wrapping sky band
      float wrapY = mod(aSeed.y * 56.0 + t * (0.9 + 0.4 * aSeed.z), 56.0) + 12.0;
      p.y = wrapY;
      p.x += sin(t * 0.42 + aSeed.w * 6.2831) * 2.2;
      float heightFade = smoothstep(12.0, 20.0, wrapY) * (1.0 - smoothstep(54.0, 68.0, wrapY));
      alpha = heightFade * (0.65 + 0.35 * sin(t * 2.4 + aSeed.w * 6.2831)) * 0.78;
      size = 76.0;
    }
    vec4 view = modelViewMatrix * vec4(p, 1.0);
    gl_Position = projectionMatrix * view;
    vAlpha = alpha;
    vMix = aSeed.x;
    gl_PointSize = clamp((size * uScale) / max(8.0, -view.z), 3.0, 34.0);
  }`;

const AMBIENCE_FRAG = /* glsl */ `
  uniform vec3 uAmbA;
  uniform vec3 uAmbB;
  uniform float uAmbIntensity;
  varying float vAlpha;
  varying float vMix;
  void main() {
    if (vAlpha <= 0.01) discard;
    vec2 uv = (gl_PointCoord - vec2(0.5)) * 2.0;
    float r = length(uv);
    if (r > 1.0) discard;
    float halo = exp(-r * r * 2.6);
    float core = exp(-r * r * 9.0) * 0.55;
    vec3 col = mix(uAmbA, uAmbB, vMix);
    gl_FragColor = vec4(col, vAlpha * (halo + core) * uAmbIntensity);
    #include <colorspace_fragment>
  }`;

interface DecorPreset {
  seasonIdx: number;
  cableColor: number;
  lightA: number;
  lightB: number;
  lightC: number;
  ambA: number;
  ambB: number;
  ambMode: number;
  ambIntensity: number;
  fwA: number;
  fwB: number;
  fwC: number;
  fwIntensity: number;
}

const DECOR_PRESETS: Record<Exclude<Season, 'normal'>, DecorPreset> = {
  christmas: {
    seasonIdx: 0,
    cableColor: 0x22543d,
    lightA: 0xfff2c6,
    lightB: 0xbfe7fc,
    lightC: 0xe8bd6b,
    ambA: 0x5be3c8,
    ambB: 0x7ac8ff,
    ambMode: 0,
    ambIntensity: 0.42,
    fwA: 0xd4f1ff,
    fwB: 0xf7d88a,
    fwC: 0xffffff,
    fwIntensity: 0.78,
  },
  hari_raya: {
    seasonIdx: 1,
    cableColor: 0x4ca87d,
    lightA: 0x62e3a6,
    lightB: 0xf4d37c,
    lightC: 0xfff5d6,
    ambA: 0xf4cf75,
    ambB: 0x62e3a6,
    ambMode: 1,
    ambIntensity: 0.85,
    fwA: 0x5ce3a4,
    fwB: 0xf5d27a,
    fwC: 0xe6fff2,
    fwIntensity: 0.88,
  },
  chinese_new_year: {
    seasonIdx: 2,
    cableColor: 0xc83238,
    lightA: 0xff545c,
    lightB: 0xffd262,
    lightC: 0xff9a4d,
    ambA: 0xff7048,
    ambB: 0xffd262,
    ambMode: 1,
    ambIntensity: 0.92,
    fwA: 0xff5258,
    fwB: 0xffd564,
    fwC: 0xffa04f,
    fwIntensity: 0.96,
  },
  deepavali: {
    seasonIdx: 3,
    cableColor: 0xc47d2a,
    lightA: 0xffb84d,
    lightB: 0xd88cf7,
    lightC: 0xffe8a3,
    ambA: 0xffb84d,
    ambB: 0xd88cf7,
    ambMode: 1,
    ambIntensity: 0.88,
    fwA: 0xffb84d,
    fwB: 0xd88cf7,
    fwC: 0xff7096,
    fwIntensity: 0.94,
  },
  new_year: {
    seasonIdx: 4,
    cableColor: 0xd9b572,
    lightA: 0xfff4cf,
    lightB: 0xe2be68,
    lightC: 0x9bb2e0,
    ambA: 0xe2be68,
    ambB: 0x9bb2e0,
    ambMode: 0,
    ambIntensity: 0.52,
    fwA: 0xfff4cf,
    fwB: 0xe2be68,
    fwC: 0x9bb2e0,
    fwIntensity: 1.0,
  },
  merdeka: {
    seasonIdx: 5,
    cableColor: 0x2455b8,
    lightA: 0xf0c24b,
    lightB: 0x80aeff,
    lightC: 0xef5a68,
    ambA: 0xf0c24b,
    ambB: 0x80aeff,
    ambMode: 1,
    ambIntensity: 0.82,
    fwA: 0xf0c24b,
    fwB: 0x80aeff,
    fwC: 0xef5a68,
    fwIntensity: 0.94,
  },
};

function pushCatenaryPoint(
  out: number[],
  x: number,
  y: number,
  z: number,
  toWorld: (x: number, y: number, z: number) => THREE.Vector3,
) {
  const w = toWorld(x, y, z);
  out.push(w.x, w.y, w.z);
}

export class SeasonalWorldDecor {
  readonly group = new THREE.Group();
  enabled = true;
  private cablesMat: THREE.LineBasicMaterial;
  private facadeLightsMat: THREE.ShaderMaterial;
  private fireworksMat: THREE.ShaderMaterial;
  private skyAmbienceMat: THREE.ShaderMaterial;
  private cables: THREE.LineSegments;
  private facadeLights: THREE.Points;
  private fireworks: THREE.Points;
  private skyAmbience: THREE.Points;
  private active = false;
  private densityScale: number;
  private nextBurstSlot = 0;
  private baseFwIntensity = 0.85;
  private baseAmbIntensity = 0.42;

  constructor(
    densityScale = 1,
    toWorld: (x: number, y: number, z: number) => THREE.Vector3 = (x, y, z) => new THREE.Vector3(x, y, z),
    facadeWidth: number = DIM.salim.length,
  ) {
    this.densityScale = densityScale;
    this.group.name = 'seasonal-world-decor';
    this.group.visible = false;

    const cablePts: number[] = [];
    const canopyY = DIM.canopyHeight + 0.85;
    const canopyZ = DIM.canopyProjection + 0.06;
    const bayCount = 4;
    const baySpan = (facadeWidth - 0.8) / bayCount;
    for (let b = 0; b < bayCount; b++) {
      const x0 = 0.4 + b * baySpan;
      const segs = 10;
      for (let s = 0; s < segs; s++) {
        const u0 = s / segs;
        const u1 = (s + 1) / segs;
        const sag0 = Math.sin(u0 * Math.PI) * 0.42;
        const sag1 = Math.sin(u1 * Math.PI) * 0.42;
        pushCatenaryPoint(cablePts, x0 + u0 * baySpan, canopyY - sag0, canopyZ, toWorld);
        pushCatenaryPoint(cablePts, x0 + u1 * baySpan, canopyY - sag1, canopyZ, toWorld);
      }
    }
    const paraY = FLOOR_Y.parapetTop - 0.25;
    const paraZ = 0.26;
    for (let s = 0; s < 16; s++) {
      const u0 = s / 16;
      const u1 = (s + 1) / 16;
      const sag0 = Math.sin(u0 * Math.PI * 4) * 0.12;
      const sag1 = Math.sin(u1 * Math.PI * 4) * 0.12;
      pushCatenaryPoint(cablePts, 0.5 + u0 * (facadeWidth - 1.0), paraY - Math.abs(sag0), paraZ, toWorld);
      pushCatenaryPoint(cablePts, 0.5 + u1 * (facadeWidth - 1.0), paraY - Math.abs(sag1), paraZ, toWorld);
    }

    const cableGeom = new THREE.BufferGeometry();
    cableGeom.setAttribute('position', new THREE.Float32BufferAttribute(cablePts, 3));
    this.cablesMat = new THREE.LineBasicMaterial({
      color: 0xe8bd6b,
      transparent: true,
      opacity: 0.72,
    });
    this.cables = new THREE.LineSegments(cableGeom, this.cablesMat);
    this.cables.name = 'seasonal-garland-cables';
    this.cables.frustumCulled = false;

    const lightPositions: number[] = [];
    const lightPhases: number[] = [];
    const lightRoles: number[] = [];

    const addFacadePoint = (lx: number, ly: number, lz: number, phase: number, role: number) => {
      const w = toWorld(lx, ly, lz);
      lightPositions.push(w.x, w.y, w.z);
      lightPhases.push(phase);
      lightRoles.push(role);
    };

    const canopyBulbs = Math.max(12, Math.round(36 * Math.max(0.5, densityScale)));
    for (let i = 0; i < canopyBulbs; i++) {
      const u = i / (canopyBulbs - 1);
      const bx = 0.5 + u * (facadeWidth - 1.0);
      const bayU = ((bx - 0.4) % baySpan) / baySpan;
      const sag = Math.sin(Math.max(0, Math.min(1, bayU)) * Math.PI) * 0.42;
      addFacadePoint(bx, canopyY - sag, canopyZ + 0.04, (i * 0.17) % 1, 0);
    }

    const paraBulbs = 24;
    for (let i = 0; i < paraBulbs; i++) {
      const u = i / (paraBulbs - 1);
      addFacadePoint(0.6 + u * (facadeWidth - 1.2), paraY, paraZ + 0.06, (i * 0.23) % 1, 1);
    }

    const hangingCount = 9;
    for (let i = 0; i < hangingCount; i++) {
      const hx = 1.4 + (i / (hangingCount - 1)) * (facadeWidth - 2.8);
      addFacadePoint(hx, DIM.canopyHeight - 0.42, DIM.canopyProjection - 0.1, (i * 0.31) % 1, 2);
    }

    const diyaXs = [2.2, 4.1, 6.4, 9.85, 11.4, 13.8, 16.5, 19.6];
    diyaXs.forEach((dx, i) => {
      addFacadePoint(dx, 0.88, -0.1, (i * 0.29) % 1, 3);
    });

    const lightGeom = new THREE.BufferGeometry();
    lightGeom.setAttribute('position', new THREE.Float32BufferAttribute(lightPositions, 3));
    lightGeom.setAttribute('aPhase', new THREE.Float32BufferAttribute(lightPhases, 1));
    lightGeom.setAttribute('aRole', new THREE.Float32BufferAttribute(lightRoles, 1));

    this.facadeLightsMat = new THREE.ShaderMaterial({
      vertexShader: LIGHT_VERT,
      fragmentShader: LIGHT_FRAG,
      transparent: true,
      depthWrite: false,
      fog: false,
      blending: THREE.AdditiveBlending,
      uniforms: {
        uTime: { value: 0 },
        uScale: { value: 1 },
        uSeasonIdx: { value: 0 },
        uIntensity: { value: 0.92 },
        uColorA: { value: new THREE.Color(0xfff2c6) },
        uColorB: { value: new THREE.Color(0xbfe7fc) },
        uColorC: { value: new THREE.Color(0xe8bd6b) },
      },
    });
    this.facadeLights = new THREE.Points(lightGeom, this.facadeLightsMat);
    this.facadeLights.name = 'seasonal-facade-lights';
    this.facadeLights.frustumCulled = false;
    this.facadeLights.renderOrder = 9;

    // 4-step willow-trail spark chains per firework ray
    const raysPerBurst = densityScale <= 0 ? 0 : Math.round(52 * densityScale);
    const tailSteps = 4;
    const totalFw = raysPerBurst * tailSteps * 4;
    const fwPos = new Float32Array(totalFw * 3);
    const fwDirs = new Float32Array(totalFw * 3);
    const fwMeta = new Float32Array(totalFw * 4);
    let seedState = 917;
    const rnd = () => ((seedState = (seedState * 16807) % 2147483647) - 1) / 2147483646;

    for (let b = 0; b < 4; b++) {
      for (let r = 0; r < raysPerBurst; r++) {
        const theta = rnd() * Math.PI * 2;
        const phi = Math.acos(2 * rnd() - 1);
        const dx = Math.sin(phi) * Math.cos(theta);
        const dy = Math.cos(phi);
        const dz = Math.sin(phi) * Math.sin(theta);
        const radial = 0.5 + rnd() * 0.5;
        const colorSlot = rnd();

        for (let t = 0; t < tailSteps; t++) {
          const idx = (b * raysPerBurst + r) * tailSteps + t;
          fwDirs[idx * 3] = dx;
          fwDirs[idx * 3 + 1] = dy;
          fwDirs[idx * 3 + 2] = dz;

          fwMeta[idx * 4] = b;
          fwMeta[idx * 4 + 1] = radial;
          fwMeta[idx * 4 + 2] = colorSlot;
          fwMeta[idx * 4 + 3] = t / tailSteps;
        }
      }
    }

    const burstCenters = [
      toWorld(-12, 34, -26),
      toWorld(8, 42, -32),
      toWorld(24, 36, -24),
      toWorld(36, 40, -30),
    ];

    const fwGeom = new THREE.BufferGeometry();
    fwGeom.setAttribute('position', new THREE.BufferAttribute(fwPos, 3));
    fwGeom.setAttribute('aDir', new THREE.BufferAttribute(fwDirs, 3));
    fwGeom.setAttribute('aMeta', new THREE.BufferAttribute(fwMeta, 4));

    this.fireworksMat = new THREE.ShaderMaterial({
      vertexShader: FIREWORK_VERT,
      fragmentShader: FIREWORK_FRAG,
      transparent: true,
      depthWrite: false,
      fog: false,
      blending: THREE.AdditiveBlending,
      uniforms: {
        uTime: { value: 0 },
        uScale: { value: 1 },
        uBurstCenters: { value: burstCenters },
        uBurstTimeOffsets: { value: new THREE.Vector4(0, 0, 0, 0) },
        uFwA: { value: new THREE.Color(0xd4f1ff) },
        uFwB: { value: new THREE.Color(0xf7d88a) },
        uFwC: { value: new THREE.Color(0xffffff) },
        uFwIntensity: { value: 0.85 },
      },
    });
    this.fireworks = new THREE.Points(fwGeom, this.fireworksMat);
    this.fireworks.name = 'seasonal-sky-fireworks';
    this.fireworks.frustumCulled = false;
    this.fireworks.renderOrder = 10;

    // 4. Floating Sky Lanterns / Aurora Veil particles behind/above hotel skyline
    const ambCount = densityScale <= 0 ? 0 : Math.round(64 * densityScale);
    const ambPos = new Float32Array(ambCount * 3);
    const ambSeed = new Float32Array(ambCount * 4);
    for (let i = 0; i < ambCount; i++) {
      const lx = -34 + rnd() * 90;
      const ly = 26 + rnd() * 34;
      const lz = -16 - rnd() * 36;
      const w = toWorld(lx, ly, lz);
      ambPos[i * 3] = w.x;
      ambPos[i * 3 + 1] = w.y;
      ambPos[i * 3 + 2] = w.z;
      ambSeed[i * 4] = i / Math.max(1, ambCount - 1);
      ambSeed[i * 4 + 1] = rnd();
      ambSeed[i * 4 + 2] = rnd();
      ambSeed[i * 4 + 3] = rnd();
    }
    const ambGeom = new THREE.BufferGeometry();
    ambGeom.setAttribute('position', new THREE.BufferAttribute(ambPos, 3));
    ambGeom.setAttribute('aSeed', new THREE.BufferAttribute(ambSeed, 4));
    this.skyAmbienceMat = new THREE.ShaderMaterial({
      vertexShader: AMBIENCE_VERT,
      fragmentShader: AMBIENCE_FRAG,
      transparent: true,
      depthWrite: false,
      fog: false,
      blending: THREE.AdditiveBlending,
      uniforms: {
        uTime: { value: 0 },
        uScale: { value: 1 },
        uMode: { value: 0 },
        uAmbA: { value: new THREE.Color(0x5be3c8) },
        uAmbB: { value: new THREE.Color(0x7ac8ff) },
        uAmbIntensity: { value: 0.42 },
      },
    });
    this.skyAmbience = new THREE.Points(ambGeom, this.skyAmbienceMat);
    this.skyAmbience.name = 'seasonal-sky-ambience';
    this.skyAmbience.frustumCulled = false;
    this.skyAmbience.renderOrder = 9;

    this.group.add(this.cables, this.facadeLights, this.fireworks, this.skyAmbience);
  }

  setSeason(season: Season, effectsEnabled: boolean): void {
    if (season === 'normal' || !effectsEnabled) {
      this.active = false;
      this.group.visible = false;
      return;
    }
    const preset = DECOR_PRESETS[season];
    this.active = true;
    this.cablesMat.color.setHex(preset.cableColor);

    const lu = this.facadeLightsMat.uniforms;
    lu.uSeasonIdx.value = preset.seasonIdx;
    lu.uColorA.value.setHex(preset.lightA);
    lu.uColorB.value.setHex(preset.lightB);
    lu.uColorC.value.setHex(preset.lightC);

    const fu = this.fireworksMat.uniforms;
    fu.uFwA.value.setHex(preset.fwA);
    fu.uFwB.value.setHex(preset.fwB);
    fu.uFwC.value.setHex(preset.fwC);
    fu.uFwIntensity.value = preset.fwIntensity;
    this.baseFwIntensity = preset.fwIntensity;

    const au = this.skyAmbienceMat.uniforms;
    au.uMode.value = preset.ambMode;
    au.uAmbA.value.setHex(preset.ambA);
    au.uAmbB.value.setHex(preset.ambB);
    au.uAmbIntensity.value = preset.ambIntensity;
    this.baseAmbIntensity = preset.ambIntensity;
  }

  /**
   * Unprojects a canvas click `(ndcX, ndcY)` into the outdoor sky above Salim Inn
   * and triggers a celebratory willow firework burst at that 3D sky point.
   */
  triggerBurstAt(ndcX: number, ndcY: number, camera: THREE.Camera): boolean {
    if (!this.enabled || this.densityScale <= 0 || !this.active) return false;
    const target = new THREE.Vector3(ndcX, ndcY, 0.5).unproject(camera);
    const dir = target.sub(camera.position).normalize();
    if (dir.y < -0.08) return false;
    const burstPos = camera.position.clone().addScaledVector(dir, 58);
    if (burstPos.y < 18) burstPos.y = 22;

    const slot = this.nextBurstSlot % 4;
    this.nextBurstSlot = (this.nextBurstSlot + 1) % 4;
    const centers = this.fireworksMat.uniforms.uBurstCenters.value as THREE.Vector3[];
    centers[slot].copy(burstPos);

    const offsets = this.fireworksMat.uniforms.uBurstTimeOffsets.value as THREE.Vector4;
    const uTime = this.fireworksMat.uniforms.uTime.value as number;
    const cycleLen = 6.6;
    const desiredLocalT = 1.06;
    const nextOffset = (((desiredLocalT - (uTime + slot * 1.65)) % cycleLen) + cycleLen) % cycleLen;
    if (slot === 0) offsets.x = nextOffset;
    else if (slot === 1) offsets.y = nextOffset;
    else if (slot === 2) offsets.z = nextOffset;
    else offsets.w = nextOffset;
    return true;
  }

  isAnimating(): boolean {
    return this.group.visible;
  }

  update(dt: number, outdoorAmount: number, dusk: number, intensityScale = 1): void {
    const show =
      this.enabled &&
      this.densityScale > 0 &&
      this.active &&
      outdoorAmount > 0.02 &&
      intensityScale > 0.01;
    this.group.visible = show;
    if (!show) return;

    const clampedScale = Math.max(0.25, Math.min(1.4, intensityScale));
    const dpr = typeof window !== 'undefined' ? Math.min(3, window.devicePixelRatio || 1) : 1;
    const lu = this.facadeLightsMat.uniforms;
    lu.uTime.value = (lu.uTime.value + dt) % 3600;
    lu.uScale.value = dpr;
    lu.uIntensity.value = (0.42 + 0.58 * dusk) * outdoorAmount * clampedScale;
    this.cablesMat.opacity = (0.55 + 0.25 * dusk) * outdoorAmount;

    const fu = this.fireworksMat.uniforms;
    fu.uTime.value = (fu.uTime.value + dt) % 3600;
    fu.uScale.value = dpr;
    fu.uFwIntensity.value = this.baseFwIntensity * clampedScale;

    const au = this.skyAmbienceMat.uniforms;
    au.uTime.value = (au.uTime.value + dt) % 3600;
    au.uScale.value = dpr;
    au.uAmbIntensity.value = this.baseAmbIntensity * (0.55 + 0.45 * dusk) * clampedScale;
  }
}
