// Ambient seasonal particles for the 3D landing scene (atmosphere/season.ts):
// a single THREE.Points draw call animated purely in the vertex shader inside
// a camera-centred wrapping box (same zero-CPU architecture as Rain.ts).
// Uniforms and shape SDF modes (`uShape`) hot-swap between normal, Christmas
// 6-branch snowflakes, Hari Raya 8-point stars & pelita motes, Chinese New Year
// 5-petal plum blossoms & spinning gold coins, and Deepavali diya flame embers.
import * as THREE from 'three';
import type { Season } from '../atmosphere/season';

const BOX = new THREE.Vector3(46, 34, 46);

const VERT = /* glsl */ `
  attribute vec4 seed; // x, z (0-1), phase (0-1), threshold (0-1)
  uniform float uTime;
  uniform vec3 uCam;
  uniform vec3 uBox;
  uniform float uSpeed;
  uniform float uSway;
  uniform float uSize;
  uniform float uAmount;
  uniform float uScale;
  varying float vFade;
  varying float vMix;
  varying float vPhase;
  varying float vRot;
  varying float vRoll;
  void main() {
    if (seed.w > uAmount) {
      gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
      gl_PointSize = 0.0;
      vFade = 0.0;
      vMix = 0.0;
      vPhase = 0.0;
      vRot = 0.0;
      vRoll = 0.0;
      return;
    }
    float t = uTime;
    float gust = sin(t * 0.48) * 1.35 + sin(t * 1.15 + seed.x * 3.0) * 0.65;
    float swayX = (sin(t * 1.15 + seed.z * 6.2831 + seed.x * 4.0) + gust * 0.55) * uSway;
    float swayZ = cos(t * 0.92 + seed.w * 6.2831 + seed.y * 4.0) * uSway * 0.72;
    vec2 xz = uCam.xz + mod(seed.xy * uBox.xz - uCam.xz + vec2(swayX, swayZ), uBox.xz) - 0.5 * uBox.xz;
    float y = uCam.y + mod(seed.z * uBox.y + t * uSpeed, uBox.y) - 0.5 * uBox.y;
    vec4 view = viewMatrix * vec4(xz.x, y, xz.y, 1.0);
    float d = length(view.xyz);
    vFade = smoothstep(1.2, 4.0, d) * (1.0 - smoothstep(0.30 * uBox.x, 0.50 * uBox.x, d));
    vMix = fract(seed.x * 13.37 + seed.y * 7.13);
    vPhase = seed.z * 6.2831 + t * 2.4;
    vRot = seed.y * 6.2831 + t * (seed.x - 0.5) * 1.8;
    vRoll = abs(cos(t * 2.1 + seed.z * 6.2831));
    gl_Position = projectionMatrix * view;
    gl_PointSize = clamp((uSize * (0.72 + 0.65 * seed.w) * uScale) / max(1.0, -view.z), 2.0, 34.0);
  }`;

const FRAG = /* glsl */ `
  uniform vec3 uColorA;
  uniform vec3 uColorB;
  uniform float uOpacity;
  uniform float uTwinkle;
  uniform float uShape; // 0 snow, 1 raya star, 2 cny blossom/coin, 3 deepavali flame, 4 new_year starburst, 5 merdeka 14-pt star/ribbon
  varying float vFade;
  varying float vMix;
  varying float vPhase;
  varying float vRot;
  varying float vRoll;

  vec2 rotate2D(vec2 p, float a) {
    float c = cos(a);
    float s = sin(a);
    return vec2(c * p.x - s * p.y, s * p.x + c * p.y);
  }

  void main() {
    if (vFade <= 0.0) discard;
    vec2 uv = (gl_PointCoord - vec2(0.5)) * 2.0;
    vec2 p = rotate2D(uv, vRot);
    float r = length(p);
    if (r > 1.0) discard;

    float mask = pow(1.0 - r, 1.55);
    vec3 col = mix(uColorA, uColorB, vMix);

    if (uShape < 0.5) {
      // Christmas: sculpted minimalist 3D-lit falling snowballs across depth planes
      float softness = mix(0.28, 0.08, smoothstep(0.0, 1.0, vMix));
      float silhouette = smoothstep(1.0, max(0.35, 1.0 - softness), r);
      float z = sqrt(max(0.0, 1.0 - r * r));
      vec3 normal = normalize(vec3(uv, z));
      vec3 lightDir = normalize(vec3(-0.35, 0.48, 0.80));
      float diffuse = max(0.0, dot(normal, lightDir));
      float spec = pow(max(0.0, dot(normal, normalize(lightDir + vec3(0.0, 0.0, 1.0)))), 18.0);
      float rim = pow(max(0.0, 1.0 - z), 1.8) * 0.14;
      col *= 0.82 + 0.28 * diffuse + spec * 0.22 + rim;
      mask = silhouette;
    } else if (uShape < 1.5) {
      // Hari Raya: 8-point star glint + soft pelita glow
      if (vMix > 0.55) {
        float ang = atan(p.y, p.x);
        float star = pow(max(0.0, cos(ang * 4.0)), 6.0) * smoothstep(1.0, 0.12, r);
        float core = smoothstep(0.35, 0.0, r);
        mask = max(core * 0.9, star);
      }
    } else if (uShape < 2.5) {
      // CNY: 5-petal plum blossom + spinning square-hole prosperity gold coin
      if (vMix > 0.72) {
        vec2 cp = vec2(p.x / max(0.26, vRoll), p.y);
        float cr = length(cp);
        float hole = max(abs(cp.x), abs(cp.y));
        float ring = smoothstep(0.85, 0.72, cr) * smoothstep(0.24, 0.34, hole);
        mask = ring;
      } else {
        float ang = atan(p.y, p.x);
        float petalR = 0.58 + 0.32 * cos(ang * 5.0);
        float blossom = smoothstep(petalR, petalR - 0.24, r);
        mask = blossom * 0.92;
      }
    } else if (uShape < 3.5) {
      // Deepavali: flickering teardrop diya flame on subset, warm sparkler star on rest
      if (vMix > 0.45) {
        vec2 fp = vec2(uv.x * (1.2 + 0.35 * uv.y), -uv.y * 0.92 + 0.12);
        float flame = smoothstep(0.74, 0.16, length(fp));
        mask = flame;
      } else {
        float ang = atan(p.y, p.x);
        float spark = pow(max(0.0, cos(ang * 4.0)), 8.0) * smoothstep(1.0, 0.08, r);
        mask = max(smoothstep(0.3, 0.0, r), spark);
      }
    } else if (uShape < 4.5) {
      // New Year's Eve: 8-point champagne starburst & rotating foil confetti
      if (vMix > 0.7) {
        vec2 cp = vec2(p.x / max(0.24, vRoll), p.y);
        float diamond = abs(cp.x) + abs(cp.y);
        mask = smoothstep(0.72, 0.42, diamond);
      } else {
        float ang = atan(p.y, p.x);
        float burst = pow(max(0.0, cos(ang * 4.0)), 10.0) * smoothstep(1.0, 0.08, r);
        mask = max(smoothstep(0.28, 0.0, r), burst);
      }
    } else {
      // Merdeka: 14-point Federation star & celebratory ribbon flecks
      if (vMix > 0.55) {
        float ang = atan(p.y, p.x);
        float starR = 0.48 + 0.42 * cos(ang * 14.0);
        mask = smoothstep(starR, starR - 0.22, r);
      } else {
        vec2 cp = vec2(p.x / max(0.28, vRoll), p.y * 1.65);
        mask = smoothstep(0.72, 0.48, max(abs(cp.x), abs(cp.y)));
      }
    }

    if (mask <= 0.02) discard;
    float shimmer = mix(1.0, 0.62 + 0.38 * sin(vPhase), uTwinkle);
    gl_FragColor = vec4(col, uOpacity * vFade * mask * shimmer);
    #include <colorspace_fragment>
  }`;

interface SeasonParticlePreset {
  shape: number;
  speed: number;
  sway: number;
  size: number;
  opacity: number;
  twinkle: number;
  amount: number;
  colorA: number;
  colorB: number;
}

const PRESETS: Record<Exclude<Season, 'normal'>, SeasonParticlePreset> = {
  christmas: {
    shape: 0,
    speed: -1.35,
    sway: 0.75,
    size: 54.0,
    opacity: 0.82,
    twinkle: 0.12,
    amount: 0.85,
    colorA: 0xf7fbff,
    colorB: 0x9cd8fa,
  },
  hari_raya: {
    shape: 1,
    speed: 0.62,
    sway: 0.55,
    size: 50.0,
    opacity: 0.64,
    twinkle: 0.88,
    amount: 0.74,
    colorA: 0xf0cf7b,
    colorB: 0x62dda5,
  },
  chinese_new_year: {
    shape: 2,
    speed: -0.78,
    sway: 1.08,
    size: 54.0,
    opacity: 0.70,
    twinkle: 0.48,
    amount: 0.82,
    colorA: 0xf6c65b,
    colorB: 0xf5848b,
  },
  deepavali: {
    shape: 3,
    speed: 0.68,
    sway: 0.48,
    size: 52.0,
    opacity: 0.72,
    twinkle: 0.92,
    amount: 0.78,
    colorA: 0xffc057,
    colorB: 0xd49cf5,
  },
  new_year: {
    shape: 4,
    speed: 0.92,
    sway: 0.72,
    size: 55.0,
    opacity: 0.80,
    twinkle: 0.95,
    amount: 0.88,
    colorA: 0xffe8a3,
    colorB: 0x9bb2e0,
  },
  merdeka: {
    shape: 5,
    speed: -0.72,
    sway: 0.95,
    size: 53.0,
    opacity: 0.74,
    twinkle: 0.76,
    amount: 0.80,
    colorA: 0xf0c24b,
    colorB: 0x80aeff,
  },
};

export class SeasonalParticles {
  readonly points: THREE.Points;
  /** Off when the governor drops to the low tier (World.applyTier). */
  enabled = true;
  private mat: THREE.ShaderMaterial;
  private count: number;
  private active = false;
  private presetAmount = 0;

  constructor(count: number) {
    this.count = count;
    const seed = new Float32Array(count * 4);
    const pos = new Float32Array(count * 3);
    let s = 19;
    const r = () => ((s = (s * 16807) % 2147483647) - 1) / 2147483646;
    for (let i = 0; i < count; i++) {
      seed[i * 4] = r();
      seed[i * 4 + 1] = r();
      seed[i * 4 + 2] = r();
      seed[i * 4 + 3] = r();
    }
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.BufferAttribute(pos, 3));
    g.setAttribute('seed', new THREE.BufferAttribute(seed, 4));
    this.mat = new THREE.ShaderMaterial({
      vertexShader: VERT,
      fragmentShader: FRAG,
      transparent: true,
      depthWrite: false,
      fog: false,
      uniforms: {
        uTime: { value: 0 },
        uCam: { value: new THREE.Vector3() },
        uBox: { value: BOX.clone() },
        uShape: { value: 0 },
        uSpeed: { value: -1.65 },
        uSway: { value: 1.15 },
        uSize: { value: 56.0 },
        uOpacity: { value: 0.78 },
        uTwinkle: { value: 0.25 },
        uAmount: { value: 0 },
        uScale: { value: 1 },
        uColorA: { value: new THREE.Color(0xf7fbff) },
        uColorB: { value: new THREE.Color(0x9cd8fa) },
      },
    });
    this.points = new THREE.Points(g, this.mat);
    this.points.name = 'seasonal-particles';
    this.points.frustumCulled = false;
    this.points.renderOrder = 8;
    this.points.visible = false;
  }

  setSeason(season: Season, effectsEnabled: boolean): void {
    if (season === 'normal' || !effectsEnabled) {
      this.active = false;
      this.presetAmount = 0;
      this.points.visible = false;
      return;
    }
    const preset = PRESETS[season];
    this.active = true;
    this.presetAmount = preset.amount;
    const u = this.mat.uniforms;
    u.uShape.value = preset.shape;
    u.uSpeed.value = preset.speed;
    u.uSway.value = preset.sway;
    u.uSize.value = preset.size;
    u.uOpacity.value = preset.opacity;
    u.uTwinkle.value = preset.twinkle;
    u.uColorA.value.setHex(preset.colorA);
    u.uColorB.value.setHex(preset.colorB);
  }

  update(dt: number, camera: THREE.Camera, amount: number): void {
    const effective = this.presetAmount * amount;
    const on = this.enabled && this.count > 0 && this.active && effective > 0.01;
    this.points.visible = on;
    if (!on) return;
    const u = this.mat.uniforms;
    u.uTime.value = (u.uTime.value + dt) % 3600;
    u.uCam.value.copy(camera.position);
    u.uAmount.value = Math.min(1, effective);
    if (typeof window !== 'undefined') {
      u.uScale.value = Math.min(3, window.devicePixelRatio || 1);
    }
  }
}
