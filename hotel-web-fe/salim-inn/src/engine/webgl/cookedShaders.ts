import * as THREE from 'three';
import type { CookedMaterialDesc, CookedWindowGroup } from '../../cooked/types';

export interface WindowLightPair {
  open: { value: number };
  dusk: { value: number };
}

export class CookedShaderUniforms {
  readonly uTime = { value: 0 };
  readonly uDusk = { value: 0 };
  readonly uLights = { value: 0 };
  readonly uWet = { value: 0 };
  readonly uCity = { value: 0 };
  readonly uLevelOn = { value: 99 };
  readonly uShadowStrength = { value: 1 };
  readonly uSunDir = { value: new THREE.Vector3(-0.9, 0.3, -0.1) };
  readonly uGroundShadowMap: { value: THREE.Texture | null } = { value: null };
  readonly uGroundBounds = { value: new THREE.Vector4(-95, -195, 1 / 290, 1 / 290) };
  readonly uDL = { value: Array.from({ length: 18 }, () => new THREE.Vector3()) };
  readonly uDLOn = { value: 0 };
  readonly uDLToLocal = { value: new THREE.Matrix4() };
  readonly uDLBox = { value: new THREE.Vector4() };
  readonly uDLK = { value: 20 };
  readonly windows: Record<Exclude<CookedWindowGroup, 'none'>, WindowLightPair> = {
    blocksShop: { open: { value: 0 }, dusk: { value: 1 } },
    blocksUpper: { open: { value: 0 }, dusk: { value: 1 } },
    salimCafe: { open: { value: 0 }, dusk: { value: 1 } },
    salimLobby: { open: { value: 0 }, dusk: { value: 1 } },
    salimRoom: { open: { value: 0 }, dusk: { value: 1 } },
    mart: { open: { value: 0 }, dusk: { value: 1 } },
  };
}

const NOISE_GLSL = /* glsl */ `
  float h12(vec2 p){ vec3 p3 = fract(vec3(p.xyx) * 0.1031); p3 += dot(p3, p3.yzx + 33.33); return fract((p3.x + p3.y) * p3.z); }
  float vnoise(vec2 p){ vec2 i = floor(p), f = fract(p); vec2 u = f*f*(3.0-2.0*f);
    return mix(mix(h12(i), h12(i+vec2(1,0)), u.x), mix(h12(i+vec2(0,1)), h12(i+vec2(1,1)), u.x), u.y); }
  float fbm3(vec2 p){ return vnoise(p)*0.55 + vnoise(p*2.13+7.1)*0.3 + vnoise(p*4.37+3.3)*0.15; }
  float aaKeep(float freq){ return 1.0 - smoothstep(0.5, 1.0, freq * length(fwidth(vW))); }
`;

function injectGroundAndVertexAo(
  s: THREE.WebGLProgramParametersWithUniforms,
  u: CookedShaderUniforms,
  useDownlights: boolean,
  isInstancedAo: boolean,
  dlCount: number,
  emissiveGroup: CookedMaterialDesc['emissiveGroup'],
): void {
  Object.assign(s.uniforms, {
    uTime: u.uTime,
    uDusk: u.uDusk,
    uLights: u.uLights,
    uWet: u.uWet,
    uCity: u.uCity,
    uShadowStrength: u.uShadowStrength,
    uGroundShadowMap: u.uGroundShadowMap,
    uGroundBounds: u.uGroundBounds,
    uSun: u.uSunDir,
  });
  if (useDownlights && dlCount > 0) {
    s.uniforms.uDL = u.uDL;
    s.uniforms.uDLOn = u.uDLOn;
    s.uniforms.uDLToLocal = u.uDLToLocal;
    s.uniforms.uDLBox = u.uDLBox;
    s.uniforms.uDLK = u.uDLK;
  }

  s.vertexShader = s.vertexShader
    .replace(
      '#include <common>',
      `#include <common>
      attribute vec2 aAoSun;
      ${isInstancedAo ? 'attribute vec2 aInstAoSun;' : ''}
      varying vec3 vW;
      varying vec2 vAoSun;
      ${emissiveGroup === 'downlight' ? 'varying float vDlIdx;' : ''}`,
    )
    .replace(
      '#include <begin_vertex>',
      `#include <begin_vertex>
      vAoSun = aAoSun;
      ${isInstancedAo ? 'vAoSun = min(vAoSun, aInstAoSun);' : ''}
      ${emissiveGroup === 'downlight' ? 'vDlIdx = float(gl_InstanceID);' : ''}`,
    )
    .replace(
      '#include <worldpos_vertex>',
      `#include <worldpos_vertex>
      vW = (modelMatrix * vec4(transformed, 1.0)).xyz;
      #ifdef USE_INSTANCING
      vW = (modelMatrix * instanceMatrix * vec4(transformed, 1.0)).xyz;
      #endif`,
    );

  const hasDlUniforms = useDownlights && dlCount > 0;
  const dlDecl = hasDlUniforms
    ? `uniform vec3 uDL[${dlCount}]; uniform float uDLOn; uniform mat4 uDLToLocal; uniform vec4 uDLBox; uniform float uDLK;`
    : '';
  const downlightExtraUniform = emissiveGroup === 'downlight' && !hasDlUniforms ? 'uniform float uDLOn;' : '';

  s.fragmentShader = s.fragmentShader
    .replace(
      '#include <common>',
      `#include <common>
      varying vec3 vW;
      varying vec2 vAoSun;
      ${emissiveGroup === 'downlight' ? 'varying float vDlIdx;' : ''}
      ${downlightExtraUniform}
      uniform float uTime; uniform float uDusk; uniform float uLights; uniform float uWet; uniform float uCity;
      uniform float uShadowStrength; uniform sampler2D uGroundShadowMap; uniform vec4 uGroundBounds; uniform vec3 uSun;
      ${dlDecl}
      ${NOISE_GLSL}`,
    );
  if (s.fragmentShader.includes('#include <lights_fragment_begin>')) {
    s.fragmentShader = s.fragmentShader
      .replace(
        '#include <lights_fragment_begin>',
        `vec2 salimGroundUv = (vW.xz - uGroundBounds.xy) * uGroundBounds.zw;
        float salimInG = step(0.0, salimGroundUv.x) * step(salimGroundUv.x, 1.0) * step(0.0, salimGroundUv.y) * step(salimGroundUv.y, 1.0);
        float salimGroundMask = smoothstep(0.26, 0.12, vW.y) * salimInG;
        vec2 salimGroundSample = texture2D(uGroundShadowMap, clamp(salimGroundUv, 0.001, 0.999)).rg;
        #include <lights_fragment_begin>`,
      )
      .replace(
        'getDirectionalLightInfo( directionalLight, directLight );',
        `getDirectionalLightInfo( directionalLight, directLight );
        {
          float gSun = mix(1.0, salimGroundSample.r, salimGroundMask);
          float sv = min(vAoSun.y, gSun);
          directLight.color *= mix(1.0, sv, uShadowStrength);
        }`,
      )
      .replace(
        '#include <lights_fragment_end>',
        `#include <lights_fragment_end>
        {
          float ao = min(vAoSun.x, mix(1.0, salimGroundSample.g, salimGroundMask));
          reflectedLight.indirectDiffuse *= ao;
          reflectedLight.indirectSpecular *= mix(1.0, ao, 0.7);
        }`,
      );
  }

  if (emissiveGroup === 'downlight') {
    s.uniforms.uDLOn = u.uDLOn;
    s.fragmentShader = s.fragmentShader.replace(
      '#include <emissivemap_fragment>',
      `#include <emissivemap_fragment>
      totalEmissiveRadiance *= 4.5 * clamp(uDLOn - vDlIdx, 0.0, 1.0);`,
    );
  }

  if (useDownlights && dlCount > 0) {
    s.fragmentShader = s.fragmentShader.replace(
      '#include <lights_fragment_end>',
      `#include <lights_fragment_end>
      if (uDLOn > 0.0) {
        vec3 lp = (uDLToLocal * vec4(vW, 1.0)).xyz;
        if (lp.x > uDLBox.x && lp.x < uDLBox.y && lp.z > uDLBox.z && lp.z < uDLBox.w && lp.y < 4.0) {
          vec3 nW = inverseTransformDirection(normal, viewMatrix);
          vec3 acc = vec3(0.0);
          for (int i = 0; i < ${dlCount}; i++) {
            vec3 D = vW - uDL[i];
            float r2 = dot(D, D);
            if (r2 > 42.0) continue;
            vec3 dir = D * inversesqrt(r2);
            float cone = smoothstep(0.64, 0.9, -dir.y);
            float lam = max(dot(nW, -dir), 0.0);
            acc += vec3(cone * lam * clamp(uDLOn - float(i), 0.0, 1.0) / (r2 + 0.35));
          }
          reflectedLight.directDiffuse += material.diffuseColor * acc * vec3(1.0, 0.72, 0.45) * uDLK;
        }
      }`,
    );
  }
}

function patchProceduralEffect(
  s: THREE.WebGLProgramParametersWithUniforms,
  desc: CookedMaterialDesc,
  u: CookedShaderUniforms,
): void {
  const tag = desc.shaderTag;
  const sp = desc.shaderParams;

  if (tag === 'asphalt') {
    const sc = (0.22 * (sp.scale ?? 1)).toFixed(3);
    s.fragmentShader = s.fragmentShader
      .replace('#include <color_fragment>', `#include <color_fragment>
        vec2 q = vW.xz * ${sc};
        float patches = smoothstep(0.35, 0.75, fbm3(q * 0.18));
        float grain = mix(0.5, vnoise(vW.xz * 7.0), aaKeep(7.0)) * 0.6 + mix(0.5, vnoise(vW.xz * 19.0), aaKeep(19.0)) * 0.4;
        float stain = smoothstep(0.62, 0.9, fbm3(q * 0.9 + 11.0));
        diffuseColor.rgb *= mix(0.86, 1.13, patches) * (0.9 + 0.2 * grain) * (1.0 - 0.28 * stain);
        float puddle = smoothstep(0.56, 0.74, fbm3(vW.xz * 0.06 + 23.0));
        diffuseColor.rgb *= 1.0 - uWet * (0.3 + 0.2 * puddle);`)
      .replace('#include <roughnessmap_fragment>', `#include <roughnessmap_fragment>
        roughnessFactor = clamp(roughnessFactor * (0.92 + 0.12 * grain) - 0.25 * stain, 0.35, 1.0);
        roughnessFactor = mix(roughnessFactor, mix(0.36, 0.12, puddle), uWet * 0.9);`)
      .replace('#include <lights_fragment_end>', `#include <lights_fragment_end>
        reflectedLight.indirectSpecular *= 1.0 + uWet * (0.4 + 1.6 * puddle);`);
    return;
  }

  if (tag === 'grass' || tag === 'groundBase') {
    if (tag === 'groundBase') {
      s.fragmentShader = s.fragmentShader.replace('#include <map_fragment>', `#include <map_fragment>
        float d1 = mix(0.5, vnoise(vW.xz * 0.35), aaKeep(0.35)) * 0.5 + mix(0.5, vnoise(vW.xz * 1.7), aaKeep(1.7)) * 0.3 + vnoise(vW.xz * 0.05) * 0.4;
        diffuseColor.rgb *= 0.78 + 0.34 * d1;`);
    }
    s.fragmentShader = s.fragmentShader.replace('#include <color_fragment>', `#include <color_fragment>
      float g1 = fbm3(vW.xz * 0.08);
      float g2 = mix(0.5, vnoise(vW.xz * 1.3), aaKeep(1.3));
      vec3 dry = vec3(0.52, 0.5, 0.3);
      diffuseColor.rgb = mix(diffuseColor.rgb * (0.82 + 0.3 * g2), dry * 0.55, smoothstep(0.55, 0.85, g1) * 0.45);`);
    return;
  }

  if (tag === 'plaster') {
    const amt = sp.amount ?? 1;
    s.fragmentShader = s.fragmentShader.replace('#include <color_fragment>', `#include <color_fragment>
      float st = fbm3(vec2(vW.x + vW.z, vW.y * 0.25) * 0.9);
      float streak = mix(0.5, vnoise(vec2((vW.x + vW.z) * 3.1, vW.y * 0.12)), aaKeep(3.1)) * smoothstep(0.0, 3.0, vW.y);
      diffuseColor.rgb *= 1.0 - ${(0.07 * amt).toFixed(3)} * st - ${(0.06 * amt).toFixed(3)} * streak * streak;`);
    return;
  }

  if (tag === 'wornPaint') {
    const bc = sp.baseColor ?? [0.31, 0.32, 0.33];
    s.uniforms.uBase = { value: new THREE.Vector3(bc[0], bc[1], bc[2]) };
    s.fragmentShader = s.fragmentShader
      .replace('uniform float uTime;', 'uniform float uTime; uniform vec3 uBase;')
      .replace('#include <color_fragment>', `#include <color_fragment>
        float wear = smoothstep(0.35, 0.8, fbm3(vW.xz * 1.7)) * 0.75 + vnoise(vW.xz * 11.0) * 0.25;
        diffuseColor.rgb = mix(diffuseColor.rgb, uBase, clamp(wear * 0.85, 0.0, 0.85));`);
    return;
  }

  if (tag === 'foliage') {
    s.fragmentShader = s.fragmentShader
      .replace('#include <color_fragment>', `#include <color_fragment>
        float clump = vnoise(vW.xz * 0.9 + vW.y * 0.7) * 0.6 + mix(0.5, vnoise(vW.xz * 3.7 - vW.y * 2.1), aaKeep(3.7)) * 0.4;
        float leaf = mix(0.5, vnoise(vW.xz * 13.0 + vW.y * 11.0), aaKeep(13.0)) * 0.6 + mix(0.5, vnoise(vW.zy * 29.0 - vW.x * 7.0), aaKeep(29.0)) * 0.4;
        diffuseColor.rgb *= (0.8 + 0.34 * clump) * (0.84 + 0.3 * leaf);`)
      .replace('#include <normal_fragment_maps>', `#include <normal_fragment_maps>
        vec3 jit = vec3(vnoise(vW.xy * 5.3), vnoise(vW.yz * 5.9 + 3.1), vnoise(vW.zx * 6.7 + 7.7)) - 0.5;
        normal = normalize(normal + jit * 0.9 * aaKeep(6.0));`)
      .replace('#include <emissivemap_fragment>', `#include <emissivemap_fragment>
        vec3 V = normalize(cameraPosition - vW);
        float back = pow(clamp(dot(-V, normalize(uSun)), 0.0, 1.0), 3.0);
        totalEmissiveRadiance += diffuseColor.rgb * vec3(1.0, 0.85, 0.45) * back * 0.35;`);
    return;
  }

  if (tag === 'corrugated') {
    const pitch = sp.pitch ?? 0.076;
    s.fragmentShader = s.fragmentShader
      .replace('#include <normal_fragment_maps>', `#include <normal_fragment_maps>
        float ph = (vW.x * 0.7 + vW.z * 0.7) * ${(6.2832 / pitch).toFixed(3)};
        float ridgeAA = 1.0 - smoothstep(0.8, 2.4, fwidth(ph));
        normal = normalize(normal + vec3(cos(ph), 0.0, 0.0) * 0.12 * ridgeAA);`)
      .replace('#include <color_fragment>', `#include <color_fragment>
        diffuseColor.rgb *= 0.9 + 0.18 * fbm3(vW.xz * 0.35) - 0.08 * smoothstep(0.6, 0.9, vnoise(vW.xz * 0.9));`);
    return;
  }

  if (tag === 'signBoards') {
    s.fragmentShader = s.fragmentShader
      .replace('#include <color_fragment>', `#include <color_fragment>
        vec3 nW = normalize(cross(dFdx(vW), dFdy(vW)));
        vec3 Tn = normalize(vec3(nW.z, 0.0, -nW.x) + 1e-5);
        float along = dot(vW, Tn);
        float yy = vW.y;
        float face = step(0.5, abs(nW.x) + abs(nW.z)) * step(abs(nW.y), 0.5);
        float band = smoothstep(3.84, 3.87, yy) * (1.0 - smoothstep(4.3, 4.33, yy));
        float cellX = along * 2.4;
        float glyph = step(0.3, h12(vec2(floor(cellX), floor(yy * 5.0) + 17.0))) * step(fract(cellX), 0.74);
        float word = step(0.22, h12(vec2(floor(along * 0.52), 5.0)));
        float trim = step(yy, 3.72) + step(4.48, yy);
        float ink = face * max(band * glyph * word, trim);
        vec3 boardCol = diffuseColor.rgb;
        vec3 paper = mix(vec3(0.93, 0.92, 0.88), boardCol, 0.12);
        diffuseColor.rgb = mix(paper, boardCol * 0.85, ink);
        vec3 signGlow = mix(vec3(1.0, 0.9, 0.74), boardCol * 0.55, ink);`)
      .replace('#include <emissivemap_fragment>', '#include <emissivemap_fragment>\ntotalEmissiveRadiance *= signGlow;');
    return;
  }

  if (tag === 'interiorWindows') {
    const depth = sp.depth ?? 3.2;
    const size = sp.size ?? [2.8, 1.5];
    const lit = sp.litShare ?? 0.62;
    const warm = sp.warm ?? [1, 0.79, 0.56];
    const grp = desc.windowGroup !== 'none' ? u.windows[desc.windowGroup] : { open: { value: 0 }, dusk: { value: 1 } };
    s.uniforms.uWarm = { value: new THREE.Vector3(warm[0], warm[1], warm[2]) };
    s.uniforms.uLevelOn = sp.usesLevels ? u.uLevelOn : { value: 99 };
    s.uniforms.uOpenLight = grp.open;
    s.uniforms.uDuskLight = grp.dusk;
    s.vertexShader = s.vertexShader
      .replace('#include <common>', '#include <common>\nattribute vec2 aWin; attribute float aSeed; attribute vec3 aTan;\nvarying vec2 vWin; varying float vSeed; varying vec3 vTan; varying vec3 vNrmW;')
      .replace('#include <worldpos_vertex>', '#include <worldpos_vertex>\n  vWin = aWin; vSeed = aSeed; vTan = normalize(mat3(modelMatrix) * aTan); vNrmW = normalize(mat3(modelMatrix) * objectNormal);');
    s.fragmentShader = s.fragmentShader
      .replace('uniform float uTime;', 'uniform float uTime; uniform vec3 uWarm; uniform float uLevelOn; uniform float uOpenLight; uniform float uDuskLight;\nvarying vec2 vWin; varying float vSeed; varying vec3 vTan; varying vec3 vNrmW;')
      .replace('#include <emissivemap_fragment>', `#include <emissivemap_fragment>
        {
          vec3 N = normalize(vNrmW);
          vec3 T = normalize(vTan);
          vec3 B = normalize(cross(N, T));
          vec3 Vw = normalize(vW - cameraPosition);
          vec3 rd = vec3(dot(Vw, T) / ${size[0].toFixed(2)}, dot(Vw, B) / ${size[1].toFixed(2)}, -dot(Vw, N) / ${depth.toFixed(2)});
          vec3 ro = vec3(vWin, 0.0);
          float D = 1.0;
          vec3 tA = (vec3(0.0, 0.0, D) - ro) / rd;
          vec3 tB = (vec3(1.0, 1.0, D) - ro) / rd;
          vec3 tMax = max(tA, tB);
          float t = min(min(tMax.x, tMax.y), tMax.z);
          vec3 hit = ro + rd * t;
          float r = fract(vSeed * 91.7);
          vec3 wall = mix(vec3(0.86, 0.82, 0.74), vec3(0.72, 0.78, 0.8), step(0.6, fract(vSeed * 13.1)));
          vec3 col;
          if (t == tMax.z) col = wall * 0.95;
          else if (t == tMax.x) col = wall * 0.78;
          else col = hit.y < 0.5 ? vec3(0.42, 0.33, 0.25) : vec3(0.95);
          float lamp = exp(-8.0 * length(hit.xy - vec2(fract(vSeed * 7.3) * 0.6 + 0.2, 0.62)));
          col *= 0.55 + 0.9 * lamp;
          float furniture = step(hit.y, 0.28) * step(0.15, hit.x) * step(hit.x, 0.85) * step(D * 0.45, hit.z);
          col = mix(col, vec3(0.3, 0.26, 0.22), furniture * 0.8);
          float curtain = step(0.55, fract(vSeed * 3.7)) * smoothstep(0.0, 0.02, vWin.x - 0.62 - 0.2 * fract(vSeed * 5.3));
          col = mix(col, vec3(0.93, 0.88, 0.78), curtain * 0.9);
          float on = step(r, ${lit.toFixed(2)}) * max(uLights * uDuskLight * step(vW.y, uLevelOn), uOpenLight);
          totalEmissiveRadiance += col * uWarm * on * 1.25;
          diffuseColor.rgb = mix(diffuseColor.rgb, col * 0.18, 0.55);
        }`);
    return;
  }

  if (tag === 'cityWindows') {
    const floor = sp.floor ?? 3.2;
    const bay = sp.bay ?? 3.0;
    const share = sp.share ?? 0.42;
    s.vertexShader = s.vertexShader
      .replace('#include <common>', '#include <common>\nvarying vec3 vLocalM; varying float vInst; varying vec3 vObjN;')
      .replace('#include <begin_vertex>', `#include <begin_vertex>
        vObjN = normal;
        #ifdef USE_INSTANCING
          vec3 sc = vec3(length(instanceMatrix[0].xyz), length(instanceMatrix[1].xyz), length(instanceMatrix[2].xyz));
          vLocalM = position * sc; vInst = float(gl_InstanceID);
        #else
          vLocalM = position; vInst = 0.0;
        #endif`);
    s.fragmentShader = s.fragmentShader
      .replace('uniform float uTime;', 'uniform float uTime;\nvarying vec3 vLocalM; varying float vInst; varying vec3 vObjN;')
      .replace('#include <emissivemap_fragment>', `#include <emissivemap_fragment>
        {
          float wallish = 1.0 - step(0.6, abs(vObjN.y));
          float u = (abs(vObjN.x) > abs(vObjN.z) ? vLocalM.z : vLocalM.x);
          vec2 cell = vec2(floor(u / ${bay.toFixed(2)}), floor((vLocalM.y - 0.9) / ${floor.toFixed(2)}));
          vec2 f = vec2(fract(u / ${bay.toFixed(2)}), fract((vLocalM.y - 0.9) / ${floor.toFixed(2)}));
          float win = step(0.2, f.x) * step(f.x, 0.8) * step(0.25, f.y) * step(f.y, 0.7) * step(0.5, vLocalM.y);
          float rnd = h12(cell + vInst * 1.37);
          float on = step(rnd, ${share.toFixed(2)});
          float aa = 1.0 - smoothstep(0.25, 0.6, max(fwidth(u / ${bay.toFixed(2)}), fwidth(vLocalM.y / ${floor.toFixed(2)})));
          float winA = mix(0.27 * step(0.5, vLocalM.y), win, aa);
          float onA = mix(${share.toFixed(2)}, on, aa);
          vec3 lampCol = mix(vec3(1.0, 0.72, 0.42), vec3(0.85, 0.9, 1.0), step(0.75, h12(cell * 3.1 + vInst)) * aa);
          totalEmissiveRadiance += lampCol * winA * onA * wallish * uCity * 1.6;
          diffuseColor.rgb *= 1.0 - winA * wallish * 0.5 * uCity;
        }`);
    return;
  }

  if (tag === 'carBody') {
    s.vertexShader = s.vertexShader
      .replace('#include <common>', '#include <common>\nattribute float aKind;\nvarying float vKind;')
      .replace('#include <begin_vertex>', '#include <begin_vertex>\nvKind = aKind;');
    s.fragmentShader = s.fragmentShader
      .replace('#include <common>', '#include <common>\nvarying float vKind;')
      .replace('#include <color_fragment>', `#include <color_fragment>
        float kGlass = step(0.5, vKind) * step(vKind, 1.5);
        float kTrim = step(1.5, vKind);
        float lum = dot(diffuseColor.rgb, vec3(0.2126, 0.7152, 0.0722));
        float solid = smoothstep(0.62, 0.8, lum);
        diffuseColor.rgb = mix(diffuseColor.rgb, vec3(0.012, 0.016, 0.02), kGlass);
        diffuseColor.rgb = mix(diffuseColor.rgb, vec3(0.022, 0.023, 0.025), kTrim);`)
      .replace('#include <roughnessmap_fragment>', `#include <roughnessmap_fragment>
        roughnessFactor = mix(mix(roughnessFactor, 0.2, solid), 0.04, kGlass);
        roughnessFactor = mix(roughnessFactor, 0.6, kTrim);`)
      .replace('#include <metalnessmap_fragment>', `#include <metalnessmap_fragment>
        metalnessFactor = mix(metalnessFactor, 0.02, max(solid, max(kGlass, kTrim)));`)
      .replace('#include <lights_physical_fragment>', `#include <lights_physical_fragment>
        #ifdef USE_CLEARCOAT
        material.clearcoat *= 1.0 - kTrim;
        #endif`);
  }
}

export function createCookedMaterial(
  desc: CookedMaterialDesc,
  texMap: Map<number, THREE.Texture>,
  u: CookedShaderUniforms,
  isInstancedAo: boolean,
  dlCount: number,
  transformedTexCache?: Map<string, THREE.Texture>,
): THREE.Material {
  if (desc.kind === 'lampPool') {
    return new THREE.ShaderMaterial({
      transparent: true,
      depthWrite: false,
      blending: THREE.AdditiveBlending,
      uniforms: { uLights: u.uLights, uColor: { value: new THREE.Color(0xffb866) } },
      vertexShader: /* glsl */ `varying vec2 vUv;
        void main(){ vUv = uv; gl_Position = projectionMatrix * modelViewMatrix * instanceMatrix * vec4(position, 1.0); }`,
      fragmentShader: /* glsl */ `uniform float uLights; uniform vec3 uColor; varying vec2 vUv;
        void main(){ float d = length(vUv - 0.5) * 2.0; float a = pow(max(1e-4, 1.0 - d), 2.2) * uLights * 0.55; gl_FragColor = vec4(uColor * a, a); }`,
    });
  }

  const resolveTex = (texId: number, rep: [number, number], rot: number): THREE.Texture | null => {
    if (texId < 0) return null;
    const base = texMap.get(texId) ?? null;
    if (!base) return null;
    if (Math.abs(rep[0] - 1) < 1e-6 && Math.abs(rep[1] - 1) < 1e-6 && Math.abs(rot) < 1e-6) {
      return base;
    }
    const cacheKey = `${texId}|${rep[0].toFixed(5)}|${rep[1].toFixed(5)}|${rot.toFixed(5)}`;
    const existing = transformedTexCache?.get(cacheKey);
    if (existing) return existing;
    const cloned = base.clone();
    cloned.repeat.set(rep[0], rep[1]);
    cloned.rotation = rot;
    transformedTexCache?.set(cacheKey, cloned);
    return cloned;
  };

  const rot = desc.mapRotation ?? 0;
  const map = resolveTex(desc.mapId, desc.mapRepeat, rot);
  const normalMap = resolveTex(desc.normalMapId, desc.mapRepeat, rot);
  const roughnessMap = resolveTex(desc.roughnessMapId, desc.mapRepeat, rot);

  if (desc.kind === 'basic' || desc.kind === 'additiveGlow') {
    const m = new THREE.MeshBasicMaterial({
      color: new THREE.Color(desc.color[0], desc.color[1], desc.color[2]),
      map,
      opacity: desc.opacity,
      transparent: desc.transparent,
      alphaTest: desc.alphaTest,
      side: desc.side,
      depthWrite: desc.depthWrite,
      blending: desc.blending === 'additive' ? THREE.AdditiveBlending : THREE.NormalBlending,
      toneMapped: desc.toneMapped,
    });
    return m;
  }

  const common = {
    color: new THREE.Color(desc.color[0], desc.color[1], desc.color[2]),
    emissive: new THREE.Color(desc.emissive[0], desc.emissive[1], desc.emissive[2]),
    emissiveIntensity: desc.emissiveGroup === 'downlight'
      ? 1
      : (desc.emissiveGroup === 'none' ? desc.emissiveIntensity : 0),
    emissiveMap: desc.emissiveGroup === 'salimSign' && map && desc.name === 'salim-sign' ? map : null,
    roughness: desc.roughness,
    metalness: desc.metalness,
    opacity: desc.opacity,
    transparent: desc.transparent,
    alphaTest: desc.alphaTest,
    side: desc.side,
    depthWrite: desc.depthWrite,
    envMapIntensity: desc.envMapIntensity,
    vertexColors: desc.vertexColors,
    toneMapped: desc.toneMapped,
    map,
    normalMap,
    normalScale: new THREE.Vector2(desc.normalScale[0], desc.normalScale[1]),
    roughnessMap,
  };

  const mat = desc.kind === 'physical'
    ? new THREE.MeshPhysicalMaterial({
        ...common,
        clearcoat: desc.clearcoat,
        clearcoatRoughness: desc.clearcoatRoughness,
        sheen: desc.sheen,
        sheenRoughness: desc.sheenRoughness,
        sheenColor: new THREE.Color(desc.sheenColor[0], desc.sheenColor[1], desc.sheenColor[2]),
      })
    : new THREE.MeshStandardMaterial(common);

  const cacheKey = `cooked|${desc.shaderTag}|${desc.downlightWash ? 1 : 0}|${isInstancedAo ? 1 : 0}|${desc.emissiveGroup}|${desc.windowGroup}`;
  mat.customProgramCacheKey = () => cacheKey;
  mat.onBeforeCompile = (s) => {
    injectGroundAndVertexAo(s, u, desc.downlightWash, isInstancedAo, dlCount, desc.emissiveGroup);
    patchProceduralEffect(s, desc, u);
  };
  return mat;
}
