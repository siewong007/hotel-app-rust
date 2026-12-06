import { execFileSync } from 'node:child_process';
import { mkdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { gzipSync } from 'node:zlib';
import { chromium } from 'playwright';

const FE_ROOT = resolve(import.meta.dirname, '../..');
const OUT_DIR = join(FE_ROOT, 'public/salim-inn/cooked');
const TEX_DIR = join(OUT_DIR, 'textures');

rmSync(OUT_DIR, { recursive: true, force: true });
mkdirSync(TEX_DIR, { recursive: true });

let manifestWritten = false;
let resolveDone;
let rejectDone;
const donePromise = new Promise((res, rej) => {
  resolveDone = res;
  rejectDone = rej;
});

const browser = await chromium.launch({
  headless: true,
  args: ['--use-gl=angle', '--use-angle=metal'],
});

const stats = { textures: 0, texBytes: 0, chunks: [] };

try {
  const page = await browser.newPage();
  page.on('pageerror', (err) => rejectDone(err));
  page.on('console', (msg) => {
    if (msg.type() === 'error') console.error('[browser error]', msg.text());
  });

  await page.exposeFunction('__cookLog', (msg) => {
    console.log('[cook]', msg);
  });

  await page.exposeFunction('__cookEmitTexture', (key, pngBase64, lossyQ) => {
    const tmpPng = join(TEX_DIR, `${key}.png`);
    const outWebp = join(TEX_DIR, `${key}.webp`);
    writeFileSync(tmpPng, Buffer.from(pngBase64, 'base64'));
    const args = lossyQ >= 95
      ? ['-quiet', '-lossless', '-m', '6', tmpPng, '-o', outWebp]
      : ['-quiet', '-q', String(lossyQ), '-m', '6', tmpPng, '-o', outWebp];
    execFileSync('cwebp', args, { stdio: 'inherit' });
    rmSync(tmpPng, { force: true });
    const bytes = statSync(outWebp).size;
    stats.textures++;
    stats.texBytes += bytes;
  });

  await page.exposeFunction('__cookEmitChunk', (name, binBase64) => {
    const buf = Buffer.from(binBase64, 'base64');
    const outPath = join(OUT_DIR, name);
    writeFileSync(outPath, buf);
    const gzLen = gzipSync(buf, { level: 9 }).length;
    stats.chunks.push({ name, raw: buf.length, gz: gzLen });
    console.log(`[cook] wrote ${name}: ${(buf.length / 1024).toFixed(1)} kB raw -> ${(gzLen / 1024).toFixed(1)} kB gz`);
  });

  await page.exposeFunction('__cookEmitManifest', (jsonStr) => {
    const outPath = join(OUT_DIR, 'manifest.json');
    writeFileSync(outPath, jsonStr);
    const gzLen = gzipSync(Buffer.from(jsonStr), { level: 9 }).length;
    console.log(`[cook] wrote manifest.json: ${(Buffer.byteLength(jsonStr) / 1024).toFixed(1)} kB raw -> ${(gzLen / 1024).toFixed(1)} kB gz`);
    manifestWritten = true;
    resolveDone();
  });

  await page.addInitScript(() => {
    window.__cookBridge = {
      log: (m) => window.__cookLog(m),
      emitTexture: (k, b, q) => window.__cookEmitTexture(k, b, q),
      emitChunk: (n, b) => window.__cookEmitChunk(n, b),
      emitManifest: (j) => window.__cookEmitManifest(j),
    };
  });

  const t0 = performance.now();
  await page.goto('http://localhost:3000/salim-inn/__cook.html', { waitUntil: 'domcontentloaded', timeout: 300000 });
  await Promise.race([
    donePromise,
    page.waitForFunction(() => Boolean(window.__cookError), null, { timeout: 300000 }).then(async () => {
      const err = await page.evaluate(() => window.__cookError);
      throw new Error(err || 'Unknown cook error');
    }),
  ]);
  const sec = ((performance.now() - t0) / 1000).toFixed(1);
  if (!manifestWritten) throw new Error('Manifest was not emitted');
  console.log(`[cook] Finished in ${sec}s: ${stats.textures} WebP textures (${(stats.texBytes / 1024).toFixed(1)} kB)`);
} finally {
  await browser.close();
}
