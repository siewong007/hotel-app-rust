struct SkyUniforms {
  invViewProj: mat4x4<f32>,
  camPos: vec4<f32>,     // xyz, w=time
  sunDir: vec4<f32>,     // xyz, w=skyIntensity
  zenith: vec4<f32>,
  upper: vec4<f32>,
  horizonSun: vec4<f32>,
  horizonAnti: vec4<f32>,
  belt: vec4<f32>,
  shadowCol: vec4<f32>,
  ground: vec4<f32>,
  glow: vec4<f32>,
  cloudParams: vec4<f32>, // x=cover, y=grey, z=dim, w=opacity
};

@group(0) @binding(0) var<uniform> u: SkyUniforms;

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) ndc: vec2<f32>,
};

@vertex
fn vsSky(@builtin(vertex_index) vid: u32) -> VsOut {
  var p = array<vec2<f32>, 3>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>(3.0, -1.0),
    vec2<f32>(-1.0, 3.0),
  );
  var out: VsOut;
  // Depth 1.0 (far plane in WebGPU [0, 1])
  out.pos = vec4<f32>(p[vid], 1.0, 1.0);
  out.ndc = p[vid];
  return out;
}

fn h12(p: vec2<f32>) -> f32 {
  var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.x + p3.y) * p3.z);
}

fn vnoise(p: vec2<f32>) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let k = f * f * (3.0 - 2.0 * f);
  return mix(
    mix(h12(i), h12(i + vec2<f32>(1.0, 0.0)), k.x),
    mix(h12(i + vec2<f32>(0.0, 1.0)), h12(i + vec2<f32>(1.0, 1.0)), k.x),
    k.y,
  );
}

fn fbm4(p_in: vec2<f32>) -> f32 {
  var p = p_in;
  var a = 0.0;
  var w = 0.5;
  for (var i = 0; i < 4; i++) {
    a += vnoise(p) * w;
    p = p * 2.07 + vec2<f32>(13.1, 7.7);
    w *= 0.5;
  }
  return a;
}

@fragment
fn fsSky(in: VsOut) -> @location(0) vec4<f32> {
  let wp = u.invViewProj * vec4<f32>(in.ndc, 1.0, 1.0);
  let d = normalize(wp.xyz / wp.w - u.camPos.xyz);
  let el = d.y;
  let hz = normalize(d.xz + vec2<f32>(1e-5, 1e-5));
  let sHz = normalize(u.sunDir.xz + vec2<f32>(1e-5, 1e-5));
  let toward = clamp(dot(hz, sHz) * 0.5 + 0.5, 0.0, 1.0);
  let h = max(el, 0.0);

  let horizon = mix(u.horizonAnti.rgb, u.horizonSun.rgb, pow(toward, 2.4));
  var col = mix(horizon, u.upper.rgb, smoothstep(0.0, 0.32, h));
  col = mix(col, u.zenith.rgb, smoothstep(0.28, 0.95, h));

  let anti = pow(max(1.0 - toward, 0.0), 1.6);
  col = mix(col, u.shadowCol.rgb, anti * (1.0 - smoothstep(0.0, 0.055, h)) * 0.7);
  col = mix(col, u.belt.rgb, anti * smoothstep(0.035, 0.09, h) * (1.0 - smoothstep(0.11, 0.3, h)) * 0.6);

  let c = clamp(dot(d, normalize(u.sunDir.xyz)), 0.0, 1.0);
  col += u.glow.rgb * (pow(c, 6.0) * 0.55 + pow(c, 48.0) * 1.2 + smoothstep(0.99955, 0.9998, c) * 14.0);
  col = mix(col, u.ground.rgb, smoothstep(0.0, -0.06, el));
  col *= u.sunDir.w;

  // High cloud deck projection onto horizontal plane y = 1100
  let cloudOpacity = u.cloudParams.w;
  if (cloudOpacity > 0.002) {
    let dy = d.y;
    let planeY = 1100.0;
    let t = (planeY - u.camPos.y) / select(dy, 0.0001, abs(dy) < 0.0001);
    if (t > 0.0 && t < 30000.0) {
      let hitXZ = u.camPos.xz + d.xz * t;
      let drift = vec2<f32>(u.camPos.w * 28.0, u.camPos.w * 8.0);
      let n = fbm4(hitXZ * 0.00028 + drift * 0.00028);
      let cov = u.cloudParams.x;
      let dense = smoothstep(0.62 - cov * 0.36, 0.85 - cov * 0.25, n);
      let distFade = 1.0 - smoothstep(4500.0, 22000.0, t);
      let ca = dense * cloudOpacity * distFade * (0.45 + 0.45 * cov);
      let baseLit = mix(vec3<f32>(0.96, 0.82, 0.76), vec3<f32>(0.68, 0.7, 0.74), u.cloudParams.y) * (1.0 - 0.82 * u.cloudParams.z);
      let rim = pow(clamp(dot(d, normalize(u.sunDir.xyz)), 0.0, 1.0), 4.0) * (1.0 - u.cloudParams.y * 0.75);
      let cloudCol = baseLit + u.glow.rgb * rim * 0.45;
      col = mix(col, cloudCol, clamp(ca, 0.0, 0.95));
    }
  }

  return vec4<f32>(col, 1.0);
}
