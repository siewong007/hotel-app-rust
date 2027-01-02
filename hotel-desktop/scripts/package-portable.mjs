// Packages the `tauri build --no-bundle` output as a portable zip: the app
// binary, the backend sidecar, and the embedded PostgreSQL/database resources,
// all resolved next to the executable at runtime. No installer required —
// meant for validation and for machines where running an installer is not an
// option. Requires a prior `bun run build:no-bundle` (or `bun run build`).
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { dirname, join, resolve } from 'node:path';
import { arch, platform, tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';

const scriptDir = dirname(fileURLToPath(import.meta.url));
const desktopRoot = resolve(scriptDir, '..');
const srcTauriRoot = join(desktopRoot, 'src-tauri');
const releaseDir = join(srcTauriRoot, 'target', 'release');
// The tauri build leaves the externalBin sidecar under src-tauri/binaries and
// the resource trees under src-tauri/{pgsql,database,assets} — only the app
// binary lands in target/release.
const sidecarDir = join(srcTauriRoot, 'binaries');
const outDir = join(releaseDir, 'bundle');

const isWindows = platform() === 'win32';
const exeSuffix = isWindows ? '.exe' : '';
const platformName = { win32: 'windows', darwin: 'macos', linux: 'linux' }[platform()] ?? platform();
const archName = { arm64: 'aarch64' }[arch()] ?? arch();
// Windows/macOS ship bsdtar, so `tar -a` writes a real .zip chosen by the file
// extension. GNU tar (Linux) has no zip writer — emit .tar.gz there instead.
const archiveExt = isWindows || platform() === 'darwin' ? 'zip' : 'tar.gz';
const outName = `hotel-desktop-${platformName}-${archName}-portable.${archiveExt}`;
const outPath = join(outDir, outName);

if (!existsSync(releaseDir)) {
  console.error(
    `No release output at ${releaseDir}. Run 'bun run build:no-bundle' (or 'bun run build') first.`,
  );
  process.exit(1);
}

// Payload = everything the app resolves relative to its own executable,
// archived flat: the Tauri binary (target/release), the backend sidecar
// (src-tauri/binaries, tauri's externalBin staging dir), and the bundled
// resource trees (src-tauri/pgsql, src-tauri/database, src-tauri/assets).
const sidecars = existsSync(sidecarDir)
  ? readdirSync(sidecarDir).filter(
      (entry) => /^hotel-app-be-.+?\.exe$/.test(entry) || /^hotel-app-be-[^.]+$/.test(entry),
    )
  : [];

if (!existsSync(join(releaseDir, `hotel-desktop${exeSuffix}`))) {
  console.error(
    `hotel-desktop${exeSuffix} not found in ${releaseDir} — run 'bun run build:no-bundle' first.`,
  );
  process.exit(1);
}
if (sidecars.length === 0) {
  console.error(`No hotel-app-be-<triple> sidecar found in ${sidecarDir} — was the sidecar copied?`);
  process.exit(1);
}
const missingResources = ['pgsql', 'database', 'assets'].filter(
  (name) => !existsSync(join(srcTauriRoot, name)),
);
if (missingResources.length > 0) {
  console.error(
    `${missingResources.join(' and ')} resource tree(s) missing under ${srcTauriRoot} — ` +
      `run 'bun run desktop:prepare' then build again.`,
  );
  process.exit(1);
}

mkdirSync(outDir, { recursive: true });

// `tauri-plugin-shell`'s sidecar("hotel-app-be") resolves the stripped runtime
// name (`hotel-app-be` / `hotel-app-be.exe`) next to the desktop executable.
// Stage the selected triple-suffixed binary under that runtime name before
// archiving so portable builds launch just like bundled installers.
const rustArch = { x64: 'x86_64', arm64: 'aarch64' }[arch()] ?? arch();
const rustOsSuffix = { darwin: 'apple-darwin', linux: 'unknown-linux-gnu', win32: 'pc-windows-msvc' }[platform()] ?? platform();
const expectedSidecarName = `hotel-app-be-${rustArch}-${rustOsSuffix}${exeSuffix}`;
const selectedSidecar =
  sidecars.find((entry) => entry === expectedSidecarName) ??
  sidecars.find((entry) => entry.startsWith(`hotel-app-be-${rustArch}-`)) ??
  null;
if (!selectedSidecar) {
  console.error(
    `No host-matching sidecar (${expectedSidecarName}) found in ${sidecarDir}; found: ${sidecars.join(', ')}`,
  );
  process.exit(1);
}

const runtimeSidecarName = `hotel-app-be${exeSuffix}`;
const stagingDir = mkdtempSync(join(tmpdir(), 'hotel-desktop-portable-'));
try {
  const sourceSidecar = join(sidecarDir, selectedSidecar);
  const stagedSidecar = join(stagingDir, runtimeSidecarName);
  copyFileSync(sourceSidecar, stagedSidecar);
  if (!isWindows) {
    chmodSync(stagedSidecar, 0o755);
  }

  // Interleaved -C lets each entry come from its real source directory while
  // keeping every archive member flat (supported by GNU tar and bsdtar).
  const payload = [
    [releaseDir, `hotel-desktop${exeSuffix}`],
    [stagingDir, runtimeSidecarName],
    [srcTauriRoot, 'pgsql'],
    [srcTauriRoot, 'database'],
    [srcTauriRoot, 'assets'],
  ];
  const tarArgs =
    archiveExt === 'zip' ? ['-a', '-c', '-f', outPath] : ['-c', '-z', '-f', outPath];
  for (const [dir, entry] of payload) {
    tarArgs.push('-C', dir, entry);
  }
  const result = spawnSync('tar', tarArgs, { stdio: 'inherit' });

  if (result.status !== 0) {
    console.error(`tar failed with exit code ${result.status ?? 1}`);
    process.exit(result.status ?? 1);
  }

  console.log(`Portable package written to ${outPath}`);
  console.log(`Contents: ${payload.map(([, entry]) => entry).join(', ')}`);
} finally {
  rmSync(stagingDir, { recursive: true, force: true });
}
