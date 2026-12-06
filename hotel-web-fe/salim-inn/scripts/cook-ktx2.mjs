import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join, resolve } from 'node:path';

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

function buildKtx2(width, height, vkFormat, mips) {
  const levelIndexOffset = 80;
  const dataStart = levelIndexOffset + mips.length * 24;
  let total = dataStart;
  for (const m of mips) {
    total = (total + 15) & ~15;
    total += m.byteLength;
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
  dv.setUint32(40, mips.length, true);
  dv.setUint32(44, 0, true); // supercompressionScheme = None (raw blocks for direct GPU upload)

  let cursor = dataStart;
  for (let i = 0; i < mips.length; i++) {
    cursor = (cursor + 15) & ~15;
    const m = mips[i];
    out.set(m, cursor);
    const idxOff = levelIndexOffset + i * 24;
    dv.setBigUint64(idxOff, BigInt(cursor), true);
    dv.setBigUint64(idxOff + 8, BigInt(m.byteLength), true);
    dv.setBigUint64(idxOff + 16, BigInt(m.byteLength), true);
    cursor += m.byteLength;
  }
  return out;
}

const manifestPath = join(COOKED_DIR, 'manifest.json');
const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));

const WRITE_INDIVIDUAL = process.argv.includes('--individual');

rmSync(BC7_DIR, { recursive: true, force: true });
rmSync(ASTC_DIR, { recursive: true, force: true });
if (WRITE_INDIVIDUAL) {
  mkdirSync(BC7_DIR, { recursive: true });
  mkdirSync(ASTC_DIR, { recursive: true });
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
    );
    const astcKtx2 = buildKtx2(
      astcKtx1.width,
      astcKtx1.height,
      tex.srgb ? VK_FORMAT_ASTC_4X4_SRGB : VK_FORMAT_ASTC_4X4_UNORM,
      astcKtx1.mips,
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
  writeFileSync(join(COOKED_DIR, 'textures-bc7.pack'), bc7Pack);
  writeFileSync(join(COOKED_DIR, 'textures-astc.pack'), astcPack);

  manifest.ktx2 = { bc7: true, astc: true, pack: true };
  writeFileSync(manifestPath, JSON.stringify(manifest));
  console.log(
    `[cook-ktx2] Baked ${manifest.textures.length} textures -> BC7 ${(totalBc7 / 1024).toFixed(1)} kB (pack ${(bc7Pack.byteLength / 1024).toFixed(1)} kB), ASTC ${(totalAstc / 1024).toFixed(1)} kB (pack ${(astcPack.byteLength / 1024).toFixed(1)} kB), VRAM ${(totalVramBc7 / (1024 * 1024)).toFixed(2)} MiB`,
  );
} finally {
  rmSync(workDir, { recursive: true, force: true });
}
void basename;
