struct CinemaUniforms {
  texAspectScale: vec2<f32>,
  exposure: f32,
  roomBlend: f32,
  nightAmt: f32,
  dayAmt: f32,
  cloudAmt: f32,
  rainAmt: f32,
  stormAmt: f32,
  hazeAmt: f32,
  outIsSrgb: f32,
  pad0: f32,
};

@group(0) @binding(0) var videoTex: texture_2d<f32>;
@group(0) @binding(1) var roomTex: texture_2d<f32>;
@group(0) @binding(2) var linSamp: sampler;
@group(0) @binding(3) var<uniform> u: CinemaUniforms;

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
};

@vertex
fn vsCinema(@builtin(vertex_index) vid: u32) -> VsOut {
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

fn srgbToLin(c: vec3<f32>) -> vec3<f32> {
  return select(
    pow((max(c, vec3<f32>(0.0)) + 0.055) / 1.055, vec3<f32>(2.4)),
    c / 12.92,
    c <= vec3<f32>(0.04045),
  );
}

fn linToSrgb(c: vec3<f32>) -> vec3<f32> {
  let cl = max(c, vec3<f32>(0.0));
  return select(
    1.055 * pow(cl, vec3<f32>(1.0 / 2.4)) - 0.055,
    cl * 12.92,
    cl <= vec3<f32>(0.0031308),
  );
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
  let x2 = val * val;
  let x4 = x2 * x2;
  val = 15.5 * x4 * x2 - 40.14 * x4 * val + 31.96 * x4 - 6.868 * x2 * val + 0.4298 * x2 + 0.1191 * val - 0.00232;
  val = agx_mat_inv * val;
  return pow(clamp(val, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(2.2));
}

@fragment
fn fsCinema(in: VsOut) -> @location(0) vec4<f32> {
  let vidUv = clamp(vec2<f32>(0.5) + (in.uv - 0.5) * u.texAspectScale, vec2<f32>(0.0), vec2<f32>(1.0));
  let vidSrgb = textureSampleLevel(videoTex, linSamp, vidUv, 0.0).rgb;
  var lin = srgbToLin(vidSrgb);

  // Live weather & time-of-day grading over hardware-decoded dusk rail
  let coolTint = vec3<f32>(0.78, 0.88, 0.96);
  let nightTint = vec3<f32>(0.24, 0.40, 0.36);
  let dayBoost = mix(vec3<f32>(1.0), vec3<f32>(1.14, 1.18, 1.24), u.dayAmt);
  lin *= dayBoost * mix(1.0, 0.72, u.cloudAmt * 0.65 + u.rainAmt * 0.45);
  lin = mix(lin, lin * coolTint, clamp(u.cloudAmt * 0.45 + u.rainAmt * 0.65 + u.hazeAmt * 0.3, 0.0, 0.85));
  lin = mix(lin, lin * nightTint, clamp(u.nightAmt + u.stormAmt * 0.55, 0.0, 0.9));
  lin *= clamp(u.exposure / 0.86, 0.5, 1.6);

  var srgb = clamp(linToSrgb(lin), vec3<f32>(0.0), vec3<f32>(1.0));
  if (u.roomBlend > 0.001) {
    let roomHdr = textureSampleLevel(roomTex, linSamp, in.uv, 0.0).rgb;
    let roomLin = agxToneMap(roomHdr * u.exposure);
    let roomSrgb = clamp(linToSrgb(roomLin), vec3<f32>(0.0), vec3<f32>(1.0));
    srgb = mix(srgb, roomSrgb, u.roomBlend);
  }

  let outCol = select(srgb, srgbToLin(srgb), u.outIsSrgb > 0.5);
  return vec4<f32>(outCol, 1.0);
}
