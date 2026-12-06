struct SplatRenderUniforms {
  skyZenith: vec4<f32>,
  skyHorizon: vec4<f32>,
  moodTint: vec4<f32>, // rgb scale, w = exposure scale
  roomBlend: vec4<f32>, // x = roomBlend, y = outIsSrgb
};

struct ProjectedSplat {
  centerAndAxisA: vec4<f32>,
  axisBAndPad: vec4<f32>,
  rgba: vec4<f32>,
};

struct DynamicSortStateRead {
  visCount: u32,
  numGroups: u32,
  pad0: u32,
  pad1: u32,
};

@group(0) @binding(0) var<uniform> uRen: SplatRenderUniforms;
@group(0) @binding(1) var<storage, read> projSplats: array<ProjectedSplat>;
@group(0) @binding(2) var<storage, read> sortedIdx: array<u32>;
@group(0) @binding(3) var<storage, read> dynState: DynamicSortStateRead;

struct SkyOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
};

@vertex
fn vsSkySplat(@builtin(vertex_index) vid: u32) -> SkyOut {
  var p = array<vec2<f32>, 3>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>(3.0, -1.0),
    vec2<f32>(-1.0, 3.0),
  );
  let pos = p[vid];
  var out: SkyOut;
  out.pos = vec4<f32>(pos, 0.0, 1.0);
  out.uv = vec2<f32>(pos.x * 0.5 + 0.5, 0.5 - pos.y * 0.5);
  return out;
}

@fragment
fn fsSkySplat(in: SkyOut) -> @location(0) vec4<f32> {
  let t = clamp(pow(1.0 - in.uv.y, 1.4), 0.0, 1.0);
  let col = mix(uRen.skyHorizon.rgb, uRen.skyZenith.rgb, t) * uRen.moodTint.rgb;
  return vec4<f32>(col, 1.0);
}

struct SplatOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) local: vec2<f32>,
  @location(1) col: vec4<f32>,
};

@vertex
fn vsSplat(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32) -> SplatOut {
  var corners = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>(1.0, -1.0),
    vec2<f32>(1.0, 1.0),
    vec2<f32>(-1.0, -1.0),
    vec2<f32>(1.0, 1.0),
    vec2<f32>(-1.0, 1.0),
  );
  var out: SplatOut;
  if (iid >= dynState.visCount) {
    out.pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
    out.local = vec2<f32>(0.0);
    out.col = vec4<f32>(0.0);
    return out;
  }
  let idx = sortedIdx[iid];
  let sp = projSplats[idx];
  if (sp.rgba.a <= 0.004) {
    out.pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
    out.local = vec2<f32>(0.0);
    out.col = vec4<f32>(0.0);
    return out;
  }
  let q = corners[vid];
  let ndc = sp.centerAndAxisA.xy + q.x * sp.centerAndAxisA.zw + q.y * sp.axisBAndPad.xy;
  out.pos = vec4<f32>(ndc, 0.0, 1.0);
  out.local = q * 2.6;
  out.col = vec4<f32>(sp.rgba.rgb * uRen.moodTint.rgb * uRen.moodTint.w, sp.rgba.a);
  return out;
}

@fragment
fn fsSplat(in: SplatOut) -> @location(0) vec4<f32> {
  let r2 = dot(in.local, in.local);
  if (r2 > 6.76) { discard; }
  let g = exp(-0.5 * r2);
  let a = clamp(in.col.a * g, 0.0, 1.0);
  if (a < 0.004) { discard; }
  let c = clamp(in.col.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
  return vec4<f32>(c * a, a);
}
