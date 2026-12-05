import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';

import {
  applyVersionBump,
  bumpSemver,
  checkVersions,
  isValidSemver,
} from './version.mjs';

function writeFixtureFile(root, relPath, content) {
  const fullPath = join(root, relPath);
  mkdirSync(dirname(fullPath), { recursive: true });
  writeFileSync(fullPath, content, 'utf8');
}

function createFixtureRepo(version = '0.3.0', versionCode = 1) {
  const dir = mkdtempSync(join(tmpdir(), 'hotel-version-test-'));
  writeFixtureFile(dir, 'VERSION', `${version}\n`);
  writeFixtureFile(
    dir,
    'hotel-app-be/Cargo.toml',
    `[package]\nname = "hotel-app-be"\nversion = "${version}"\nedition = "2024"\n\n[dependencies]\nserde = { version = "1.0" }\n`,
  );
  writeFixtureFile(
    dir,
    'hotel-app-be/Cargo.lock',
    `[[package]]\nname = "anyhow"\nversion = "1.0.95"\n\n[[package]]\nname = "hotel-app-be"\nversion = "${version}"\n`,
  );
  writeFixtureFile(
    dir,
    'hotel-web-fe/package.json',
    `{\n  "name": "hotel-web-fe",\n  "version": "${version}"\n}\n`,
  );
  writeFixtureFile(
    dir,
    'hotel-desktop/package.json',
    `{\n  "name": "hotel-desktop",\n  "version": "${version}"\n}\n`,
  );
  writeFixtureFile(
    dir,
    'hotel-desktop/src-tauri/Cargo.toml',
    `[package]\nname = "hotel-desktop"\nversion = "${version}"\n\n[dependencies]\ntauri = "2"\n`,
  );
  writeFixtureFile(
    dir,
    'hotel-desktop/src-tauri/Cargo.lock',
    `[[package]]\nname = "hotel-desktop"\nversion = "${version}"\n\n[[package]]\nname = "tauri"\nversion = "2.5.0"\n`,
  );
  writeFixtureFile(
    dir,
    'hotel-desktop/src-tauri/tauri.conf.json',
    `{\n  "productName": "Hotel Management System",\n  "version": "${version}"\n}\n`,
  );
  writeFixtureFile(
    dir,
    'hotel-android/app/build.gradle.kts',
    `android {\n    defaultConfig {\n        versionCode = ${versionCode}\n        versionName = "${version}"\n    }\n}\n`,
  );
  return dir;
}

test('isValidSemver validates SemVer strings strictly', () => {
  assert.equal(isValidSemver('0.3.0'), true);
  assert.equal(isValidSemver('1.2.3-rc.1'), true);
  assert.equal(isValidSemver('v0.3.0'), false);
  assert.equal(isValidSemver('0.3'), false);
  assert.equal(isValidSemver(''), false);
});

test('bumpSemver computes patch, minor, major, and explicit versions', () => {
  assert.equal(bumpSemver('0.3.0', 'patch'), '0.3.1');
  assert.equal(bumpSemver('0.3.4', 'minor'), '0.4.0');
  assert.equal(bumpSemver('0.3.4', 'major'), '1.0.0');
  assert.equal(bumpSemver('0.3.0', '2.0.0-rc.1'), '2.0.0-rc.1');
  assert.throws(() => bumpSemver('0.3.0', 'not-a-version'), /Invalid bump target/);
});

test('checkVersions passes when aligned and catches drift or tag mismatch', () => {
  const dir = createFixtureRepo('0.3.0', 1);
  try {
    assert.equal(checkVersions(dir).ok, true);
    assert.equal(checkVersions(dir, { tag: 'v0.3.0' }).ok, true);

    const tagMismatch = checkVersions(dir, { tag: 'v0.3.1' });
    assert.equal(tagMismatch.ok, false);
    assert.match(tagMismatch.errors[0], /does not match VERSION/);

    writeFixtureFile(
      dir,
      'hotel-web-fe/package.json',
      `{\n  "name": "hotel-web-fe",\n  "version": "0.3.9"\n}\n`,
    );
    const drift = checkVersions(dir);
    assert.equal(drift.ok, false);
    assert.match(drift.errors[0], /hotel-web-fe\/package\.json/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('applyVersionBump updates all manifests, lockfiles, and Android versionCode', () => {
  const dir = createFixtureRepo('0.3.0', 4);
  try {
    const result = applyVersionBump(dir, 'minor');
    assert.equal(result.previousVersion, '0.3.0');
    assert.equal(result.nextVersion, '0.4.0');
    assert.equal(result.changed, true);
    assert.equal(checkVersions(dir, { tag: 'v0.4.0' }).ok, true);

    const gradle = readFileSync(join(dir, 'hotel-android/app/build.gradle.kts'), 'utf8');
    assert.match(gradle, /versionCode = 5/);
    assert.match(gradle, /versionName = "0\.4\.0"/);

    const beToml = readFileSync(join(dir, 'hotel-app-be/Cargo.toml'), 'utf8');
    assert.match(beToml, /version = "0\.4\.0"/);
    assert.match(beToml, /serde = \{ version = "1\.0" \}/);

    const beLock = readFileSync(join(dir, 'hotel-app-be/Cargo.lock'), 'utf8');
    assert.match(beLock, /name = "anyhow"\nversion = "1\.0\.95"/);
    assert.match(beLock, /name = "hotel-app-be"\nversion = "0\.4\.0"/);

    const desktopLock = readFileSync(join(dir, 'hotel-desktop/src-tauri/Cargo.lock'), 'utf8');
    assert.match(desktopLock, /name = "hotel-desktop"\nversion = "0\.4\.0"/);
    assert.match(desktopLock, /name = "tauri"\nversion = "2\.5\.0"/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
