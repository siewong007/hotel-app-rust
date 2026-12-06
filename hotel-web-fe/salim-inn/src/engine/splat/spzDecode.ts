const SPZ_MAGIC = 0x5053474e; // 'NGSP' little-endian
const SH_C0 = 0.28209479177387814;
const SPZ_COLOR_SCALE = 0.15;

export interface DecodedSpz {
  version: number;
  numPoints: number;
  shDegree: number;
  fractionalBits: number;
  positions: Float32Array;
  alphas: Float32Array;
  colors: Float32Array;
  scales: Float32Array;
  rotations: Float32Array;
}

export async function decompressGzip(buf: ArrayBuffer): Promise<ArrayBuffer> {
  if (buf.byteLength >= 4) {
    const dv = new DataView(buf);
    if (dv.getUint32(0, true) === SPZ_MAGIC) return buf;
  }
  const readable = new ReadableStream<BufferSource>({
    start(ctrl) {
      ctrl.enqueue(new Uint8Array(buf));
      ctrl.close();
    },
  });
  const stream = readable.pipeThrough(new DecompressionStream('gzip'));
  return new Response(stream).arrayBuffer();
}

export function decodeSpzV2(raw: ArrayBuffer): DecodedSpz {
  if (raw.byteLength < 16) throw new Error('SPZ buffer too small');
  const u8 = new Uint8Array(raw);
  const dv = new DataView(raw);
  const magic = dv.getUint32(0, true);
  if (magic !== SPZ_MAGIC) throw new Error(`Invalid SPZ magic: 0x${magic.toString(16)}`);
  const version = dv.getUint32(4, true);
  if (version !== 2) throw new Error(`Unsupported SPZ version: ${version}`);

  const numPoints = dv.getUint32(8, true);
  const shDegree = u8[12];
  const fractionalBits = u8[13];
  const expected = 16 + numPoints * 19;
  if (raw.byteLength < expected) {
    throw new Error(`Truncated SPZ payload: expected >= ${expected}, got ${raw.byteLength}`);
  }

  const posScale = 1 / (1 << fractionalBits);
  const positions = new Float32Array(numPoints * 3);
  const alphas = new Float32Array(numPoints);
  const colors = new Float32Array(numPoints * 3);
  const scales = new Float32Array(numPoints * 3);
  const rotations = new Float32Array(numPoints * 4);

  let posOff = 16;
  let alpOff = posOff + numPoints * 9;
  let colOff = alpOff + numPoints;
  let sclOff = colOff + numPoints * 3;
  let rotOff = sclOff + numPoints * 3;

  for (let i = 0; i < numPoints; i++) {
    for (let c = 0; c < 3; c++) {
      let q = u8[posOff] | (u8[posOff + 1] << 8) | (u8[posOff + 2] << 16);
      posOff += 3;
      if (q & 0x800000) q -= 0x1000000;
      positions[i * 3 + c] = q * posScale;
    }

    alphas[i] = u8[alpOff++] / 255;

    for (let c = 0; c < 3; c++) {
      const dc = (u8[colOff++] / 255 - 0.5) / SPZ_COLOR_SCALE;
      colors[i * 3 + c] = Math.max(0, Math.min(1, 0.5 + SH_C0 * dc));
    }

    for (let c = 0; c < 3; c++) {
      scales[i * 3 + c] = Math.exp(u8[sclOff++] / 16.0 - 10.0);
    }

    const qx = (u8[rotOff++] - 127.5) / 127.5;
    const qy = (u8[rotOff++] - 127.5) / 127.5;
    const qz = (u8[rotOff++] - 127.5) / 127.5;
    const wSq = Math.max(0, 1 - qx * qx - qy * qy - qz * qz);
    const qw = Math.sqrt(wSq);
    const invLen = 1 / (Math.hypot(qx, qy, qz, qw) || 1);
    rotations[i * 4] = qx * invLen;
    rotations[i * 4 + 1] = qy * invLen;
    rotations[i * 4 + 2] = qz * invLen;
    rotations[i * 4 + 3] = qw * invLen;
  }

  return { version, numPoints, shDegree, fractionalBits, positions, alphas, colors, scales, rotations };
}

export function packSplatsForGpu(dec: DecodedSpz): Float32Array {
  const n = dec.numPoints;
  const out = new Float32Array(n * 16);
  for (let i = 0; i < n; i++) {
    const b = i * 16;
    out[b] = dec.positions[i * 3];
    out[b + 1] = dec.positions[i * 3 + 1];
    out[b + 2] = dec.positions[i * 3 + 2];
    out[b + 3] = dec.alphas[i];

    out[b + 4] = dec.colors[i * 3];
    out[b + 5] = dec.colors[i * 3 + 1];
    out[b + 6] = dec.colors[i * 3 + 2];
    out[b + 7] = 0;

    out[b + 8] = dec.scales[i * 3];
    out[b + 9] = dec.scales[i * 3 + 1];
    out[b + 10] = dec.scales[i * 3 + 2];
    out[b + 11] = 0;

    out[b + 12] = dec.rotations[i * 4];
    out[b + 13] = dec.rotations[i * 4 + 1];
    out[b + 14] = dec.rotations[i * 4 + 2];
    out[b + 15] = dec.rotations[i * 4 + 3];
  }
  return out;
}
