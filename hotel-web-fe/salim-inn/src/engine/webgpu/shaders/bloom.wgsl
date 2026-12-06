struct BloomParams {
  invSize: vec2<f32>, // 1 / dstWidth, 1 / dstHeight
  threshold: f32,
  knee: f32,
  intensity: f32,
  radius: f32,
  firstPass: f32,
  pad: f32,
};

@group(0) @binding(0) var srcTex: texture_2d<f32>;
@group(0) @binding(1) var srcSamp: sampler;
@group(0) @binding(2) var dstTex: texture_storage_2d<rgba16float, write>;
@group(0) @binding(3) var<uniform> bp: BloomParams;

fn karisThreshold(c: vec3<f32>) -> vec3<f32> {
  let l = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
  let soft = clamp(l - bp.threshold + bp.knee, 0.0, 2.0 * bp.knee);
  let k = (soft * soft) / (4.0 * max(bp.knee, 1e-4) + 1e-4);
  let contrib = max(k, l - bp.threshold) / max(l, 1e-4);
  return c * max(contrib, 0.0);
}

@compute @workgroup_size(8, 8)
fn csDownsample(@builtin(global_invocation_id) gid: vec3<u32>) {
  let dims = textureDimensions(dstTex);
  if (gid.x >= dims.x || gid.y >= dims.y) { return; }
  let uv = (vec2<f32>(gid.xy) + 0.5) * bp.invSize;
  let o = bp.invSize * 0.5;

  let c0 = textureSampleLevel(srcTex, srcSamp, uv, 0.0).rgb;
  let c1 = textureSampleLevel(srcTex, srcSamp, uv + vec2<f32>(-o.x, -o.y), 0.0).rgb;
  let c2 = textureSampleLevel(srcTex, srcSamp, uv + vec2<f32>( o.x, -o.y), 0.0).rgb;
  let c3 = textureSampleLevel(srcTex, srcSamp, uv + vec2<f32>(-o.x,  o.y), 0.0).rgb;
  let c4 = textureSampleLevel(srcTex, srcSamp, uv + vec2<f32>( o.x,  o.y), 0.0).rgb;

  var acc = (c0 * 0.5 + (c1 + c2 + c3 + c4) * 0.125);
  if (bp.firstPass > 0.5) {
    acc = karisThreshold(acc);
  }
  textureStore(dstTex, gid.xy, vec4<f32>(min(acc, vec3<f32>(16.0)), 1.0));
}

// Single-pass 5-mip shared-memory SPD downsample (all 5 mips in 1 dispatch)
@group(0) @binding(4) var spdDst1: texture_storage_2d<rgba16float, write>;
@group(0) @binding(5) var spdDst2: texture_storage_2d<rgba16float, write>;
@group(0) @binding(6) var spdDst3: texture_storage_2d<rgba16float, write>;
@group(0) @binding(7) var spdDst4: texture_storage_2d<rgba16float, write>;

var<workgroup> spdTile: array<vec3<f32>, 256>;

@compute @workgroup_size(16, 16)
fn csBloomSpd(
  @builtin(global_invocation_id) gid: vec3<u32>,
  @builtin(local_invocation_id) lid: vec3<u32>,
  @builtin(workgroup_id) wg: vec3<u32>,
) {
  let d0 = textureDimensions(dstTex);
  let uv = (vec2<f32>(gid.xy) + 0.5) * bp.invSize;
  let o = bp.invSize * 0.5;

  let s0 = textureSampleLevel(srcTex, srcSamp, uv, 0.0).rgb;
  let s1 = textureSampleLevel(srcTex, srcSamp, uv + vec2<f32>(-o.x, -o.y), 0.0).rgb;
  let s2 = textureSampleLevel(srcTex, srcSamp, uv + vec2<f32>( o.x, -o.y), 0.0).rgb;
  let s3 = textureSampleLevel(srcTex, srcSamp, uv + vec2<f32>(-o.x,  o.y), 0.0).rgb;
  let s4 = textureSampleLevel(srcTex, srcSamp, uv + vec2<f32>( o.x,  o.y), 0.0).rgb;
  var v0 = min(karisThreshold(s0 * 0.5 + (s1 + s2 + s3 + s4) * 0.125), vec3<f32>(16.0));
  if (gid.x >= d0.x || gid.y >= d0.y) {
    v0 = vec3<f32>(0.0);
  } else {
    textureStore(dstTex, gid.xy, vec4<f32>(v0, 1.0));
  }
  let lx = lid.x;
  let ly = lid.y;
  spdTile[ly * 16u + lx] = v0;
  workgroupBarrier();

  // Mip 1 (8x8 active)
  var v1 = vec3<f32>(0.0);
  if ((lx & 1u) == 0u && (ly & 1u) == 0u) {
    let i = ly * 16u + lx;
    v1 = (spdTile[i] + spdTile[i + 1u] + spdTile[i + 16u] + spdTile[i + 17u]) * 0.25;
    let c1 = gid.xy >> vec2<u32>(1u);
    let d1 = textureDimensions(spdDst1);
    if (c1.x < d1.x && c1.y < d1.y) {
      textureStore(spdDst1, c1, vec4<f32>(v1, 1.0));
    }
  }
  workgroupBarrier();
  if ((lx & 1u) == 0u && (ly & 1u) == 0u) {
    spdTile[(ly >> 1u) * 16u + (lx >> 1u)] = v1;
  }
  workgroupBarrier();

  // Mip 2 (4x4 active)
  var v2 = vec3<f32>(0.0);
  if (lx < 8u && ly < 8u && (lx & 1u) == 0u && (ly & 1u) == 0u) {
    let i = ly * 16u + lx;
    v2 = (spdTile[i] + spdTile[i + 1u] + spdTile[i + 16u] + spdTile[i + 17u]) * 0.25;
    let c2 = (wg.xy * 4u) + vec2<u32>(lx >> 1u, ly >> 1u);
    let d2 = textureDimensions(spdDst2);
    if (c2.x < d2.x && c2.y < d2.y) {
      textureStore(spdDst2, c2, vec4<f32>(v2, 1.0));
    }
  }
  workgroupBarrier();
  if (lx < 8u && ly < 8u && (lx & 1u) == 0u && (ly & 1u) == 0u) {
    spdTile[(ly >> 1u) * 16u + (lx >> 1u)] = v2;
  }
  workgroupBarrier();

  // Mip 3 (2x2 active)
  var v3 = vec3<f32>(0.0);
  if (lx < 4u && ly < 4u && (lx & 1u) == 0u && (ly & 1u) == 0u) {
    let i = ly * 16u + lx;
    v3 = (spdTile[i] + spdTile[i + 1u] + spdTile[i + 16u] + spdTile[i + 17u]) * 0.25;
    let c3 = (wg.xy * 2u) + vec2<u32>(lx >> 1u, ly >> 1u);
    let d3 = textureDimensions(spdDst3);
    if (c3.x < d3.x && c3.y < d3.y) {
      textureStore(spdDst3, c3, vec4<f32>(v3, 1.0));
    }
  }
  workgroupBarrier();
  if (lx < 4u && ly < 4u && (lx & 1u) == 0u && (ly & 1u) == 0u) {
    spdTile[(ly >> 1u) * 16u + (lx >> 1u)] = v3;
  }
  workgroupBarrier();

  // Mip 4 (1x1 active)
  if (lx == 0u && ly == 0u) {
    let v4 = (spdTile[0] + spdTile[1] + spdTile[16] + spdTile[17]) * 0.25;
    let c4 = wg.xy;
    let d4 = textureDimensions(spdDst4);
    if (c4.x < d4.x && c4.y < d4.y) {
      textureStore(spdDst4, c4, vec4<f32>(v4, 1.0));
    }
  }
}

@group(1) @binding(0) var upLowTex: texture_2d<f32>;
@group(1) @binding(1) var upHighTex: texture_2d<f32>;

@compute @workgroup_size(8, 8)
fn csUpsample(@builtin(global_invocation_id) gid: vec3<u32>) {
  let dims = textureDimensions(dstTex);
  if (gid.x >= dims.x || gid.y >= dims.y) { return; }
  let uv = (vec2<f32>(gid.xy) + 0.5) * bp.invSize;
  let r = bp.invSize * bp.radius * 2.2;

  let low =
    textureSampleLevel(upLowTex, srcSamp, uv + vec2<f32>(-r.x, -r.y), 0.0).rgb * 1.0 +
    textureSampleLevel(upLowTex, srcSamp, uv + vec2<f32>( 0.0, -r.y), 0.0).rgb * 2.0 +
    textureSampleLevel(upLowTex, srcSamp, uv + vec2<f32>( r.x, -r.y), 0.0).rgb * 1.0 +
    textureSampleLevel(upLowTex, srcSamp, uv + vec2<f32>(-r.x,  0.0), 0.0).rgb * 2.0 +
    textureSampleLevel(upLowTex, srcSamp, uv,                          0.0).rgb * 4.0 +
    textureSampleLevel(upLowTex, srcSamp, uv + vec2<f32>( r.x,  0.0), 0.0).rgb * 2.0 +
    textureSampleLevel(upLowTex, srcSamp, uv + vec2<f32>(-r.x,  r.y), 0.0).rgb * 1.0 +
    textureSampleLevel(upLowTex, srcSamp, uv + vec2<f32>( 0.0,  r.y), 0.0).rgb * 2.0 +
    textureSampleLevel(upLowTex, srcSamp, uv + vec2<f32>( r.x,  r.y), 0.0).rgb * 1.0;

  let high = textureSampleLevel(upHighTex, srcSamp, uv, 0.0).rgb;
  let outCol = mix(high, low / 16.0, bp.radius);
  textureStore(dstTex, gid.xy, vec4<f32>(outCol, 1.0));
}
