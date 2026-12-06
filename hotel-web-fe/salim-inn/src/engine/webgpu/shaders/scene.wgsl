struct FrameUniforms {
  viewProj: mat4x4<f32>,
  camPos: vec4<f32>,       // xyz, w=time
  sunDir: vec4<f32>,       // xyz, w=sunIntensity
  sunCol: vec4<f32>,       // rgb, w=shadowStrength
  hemiSky: vec4<f32>,      // rgb, w=hemiIntensity
  hemiGround: vec4<f32>,   // rgb, w=envIntensity
  fogCol: vec4<f32>,       // rgb, w=fogDensity
  scalars0: vec4<f32>,     // x=uDusk, y=uLights, z=uWet, w=uCity
  scalars1: vec4<f32>,     // x=uLevelOn, y=uDLOn, z=uDLK, w=roomEnvWeight
  groundBounds: vec4<f32>, // minX, minZ, invW, invD
  dlToLocal: mat4x4<f32>,
  dlBox: vec4<f32>,        // x0, x1, z0, z1
  dlMeta: vec4<f32>,       // x=dlCount, y=day, z=night, w=0
  dlPos: array<vec4<f32>, 32>,
  indoorPos: array<vec4<f32>, 6>,   // xyz, w=decay
  indoorCol: array<vec4<f32>, 6>,   // rgb*intensity, w=1/range^2
  indoorDir: array<vec4<f32>, 6>,   // spotDir xyz, w=cosOuter
  indoorCone: array<vec4<f32>, 6>,  // x=cosInner, y=1/(cosInner-cosOuter), z=isSpot, w=0
  winPairs: array<vec4<f32>, 8>,    // x=open, y=dusk (0:none,1:blocksShop,2:blocksUpper,3:salimCafe,4:salimLobby,5:salimRoom,6:mart)
};

struct DrawUniforms {
  model: mat4x4<f32>,
  color: vec4<f32>,       // rgb, a=opacity
  emissive: vec4<f32>,    // rgb*intensity, w=kindId (0=std,1=phys,2=basic,3=addGlow,4=lampPool)
  pbr: vec4<f32>,         // x=roughness, y=metalness, z=clearcoat, w=clearcoatRoughness
  flags0: vec4<f32>,      // x=shaderTag, y=alphaTest, z=envIntensity, w=downlightWash
  flags1: vec4<f32>,      // x=hasMap, y=hasNorm, z=hasRough, w=vertexColors
  uvTransform: vec4<f32>, // repX, repY, cosRot, sinRot
  sp0: vec4<f32>,         // scale/amount/pitch/depth, sizeX/floor, sizeY/bay, litShare/share
  sp1: vec4<f32>,         // r, g, b, usesLevels
  winMeta: vec4<f32>,     // x=windowGroupIdx, y=isEmissiveMap, z=toneMapped, w=isInstancedAo
  posMin: vec4<f32>,      // xyz=aabbMin, w=uvMin.x
  posScale: vec4<f32>,    // xyz=aabbMax-aabbMin, w=uvMin.y
  uvScale: vec4<f32>,     // xy=uvMax-uvMin, zw=0
};

@group(0) @binding(0) var<uniform> frame: FrameUniforms;
@group(0) @binding(1) var groundShadowTex: texture_2d<f32>;
@group(0) @binding(2) var clampSamp: sampler;

@group(1) @binding(0) var<uniform> drawU: DrawUniforms;

@group(2) @binding(0) var mapTex: texture_2d<f32>;
@group(2) @binding(1) var normTex: texture_2d<f32>;
@group(2) @binding(2) var roughTex: texture_2d<f32>;
@group(2) @binding(3) var texSamp: sampler;

struct BaseVertIn {
  @location(0) qPosAo: vec4<f32>,   // unorm16x4: xyz normalized pos, w = ao
  @location(1) qUv: vec2<f32>,      // unorm16x2: normalized uv
  @location(2) qNormSun: vec4<f32>, // snorm8x4: xyz normal, w*0.5+0.5 = sunVis
  @location(3) qColKind: vec4<f32>, // unorm8x4: rgb color, a*255 = carKind
};

struct WinVertIn {
  @location(5) winUvSeed: vec3<f32>, // .xy = aWin, .z = aSeed
  @location(6) winTan: vec3<f32>,
};

struct InstIn {
  @location(7) m0: vec4<f32>,
  @location(8) m1: vec4<f32>,
  @location(9) m2: vec4<f32>,
  @location(10) m3: vec4<f32>,
  @location(11) instColor: vec4<f32>,
  @location(12) instAoSun: vec4<f32>, // .xy = ao, sunVis
};

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) wPos: vec3<f32>,
  @location(1) wNorm: vec3<f32>,
  @location(2) uv: vec2<f32>,
  @location(3) color: vec3<f32>,
  @location(4) aoSun: vec2<f32>,
  @location(5) winUv: vec2<f32>,
  @location(6) winSeed: f32,
  @location(7) wTan: vec3<f32>,
  @location(8) carKind: f32,
  @location(9) localPos: vec3<f32>,
  @location(10) objNorm: vec3<f32>,
  @location(11) instIdx: f32,
};

fn buildOut(
  v: BaseVertIn,
  winUvSeed: vec3<f32>,
  winTan: vec3<f32>,
  mat: mat4x4<f32>,
  colMul: vec3<f32>,
  aoSun: vec2<f32>,
  instLocalScale: vec3<f32>,
  iid: u32,
) -> VsOut {
  let lPos = drawU.posMin.xyz + v.qPosAo.xyz * drawU.posScale.xyz;
  let lNorm = normalize(v.qNormSun.xyz + vec3<f32>(1e-6));
  let rawUv = vec2<f32>(drawU.posMin.w, drawU.posScale.w) + v.qUv * drawU.uvScale.xy;
  let wp4 = mat * vec4<f32>(lPos, 1.0);
  let wn = normalize((mat * vec4<f32>(lNorm, 0.0)).xyz);
  let wt = normalize((mat * vec4<f32>(winTan, 0.0)).xyz);
  // Three.js UV transform: center-at-(0,0) rotation + scale
  let c = drawU.uvTransform.z;
  let s = drawU.uvTransform.w;
  let uvs = vec2<f32>(rawUv.x * drawU.uvTransform.x, rawUv.y * drawU.uvTransform.y);
  let uvr = vec2<f32>(uvs.x * c - uvs.y * s, uvs.x * s + uvs.y * c);

  var out: VsOut;
  out.pos = frame.viewProj * wp4;
  out.wPos = wp4.xyz;
  out.wNorm = wn;
  out.uv = uvr;
  out.color = colMul;
  out.aoSun = aoSun;
  out.winUv = winUvSeed.xy;
  out.winSeed = winUvSeed.z;
  out.wTan = wt;
  out.carKind = round(v.qColKind.a * 255.0);
  out.localPos = lPos * instLocalScale;
  out.objNorm = lNorm;
  out.instIdx = f32(iid);
  return out;
}

@vertex
fn vsSingle(v: BaseVertIn) -> VsOut {
  let aoSun = vec2<f32>(v.qPosAo.w, clamp(v.qNormSun.w * 0.5 + 0.5, 0.0, 1.0));
  return buildOut(v, vec3<f32>(0.0), vec3<f32>(1.0, 0.0, 0.0), drawU.model, select(vec3<f32>(1.0), v.qColKind.rgb, drawU.flags1.w > 0.5), aoSun, vec3<f32>(1.0), 0u);
}

@vertex
fn vsWindow(v: BaseVertIn, w: WinVertIn) -> VsOut {
  let aoSun = vec2<f32>(v.qPosAo.w, clamp(v.qNormSun.w * 0.5 + 0.5, 0.0, 1.0));
  return buildOut(v, w.winUvSeed, w.winTan, drawU.model, select(vec3<f32>(1.0), v.qColKind.rgb, drawU.flags1.w > 0.5), aoSun, vec3<f32>(1.0), 0u);
}

@vertex
fn vsInstanced(@builtin(instance_index) iid: u32, v: BaseVertIn, inst: InstIn) -> VsOut {
  let iMat = mat4x4<f32>(inst.m0, inst.m1, inst.m2, inst.m3);
  let mat = drawU.model * iMat;
  let sc = vec3<f32>(length(inst.m0.xyz), length(inst.m1.xyz), length(inst.m2.xyz));
  var col = select(vec3<f32>(1.0), v.qColKind.rgb, drawU.flags1.w > 0.5);
  if (inst.instColor.a > 0.5) {
    col *= inst.instColor.rgb;
  }
  let baseAoSun = vec2<f32>(v.qPosAo.w, clamp(v.qNormSun.w * 0.5 + 0.5, 0.0, 1.0));
  let aoSun = select(baseAoSun, min(baseAoSun, inst.instAoSun.xy), drawU.winMeta.w > 0.5);
  return buildOut(v, vec3<f32>(0.0), vec3<f32>(1.0, 0.0, 0.0), mat, col, aoSun, sc, iid);
}

// ------------------------------------------------------------------ Helpers
const PI: f32 = 3.14159265;

fn h12(p: vec2<f32>) -> f32 {
  var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.x + p3.y) * p3.z);
}

fn vnoise(p: vec2<f32>) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let u = f * f * (3.0 - 2.0 * f);
  return mix(
    mix(h12(i), h12(i + vec2<f32>(1.0, 0.0)), u.x),
    mix(h12(i + vec2<f32>(0.0, 1.0)), h12(i + vec2<f32>(1.0, 1.0)), u.x),
    u.y,
  );
}

fn fbm3(p: vec2<f32>) -> f32 {
  return vnoise(p) * 0.55 + vnoise(p * 2.13 + 7.1) * 0.3 + vnoise(p * 4.37 + 3.3) * 0.15;
}

fn aaKeep(freq: f32, wPos: vec3<f32>) -> f32 {
  return 1.0 - smoothstep(0.5, 1.0, freq * length(fwidth(wPos)));
}

fn dGGX(NoH: f32, rough: f32) -> f32 {
  let a = max(rough * rough, 0.002);
  let a2 = a * a;
  let d = (NoH * NoH) * (a2 - 1.0) + 1.0;
  return a2 / max(PI * d * d, 1e-5);
}

fn vSchlickGGX(NoV: f32, NoL: f32, rough: f32) -> f32 {
  let r = rough + 1.0;
  let k = (r * r) / 8.0;
  let g1v = NoV / (NoV * (1.0 - k) + k);
  let g1l = NoL / (NoL * (1.0 - k) + k);
  return g1v * g1l;
}

fn fSchlick(cosT: f32, f0: vec3<f32>) -> vec3<f32> {
  return f0 + (1.0 - f0) * pow(clamp(1.0 - cosT, 0.0, 1.0), 5.0);
}

fn perturbNormal(
  n: vec3<f32>,
  dp1: vec3<f32>,
  dp2: vec3<f32>,
  duv1: vec2<f32>,
  duv2: vec2<f32>,
  mapN: vec3<f32>,
) -> vec3<f32> {
  let dp2perp = cross(dp2, n);
  let dp1perp = cross(n, dp1);
  let T = dp2perp * duv1.x + dp1perp * duv2.x;
  let B = dp2perp * duv1.y + dp1perp * duv2.y;
  let invmax = inverseSqrt(max(dot(T, T), dot(B, B)) + 1e-8);
  let tbn = mat3x3<f32>(T * invmax, B * invmax, n);
  return normalize(tbn * mapN);
}

fn pbrDirect(
  albedo: vec3<f32>,
  N: vec3<f32>,
  V: vec3<f32>,
  L: vec3<f32>,
  rad: vec3<f32>,
  rough: f32,
  metal: f32,
  clearcoat: f32,
  ccRough: f32,
) -> vec3<f32> {
  let NoL = max(dot(N, L), 0.0);
  if (NoL <= 0.0) { return vec3<f32>(0.0); }
  let NoV = max(dot(N, V), 1e-4);
  let H = normalize(L + V);
  let NoH = max(dot(N, H), 0.0);
  let HoV = max(dot(H, V), 0.0);

  let f0 = mix(vec3<f32>(0.04), albedo, metal);
  let F = fSchlick(HoV, f0);
  let D = dGGX(NoH, rough);
  let G = vSchlickGGX(NoV, NoL, rough);
  let spec = (D * G * F) / max(4.0 * NoV * NoL, 1e-4);
  let kD = (vec3<f32>(1.0) - F) * (1.0 - metal);
  var outCol = (kD * (albedo / PI) + spec) * rad * NoL;

  if (clearcoat > 0.01) {
    let Fc = 0.04 + 0.96 * pow(1.0 - HoV, 5.0);
    let Dc = dGGX(NoH, max(ccRough, 0.04));
    let Gc = vSchlickGGX(NoV, NoL, max(ccRough, 0.04));
    let cs = (Dc * Gc * Fc) / max(4.0 * NoV * NoL, 1e-4);
    outCol += vec3<f32>(cs * clearcoat) * rad * NoL;
  }
  return outCol;
}

fn shadeSceneBody(
  in: VsOut,
  frontFace: bool,
  kind: i32,
  mapCol: vec4<f32>,
  normSample: vec3<f32>,
  roughSample: f32,
  gSample: vec2<f32>,
  fwW: vec3<f32>,
  dp1W: vec3<f32>,
  dp2W: vec3<f32>,
  duv1: vec2<f32>,
  duv2: vec2<f32>,
  fwLocal: vec3<f32>,
  alpha: f32,
) -> vec4<f32> {
  // Ground shadow mask derived from pre-sampled gSample (computed in uniform control flow)
  let gUv = (in.wPos.xz - frame.groundBounds.xy) * frame.groundBounds.zw;
  let inG = step(0.0, gUv.x) * step(gUv.x, 1.0) * step(0.0, gUv.y) * step(gUv.y, 1.0);
  let gMask = smoothstep(0.26, 0.12, in.wPos.y) * inG;
  let gSun = mix(1.0, gSample.r, gMask);
  let gAo = mix(1.0, gSample.g, gMask);

  let aa13 = 1.0 - smoothstep(0.5, 1.0, 1.3 * length(fwW));
  let aa035 = 1.0 - smoothstep(0.5, 1.0, 0.35 * length(fwW));
  let aa17 = 1.0 - smoothstep(0.5, 1.0, 1.7 * length(fwW));
  let aa7 = 1.0 - smoothstep(0.5, 1.0, 7.0 * length(fwW));
  let aa19 = 1.0 - smoothstep(0.5, 1.0, 19.0 * length(fwW));
  let aa31 = 1.0 - smoothstep(0.5, 1.0, 3.1 * length(fwW));
  let aa37 = 1.0 - smoothstep(0.5, 1.0, 3.7 * length(fwW));
  let aa130 = 1.0 - smoothstep(0.5, 1.0, 13.0 * length(fwW));
  let aa290 = 1.0 - smoothstep(0.5, 1.0, 29.0 * length(fwW));
  let aa60 = 1.0 - smoothstep(0.5, 1.0, 6.0 * length(fwW));

  // Basic or additive glow (unlit)
  if (kind == 2 || kind == 3) {
    let basicCol = drawU.color.rgb * in.color * mapCol.rgb;
    if (kind == 3) {
      return vec4<f32>(basicCol * alpha, alpha);
    }
    return vec4<f32>(basicCol, alpha);
  }

  var albedo = drawU.color.rgb * in.color * mapCol.rgb;
  var rough = drawU.pbr.x * roughSample;
  var metal = drawU.pbr.y;
  var clearcoat = drawU.pbr.z;
  let ccRough = drawU.pbr.w;
  var N = normalize(in.wNorm);
  if (!frontFace) { N = -N; }
  if (drawU.flags1.y > 0.5) {
    N = perturbNormal(N, dp1W, dp2W, duv1, duv2, normSample);
  }

  let tag = i32(drawU.flags0.x + 0.5);
  var specBoost = 1.0;
  var emissive = select(drawU.emissive.rgb, drawU.emissive.rgb * mapCol.rgb, drawU.winMeta.y > 0.5);
  let V = normalize(frame.camPos.xyz - in.wPos);

  // Downlights emissive multiplier on tag=downlight or drawU.flags0.w == 2? Let's encode downlight via winMeta.y == 2
  if (drawU.winMeta.y > 1.5) {
    emissive *= 4.5 * clamp(frame.scalars1.y - in.instIdx, 0.0, 1.0);
  }

  if (tag == 1) { // asphalt
    let q = in.wPos.xz * (0.22 * max(drawU.sp0.x, 0.01));
    let patches = smoothstep(0.35, 0.75, fbm3(q * 0.18));
    let grain = mix(0.5, vnoise(in.wPos.xz * 7.0), aa7) * 0.6 + mix(0.5, vnoise(in.wPos.xz * 19.0), aa19) * 0.4;
    let stain = smoothstep(0.62, 0.9, fbm3(q * 0.9 + 11.0));
    albedo *= mix(0.86, 1.13, patches) * (0.9 + 0.2 * grain) * (1.0 - 0.28 * stain);
    let puddle = smoothstep(0.56, 0.74, fbm3(in.wPos.xz * 0.06 + 23.0));
    let wet = frame.scalars0.z;
    albedo *= 1.0 - wet * (0.3 + 0.2 * puddle);
    rough = clamp(rough * (0.92 + 0.12 * grain) - 0.25 * stain, 0.35, 1.0);
    rough = mix(rough, mix(0.36, 0.12, puddle), wet * 0.9);
    specBoost = 1.0 + wet * (0.4 + 1.6 * puddle);
  } else if (tag == 2 || tag == 4) { // groundBase (2) or grass (4)
    if (tag == 2) {
      let d1 = mix(0.5, vnoise(in.wPos.xz * 0.35), aa035) * 0.5
             + mix(0.5, vnoise(in.wPos.xz * 1.7), aa17) * 0.3
             + vnoise(in.wPos.xz * 0.05) * 0.4;
      albedo *= 0.78 + 0.34 * d1;
    }
    let g1 = fbm3(in.wPos.xz * 0.08);
    let g2 = mix(0.5, vnoise(in.wPos.xz * 1.3), aa13);
    let dry = vec3<f32>(0.52, 0.5, 0.3);
    albedo = mix(albedo * (0.82 + 0.3 * g2), dry * 0.55, smoothstep(0.55, 0.85, g1) * 0.45);
  } else if (tag == 3) { // plaster
    let amt = max(drawU.sp0.x, 0.0);
    let st = fbm3(vec2<f32>(in.wPos.x + in.wPos.z, in.wPos.y * 0.25) * 0.9);
    let streak = mix(0.5, vnoise(vec2<f32>((in.wPos.x + in.wPos.z) * 3.1, in.wPos.y * 0.12)), aa31) * smoothstep(0.0, 3.0, in.wPos.y);
    albedo *= 1.0 - 0.07 * amt * st - 0.06 * amt * streak * streak;
  } else if (tag == 5) { // wornPaint
    let wear = smoothstep(0.35, 0.8, fbm3(in.wPos.xz * 1.7)) * 0.75 + vnoise(in.wPos.xz * 11.0) * 0.25;
    albedo = mix(albedo, drawU.sp1.rgb, clamp(wear * 0.85, 0.0, 0.85));
  } else if (tag == 6) { // foliage
    let clump = vnoise(in.wPos.xz * 0.9 + in.wPos.y * 0.7) * 0.6
              + mix(0.5, vnoise(in.wPos.xz * 3.7 - in.wPos.y * 2.1), aa37) * 0.4;
    let leaf = mix(0.5, vnoise(in.wPos.xz * 13.0 + in.wPos.y * 11.0), aa130) * 0.6
             + mix(0.5, vnoise(in.wPos.zy * 29.0 - in.wPos.x * 7.0), aa290) * 0.4;
    albedo *= (0.8 + 0.34 * clump) * (0.84 + 0.3 * leaf);
    let jit = vec3<f32>(vnoise(in.wPos.xy * 5.3), vnoise(in.wPos.yz * 5.9 + 3.1), vnoise(in.wPos.zx * 6.7 + 7.7)) - 0.5;
    N = normalize(N + jit * 0.9 * aa60);
    let back = pow(clamp(dot(-V, normalize(frame.sunDir.xyz)), 0.0, 1.0), 3.0);
    emissive += albedo * vec3<f32>(1.0, 0.85, 0.45) * back * 0.35;
  } else if (tag == 7) { // corrugated
    let phScale = 6.2832 / max(drawU.sp0.x, 0.01);
    let ph = (in.wPos.x * 0.7 + in.wPos.z * 0.7) * phScale;
    let ridgeAA = 1.0 - smoothstep(0.8, 2.4, length(fwW) * 0.7 * phScale);
    N = normalize(N + vec3<f32>(cos(ph), 0.0, 0.0) * 0.12 * ridgeAA);
    albedo *= 0.9 + 0.18 * fbm3(in.wPos.xz * 0.35) - 0.08 * smoothstep(0.6, 0.9, vnoise(in.wPos.xz * 0.9));
  } else if (tag == 8) { // interiorWindows
    let depth = max(drawU.sp0.x, 0.1);
    let sw = max(drawU.sp0.y, 0.1);
    let sh = max(drawU.sp0.z, 0.1);
    let litShare = drawU.sp0.w;
    let Nf = normalize(in.wNorm);
    let T = normalize(in.wTan);
    let B = normalize(cross(Nf, T));
    let Vw = -V;
    let rd = vec3<f32>(dot(Vw, T) / sw, dot(Vw, B) / sh, -dot(Vw, Nf) / depth);
    let ro = vec3<f32>(in.winUv, 0.0);
    let rds = select(rd, vec3<f32>(1e-5), abs(rd) < vec3<f32>(1e-5));
    let tA = (vec3<f32>(0.0, 0.0, 1.0) - ro) / rds;
    let tB = (vec3<f32>(1.0, 1.0, 1.0) - ro) / rds;
    let tMax = max(tA, tB);
    let t = min(min(tMax.x, tMax.y), tMax.z);
    let hit = ro + rd * t;
    let r = fract(in.winSeed * 91.7);
    let wall = mix(vec3<f32>(0.86, 0.82, 0.74), vec3<f32>(0.72, 0.78, 0.8), step(0.6, fract(in.winSeed * 13.1)));
    var col = mix(vec3<f32>(0.95), vec3<f32>(0.42, 0.33, 0.25), step(hit.y, 0.5));
    if (t == tMax.z) { col = wall * 0.95; }
    else if (t == tMax.x) { col = wall * 0.78; }
    let lamp = exp(-8.0 * length(hit.xy - vec2<f32>(fract(in.winSeed * 7.3) * 0.6 + 0.2, 0.62)));
    col *= 0.55 + 0.9 * lamp;
    let furniture = step(hit.y, 0.28) * step(0.15, hit.x) * step(hit.x, 0.85) * step(0.45, hit.z);
    col = mix(col, vec3<f32>(0.3, 0.26, 0.22), furniture * 0.8);
    let curtain = step(0.55, fract(in.winSeed * 3.7)) * smoothstep(0.0, 0.02, in.winUv.x - 0.62 - 0.2 * fract(in.winSeed * 5.3));
    col = mix(col, vec3<f32>(0.93, 0.88, 0.78), curtain * 0.9);
    let wgIdx = i32(drawU.winMeta.x + 0.5);
    let wp = frame.winPairs[wgIdx];
    let lvlOk = select(1.0, step(in.wPos.y, frame.scalars1.x), drawU.sp1.w > 0.5);
    let on = step(r, litShare) * max(frame.scalars0.y * wp.y * lvlOk, wp.x);
    emissive += col * drawU.sp1.rgb * on * 1.25;
    albedo = mix(albedo, col * 0.18, 0.55);
  } else if (tag == 9) { // cityWindows
    let floorH = max(drawU.sp0.x, 0.5);
    let bayW = max(drawU.sp0.y, 0.5);
    let share = drawU.sp0.z;
    let wallish = 1.0 - step(0.6, abs(in.objNorm.y));
    let u = select(in.localPos.x, in.localPos.z, abs(in.objNorm.x) > abs(in.objNorm.z));
    let cell = vec2<f32>(floor(u / bayW), floor((in.localPos.y - 0.9) / floorH));
    let f = vec2<f32>(fract(u / bayW), fract((in.localPos.y - 0.9) / floorH));
    let win = step(0.2, f.x) * step(f.x, 0.8) * step(0.25, f.y) * step(f.y, 0.7) * step(0.5, in.localPos.y);
    let rnd = h12(cell + in.instIdx * 1.37);
    let on = step(rnd, share);
    let fwu = select(fwLocal.x, fwLocal.z, abs(in.objNorm.x) > abs(in.objNorm.z));
    let aa = 1.0 - smoothstep(0.25, 0.6, max(fwu / bayW, fwLocal.y / floorH));
    let winA = mix(0.27 * step(0.5, in.localPos.y), win, aa);
    let onA = mix(share, on, aa);
    let lampCol = mix(vec3<f32>(1.0, 0.72, 0.42), vec3<f32>(0.85, 0.9, 1.0), step(0.75, h12(cell * 3.1 + in.instIdx)) * aa);
    emissive += lampCol * winA * onA * wallish * frame.scalars0.w * 1.6;
    albedo *= 1.0 - winA * wallish * 0.5 * frame.scalars0.w;
  } else if (tag == 10) { // signBoards
    let nW = normalize(cross(dp1W, dp2W));
    let Tn = normalize(vec3<f32>(nW.z, 0.0, -nW.x) + vec3<f32>(1e-5, 0.0, 1e-5));
    let along = dot(in.wPos, Tn);
    let yy = in.wPos.y;
    let face = step(0.5, abs(nW.x) + abs(nW.z)) * step(abs(nW.y), 0.5);
    let band = smoothstep(3.84, 3.87, yy) * (1.0 - smoothstep(4.3, 4.33, yy));
    let cellX = along * 2.4;
    let glyph = step(0.3, h12(vec2<f32>(floor(cellX), floor(yy * 5.0) + 17.0))) * step(fract(cellX), 0.74);
    let word = step(0.22, h12(vec2<f32>(floor(along * 0.52), 5.0)));
    let trim = step(yy, 3.72) + step(4.48, yy);
    let ink = face * max(band * glyph * word, trim);
    let boardCol = albedo;
    let paper = mix(vec3<f32>(0.93, 0.92, 0.88), boardCol, 0.12);
    albedo = mix(paper, boardCol * 0.85, ink);
    emissive *= mix(vec3<f32>(1.0, 0.9, 0.74), boardCol * 0.55, ink);
  } else if (tag == 11) { // carBody
    let kGlass = step(0.5, in.carKind) * step(in.carKind, 1.5);
    let kTrim = step(1.5, in.carKind);
    let lum = dot(albedo, vec3<f32>(0.2126, 0.7152, 0.0722));
    let solid = smoothstep(0.62, 0.8, lum);
    albedo = mix(albedo, vec3<f32>(0.012, 0.016, 0.02), kGlass);
    albedo = mix(albedo, vec3<f32>(0.022, 0.023, 0.025), kTrim);
    rough = mix(mix(rough, 0.2, solid), 0.04, kGlass);
    rough = mix(rough, 0.6, kTrim);
    metal = mix(metal, 0.02, max(solid, max(kGlass, kTrim)));
    clearcoat *= 1.0 - kTrim;
  }

  // Lighting
  let ao = min(in.aoSun.x, gAo);
  let sv = min(in.aoSun.y, gSun);
  let sunVis = mix(1.0, sv, frame.sunCol.w);

  // Direct Sun + Baked shadow modulation
  var lo = pbrDirect(
    albedo,
    N,
    V,
    normalize(frame.sunDir.xyz),
    frame.sunCol.rgb * frame.sunDir.w * sunVis,
    rough,
    metal,
    clearcoat,
    ccRough,
  );

  // Downlight canopy wash
  let dlOn = frame.scalars1.y;
  let dlCount = i32(frame.dlMeta.x + 0.5);
  if (drawU.flags0.w > 0.5 && dlOn > 0.0 && dlCount > 0) {
    let lp = (frame.dlToLocal * vec4<f32>(in.wPos, 1.0)).xyz;
    if (lp.x > frame.dlBox.x && lp.x < frame.dlBox.y && lp.z > frame.dlBox.z && lp.z < frame.dlBox.w && lp.y < 4.0) {
      var acc = 0.0;
      for (var i = 0; i < dlCount; i++) {
        let D = in.wPos - frame.dlPos[i].xyz;
        let r2 = dot(D, D);
        if (r2 > 42.0) { continue; }
        let dir = D * inverseSqrt(r2);
        let cone = smoothstep(0.64, 0.9, -dir.y);
        let lam = max(dot(N, -dir), 0.0);
        acc += (cone * lam * clamp(dlOn - f32(i), 0.0, 1.0)) / (r2 + 0.35);
      }
      lo += albedo * (acc / PI) * vec3<f32>(1.0, 0.72, 0.45) * frame.scalars1.z;
    }
  }

  // Permanent indoor lights (6: lobby, stair, corridor, roomSpot, roomFill)
  for (var li = 0; li < 6; li++) {
    let lc = frame.indoorCol[li];
    if (lc.x + lc.y + lc.z <= 0.0001) { continue; }
    let lp = frame.indoorPos[li];
    let toLight = lp.xyz - in.wPos;
    let d2 = dot(toLight, toLight);
    let invR2 = lc.w;
    if (invR2 > 0.0 && d2 * invR2 >= 1.0) { continue; }
    let d = sqrt(max(d2, 1e-6));
    let L = toLight / d;
    // Physically based distance attenuation similar to Three.js getDistanceAttenuation
    let distFactor = clamp(1.0 - pow(d2 * invR2, 2.0), 0.0, 1.0);
    var atten = (distFactor * distFactor) / pow(max(d, 0.1), lp.w);
    let cone = frame.indoorCone[li];
    if (cone.z > 0.5) {
      let cosAng = dot(-L, frame.indoorDir[li].xyz);
      let spot = smoothstep(frame.indoorDir[li].w, cone.x, cosAng);
      atten *= spot;
    }
    if (atten > 0.0005) {
      lo += pbrDirect(albedo, N, V, L, lc.rgb * atten, rough, metal, clearcoat, ccRough);
    }
  }

  // Hemisphere + analytical sky/room reflection IBL
  let hemiT = N.y * 0.5 + 0.5;
  let hemiRad = mix(frame.hemiGround.rgb, frame.hemiSky.rgb, hemiT) * frame.hemiSky.w;
  let R = reflect(-V, N);
  let skyR = mix(frame.hemiGround.rgb, frame.hemiSky.rgb, clamp(R.y * 0.5 + 0.5, 0.0, 1.0));
  let roomEnvCol = vec3<f32>(0.92, 0.87, 0.8);
  let iblEnv = mix(skyR, roomEnvCol, frame.scalars1.w) * frame.hemiGround.w;

  let NoV = max(dot(N, V), 1e-4);
  let f0 = mix(vec3<f32>(0.04), albedo, metal);
  let kS = f0 + (max(vec3<f32>(1.0 - rough), f0) - f0) * pow(1.0 - NoV, 5.0);
  let kD = (1.0 - kS) * (1.0 - metal);
  let indirectDiffuse = kD * (albedo / PI) * (hemiRad * 1.15 + iblEnv * 0.85) * ao;
  let indirectSpecular = kS * iblEnv * drawU.flags0.z * (1.0 - rough * 0.72) * specBoost * mix(1.0, ao, 0.7);

  var color = lo + indirectDiffuse + indirectSpecular + emissive;

  // Exponential distance fog (matching THREE.FogExp2)
  let camDist = length(frame.camPos.xyz - in.wPos);
  let fDens = frame.fogCol.w;
  let fogFactor = 1.0 - exp(-fDens * fDens * camDist * camDist);
  color = mix(color, frame.fogCol.rgb, clamp(fogFactor, 0.0, 1.0));

  return vec4<f32>(color, alpha);
}

@fragment
fn fsSceneOpaque(in: VsOut, @builtin(front_facing) frontFace: bool) -> @location(0) vec4<f32> {
  let kind = i32(drawU.emissive.w + 0.5);

  var mapCol = vec4<f32>(1.0);
  if (drawU.flags1.x > 0.5) {
    mapCol = textureSample(mapTex, texSamp, in.uv);
  }
  var normSample = vec3<f32>(0.0, 0.0, 1.0);
  if (drawU.flags1.y > 0.5) {
    normSample = textureSample(normTex, texSamp, in.uv).xyz * 2.0 - 1.0;
  }
  var roughSample = 1.0;
  if (drawU.flags1.z > 0.5) {
    roughSample = textureSample(roughTex, texSamp, in.uv).g;
  }

  let gUv = (in.wPos.xz - frame.groundBounds.xy) * frame.groundBounds.zw;
  let gSample = textureSample(groundShadowTex, clampSamp, clamp(gUv, vec2<f32>(0.001), vec2<f32>(0.999))).rg;

  let fwW = fwidth(in.wPos);
  let dp1W = dpdx(in.wPos);
  let dp2W = dpdy(in.wPos);
  let duv1 = dpdx(in.uv);
  let duv2 = dpdy(in.uv);
  let fwLocal = fwidth(in.localPos);

  let alpha = drawU.color.a * mapCol.a;
  return shadeSceneBody(
    in, frontFace, kind, mapCol, normSample, roughSample, gSample,
    fwW, dp1W, dp2W, duv1, duv2, fwLocal, alpha,
  );
}

@fragment
fn fsSceneAlphaTest(in: VsOut, @builtin(front_facing) frontFace: bool) -> @location(0) vec4<f32> {
  let kind = i32(drawU.emissive.w + 0.5);

  // Special additive street lamp pool shader
  if (kind == 4) {
    let d = length(in.uv - vec2<f32>(0.5)) * 2.0;
    let a = pow(max(1e-4, 1.0 - d), 2.2) * frame.scalars0.y * 0.55;
    if (a <= 0.002) { discard; }
    return vec4<f32>(vec3<f32>(1.0, 0.72, 0.4) * a, a);
  }

  var mapCol = vec4<f32>(1.0);
  if (drawU.flags1.x > 0.5) {
    mapCol = textureSample(mapTex, texSamp, in.uv);
  }
  var normSample = vec3<f32>(0.0, 0.0, 1.0);
  if (drawU.flags1.y > 0.5) {
    normSample = textureSample(normTex, texSamp, in.uv).xyz * 2.0 - 1.0;
  }
  var roughSample = 1.0;
  if (drawU.flags1.z > 0.5) {
    roughSample = textureSample(roughTex, texSamp, in.uv).g;
  }

  // Ground shadow map must be sampled cleanly in uniform control flow
  let gUv = (in.wPos.xz - frame.groundBounds.xy) * frame.groundBounds.zw;
  let gSample = textureSample(groundShadowTex, clampSamp, clamp(gUv, vec2<f32>(0.001), vec2<f32>(0.999))).rg;

  // Compute all derivatives in uniform control flow BEFORE any non-uniform discard
  let fwW = fwidth(in.wPos);
  let dp1W = dpdx(in.wPos);
  let dp2W = dpdy(in.wPos);
  let duv1 = dpdx(in.uv);
  let duv2 = dpdy(in.uv);
  let fwLocal = fwidth(in.localPos);

  let alpha = drawU.color.a * mapCol.a;
  if (drawU.flags0.y > 0.0 && alpha < drawU.flags0.y) { discard; }

  return shadeSceneBody(
    in, frontFace, kind, mapCol, normSample, roughSample, gSample,
    fwW, dp1W, dp2W, duv1, duv2, fwLocal, alpha,
  );
}
