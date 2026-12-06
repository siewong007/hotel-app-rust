import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, statSync } from 'node:fs';
import { join, resolve } from 'node:path';

const FE_ROOT = resolve(import.meta.dirname, '../..');
const SALIM_ROOT = join(FE_ROOT, 'salim-inn');
const OUT_DIR = join(FE_ROOT, 'public/salim-inn/fonts');
const PYFTSUBSET = '/opt/anaconda3/bin/pyftsubset';

mkdirSync(OUT_DIR, { recursive: true });

// Gather non-CJK glyphs used in HTML, English, and Malay copy + standard ASCII/Latin-1/typographic punctuation
const sources = [
  join(SALIM_ROOT, 'index.html'),
  join(SALIM_ROOT, 'src/content/en.ts'),
  join(SALIM_ROOT, 'src/content/ms.ts'),
  join(SALIM_ROOT, 'src/content/lang.ts'),
];
const codepoints = new Set();
for (let cp = 0x0020; cp <= 0x007e; cp++) codepoints.add(cp);
for (let cp = 0x00a0; cp <= 0x00ff; cp++) codepoints.add(cp);
for (const cp of [0x2013, 0x2014, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2026, 0x2190, 0x2191, 0x2192, 0x2193, 0x2248, 0x00b7]) {
  codepoints.add(cp);
}
for (const file of sources) {
  const txt = readFileSync(file, 'utf8');
  for (const ch of txt) {
    const cp = ch.codePointAt(0);
    if (cp !== undefined && cp >= 0x20 && cp < 0x3000) codepoints.add(cp);
  }
}
const unicodeArg = [...codepoints]
  .sort((a, b) => a - b)
  .map((cp) => `U+${cp.toString(16).toUpperCase().padStart(4, '0')}`)
  .join(',');

const faces = [
  {
    src: join(FE_ROOT, 'node_modules/@fontsource/inter/files/inter-latin-400-normal.woff2'),
    out: join(OUT_DIR, 'inter-400.woff2'),
  },
  {
    src: join(FE_ROOT, 'node_modules/@fontsource/inter/files/inter-latin-500-normal.woff2'),
    out: join(OUT_DIR, 'inter-500.woff2'),
  },
  {
    src: join(FE_ROOT, 'node_modules/@fontsource/inter/files/inter-latin-600-normal.woff2'),
    out: join(OUT_DIR, 'inter-600.woff2'),
  },
  {
    src: join(FE_ROOT, 'node_modules/@fontsource/inter/files/inter-latin-700-normal.woff2'),
    out: join(OUT_DIR, 'inter-700.woff2'),
  },
  {
    src: join(FE_ROOT, 'node_modules/@fontsource-variable/cormorant-garamond/files/cormorant-garamond-latin-wght-normal.woff2'),
    out: join(OUT_DIR, 'cormorant-garamond-wght.woff2'),
  },
];

let beforeBytes = 0;
let afterBytes = 0;
for (const f of faces) {
  beforeBytes += statSync(f.src).size;
  execFileSync(
    PYFTSUBSET,
    [
      f.src,
      `--output-file=${f.out}`,
      '--flavor=woff2',
      '--layout-features=kern,liga',
      `--unicodes=${unicodeArg}`,
    ],
    { stdio: 'inherit' },
  );
  const sz = statSync(f.out).size;
  afterBytes += sz;
  console.log(`[subset-fonts] ${f.out.split('/').pop()}: ${(sz / 1024).toFixed(2)} KiB (was ${(statSync(f.src).size / 1024).toFixed(2)} KiB)`);
}
console.log(
  `[subset-fonts] Total ${faces.length} woff2 faces (${codepoints.size} codepoints): ${(beforeBytes / 1024).toFixed(1)} KiB -> ${(afterBytes / 1024).toFixed(2)} KiB`,
);
