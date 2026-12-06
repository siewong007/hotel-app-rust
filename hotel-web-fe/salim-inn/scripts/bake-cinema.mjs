import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const require = createRequire('/Volumes/APPLE EXTERNAL SSD /Personal Projects/hotel-app-rust/hotel-web-fe/package.json');
const { chromium } = require('playwright');

const FE_ROOT = resolve(import.meta.dirname, '../..');
const OUT_DIR = join(FE_ROOT, 'public/salim-inn/cinema');
const FFMPEG = '/opt/anaconda3/bin/ffmpeg';
const WIDTH = 1280;
const HEIGHT = 720;
const GOP_SIZE = 8;
const CODEC = 'vp09.00.31.08';

const SEGMENTS = [
  { id: 'seg-0', pStart: 0.0, pEnd: 0.36, frameCount: 60 },
  { id: 'seg-1', pStart: 0.36, pEnd: 0.795, frameCount: 72 },
  { id: 'seg-2', pStart: 0.885, pEnd: 1.0, frameCount: 24 },
];

function parseIvfFrames(ivfBuf) {
  if (ivfBuf.byteLength < 32) throw new Error('IVF buffer too small');
  if (ivfBuf[0] !== 0x44 || ivfBuf[1] !== 0x4b || ivfBuf[2] !== 0x49 || ivfBuf[3] !== 0x46) {
    throw new Error('Invalid IVF magic');
  }
  const dv = new DataView(ivfBuf.buffer, ivfBuf.byteOffset, ivfBuf.byteLength);
  let cursor = 32;
  const aus = [];
  while (cursor + 12 <= ivfBuf.byteLength) {
    const frameSize = dv.getUint32(cursor, true);
    cursor += 12;
    const bytes = ivfBuf.subarray(cursor, cursor + frameSize);
    cursor += frameSize;
    // VP9 uncompressed header bit 2 (0x04) is frame_type: 0 = keyframe
    const showExisting = (bytes[0] & 0x08) !== 0;
    const isKey = !showExisting && (bytes[0] & 0x04) === 0;
    aus.push({ bytes, isKey });
  }
  return aus;
}

function packScin(seg, aus) {
  const headerSize = 32;
  const tableSize = aus.length * 12;
  const dataStart = headerSize + tableSize;
  let total = dataStart;
  for (const au of aus) total += au.bytes.byteLength;

  const out = new Uint8Array(total);
  out[0] = 0x53; // S
  out[1] = 0x43; // C
  out[2] = 0x49; // I
  out[3] = 0x4e; // N
  const dv = new DataView(out.buffer);
  dv.setUint32(4, 1, true);
  dv.setUint32(8, WIDTH, true);
  dv.setUint32(12, HEIGHT, true);
  dv.setUint32(16, aus.length, true);
  dv.setUint32(20, GOP_SIZE, true);
  dv.setFloat32(24, seg.pStart, true);
  dv.setFloat32(28, seg.pEnd, true);

  let cursor = dataStart;
  for (let i = 0; i < aus.length; i++) {
    const au = aus[i];
    out.set(au.bytes, cursor);
    const row = headerSize + i * 12;
    dv.setUint32(row, cursor, true);
    dv.setUint32(row + 4, au.bytes.byteLength, true);
    dv.setUint32(row + 8, au.isKey ? 1 : 0, true);
    cursor += au.bytes.byteLength;
  }
  return out;
}

rmSync(OUT_DIR, { recursive: true, force: true });
mkdirSync(OUT_DIR, { recursive: true });
const workDir = mkdtempSync(join(tmpdir(), 'salim-cinema-'));

const browser = await chromium.launch({
  headless: true,
  args: ['--enable-unsafe-webgpu', '--use-gl=angle', '--use-angle=metal', '--ignore-gpu-blocklist'],
});

try {
  const ctx = await browser.newContext({ viewport: { width: WIDTH, height: HEIGHT }, deviceScaleFactor: 1 });
  const page = await ctx.newPage();
  await page.goto('http://localhost:3000/salim-inn/?worker=0&debug=1&nogovernor=1', { waitUntil: 'domcontentloaded' });
  await page.waitForFunction(() => Boolean(window.__salim) && document.documentElement.classList.contains('film-live'), {
    timeout: 30000,
  });

  // Hide all DOM overlays & force clean dusk mood during cinema capture
  await page.evaluate(async () => {
    document.documentElement.classList.add('no-ui');
    window.__salim.engine.setAtmosphere({ pin: 0, duskTo: 0, day: 0, night: 0, cloud: 0, rain: 0, storm: 0, haze: 0 }, true);
    // Warm interior so Ch 5 reception/stairs render smoothly in seg-1
    await window.__salim.goto(0.65, 25);
    window.__salim.engine.setAtmosphere({ pin: 0, duskTo: 0, day: 0, night: 0, cloud: 0, rain: 0, storm: 0, haze: 0 }, true);
  });

  const manifestSegs = [];
  for (const seg of SEGMENTS) {
    const segDir = join(workDir, seg.id);
    mkdirSync(segDir, { recursive: true });

    for (let i = 0; i < seg.frameCount; i++) {
      const t = seg.frameCount > 1 ? i / (seg.frameCount - 1) : 0;
      const p = seg.pStart + (seg.pEnd - seg.pStart) * t;
      await page.evaluate(async (prog) => {
        window.__salim.engine.setAtmosphere({ pin: 0, duskTo: 0, day: 0, night: 0, cloud: 0, rain: 0, storm: 0, haze: 0 }, true);
        await window.__salim.goto(prog, 8);
      }, p);
      await page.screenshot({ path: join(segDir, `f-${String(i).padStart(4, '0')}.png`) });
    }

    const ivfPath = join(workDir, `${seg.id}.ivf`);
    execFileSync(
      FFMPEG,
      [
        '-y',
        '-loglevel',
        'error',
        '-framerate',
        '30',
        '-i',
        join(segDir, 'f-%04d.png'),
        '-c:v',
        'libvpx-vp9',
        '-pix_fmt',
        'yuv420p',
        '-deadline',
        'good',
        '-cpu-used',
        '2',
        '-crf',
        '34',
        '-b:v',
        '0',
        '-g',
        String(GOP_SIZE),
        '-keyint_min',
        String(GOP_SIZE),
        '-lag-in-frames',
        '0',
        '-auto-alt-ref',
        '0',
        '-f',
        'ivf',
        ivfPath,
      ],
      { stdio: 'inherit' },
    );

    const ivfBuf = readFileSync(ivfPath);
    const aus = parseIvfFrames(ivfBuf);
    if (aus.length !== seg.frameCount) {
      throw new Error(`${seg.id}: expected ${seg.frameCount} AUs, got ${aus.length}`);
    }
    const scin = packScin(seg, aus);
    const outPath = join(OUT_DIR, `${seg.id}.scin`);
    writeFileSync(outPath, scin);

    const keyCount = aus.filter((a) => a.isKey).length;
    console.log(`[bake-cinema] ${seg.id}: ${aus.length} frames (${keyCount} IDR keys), ${(scin.byteLength / 1024).toFixed(1)} kB`);
    manifestSegs.push({
      id: seg.id,
      url: `/salim-inn/cinema/${seg.id}.scin`,
      pStart: seg.pStart,
      pEnd: seg.pEnd,
      frameCount: aus.length,
      bytes: scin.byteLength,
    });
  }

  writeFileSync(
    join(OUT_DIR, 'manifest.json'),
    JSON.stringify({ codec: CODEC, width: WIDTH, height: HEIGHT, gopSize: GOP_SIZE, segments: manifestSegs }, null, 2),
  );
  console.log(`[bake-cinema] Wrote ${manifestSegs.length} segments to ${OUT_DIR}`);
  await ctx.close();
} finally {
  await browser.close();
  rmSync(workDir, { recursive: true, force: true });
}
