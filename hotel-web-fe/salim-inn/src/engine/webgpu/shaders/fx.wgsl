struct FxUniforms {
  viewProj: mat4x4<f32>,
  viewRight: vec4<f32>,   // xyz
  viewUp: vec4<f32>,      // xyz
  viewForward: vec4<f32>, // xyz
  camPos: vec4<f32>,      // xyz, w=time
  rainParams: vec4<f32>,  // x=amount, y=opacity, z=windX, w=windZ
  seasonParams: vec4<f32>, // x=amount, y=shape, z=opacity, w=twinkle
  seasonSizeSpeed: vec4<f32>, // x=size, y=speed, z=sway, w=scale
  seasonColA: vec4<f32>,
  seasonColB: vec4<f32>,
  walkCentre: vec4<f32>,  // xyz, w=walkAlpha
  walkRadii: vec4<f32>,   // r0, r1, r2, pinReveal
  pinBase: vec4<f32>,     // xyz, w=ringRadius
};

@group(0) @binding(0) var<uniform> u: FxUniforms;

// ------------------------------------------------------------------ Rain
struct RainIn {
  @location(0) seed: vec4<f32>,
  @location(1) tail: f32,
};

struct RainOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) fade: f32,
};

@vertex
fn vsRain(v: RainIn) -> RainOut {
  var out: RainOut;
  if (v.seed.w > u.rainParams.x) {
    out.pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
    out.fade = 0.0;
    return out;
  }
  let box = vec3<f32>(46.0, 34.0, 46.0);
  let vel = vec3<f32>(u.rainParams.z, -9.5, u.rainParams.w);
  let t = u.camPos.w;
  let xz = u.camPos.xz + (v.seed.xy * box.xz - u.camPos.xz - box.xz * floor((v.seed.xy * box.xz - u.camPos.xz) / box.xz)) - 0.5 * box.xz;
  let ry = v.seed.z * box.y + t * vel.y;
  let y = u.camPos.y + (ry - box.y * floor(ry / box.y)) - 0.5 * box.y;
  let wp = vec3<f32>(xz.x, y, xz.y) - vel * 0.055 * v.tail;
  let d = length(wp - u.camPos.xyz);
  out.fade = smoothstep(1.2, 3.5, d) * (1.0 - smoothstep(0.32 * box.x, 0.5 * box.x, d));
  out.pos = u.viewProj * vec4<f32>(wp, 1.0);
  return out;
}

@fragment
fn fsRain(in: RainOut) -> @location(0) vec4<f32> {
  if (in.fade <= 0.001) { discard; }
  return vec4<f32>(vec3<f32>(0.78, 0.82, 0.88), u.rainParams.y * in.fade);
}

// ------------------------------------------------------------------ Seasonal Billboard Particles
struct SeasonOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) fade: f32,
  @location(2) mixv: f32,
  @location(3) phase: f32,
  @location(4) rot: f32,
  @location(5) roll: f32,
};

@vertex
fn vsSeason(@builtin(vertex_index) vid: u32, @location(0) seed: vec4<f32>) -> SeasonOut {
  var out: SeasonOut;
  if (seed.w > u.seasonParams.x) {
    out.pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
    out.fade = 0.0;
    out.uv = vec2<f32>(0.0);
    out.mixv = 0.0; out.phase = 0.0; out.rot = 0.0; out.roll = 0.0;
    return out;
  }
  var q = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
    vec2<f32>(-1.0,  1.0), vec2<f32>(1.0, -1.0), vec2<f32>( 1.0, 1.0),
  );
  let box = vec3<f32>(46.0, 34.0, 46.0);
  let t = u.camPos.w;
  let gust = sin(t * 0.48) * 1.35 + sin(t * 1.15 + seed.x * 3.0) * 0.65;
  let swayX = (sin(t * 1.15 + seed.z * 6.2831 + seed.x * 4.0) + gust * 0.55) * u.seasonSizeSpeed.z;
  let swayZ = cos(t * 0.92 + seed.w * 6.2831 + seed.y * 4.0) * u.seasonSizeSpeed.z * 0.72;
  let mpx = seed.xy * box.xz - u.camPos.xz + vec2<f32>(swayX, swayZ);
  let xz = u.camPos.xz + (mpx - box.xz * floor(mpx / box.xz)) - 0.5 * box.xz;
  let my = seed.z * box.y + t * u.seasonSizeSpeed.y;
  let y = u.camPos.y + (my - box.y * floor(my / box.y)) - 0.5 * box.y;
  let center = vec3<f32>(xz.x, y, xz.y);
  let d = length(center - u.camPos.xyz);
  let worldSz = clamp(u.seasonSizeSpeed.x * (0.72 + 0.65 * seed.w) * 0.015, 0.015, 0.14);
  let corner = q[vid % 6u];
  let wp = center + (u.viewRight.xyz * corner.x + u.viewUp.xyz * corner.y) * worldSz;
  out.pos = u.viewProj * vec4<f32>(wp, 1.0);
  out.uv = corner;
  out.fade = smoothstep(1.2, 4.0, d) * (1.0 - smoothstep(0.3 * box.x, 0.5 * box.x, d));
  out.mixv = fract(seed.x * 13.37 + seed.y * 7.13);
  out.phase = seed.z * 6.2831 + t * 2.4;
  out.rot = seed.y * 6.2831 + t * (seed.x - 0.5) * 1.8;
  out.roll = abs(cos(t * 2.1 + seed.z * 6.2831));
  return out;
}

fn rotate2(p: vec2<f32>, a: f32) -> vec2<f32> {
  let c = cos(a);
  let s = sin(a);
  return vec2<f32>(c * p.x - s * p.y, s * p.x + c * p.y);
}

@fragment
fn fsSeason(in: SeasonOut) -> @location(0) vec4<f32> {
  if (in.fade <= 0.001) { discard; }
  let p = rotate2(in.uv, in.rot);
  let r = length(p);
  if (r > 1.0) { discard; }
  var mask = pow(max(1e-4, 1.0 - r), 1.55);
  var col = mix(u.seasonColA.rgb, u.seasonColB.rgb, in.mixv);
  let shp = u.seasonParams.y;
  if (shp < 0.5) {
    // Christmas: sculpted minimalist 3D-lit falling snowballs
    let softness = mix(0.28, 0.08, smoothstep(0.0, 1.0, in.mixv));
    let silhouette = smoothstep(1.0, max(0.35, 1.0 - softness), r);
    let z = sqrt(max(0.0, 1.0 - r * r));
    let normal = normalize(vec3<f32>(in.uv.x, in.uv.y, z));
    let lightDir = normalize(vec3<f32>(-0.35, 0.48, 0.80));
    let diffuse = max(0.0, dot(normal, lightDir));
    let halfVec = normalize(lightDir + vec3<f32>(0.0, 0.0, 1.0));
    let spec = pow(max(0.0, dot(normal, halfVec)), 18.0);
    let rim = pow(max(0.0, 1.0 - z), 1.8) * 0.14;
    col = col * (0.82 + 0.28 * diffuse + spec * 0.22 + rim);
    mask = silhouette;
  } else if (shp < 1.5) {
    let ang = atan2(p.y, p.x);
    let star = smoothstep(0.45, 0.1, abs(sin(ang * 4.0))) * smoothstep(1.0, 0.18, r);
    mask = max(smoothstep(0.35, 0.0, r), star * 0.95);
  } else if (shp < 2.5) {
    if (in.mixv < 0.52) {
      let ang = atan2(p.y, p.x);
      let petal = smoothstep(0.95, 0.42, r / (0.68 + 0.32 * cos(ang * 5.0)));
      mask = petal;
    } else {
      let er = length(vec2<f32>(p.x / max(0.22, in.roll), p.y));
      mask = smoothstep(0.95, 0.72, er);
    }
  } else if (shp < 3.5) {
    // Deepavali: warm ember / diya flame teardrop & gentle sparkler glint
    if (in.mixv > 0.45) {
      let fp = vec2<f32>(in.uv.x * (1.2 + 0.35 * in.uv.y), -in.uv.y * 0.92 + 0.12);
      mask = smoothstep(0.74, 0.16, length(fp));
    } else {
      let ang = atan2(p.y, p.x);
      let spark = pow(max(0.0, cos(ang * 4.0)), 8.0) * smoothstep(1.0, 0.08, r);
      mask = max(smoothstep(0.3, 0.0, r), spark);
    }
  } else if (shp < 4.5) {
    // New Year: champagne pearl orb + 4-pt star glint
    if (in.mixv > 0.65) {
      let ang = atan2(p.y, p.x);
      let glint = pow(max(0.0, cos(ang * 2.0)), 10.0) * smoothstep(1.0, 0.08, r);
      mask = max(smoothstep(0.3, 0.0, r), glint);
    } else {
      let rim = smoothstep(0.92, 0.68, r);
      let core = smoothstep(0.45, 0.0, r) * 0.4;
      mask = max(core, rim * 0.88);
    }
  } else {
    // Merdeka: crisp minimalist star & celebratory ribbon fleck
    if (in.mixv > 0.55) {
      let ang = atan2(p.y, p.x);
      let starR = 0.48 + 0.38 * cos(ang * 7.0);
      mask = smoothstep(starR, starR - 0.22, r);
    } else {
      let cp = vec2<f32>(p.x / max(0.28, in.roll), p.y * 1.65);
      mask = smoothstep(0.72, 0.48, max(abs(cp.x), abs(cp.y)));
    }
  }
  let tw = mix(1.0, 0.65 + 0.35 * sin(in.phase), u.seasonParams.w);
  let a = clamp(mask * in.fade * u.seasonParams.z * tw, 0.0, 1.0);
  if (a <= 0.002) { discard; }
  return vec4<f32>(col * a, a);
}

// ------------------------------------------------------------------ Ground Quads (Hotspot pin rings & Walk rings)
struct GroundOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) localXZ: vec2<f32>,
  @location(1) extra: f32,
};

@vertex
fn vsWalkRings(@builtin(vertex_index) vid: u32) -> GroundOut {
  var c = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
    vec2<f32>(-1.0,  1.0), vec2<f32>(1.0, -1.0), vec2<f32>( 1.0, 1.0),
  );
  let R = u.pinBase.w;
  let lp = c[vid] * R;
  let wp = vec3<f32>(u.walkCentre.x + lp.x, 0.45, u.walkCentre.z + lp.y);
  var out: GroundOut;
  out.pos = u.viewProj * vec4<f32>(wp, 1.0);
  out.localXZ = lp;
  out.extra = u.walkCentre.w;
  return out;
}

fn ringFalloff(d: f32, r: f32, w: f32) -> f32 {
  if (r < 0.5) { return 0.0; }
  let x = (d - r) / w;
  return exp(-x * x);
}

@fragment
fn fsWalkRings(in: GroundOut) -> @location(0) vec4<f32> {
  if (in.extra <= 0.002) { discard; }
  let d = length(in.localXZ);
  var a = 0.0;
  let r0 = u.walkRadii.x;
  let r1 = u.walkRadii.y;
  let r2 = u.walkRadii.z;
  a += ringFalloff(d, r0, 0.9) * 0.9 + ringFalloff(d, r0, 5.0) * 0.22;
  a += ringFalloff(d, r1, 0.9) * 0.9 + ringFalloff(d, r1, 5.0) * 0.22;
  a += ringFalloff(d, r2, 0.9) * 0.9 + ringFalloff(d, r2, 5.0) * 0.22;
  a += 0.05 * (1.0 - smoothstep(0.0, max(r0, 0.001), d)) * step(0.5, r0);
  let gold = vec3<f32>(0.83, 0.66, 0.28) * 1.6;
  return vec4<f32>(gold * (a * in.extra), a * in.extra);
}

@vertex
fn vsPinRings(@builtin(vertex_index) vid: u32) -> GroundOut {
  var c = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
    vec2<f32>(-1.0,  1.0), vec2<f32>(1.0, -1.0), vec2<f32>( 1.0, 1.0),
  );
  let lp = c[vid] * 6.5;
  let wp = vec3<f32>(u.pinBase.x + lp.x, 0.22, u.pinBase.z + lp.y);
  var out: GroundOut;
  out.pos = u.viewProj * vec4<f32>(wp, 1.0);
  out.localXZ = lp;
  out.extra = u.walkRadii.w;
  return out;
}

@fragment
fn fsPinRings(in: GroundOut) -> @location(0) vec4<f32> {
  if (in.extra <= 0.002) { discard; }
  let d = length(in.localXZ);
  let g = smoothstep(0.15, 0.0, abs(d - 2.35)) * 0.75
        + smoothstep(0.15, 0.0, abs(d - 3.95)) * 0.55
        + smoothstep(0.15, 0.0, abs(d - 5.55)) * 0.35;
  if (g <= 0.002) { discard; }
  let gold = vec3<f32>(0.83, 0.66, 0.28) * 2.2;
  let a = g * in.extra;
  return vec4<f32>(gold * a, a);
}

@vertex
fn vsPinBeam(@builtin(vertex_index) vid: u32) -> GroundOut {
  // Billboarded vertical beam at pinBase
  var c = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(-1.0, 1.0),
    vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>( 1.0, 1.0),
  );
  let uv = c[vid];
  let rad = mix(0.42, 0.07, uv.y);
  let wp = u.pinBase.xyz + vec3<f32>(0.0, uv.y * 34.0, 0.0) + u.viewRight.xyz * (uv.x * rad);
  var out: GroundOut;
  out.pos = u.viewProj * vec4<f32>(wp, 1.0);
  out.localXZ = uv;
  out.extra = u.walkRadii.w * 0.5;
  return out;
}

@fragment
fn fsPinBeam(in: GroundOut) -> @location(0) vec4<f32> {
  if (in.extra <= 0.002) { discard; }
  let vRim = max(1e-4, 1.0 - abs(in.localXZ.x));
  let y = in.localXZ.y;
  let a = smoothstep(0.0, 0.3, y) * pow(max(1e-4, 1.0 - y), 1.4) * (vRim * vRim) * in.extra;
  let gold = vec3<f32>(0.83, 0.66, 0.28) * 1.8;
  return vec4<f32>(gold * a, a);
}
