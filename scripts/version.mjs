#!/usr/bin/env node
/**
 * Unified project version manager across VERSION, Cargo.toml/Cargo.lock,
 * package.json, tauri.conf.json, and Android build.gradle.kts.
 *
 * Usage:
 *   node scripts/version.mjs show
 *   node scripts/version.mjs check [--tag vX.Y.Z]
 *   node scripts/version.mjs bump <patch|minor|major|X.Y.Z>
 */

import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const SEMVER_RE =
  /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*)(?:\.(?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*))*))?(?:\+([0-9a-zA-Z-]+(?:\.[0-9a-zA-Z-]+)*))?$/;

const DEFAULT_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');

export function isValidSemver(value) {
  return typeof value === 'string' && SEMVER_RE.test(value.trim());
}

export function bumpSemver(current, target) {
  const trimmedCurrent = current.trim();
  const match = trimmedCurrent.match(SEMVER_RE);
  if (!match) {
    throw new Error(`Invalid current version '${current}' (expected SemVer X.Y.Z)`);
  }
  const major = Number(match[1]);
  const minor = Number(match[2]);
  const patch = Number(match[3]);

  const normalizedTarget = target.trim();
  if (normalizedTarget === 'patch') {
    return `${major}.${minor}.${patch + 1}`;
  }
  if (normalizedTarget === 'minor') {
    return `${major}.${minor + 1}.0`;
  }
  if (normalizedTarget === 'major') {
    return `${major + 1}.0.0`;
  }
  if (isValidSemver(normalizedTarget)) {
    return normalizedTarget;
  }
  throw new Error(
    `Invalid bump target '${target}' (expected patch, minor, major, or SemVer X.Y.Z)`,
  );
}

function readPackageTomlVersion(content, fileLabel) {
  const lines = content.split(/\r?\n/);
  let inPackage = false;
  for (const line of lines) {
    const trimmed = line.trim();
    if (/^\[/.test(trimmed)) {
      inPackage = trimmed === '[package]';
      continue;
    }
    if (inPackage) {
      const m = trimmed.match(/^version\s*=\s*"([^"]+)"/);
      if (m) return m[1];
    }
  }
  throw new Error(`Could not find [package] version in ${fileLabel}`);
}

function writePackageTomlVersion(content, nextVersion, fileLabel) {
  const eol = content.includes('\r\n') ? '\r\n' : '\n';
  const lines = content.split(/\r?\n/);
  let inPackage = false;
  let updated = false;
  const out = lines.map((line) => {
    const trimmed = line.trim();
    if (/^\[/.test(trimmed)) {
      inPackage = trimmed === '[package]';
      return line;
    }
    if (inPackage && !updated && /^version\s*=\s*"[^"]+"/.test(trimmed)) {
      updated = true;
      return line.replace(/^(version\s*=\s*)"[^"]+"/, `$1"${nextVersion}"`);
    }
    return line;
  });
  if (!updated) {
    throw new Error(`Could not update [package] version in ${fileLabel}`);
  }
  return out.join(eol);
}

function readJsonVersion(content, fileLabel) {
  const parsed = JSON.parse(content);
  if (typeof parsed.version !== 'string' || !parsed.version.trim()) {
    throw new Error(`Missing "version" field in ${fileLabel}`);
  }
  return parsed.version;
}

function writeJsonVersion(content, nextVersion, fileLabel) {
  const match = content.match(/^(\s*"version"\s*:\s*)"([^"]+)"/m);
  if (!match) {
    throw new Error(`Could not find "version" property in ${fileLabel}`);
  }
  return content.replace(/^(\s*"version"\s*:\s*)"([^"]+)"/m, `$1"${nextVersion}"`);
}

function readAndroidVersion(content, fileLabel) {
  const nameMatch = content.match(/versionName\s*=\s*"([^"]+)"/);
  if (!nameMatch) {
    throw new Error(`Could not find versionName in ${fileLabel}`);
  }
  const codeMatch = content.match(/versionCode\s*=\s*(\d+)/);
  if (!codeMatch) {
    throw new Error(`Could not find versionCode in ${fileLabel}`);
  }
  return {
    versionName: nameMatch[1],
    versionCode: Number(codeMatch[1]),
  };
}

function writeAndroidVersion(content, nextVersion, incrementCode, fileLabel) {
  if (!/versionName\s*=\s*"[^"]+"/.test(content)) {
    throw new Error(`Could not find versionName in ${fileLabel}`);
  }
  let next = content.replace(/(versionName\s*=\s*)"[^"]+"/, `$1"${nextVersion}"`);
  if (incrementCode) {
    const codeMatch = next.match(/(versionCode\s*=\s*)(\d+)/);
    if (!codeMatch) {
      throw new Error(`Could not find versionCode in ${fileLabel}`);
    }
    const nextCode = Number(codeMatch[2]) + 1;
    next = next.replace(/(versionCode\s*=\s*)(\d+)/, `$1${nextCode}`);
  }
  return next;
}

function updateCargoLockPackage(content, packageName, nextVersion, fileLabel) {
  const eol = content.includes('\r\n') ? '\r\n' : '\n';
  const lines = content.split(/\r?\n/);
  let matchedPackage = false;
  let updated = false;
  const out = lines.map((line) => {
    const trimmed = line.trim();
    if (trimmed === '[[package]]') {
      matchedPackage = false;
      return line;
    }
    if (trimmed === `name = "${packageName}"`) {
      matchedPackage = true;
      return line;
    }
    if (matchedPackage && !updated && /^version\s*=\s*"[^"]+"/.test(trimmed)) {
      updated = true;
      matchedPackage = false;
      return line.replace(/^(version\s*=\s*)"[^"]+"/, `$1"${nextVersion}"`);
    }
    return line;
  });
  if (!updated) {
    throw new Error(`Could not find package '${packageName}' in ${fileLabel}`);
  }
  return out.join(eol);
}

const MANIFEST_SPECS = [
  {
    name: 'VERSION',
    relPath: 'VERSION',
    read: (content) => content.trim(),
  },
  {
    name: 'hotel-app-be/Cargo.toml',
    relPath: 'hotel-app-be/Cargo.toml',
    read: (content, rel) => readPackageTomlVersion(content, rel),
  },
  {
    name: 'hotel-web-fe/package.json',
    relPath: 'hotel-web-fe/package.json',
    read: (content, rel) => readJsonVersion(content, rel),
  },
  {
    name: 'hotel-desktop/package.json',
    relPath: 'hotel-desktop/package.json',
    read: (content, rel) => readJsonVersion(content, rel),
  },
  {
    name: 'hotel-desktop/src-tauri/Cargo.toml',
    relPath: 'hotel-desktop/src-tauri/Cargo.toml',
    read: (content, rel) => readPackageTomlVersion(content, rel),
  },
  {
    name: 'hotel-desktop/src-tauri/tauri.conf.json',
    relPath: 'hotel-desktop/src-tauri/tauri.conf.json',
    read: (content, rel) => readJsonVersion(content, rel),
  },
  {
    name: 'hotel-android/app/build.gradle.kts',
    relPath: 'hotel-android/app/build.gradle.kts',
    read: (content, rel) => readAndroidVersion(content, rel).versionName,
  },
];

export function readVersions(rootDir = DEFAULT_ROOT) {
  return MANIFEST_SPECS.map((spec) => {
    const absPath = join(rootDir, spec.relPath);
    if (!existsSync(absPath)) {
      throw new Error(`Missing versioned file: ${spec.relPath}`);
    }
    const content = readFileSync(absPath, 'utf8');
    return {
      name: spec.name,
      relPath: spec.relPath,
      version: spec.read(content, spec.relPath),
    };
  });
}

export function checkVersions(rootDir = DEFAULT_ROOT, options = {}) {
  const entries = readVersions(rootDir);
  const canonical = entries[0].version;
  const errors = [];

  if (!isValidSemver(canonical)) {
    errors.push(`VERSION '${canonical}' is not valid SemVer`);
  }

  for (const entry of entries) {
    if (entry.version !== canonical) {
      errors.push(`${entry.name} is '${entry.version}' (expected '${canonical}')`);
    }
  }

  if (options.tag !== undefined) {
    const rawTag = String(options.tag).trim();
    const normalizedTag = rawTag.startsWith('v') ? rawTag.slice(1) : rawTag;
    if (!rawTag) {
      errors.push('--tag requires a non-empty tag value');
    } else if (normalizedTag !== canonical) {
      errors.push(`tag '${rawTag}' does not match VERSION '${canonical}'`);
    }
  }

  return {
    ok: errors.length === 0,
    version: canonical,
    entries,
    errors,
  };
}

export function applyVersionBump(rootDir = DEFAULT_ROOT, target) {
  const precheck = checkVersions(rootDir);
  if (!precheck.ok) {
    throw new Error(`Cannot bump while versions are out of sync:\n  - ${precheck.errors.join('\n  - ')}`);
  }

  const previousVersion = precheck.version;
  const nextVersion = bumpSemver(previousVersion, target);
  const changed = nextVersion !== previousVersion;

  const updates = [
    {
      relPath: 'VERSION',
      transform: () => `${nextVersion}\n`,
    },
    {
      relPath: 'hotel-app-be/Cargo.toml',
      transform: (content, rel) => writePackageTomlVersion(content, nextVersion, rel),
    },
    {
      relPath: 'hotel-web-fe/package.json',
      transform: (content, rel) => writeJsonVersion(content, nextVersion, rel),
    },
    {
      relPath: 'hotel-desktop/package.json',
      transform: (content, rel) => writeJsonVersion(content, nextVersion, rel),
    },
    {
      relPath: 'hotel-desktop/src-tauri/Cargo.toml',
      transform: (content, rel) => writePackageTomlVersion(content, nextVersion, rel),
    },
    {
      relPath: 'hotel-desktop/src-tauri/tauri.conf.json',
      transform: (content, rel) => writeJsonVersion(content, nextVersion, rel),
    },
    {
      relPath: 'hotel-android/app/build.gradle.kts',
      transform: (content, rel) => writeAndroidVersion(content, nextVersion, changed, rel),
    },
  ];

  const lockTargets = [
    { relPath: 'hotel-app-be/Cargo.lock', packageName: 'hotel-app-be' },
    { relPath: 'hotel-desktop/src-tauri/Cargo.lock', packageName: 'hotel-desktop' },
  ];

  for (const item of updates) {
    const absPath = join(rootDir, item.relPath);
    const currentContent = readFileSync(absPath, 'utf8');
    const nextContent = item.transform(currentContent, item.relPath);
    writeFileSync(absPath, nextContent, 'utf8');
  }

  const updatedLocks = [];
  for (const lock of lockTargets) {
    const absPath = join(rootDir, lock.relPath);
    if (!existsSync(absPath)) continue;
    const currentContent = readFileSync(absPath, 'utf8');
    const nextContent = updateCargoLockPackage(
      currentContent,
      lock.packageName,
      nextVersion,
      lock.relPath,
    );
    writeFileSync(absPath, nextContent, 'utf8');
    updatedLocks.push(lock.relPath);
  }

  const postcheck = checkVersions(rootDir);
  if (!postcheck.ok) {
    throw new Error(`Post-bump parity check failed:\n  - ${postcheck.errors.join('\n  - ')}`);
  }

  return {
    previousVersion,
    nextVersion,
    changed,
    updatedFiles: [...updates.map((u) => u.relPath), ...updatedLocks],
  };
}

function parseCliArgs(argv) {
  const [command, ...rest] = argv;
  if (!command || command === 'help' || command === '--help' || command === '-h') {
    return { command: 'help' };
  }
  if (command === 'show') {
    return { command: 'show' };
  }
  if (command === 'check') {
    let tag;
    for (let i = 0; i < rest.length; i += 1) {
      if (rest[i] === '--tag') {
        tag = rest[i + 1] ?? '';
        i += 1;
      } else if (rest[i].startsWith('--tag=')) {
        tag = rest[i].slice('--tag='.length);
      } else {
        throw new Error(`Unknown check option: ${rest[i]}`);
      }
    }
    return { command: 'check', tag };
  }
  if (command === 'bump') {
    const target = rest[0];
    if (!target || rest.length > 1) {
      throw new Error('Usage: node scripts/version.mjs bump <patch|minor|major|X.Y.Z>');
    }
    return { command: 'bump', target };
  }
  throw new Error(`Unknown command: ${command}`);
}

function runCli(argv) {
  const parsed = parseCliArgs(argv);
  if (parsed.command === 'help') {
    console.log(
      [
        'Usage:',
        '  node scripts/version.mjs show',
        '  node scripts/version.mjs check [--tag vX.Y.Z]',
        '  node scripts/version.mjs bump <patch|minor|major|X.Y.Z>',
      ].join('\n'),
    );
    return;
  }

  if (parsed.command === 'show') {
    const [canonical] = readVersions(DEFAULT_ROOT);
    console.log(canonical.version);
    return;
  }

  if (parsed.command === 'check') {
    const result = checkVersions(DEFAULT_ROOT, { tag: parsed.tag });
    if (!result.ok) {
      console.error(`Version check failed:\n  - ${result.errors.join('\n  - ')}`);
      process.exit(1);
    }
    console.log(
      `Version OK (${result.version}) across ${result.entries.length} manifests${
        parsed.tag ? ` (matches tag ${parsed.tag})` : ''
      }.`,
    );
    return;
  }

  if (parsed.command === 'bump') {
    const result = applyVersionBump(DEFAULT_ROOT, parsed.target);
    console.log(
      `Bumped project version: ${result.previousVersion} -> ${result.nextVersion} (${result.updatedFiles.length} files updated).`,
    );
  }
}

if (resolve(process.argv[1] ?? '') === fileURLToPath(import.meta.url)) {
  try {
    runCli(process.argv.slice(2));
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(1);
  }
}
