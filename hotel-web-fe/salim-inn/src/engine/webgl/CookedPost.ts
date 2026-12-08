import * as THREE from 'three';
import {
  BlendFunction,
  BloomEffect,
  DepthOfFieldEffect,
  Effect,
  EffectAttribute,
  EffectComposer,
  EffectPass,
  NoiseEffect,
  RenderPass,
  ToneMappingEffect,
  ToneMappingMode,
  VignetteEffect,
} from 'postprocessing';
import type { Tier } from '../../config/quality';

const COOL_SHADOW = new THREE.Vector3(-0.012, 0.004, 0.022);
const EMERALD_SHADOW = new THREE.Vector3(-0.003, 0.006, 0.0025);

class GradeEffect extends Effect {
  constructor() {
    super('GradeEffect', /* glsl */ `
      uniform float uContrast; uniform float uSat; uniform vec3 uShadow; uniform vec3 uHigh; uniform float uSplit;
      void mainImage(const in vec4 inputColor, const in vec2 uv, out vec4 outputColor) {
        vec3 c = inputColor.rgb;
        float l = dot(c, vec3(0.2126, 0.7152, 0.0722));
        c = mix(vec3(l), c, uSat);
        c = clamp(0.5 + (c - 0.5) * uContrast, 0.0, 1.0);
        c = c * c * (3.0 - 2.0 * c) * 0.35 + c * 0.65;
        float w = smoothstep(0.0, 1.0, l);
        c += (uShadow * (1.0 - w) + uHigh * w) * uSplit;
        outputColor = vec4(clamp(c, 0.0, 1.0), inputColor.a);
      }`, {
      uniforms: new Map<string, THREE.Uniform>([
        ['uContrast', new THREE.Uniform(1.1)],
        ['uSat', new THREE.Uniform(1.2)],
        ['uShadow', new THREE.Uniform(COOL_SHADOW.clone())],
        ['uHigh', new THREE.Uniform(new THREE.Vector3(0.02, 0.008, -0.014))],
        ['uSplit', new THREE.Uniform(1.0)],
      ]),
    });
  }
}

class SharpenEffect extends Effect {
  constructor() {
    super('SharpenEffect', /* glsl */ `
      uniform float uAmount;
      vec3 casProxy(const in vec3 c) { return c / (1.0 + c); }
      void mainImage(const in vec4 inputColor, const in vec2 uv, out vec4 outputColor) {
        vec3 e = inputColor.rgb;
        vec3 b = texture2D(inputBuffer, uv - vec2(0.0, texelSize.y)).rgb;
        vec3 d = texture2D(inputBuffer, uv - vec2(texelSize.x, 0.0)).rgb;
        vec3 f = texture2D(inputBuffer, uv + vec2(texelSize.x, 0.0)).rgb;
        vec3 h = texture2D(inputBuffer, uv + vec2(0.0, texelSize.y)).rgb;
        vec3 E = casProxy(e), B = casProxy(b), D = casProxy(d), F = casProxy(f), H = casProxy(h);
        vec3 mn = min(E, min(min(B, D), min(F, H)));
        vec3 mx = max(E, max(max(B, D), max(F, H)));
        vec3 amp = sqrt(clamp(min(mn, 1.0 - mx) / max(mx, vec3(1e-4)), 0.0, 1.0));
        vec3 w = -amp / mix(8.0, 5.0, uAmount);
        outputColor = vec4(max((e + (b + d + f + h) * w) / (1.0 + 4.0 * w), 0.0), inputColor.a);
      }`, {
      attributes: EffectAttribute.CONVOLUTION,
      uniforms: new Map<string, THREE.Uniform>([['uAmount', new THREE.Uniform(0.3)]]),
    });
  }
}

/** Lean WebGL2 post-processing chain using hardware 4x MSAA on HalfFloat
 *  render targets instead of runtime N8AO + software SMAA passes. */
export class CookedPost {
  readonly composer: EffectComposer;
  readonly renderPass: RenderPass;
  readonly bloom: BloomEffect;
  readonly dof: DepthOfFieldEffect;
  readonly tone: ToneMappingEffect;
  readonly vignette: VignetteEffect;
  readonly noise: NoiseEffect;
  readonly grade: GradeEffect;
  readonly sharpen: SharpenEffect;
  private dofOn = false;
  private dofTier = false;
  private camera: THREE.PerspectiveCamera;
  private mainPass: EffectPass;

  constructor(
    renderer: THREE.WebGLRenderer,
    scene: THREE.Scene,
    camera: THREE.PerspectiveCamera,
    options?: { multisampling?: number },
  ) {
    this.camera = camera;
    const maxSamples = renderer.capabilities.maxSamples || 0;
    const requestedSamples = options?.multisampling ?? 4;
    const msaaSamples = Math.min(requestedSamples, maxSamples);
    this.composer = new EffectComposer(renderer, {
      frameBufferType: THREE.HalfFloatType,
      multisampling: msaaSamples,
    });
    this.renderPass = new RenderPass(scene, camera);
    this.composer.addPass(this.renderPass);

    this.bloom = new BloomEffect({
      luminanceThreshold: 1.15,
      luminanceSmoothing: 0.25,
      intensity: 0.9,
      radius: 0.68,
      mipmapBlur: true,
      levels: 5,
    });
    const bloomUpdate = this.bloom.update.bind(this.bloom);
    this.bloom.update = (r, input, dt) => {
      if (this.bloom.blendMode.opacity.value > 0) bloomUpdate(r, input, dt);
    };

    this.tone = new ToneMappingEffect({ mode: ToneMappingMode.AGX });
    this.dof = new DepthOfFieldEffect(camera, {
      focusDistance: 3,
      focusRange: 6,
      bokehScale: 1,
      resolutionScale: 0.5,
    });
    this.dof.blendMode.opacity.value = 0;
    const dofUpdate = this.dof.update.bind(this.dof);
    this.dof.update = (r, input, dt) => {
      if (this.dofOn) dofUpdate(r, input, dt);
    };

    this.sharpen = new SharpenEffect();
    this.grade = new GradeEffect();
    this.vignette = new VignetteEffect({ offset: 0.32, darkness: 0.42 });
    this.noise = new NoiseEffect({ blendFunction: BlendFunction.OVERLAY, premultiply: false });
    this.noise.blendMode.opacity.value = 0.028;

    const params = new URLSearchParams(location.search);
    if (params.get('grain') === '0') this.noise.blendMode.opacity.value = 0;
    if (params.get('sharpen') === '0') this.sharpen.blendMode.opacity.value = 0;

    this.mainPass = new EffectPass(
      camera,
      this.sharpen,
      this.dof,
      this.bloom,
      this.tone,
      this.grade,
      this.vignette,
      this.noise,
    );
    this.mainPass.dithering = true;
    this.composer.addPass(this.mainPass);
  }

  applyTier(t: Tier): void {
    const params = new URLSearchParams(location.search);
    this.bloom.blendMode.opacity.value = t.bloom ? 1 : 0;
    if (t.bloom) this.bloom.mipmapBlurPass.levels = t.bloom;
    this.dofTier = params.has('dof') ? params.get('dof') !== '0' : t.dof;
  }

  setDof(weight: number, distance: number): void {
    const w = this.dofTier ? weight : 0;
    this.dofOn = w > 0.001;
    this.dof.blendMode.opacity.value = w;
    if (!this.dofOn) return;
    this.dof.cocMaterial.focusDistance = distance;
    this.dof.cocMaterial.adoptCameraSettings(this.camera);
  }

  get dofShown(): boolean {
    return this.dofOn;
  }

  setSplit(v: number): void {
    const u = this.grade.uniforms.get('uSplit')!;
    if (u.value !== v) u.value = v;
  }

  setWeather(cloud: number, rain: number, night = 0): void {
    const u = this.grade.uniforms.get('uSat')!;
    const v = 1.2 * (1 - 0.12 * cloud - 0.06 * rain);
    if (Math.abs(u.value - v) > 1e-4) u.value = v;
    const toEmerald = Math.max(night, 0.6 * Math.min(1, rain * 1.2));
    (this.grade.uniforms.get('uShadow')!.value as THREE.Vector3).copy(COOL_SHADOW).lerp(EMERALD_SHADOW, toEmerald);
  }

  setSharpen(upscale: number): void {
    this.sharpen.uniforms.get('uAmount')!.value = THREE.MathUtils.clamp(0.3 + 0.5 * (upscale - 1), 0.3, 0.8);
  }

  setSize(w: number, h: number): void {
    this.composer.setSize(w, h, false);
  }

  render(dt: number): void {
    this.composer.render(dt);
  }

  dispose(): void {
    this.composer.dispose();
  }
}
