import { execFileSync } from 'node:child_process';
import { readdirSync, statSync, unlinkSync } from 'node:fs';
import { basename, extname, join, resolve } from 'node:path';

const ROOT = resolve(import.meta.dirname, '../../public/salim-inn');
const DIRS = ['posters', 'rooms', 'gallery'];

let totalJpg = 0;
let totalWebp = 0;
let totalAvif = 0;

for (const dirName of DIRS) {
  const dir = join(ROOT, dirName);
  const files = readdirSync(dir).filter((f) => extname(f).toLowerCase() === '.jpg').sort();
  for (const file of files) {
    const src = join(dir, file);
    const stem = basename(file, extname(file));
    const webp = join(dir, `${stem}.webp`);
    const avif = join(dir, `${stem}.avif`);

    execFileSync('cwebp', ['-quiet', '-q', '82', '-m', '6', src, '-o', webp], { stdio: 'inherit' });
    try {
      execFileSync(
        'ffmpeg',
        ['-y', '-loglevel', 'error', '-i', src, '-frames:v', '1', '-c:v', 'libaom-av1', '-still-picture', '1', '-crf', '30', '-cpu-used', '4', '-pix_fmt', 'yuv420p', '-f', 'avif', avif],
        { stdio: 'inherit' },
      );
    } catch (err) {
      try { unlinkSync(avif); } catch { /* ignore */ }
      throw new Error(`AVIF transcode failed for ${src}: ${String(err)}`);
    }

    const jpgSize = statSync(src).size;
    const webpSize = statSync(webp).size;
    const avifSize = statSync(avif).size;
    if (avifSize >= jpgSize && avifSize >= webpSize) {
      throw new Error(`AVIF unexpectedly larger than WebP/JPEG for ${src}: jpg=${jpgSize}, webp=${webpSize}, avif=${avifSize}`);
    }
    totalJpg += jpgSize;
    totalWebp += webpSize;
    totalAvif += avifSize;
    console.log(`${dirName}/${file}: jpg=${(jpgSize / 1024).toFixed(1)}K -> webp=${(webpSize / 1024).toFixed(1)}K -> avif=${(avifSize / 1024).toFixed(1)}K`);
  }
}

console.log(`Total: jpg=${(totalJpg / 1024).toFixed(1)}K, webp=${(totalWebp / 1024).toFixed(1)}K, avif=${(totalAvif / 1024).toFixed(1)}K`);
