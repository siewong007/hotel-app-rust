struct CompositeUniforms {
  texelSize: vec2<f32>,
  exposure: f32,
  sharpen: f32,
  dofWeight: f32,
  focusDist: f32,
  nearPlane: f32,
  farPlane: f32,
  bloomOpacity: f32,
  gradeSplit: f32,
  contrast: f32,
  sat: f32,
  shadowTint: vec4<f32>, // xyz
  highTint: vec4<f32>,   // xyz
  grainOpacity: f32,
  vigOffset: f32,
  vigDarkness: f32,
  time: f32,
  outIsSrgb: f32,
  pad0: f32,
  pad1: f32,
  pad2: f32,
};

@group(0) @binding(0) var hdrTex: texture_2d<f32>;
@group(0) @binding(1) var bloomTex: texture_2d<f32>;
@group(0) @binding(2) var depthTex: texture_depth_2d;
@group(0) @binding(3) var linSamp: sampler;
@group(0) @binding(4) var<uniform> u: CompositeUniforms;

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
};

@vertex
fn vsComp(@builtin(vertex_index) vid: u32) -> VsOut {
  var p = array<vec2<f32>, 3>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>(3.0, -1.0),
    vec2<f32>(-1.0, 3.0),
  );
  let pos = p[vid];
  var out: VsOut;
  out.pos = vec4<f32>(pos, 0.0, 1.0);
  out.uv = vec2<f32>(pos.x * 0.5 + 0.5, 0.5 - pos.y * 0.5);
  return out;
}

fn casProxy(c: vec3<f32>) -> vec3<f32> {
  return c / (1.0 + c);
}

fn agxDefaultContrastApprox(x: vec3<f32>) -> vec3<f32> {
  let x2 = x * x;
  let x4 = x2 * x2;
  return 15.5 * x4 * x2
    - 40.14 * x4 * x
    + 31.96 * x4
    - 6.868 * x2 * x
    + 0.4298 * x2
    + 0.1191 * x
    - 0.00232;
}

fn agxToneMap(col: vec3<f32>) -> vec3<f32> {
  let agx_mat = mat3x3<f32>(
    vec3<f32>(0.856627153315983, 0.137318972929847, 0.11189821299995),
    vec3<f32>(0.0951212405381588, 0.761241990602591, 0.0767994186031903),
    vec3<f32>(0.0482516061458583, 0.101439036467562, 0.811302368396859),
  );
  let agx_mat_inv = mat3x3<f32>(
    vec3<f32>(1.1271005818144368, -0.1413297634984383, -0.14132976349843826),
    vec3<f32>(-0.11060664309660323, 1.157823702216272, -0.11060664309660294),
    vec3<f32>(-0.016493938717834573, -0.016493938717834257, 1.2519364065950405),
  );
  let minEv = -12.47393;
  let maxEv = 4.026069;
  var val = agx_mat * max(col, vec3<f32>(0.0));
  val = clamp(log2(max(val, vec3<f32>(1e-10))), vec3<f32>(minEv), vec3<f32>(maxEv));
  val = (val - minEv) / (maxEv - minEv);
  val = agxDefaultContrastApprox(val);
  val = agx_mat_inv * val;
  val = pow(clamp(val, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(2.2));
  return val;
}

fn rand(uv: vec2<f32>) -> f32 {
  return fract(sin(dot(uv, vec2<f32>(12.9898, 78.233))) * 43758.5453);
}

fn linearDepth(d: f32) -> f32 {
  // WebGPU Z maps [near, far] -> [0, 1]
  return (u.farPlane * u.nearPlane) / max(u.farPlane - d * (u.farPlane - u.nearPlane), 1e-4);
}

fn lumaPerceptual(c: vec3<f32>) -> f32 {
  return sqrt(max(dot(c, vec3<f32>(0.299, 0.587, 0.114)), 0.0));
}

fn tonemapQuick(c: vec3<f32>) -> vec3<f32> {
  return agxToneMap(c * u.exposure);
}

@fragment
fn fsComp(in: VsOut) -> @location(0) vec4<f32> {
  let uv = in.uv;
  let e = textureSampleLevel(hdrTex, linSamp, uv, 0.0).rgb;
  var col = e;

  // Lightweight FXAA 3.11 edge blend in HDR sample space when not blurred by DOF
  let lM = lumaPerceptual(tonemapQuick(e));
  let sN = textureSampleLevel(hdrTex, linSamp, uv + vec2<f32>(0.0, -u.texelSize.y), 0.0).rgb;
  let sS = textureSampleLevel(hdrTex, linSamp, uv + vec2<f32>(0.0,  u.texelSize.y), 0.0).rgb;
  let sW = textureSampleLevel(hdrTex, linSamp, uv + vec2<f32>(-u.texelSize.x, 0.0), 0.0).rgb;
  let sE = textureSampleLevel(hdrTex, linSamp, uv + vec2<f32>( u.texelSize.x, 0.0), 0.0).rgb;
  let lN = lumaPerceptual(tonemapQuick(sN));
  let lS = lumaPerceptual(tonemapQuick(sS));
  let lW = lumaPerceptual(tonemapQuick(sW));
  let lE = lumaPerceptual(tonemapQuick(sE));
  let lMin = min(lM, min(min(lN, lS), min(lW, lE)));
  let lMax = max(lM, max(max(lN, lS), max(lW, lE)));
  let lRange = lMax - lMin;
  if (lRange > max(0.05, lMax * 0.14)) {
    let dir = vec2<f32>(-((lN + lS) - 2.0 * lM), (lW + lE) - 2.0 * lM);
    let absD = max(abs(dir.x), abs(dir.y));
    if (absD > 1e-4) {
      let stepUv = clamp(dir / (absD * 1.5), vec2<f32>(-1.5), vec2<f32>(1.5)) * u.texelSize;
      let a0 = textureSampleLevel(hdrTex, linSamp, uv + stepUv * 0.35, 0.0).rgb;
      let a1 = textureSampleLevel(hdrTex, linSamp, uv - stepUv * 0.35, 0.0).rgb;
      col = mix(e, (a0 + a1) * 0.5, 0.65);
    }
  }

  // Contrast-adaptive sharpen
  if (u.sharpen > 0.001) {
    let E = casProxy(col); let B = casProxy(sN); let D = casProxy(sW); let F = casProxy(sE); let H = casProxy(sS);
    let mn = min(E, min(min(B, D), min(F, H)));
    let mx = max(E, max(max(B, D), max(F, H)));
    let amp = sqrt(clamp(min(mn, 1.0 - mx) / max(mx, vec3<f32>(1e-4)), vec3<f32>(0.0), vec3<f32>(1.0)));
    let w = -amp / mix(8.0, 5.0, u.sharpen);
    col = max((col + (sN + sW + sE + sS) * w) / (1.0 + 4.0 * w), vec3<f32>(0.0));
  }

  // Depth of field (shallow focus indoors Ch.5 & Ch.6)
  if (u.dofWeight > 0.001) {
    let dims = textureDimensions(hdrTex);
    let px = clamp(vec2<i32>(uv * vec2<f32>(dims)), vec2<i32>(0), vec2<i32>(dims) - vec2<i32>(1));
    let rawD = textureLoad(depthTex, px, 0);
    let z = linearDepth(rawD);
    let coc = clamp(abs(z - u.focusDist) / 6.0, 0.0, 1.0) * u.dofWeight;
    if (coc > 0.02) {
      let taps = array<vec2<f32>, 8>(
        vec2<f32>(-0.707, -0.707), vec2<f32>(0.0, -1.0), vec2<f32>(0.707, -0.707), vec2<f32>(-1.0, 0.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(-0.707, 0.707), vec2<f32>(0.0, 1.0), vec2<f32>(0.707, 0.707),
      );
      var blur = col;
      let rad = u.texelSize * coc * 5.0;
      for (var i = 0; i < 8; i++) {
        blur += textureSampleLevel(hdrTex, linSamp, uv + taps[i] * rad, 0.0).rgb;
      }
      col = mix(col, blur / 9.0, clamp(coc * 0.85, 0.0, 1.0));
    }
  }

  // Bloom
  if (u.bloomOpacity > 0.001) {
    col += textureSampleLevel(bloomTex, linSamp, uv, 0.0).rgb * u.bloomOpacity;
  }

  // Exposure + AgX tone mapping -> linear [0, 1] -> sRGB grade matching postprocessing
  col = agxToneMap(col * u.exposure);

  // Split-tone film grade
  let lum = dot(col, vec3<f32>(0.2126, 0.7152, 0.0722));
  col = mix(vec3<f32>(lum), col, u.sat);
  col = clamp(0.5 + (col - 0.5) * u.contrast, vec3<f32>(0.0), vec3<f32>(1.0));
  col = col * col * (3.0 - 2.0 * col) * 0.35 + col * 0.65;
  let wgt = smoothstep(0.0, 1.0, lum);
  col += (u.shadowTint.rgb * (1.0 - wgt) + u.highTint.rgb * wgt) * u.gradeSplit;
  col = clamp(col, vec3<f32>(0.0), vec3<f32>(1.0));

  // Vignette (offset 0.32, darkness 0.42)
  let vc = (uv - 0.5) * length(vec2<f32>(1.0, 1.0));
  let vig = smoothstep(u.vigOffset, u.vigOffset + 0.75, length(vc));
  col *= 1.0 - vig * u.vigDarkness;

  // Overlay grain
  if (u.grainOpacity > 0.0005) {
    let n = rand(uv + fract(u.time * 0.137));
    let overlay = mix(2.0 * col * n, 1.0 - 2.0 * (1.0 - col) * (1.0 - n), step(vec3<f32>(0.5), col));
    col = mix(col, overlay, u.grainOpacity);
  }

  // Triangular-PDF 8-bit dither + linear->sRGB encode (when swapchain is non-srgb; handle explicitly cleanly)
  let srgb = select(
    1.055 * pow(max(col, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055,
    col * 12.92,
    col <= vec3<f32>(0.0031308),
  );
  let dither = (rand(uv * 1.7 + 0.3) + rand(uv * 2.3 + 0.7) - 1.0) / 255.0;
  let finalCol = select(srgb, col, u.outIsSrgb > 0.5);
  return vec4<f32>(clamp(finalCol + dither, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
