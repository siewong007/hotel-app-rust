import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join, resolve } from 'node:path';
import * as nodeZlib from 'node:zlib';

const FE_ROOT = resolve(import.meta.dirname, '../..');
const COOKED_DIR = join(FE_ROOT, 'public/salim-inn/cooked');
const BC7_DIR = join(COOKED_DIR, 'textures-bc7');
const ASTC_DIR = join(COOKED_DIR, 'textures-astc');

const KTX2_MAGIC = Uint8Array.from([0xab, 0x4b, 0x54, 0x58, 0x20, 0x32, 0x30, 0xbb, 0x0d, 0x0a, 0x1a, 0x0a]);
const VK_FORMAT_BC7_UNORM = 145;
const VK_FORMAT_BC7_SRGB = 146;
const VK_FORMAT_ASTC_4X4_UNORM = 157;
const VK_FORMAT_ASTC_4X4_SRGB = 158;

function extractKtx1Mips(ktxBuf) {
  // KTX1 header is 64 bytes:
  // 36: pixelWidth, 40: pixelHeight, 56: numberOfMipmapLevels, 60: bytesOfKeyValueData
  const dv = new DataView(ktxBuf.buffer, ktxBuf.byteOffset, ktxBuf.byteLength);
  const width = dv.getUint32(36, true);
  const height = dv.getUint32(40, true);
  const levels = dv.getUint32(56, true);
  const kvBytes = dv.getUint32(60, true);
  let cursor = 64 + kvBytes;
  const mips = [];
  for (let i = 0; i < levels; i++) {
    const imgSize = dv.getUint32(cursor, true);
    cursor += 4;
    mips.push(ktxBuf.subarray(cursor, cursor + imgSize));
    cursor += imgSize;
    cursor = (cursor + 3) & ~3;
  }
  return { width, height, mips };
}

function resolveZstdBin() {
  for (const candidate of ['/opt/anaconda3/bin/zstd', '/opt/homebrew/bin/zstd', '/usr/local/bin/zstd', '/usr/bin/zstd']) {
    if (existsSync(candidate)) return candidate;
  }
  return null;
}

const ZSTD_BIN = resolveZstdBin();

function compressZstdMip(rawBytes) {
  if (ZSTD_BIN) {
    return new Uint8Array(
      execFileSync(ZSTD_BIN, ['-19', '--quiet', '-c'], {
        input: rawBytes,
        maxBuffer: 32 * 1024 * 1024,
      }),
    );
  }
  if (typeof nodeZlib.zstdCompressSync === 'function') {
    return new Uint8Array(nodeZlib.zstdCompressSync(rawBytes));
  }
  throw new Error('Neither zstd CLI nor Node zstdCompressSync is available');
}

function buildKtx2(width, height, vkFormat, mips, useZstd = true) {
  const levelIndexOffset = 80;
  const dataStart = levelIndexOffset + mips.length * 24;
  const encodedMips = mips.map((raw) => ({
    raw,
    payload: useZstd ? compressZstdMip(raw) : raw,
  }));
  let total = dataStart;
  for (const entry of encodedMips) {
    total = (total + 15) & ~15;
    total += entry.payload.byteLength;
  }
  const out = new Uint8Array(total);
  out.set(KTX2_MAGIC, 0);
  const dv = new DataView(out.buffer);
  dv.setUint32(12, vkFormat, true);
  dv.setUint32(16, 1, true); // typeSize
  dv.setUint32(20, width, true);
  dv.setUint32(24, height, true);
  dv.setUint32(28, 0, true); // pixelDepth
  dv.setUint32(32, 0, true); // layerCount
  dv.setUint32(36, 1, true); // faceCount
  dv.setUint32(40, encodedMips.length, true);
  dv.setUint32(44, useZstd ? 2 : 0, true); // 2 = Zstd supercompression, 0 = None

  let cursor = dataStart;
  for (let i = 0; i < encodedMips.length; i++) {
    cursor = (cursor + 15) & ~15;
    const { raw, payload } = encodedMips[i];
    out.set(payload, cursor);
    const idxOff = levelIndexOffset + i * 24;
    dv.setBigUint64(idxOff, BigInt(cursor), true);
    dv.setBigUint64(idxOff + 8, BigInt(payload.byteLength), true);
    dv.setBigUint64(idxOff + 16, BigInt(raw.byteLength), true);
    cursor += payload.byteLength;
  }
  return out;
}

function parseKtx2HeaderAndRawMips(bytes) {
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const vkFormat = dv.getUint32(12, true);
  const width = dv.getUint32(20, true);
  const height = dv.getUint32(24, true);
  const levelCount = Math.max(1, dv.getUint32(40, true));
  const supercompression = dv.getUint32(44, true);
  const mips = [];
  for (let i = 0; i < levelCount; i++) {
    const off = 80 + i * 24;
    const byteOffset = Number(dv.getBigUint64(off, true));
    const byteLength = Number(dv.getBigUint64(off + 8, true));
    mips.push(bytes.subarray(byteOffset, byteOffset + byteLength));
  }
  return { vkFormat, width, height, supercompression, mips };
}

function buildKtxPack(entries) {
  const header = 12 + entries.length * 12;
  let total = header;
  for (const e of entries) {
    total = (total + 15) & ~15;
    total += e.bytes.byteLength;
  }
  const out = new Uint8Array(total);
  const dv = new DataView(out.buffer);
  dv.setUint32(0, 0x5058544b, true); // 'KTXP'
  dv.setUint32(4, 1, true);
  dv.setUint32(8, entries.length, true);
  let cursor = header;
  for (let i = 0; i < entries.length; i++) {
    cursor = (cursor + 15) & ~15;
    const e = entries[i];
    out.set(e.bytes, cursor);
    const row = 12 + i * 12;
    dv.setUint32(row, e.id, true);
    dv.setUint32(row + 4, cursor, true);
    dv.setUint32(row + 8, e.bytes.byteLength, true);
    cursor += e.bytes.byteLength;
  }
  return out;
}

function repackKtxPackWithZstd(packPath) {
  const raw = readFileSync(packPath);
  const dv = new DataView(raw.buffer, raw.byteOffset, raw.byteLength);
  if (dv.getUint32(0, true) !== 0x5058544b) {
    throw new Error(`Invalid KTXP pack magic in ${packPath}`);
  }
  const count = dv.getUint32(8, true);
  const nextEntries = [];
  let compressedCount = 0;

  for (let i = 0; i < count; i++) {
    const row = 12 + i * 12;
    const id = dv.getUint32(row, true);
    const offset = dv.getUint32(row + 4, true);
    const length = dv.getUint32(row + 8, true);
    const slice = raw.subarray(offset, offset + length);
    const parsed = parseKtx2HeaderAndRawMips(slice);
    if (parsed.supercompression === 0) {
      compressedCount++;
      nextEntries.push({
        id,
        bytes: buildKtx2(parsed.width, parsed.height, parsed.vkFormat, parsed.mips, true),
      });
    } else if (parsed.supercompression === 2) {
      nextEntries.push({ id, bytes: new Uint8Array(slice) });
    } else {
      throw new Error(`Unsupported existing supercompressionScheme ${parsed.supercompression} for entry ${id}`);
    }
  }

  const outPack = buildKtxPack(nextEntries);
  writeFileSync(packPath, outPack);
  return {
    count,
    compressedCount,
    beforeBytes: raw.byteLength,
    afterBytes: outPack.byteLength,
  };
}

const manifestPath = join(COOKED_DIR, 'manifest.json');
const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));

const USE_ZSTD = !process.argv.includes('--no-zstd');
const REPACK_ZSTD = process.argv.includes('--repack-zstd');
const WRITE_INDIVIDUAL = process.argv.includes('--individual');

if (REPACK_ZSTD) {
  const bc7Res = repackKtxPackWithZstd(join(COOKED_DIR, 'textures-bc7.pack'));
  const astcRes = repackKtxPackWithZstd(join(COOKED_DIR, 'textures-astc.pack'));
  manifest.ktx2 = { ...(manifest.ktx2 || {}), bc7: true, astc: true, pack: true, zstd: true };
  writeFileSync(manifestPath, JSON.stringify(manifest));
  console.log(
    `[cook-ktx2] Repacked ${bc7Res.count} BC7 (${bc7Res.compressedCount} encoded): ${(bc7Res.beforeBytes / 1048576).toFixed(2)} MB -> ${(bc7Res.afterBytes / 1048576).toFixed(2)} MB; ${astcRes.count} ASTC (${astcRes.compressedCount} encoded): ${(astcRes.beforeBytes / 1048576).toFixed(2)} MB -> ${(astcRes.afterBytes / 1048576).toFixed(2)} MB`,
  );
  process.exit(0);
}

rmSync(BC7_DIR, { recursive: true, force: true });
rmSync(ASTC_DIR, { recursive: true, force: true });
if (WRITE_INDIVIDUAL) {
  mkdirSync(BC7_DIR, { recursive: true });
  mkdirSync(ASTC_DIR, { recursive: true });
}

function noop() {}
void noop;

const workDir = mkdtempSync(join(tmpdir(), 'salim-ktx2-'));
let totalBc7 = 0;
let totalAstc = 0;
let totalVramBc7 = 0;
const bc7Entries = [];
const astcEntries = [];

try {
  for (const tex of manifest.textures) {
    const srcRel = tex.url.replace(/^\/salim-inn\/cooked\//, '');
    const srcPath = join(COOKED_DIR, srcRel);
    const stem = `t-${tex.id}`;
    const pngPath = join(workDir, `${stem}.png`);
    const uastcPath = join(workDir, `${stem}.ktx2`);

    const isGs = tex.id === manifest.groundShadow.textureId;
    const ffArgs = ['-y', '-loglevel', 'error', '-i', srcPath];
    if (!isGs) ffArgs.push('-vf', 'vflip');
    ffArgs.push(pngPath);
    execFileSync('/opt/anaconda3/bin/ffmpeg', ffArgs, {
      stdio: 'inherit',
    });

    const basisArgs = ['-ktx2', '-uastc', '-uastc_level', '2'];
    if (tex.mipmaps) basisArgs.push('-mipmap');
    if (!tex.srgb) basisArgs.push('-linear');
    basisArgs.push('-output_path', workDir, pngPath);
    execFileSync('basisu', basisArgs, { stdio: 'ignore' });

    const colorFlag = tex.srgb ? '-srgb' : '-linear';
    execFileSync('basisu', ['-export_ktx', 'BC7', colorFlag, '-output_path', workDir, uastcPath], {
      stdio: 'ignore',
    });
    execFileSync('basisu', ['-export_ktx', 'ASTC_4x4', colorFlag, '-output_path', workDir, uastcPath], {
      stdio: 'ignore',
    });

    const bc7Ktx1 = extractKtx1Mips(readFileSync(join(workDir, `${stem}_BC7.ktx`)));
    const astcKtx1 = extractKtx1Mips(readFileSync(join(workDir, `${stem}_ASTC_4x4.ktx`)));

    const bc7Ktx2 = buildKtx2(
      bc7Ktx1.width,
      bc7Ktx1.height,
      tex.srgb ? VK_FORMAT_BC7_SRGB : VK_FORMAT_BC7_UNORM,
      bc7Ktx1.mips,
      USE_ZSTD,
    );
    const astcKtx2 = buildKtx2(
      astcKtx1.width,
      astcKtx1.height,
      tex.srgb ? VK_FORMAT_ASTC_4X4_SRGB : VK_FORMAT_ASTC_4X4_UNORM,
      astcKtx1.mips,
      USE_ZSTD,
    );

    if (WRITE_INDIVIDUAL) {
      writeFileSync(join(BC7_DIR, `${stem}.ktx2`), bc7Ktx2);
      writeFileSync(join(ASTC_DIR, `${stem}.ktx2`), astcKtx2);
    }
    bc7Entries.push({ id: tex.id, bytes: bc7Ktx2 });
    astcEntries.push({ id: tex.id, bytes: astcKtx2 });
    totalBc7 += bc7Ktx2.byteLength;
    totalAstc += astcKtx2.byteLength;
    for (const m of bc7Ktx1.mips) totalVramBc7 += m.byteLength;
  }

  const bc7Pack = buildKtxPack(bc7Entries);
  const astcPack = buildKtxPack(astcEntries);
  const bc7PackPath = join(COOKED_DIR, 'textures-bc7.pack');
  const astcPackPath = join(COOKED_DIR, 'textures-astc.pack');
  writeFileSync(bc7PackPath, bc7Pack);
  writeFileSync(astcPackPath, astcPack);

  manifest.ktx2 = { bc7: true, astc: true, pack: true, splitPacks: true, zstd: USE_ZSTD };
  writeFileSync(manifestPath, JSON.stringify(manifest));

  // Emit scoped split packs via salim-cook-cli and remove temporary monolithic packs
  execFileSync(
    'cargo',
    [
      'run',
      '--release',
      '--manifest-path',
      join(FE_ROOT, '../tools/salim-cook-cli/Cargo.toml'),
      '--',
      'split-ktx2',
      '--cooked-dir',
      COOKED_DIR,
    ],
    { stdio: 'inherit' },
  );
  rmSync(bc7PackPath, { force: true });
  rmSync(astcPackPath, { force: true });

  console.log(
    `[cook-ktx2] Baked ${manifest.textures.length} textures into split packs -> BC7 ${(totalBc7 / 1024).toFixed(1)} kB, ASTC ${(totalAstc / 1024).toFixed(1)} kB, VRAM ${(totalVramBc7 / (1024 * 1024)).toFixed(2)} MiB`,
  );
} finally {
  rmSync(workDir, { recursive: true, force: true });
}
void basename;
