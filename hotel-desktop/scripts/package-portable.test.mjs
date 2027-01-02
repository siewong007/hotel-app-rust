import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { spawnSync } from 'node:child_process';
import { arch, platform, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, test } from 'bun:test';

const scriptDir = dirname(fileURLToPath(import.meta.url));
const isWindows = platform() === 'win32';
const exeSuffix = isWindows ? '.exe' : '';
const platformName = { win32: 'windows', darwin: 'macos', linux: 'linux' }[platform()] ?? platform();
const archName = { arm64: 'aarch64' }[arch()] ?? arch();
const archiveExt = isWindows || platform() === 'darwin' ? 'zip' : 'tar.gz';
const rustArch = { x64: 'x86_64', arm64: 'aarch64' }[arch()] ?? arch();
const rustOsSuffix =
  { darwin: 'apple-darwin', linux: 'unknown-linux-gnu', win32: 'pc-windows-msvc' }[platform()] ??
  platform();

function createPortableFixture({ includeAssets = true } = {}) {
  const tempRoot = mkdtempSync(join(tmpdir(), 'hotel-desktop-portable-test-'));
  const testDesktop = join(tempRoot, 'hotel-desktop');
  const srcTauriRoot = join(testDesktop, 'src-tauri');
  const releaseDir = join(srcTauriRoot, 'target', 'release');
  const sidecarDir = join(srcTauriRoot, 'binaries');

  mkdirSync(join(testDesktop, 'scripts'), { recursive: true });
  mkdirSync(releaseDir, { recursive: true });
  mkdirSync(sidecarDir, { recursive: true });
  mkdirSync(join(srcTauriRoot, 'pgsql', 'bin'), { recursive: true });
  mkdirSync(join(srcTauriRoot, 'database', 'postgres'), { recursive: true });

  copyFileSync(
    join(scriptDir, 'package-portable.mjs'),
    join(testDesktop, 'scripts', 'package-portable.mjs'),
  );
  writeFileSync(join(releaseDir, `hotel-desktop${exeSuffix}`), 'desktop-bin');
  writeFileSync(
    join(sidecarDir, `hotel-app-be-${rustArch}-${rustOsSuffix}${exeSuffix}`),
    'sidecar-bin',
  );
  writeFileSync(join(srcTauriRoot, 'pgsql', 'bin', `postgres${exeSuffix}`), 'pg');
  writeFileSync(join(srcTauriRoot, 'database', 'postgres', 'seed.sql'), '-- seed');

  if (includeAssets) {
    mkdirSync(join(srcTauriRoot, 'assets', 'fonts'), { recursive: true });
    writeFileSync(join(srcTauriRoot, 'assets', 'fonts', 'NotoSansCJKsc-Regular.ttf'), 'ttf-font');
  }

  return {
    tempRoot,
    testDesktop,
    outPath: join(
      releaseDir,
      'bundle',
      `hotel-desktop-${platformName}-${archName}-portable.${archiveExt}`,
    ),
  };
}

describe('package-portable.mjs', () => {
  test('includes assets/fonts/NotoSansCJKsc-Regular.ttf in the portable archive', () => {
    const { tempRoot, testDesktop, outPath } = createPortableFixture({ includeAssets: true });

    try {
      const pkg = spawnSync('bun', ['scripts/package-portable.mjs'], {
        cwd: testDesktop,
        encoding: 'utf8',
      });

      expect(pkg.status).toBe(0);
      expect(existsSync(outPath)).toBe(true);
      expect(pkg.stdout).toContain('assets');

      const listing = spawnSync('tar', ['-tf', outPath], { encoding: 'utf8' });
      expect(listing.status).toBe(0);

      const entries = listing.stdout.split(/\r?\n/).map((line) => line.replace(/\/$/, ''));
      expect(entries).toContain(`hotel-desktop${exeSuffix}`);
      expect(entries).toContain(`hotel-app-be${exeSuffix}`);
      expect(entries.some((e) => e === 'assets/fonts/NotoSansCJKsc-Regular.ttf')).toBe(true);
    } finally {
      rmSync(tempRoot, { recursive: true, force: true });
    }
  });

  test('fails clearly if src-tauri/assets is missing', () => {
    const { tempRoot, testDesktop } = createPortableFixture({ includeAssets: false });

    try {
      const pkg = spawnSync('bun', ['scripts/package-portable.mjs'], {
        cwd: testDesktop,
        encoding: 'utf8',
      });

      expect(pkg.status).not.toBe(0);
      expect(`${pkg.stdout}${pkg.stderr}`).toContain('assets');
    } finally {
      rmSync(tempRoot, { recursive: true, force: true });
    }
  });
});
