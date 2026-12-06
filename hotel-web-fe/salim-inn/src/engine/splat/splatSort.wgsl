struct ProjUniforms {
  viewMat: mat4x4<f32>,
  projMat: mat4x4<f32>,
  screenAndCount: vec4<f32>, // x = width, y = height, z = near, w = far
  counts: vec4<u32>,         // x = numSplats
};

struct RawSplat {
  posAlpha: vec4<f32>, // xyz = world pos, w = alpha
  colPad: vec4<f32>,   // rgb = display color
  scalePad: vec4<f32>, // xyz = 3D scale
  rot: vec4<f32>,      // xyzw = unit quaternion
};

struct ProjectedSplat {
  centerAndAxisA: vec4<f32>, // xy = ndc center, zw = ndc axis A
  axisBAndPad: vec4<f32>,    // xy = ndc axis B, zw = unused
  rgba: vec4<f32>,           // rgb, alpha (0 if culled)
};

struct DynamicSortStateWrite {
  visCount: atomic<u32>,
  numGroups: u32,
  pad0: u32,
  pad1: u32,
};

struct DynamicSortStateRead {
  visCount: u32,
  numGroups: u32,
  pad0: u32,
  pad1: u32,
};

@group(0) @binding(0) var<uniform> uProj: ProjUniforms;
@group(0) @binding(1) var<storage, read> splatsIn: array<RawSplat>;
@group(0) @binding(2) var<storage, read_write> projOut: array<ProjectedSplat>;
@group(0) @binding(3) var<storage, read_write> keysOut: array<u32>;
@group(0) @binding(4) var<storage, read_write> valsOut: array<u32>;
@group(0) @binding(5) var<storage, read_write> dynState: DynamicSortStateWrite;

var<workgroup> wgVisCount: atomic<u32>;
var<workgroup> wgGlobalBase: u32;

@compute @workgroup_size(128)
fn csProject(
  @builtin(global_invocation_id) gid: vec3<u32>,
  @builtin(local_invocation_id) lidVec: vec3<u32>,
) {
  let lid = lidVec.x;
  if (lid == 0u) {
    atomicStore(&wgVisCount, 0u);
  }
  workgroupBarrier();

  let i = gid.x;
  let inRange = i < uProj.counts.x;
  var vis = false;
  var localSlot = 0u;
  var sortKey = 0u;

  if (inRange) {
    let s = splatsIn[i];

    let viewPos4 = uProj.viewMat * vec4<f32>(s.posAlpha.xyz, 1.0);
    let vx = viewPos4.x;
    let vy = viewPos4.y;
    let vz = viewPos4.z;
    let d = -vz;
    let clip = uProj.projMat * viewPos4;

    vis = d > 0.12 && clip.w > 0.05;
    var ndc = vec2<f32>(2.0, 2.0);
    if (vis) {
      ndc = clip.xy / clip.w;
      if (abs(ndc.x) > 1.35 || abs(ndc.y) > 1.35) {
        vis = false;
      }
    }

    if (!vis) {
      projOut[i].rgba = vec4<f32>(0.0);
    } else {
      let q = s.rot;
      let qx = q.x; let qy = q.y; let qz = q.z; let qw = q.w;
      let r0 = vec3<f32>(1.0 - 2.0 * (qy*qy + qz*qz), 2.0 * (qx*qy + qw*qz), 2.0 * (qx*qz - qw*qy));
      let r1 = vec3<f32>(2.0 * (qx*qy - qw*qz), 1.0 - 2.0 * (qx*qx + qz*qz), 2.0 * (qy*qz + qw*qx));
      let r2 = vec3<f32>(2.0 * (qx*qz + qw*qy), 2.0 * (qy*qz - qw*qx), 1.0 - 2.0 * (qx*qx + qy*qy));

      let sc = s.scalePad.xyz;
      let wMat = mat3x3<f32>(uProj.viewMat[0].xyz, uProj.viewMat[1].xyz, uProj.viewMat[2].xyz);
      let c0 = wMat * (r0 * sc.x);
      let c1 = wMat * (r1 * sc.y);
      let c2 = wMat * (r2 * sc.z);

      let w = uProj.screenAndCount.x;
      let h = uProj.screenAndCount.y;
      let fx = abs(uProj.projMat[0][0]) * w * 0.5;
      let fy = abs(uProj.projMat[1][1]) * h * 0.5;
      let invD = 1.0 / max(d, 0.25);
      let invD2 = invD * invD;
      let jr0 = vec3<f32>(fx * invD, 0.0, fx * vx * invD2);
      let jr1 = vec3<f32>(0.0, fy * invD, fy * vy * invD2);

      let t0 = vec2<f32>(dot(jr0, c0), dot(jr1, c0));
      let t1 = vec2<f32>(dot(jr0, c1), dot(jr1, c1));
      let t2 = vec2<f32>(dot(jr0, c2), dot(jr1, c2));

      let covA = t0.x*t0.x + t1.x*t1.x + t2.x*t2.x + 0.35;
      let covB = t0.x*t0.y + t1.x*t1.y + t2.x*t2.y;
      let covC = t0.y*t0.y + t1.y*t1.y + t2.y*t2.y + 0.35;

      let mid = 0.5 * (covA + covC);
      let disc = sqrt(max(0.0, 0.25 * (covA - covC) * (covA - covC) + covB * covB));
      let lam1 = mid + disc;
      let lam2 = max(0.25, mid - disc);

      var v1 = vec2<f32>(covB, lam1 - covA);
      let v1Len = length(v1);
      if (v1Len < 1e-6) {
        v1 = vec2<f32>(1.0, 0.0);
      } else {
        v1 /= v1Len;
      }
      let v2 = vec2<f32>(-v1.y, v1.x);

      let pxToNdc = vec2<f32>(2.0 / w, 2.0 / h);
      let axisA = v1 * min(96.0, 2.35 * sqrt(lam1)) * pxToNdc;
      let axisB = v2 * min(96.0, 2.35 * sqrt(lam2)) * pxToNdc;

      projOut[i].centerAndAxisA = vec4<f32>(ndc, axisA);
      projOut[i].axisBAndPad = vec4<f32>(axisB, 0.0, 0.0);
      projOut[i].rgba = vec4<f32>(s.colPad.rgb, s.posAlpha.w);

      // Workgroup-local atomic slot before single global atomic reservation
      localSlot = atomicAdd(&wgVisCount, 1u);
      let normD = clamp(log2(max(d, 0.1) / 0.1) / log2(60000.0 / 0.1), 0.0, 1.0);
      sortKey = u32((1.0 - normD) * 65534.0) + 1u;
    }
  }
  workgroupBarrier();

  if (lid == 0u) {
    let wgCount = atomicLoad(&wgVisCount);
    if (wgCount > 0u) {
      wgGlobalBase = atomicAdd(&dynState.visCount, wgCount);
    } else {
      wgGlobalBase = 0u;
    }
  }
  workgroupBarrier();

  if (vis) {
    let slot = wgGlobalBase + localSlot;
    keysOut[slot] = sortKey;
    valsOut[slot] = i;
  }
}

@group(0) @binding(0) var<storage, read_write> dynBuild: DynamicSortStateRead;
@group(0) @binding(1) var<storage, read_write> sortIndirectOut: array<u32>;
@group(0) @binding(2) var<storage, read_write> drawIndirectOut: array<u32>;

@compute @workgroup_size(1)
fn csBuildIndirect() {
  let n = dynBuild.visCount;
  let ng = select((n + 255u) / 256u, 0u, n == 0u);
  dynBuild.numGroups = ng;
  sortIndirectOut[0] = ng;
  sortIndirectOut[1] = 1u;
  sortIndirectOut[2] = 1u;
  drawIndirectOut[0] = 6u;
  drawIndirectOut[1] = n;
  drawIndirectOut[2] = 0u;
  drawIndirectOut[3] = 0u;
}

struct SortUniforms {
  info: vec4<u32>, // z = shift
};

@group(0) @binding(0) var<uniform> uSort: SortUniforms;
@group(0) @binding(1) var<storage, read> keysIn: array<u32>;
@group(0) @binding(2) var<storage, read_write> groupHist: array<u32>;
@group(0) @binding(3) var<storage, read> dynHist: DynamicSortStateRead;

var<workgroup> localHist: array<atomic<u32>, 256>;

@compute @workgroup_size(256)
fn csHistogram(@builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_id) lidVec: vec3<u32>) {
  let lid = lidVec.x;
  atomicStore(&localHist[lid], 0u);
  workgroupBarrier();

  let count = dynHist.visCount;
  let numGroups = dynHist.numGroups;
  let gid = wid.x * 256u + lid;
  if (gid < count) {
    let d = (keysIn[gid] >> uSort.info.z) & 0xffu;
    atomicAdd(&localHist[d], 1u);
  }
  workgroupBarrier();

  if (wid.x < numGroups) {
    groupHist[lid * numGroups + wid.x] = atomicLoad(&localHist[lid]);
  }
}

@group(0) @binding(0) var<storage, read_write> prefHist: array<u32>;
@group(0) @binding(1) var<storage, read> dynPref: DynamicSortStateRead;

var<workgroup> binTotals: array<u32, 256>;
var<workgroup> binOffsets: array<u32, 256>;

@compute @workgroup_size(256)
fn csPrefix(@builtin(local_invocation_id) lidVec: vec3<u32>) {
  let lid = lidVec.x;
  let numGroups = dynPref.numGroups;

  var sum = 0u;
  for (var g = 0u; g < numGroups; g++) {
    sum += prefHist[lid * numGroups + g];
  }
  binTotals[lid] = sum;
  workgroupBarrier();

  // 8-step ping-pong Hillis-Steele exclusive scan over 256 bins
  binOffsets[lid] = select(0u, binTotals[lid - 1u], lid > 0u);
  workgroupBarrier();

  for (var step = 0u; step < 8u; step++) {
    let offset = 1u << step;
    if ((step & 1u) == 0u) {
      let cur = binOffsets[lid];
      let prev = select(0u, binOffsets[lid - offset], lid >= offset);
      binTotals[lid] = cur + prev;
    } else {
      let cur = binTotals[lid];
      let prev = select(0u, binTotals[lid - offset], lid >= offset);
      binOffsets[lid] = cur + prev;
    }
    workgroupBarrier();
  }

  var run = binOffsets[lid];
  for (var g = 0u; g < numGroups; g++) {
    let idx = lid * numGroups + g;
    let c = prefHist[idx];
    prefHist[idx] = run;
    run += c;
  }
}

@group(0) @binding(0) var<uniform> uScat: SortUniforms;
@group(0) @binding(1) var<storage, read> scatKeysIn: array<u32>;
@group(0) @binding(2) var<storage, read> scatValsIn: array<u32>;
@group(0) @binding(3) var<storage, read> scatHist: array<u32>;
@group(0) @binding(4) var<storage, read_write> scatKeysOut: array<u32>;
@group(0) @binding(5) var<storage, read_write> scatValsOut: array<u32>;
@group(0) @binding(6) var<storage, read> dynScat: DynamicSortStateRead;

// 256 digits x 8 u32 words (256 bits/digit) = 8 KiB workgroup memory
var<workgroup> wgBitmask: array<atomic<u32>, 2048>;

@compute @workgroup_size(256)
fn csScatter(@builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_id) lidVec: vec3<u32>) {
  let lid = lidVec.x;
  let count = dynScat.visCount;
  let numGroups = dynScat.numGroups;
  let gid = wid.x * 256u + lid;
  let inBounds = gid < count && wid.x < numGroups;

  for (var w = 0u; w < 8u; w++) {
    atomicStore(&wgBitmask[lid * 8u + w], 0u);
  }
  workgroupBarrier();

  var myKey = 0u;
  var myVal = 0u;
  var myDigit = 0u;
  if (inBounds) {
    myKey = scatKeysIn[gid];
    myVal = scatValsIn[gid];
    myDigit = (myKey >> uScat.info.z) & 0xffu;
    atomicOr(&wgBitmask[myDigit * 8u + (lid >> 5u)], 1u << (lid & 31u));
  }
  workgroupBarrier();

  if (inBounds) {
    let myWord = lid >> 5u;
    let lowMask = (1u << (lid & 31u)) - 1u;
    let base = myDigit * 8u;
    var rank = 0u;
    for (var w = 0u; w < myWord; w++) {
      rank += countOneBits(atomicLoad(&wgBitmask[base + w]));
    }
    rank += countOneBits(atomicLoad(&wgBitmask[base + myWord]) & lowMask);
    let dst = scatHist[myDigit * numGroups + wid.x] + rank;
    scatKeysOut[dst] = myKey;
    scatValsOut[dst] = myVal;
  }
}
