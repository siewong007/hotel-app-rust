struct CullUniforms {
  planes: array<vec4<f32>, 6>,
  camPos: vec4<f32>, // xyz, w = lodThreshold (projRadius)
  cullInfo: vec4<u32>, // x = batchCount, y = forceLod0
};

struct CullMeta {
  sphere: vec4<f32>, // xyz = center, w = radius (<= 0 disables frustum cull)
  lod0Count: u32,
  lod1Count: u32,
  lod1First: u32,
  baseInstCount: u32,
  visibleMask: u32,
  allowCull: u32,
  pad0: u32,
  pad1: u32,
};

struct DrawArgs {
  indexCount: u32,
  instanceCount: u32,
  firstIndex: u32,
  baseVertex: i32,
  firstInstance: u32,
};

@group(0) @binding(0) var<uniform> u: CullUniforms;
@group(0) @binding(1) var<storage, read> batches: array<CullMeta>;
@group(0) @binding(2) var<storage, read_write> args: array<DrawArgs>;

@compute @workgroup_size(64)
fn csCull(@builtin(global_invocation_id) gid: vec3<u32>) {
  let i = gid.x;
  if (i >= u.cullInfo.x) { return; }
  let m = batches[i];

  var vis = m.visibleMask != 0u;
  if (vis && m.allowCull != 0u && m.sphere.w > 0.0) {
    let c = m.sphere.xyz;
    let r = m.sphere.w;
    for (var p = 0u; p < 6u; p++) {
      let pl = u.planes[p];
      if (dot(pl.xyz, c) + pl.w < -r) {
        vis = false;
        break;
      }
    }
  }

  if (!vis) {
    args[i].instanceCount = 0u;
    return;
  }

  var useLod1 = false;
  if (u.cullInfo.y == 0u && m.lod1Count > 0u && m.sphere.w > 0.0) {
    let dist = max(1.0, length(m.sphere.xyz - u.camPos.xyz) - m.sphere.w);
    let proj = m.sphere.w / dist;
    if (proj < u.camPos.w) {
      useLod1 = true;
    }
  }

  if (useLod1) {
    args[i].indexCount = m.lod1Count;
    args[i].firstIndex = m.lod1First;
  } else {
    args[i].indexCount = m.lod0Count;
    args[i].firstIndex = 0u;
  }
  args[i].instanceCount = m.baseInstCount;
  args[i].baseVertex = 0;
  args[i].firstInstance = 0u;
}
