import { afterEach, describe, expect, it } from 'bun:test';
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { main, mergeCoverageFiles } from './merge-vitest-coverage.mjs';

const tempDirs = [];

function createTempDir() {
  const dir = mkdtempSync(path.join(tmpdir(), 'vitest-cov-merge-'));
  tempDirs.push(dir);
  return dir;
}

function makeFileCoverage(filePath, stmtCounts, branchCounts = {}, fnCounts = {}) {
  const statementMap = {};
  for (const id of Object.keys(stmtCounts)) {
    const line = Number(id) + 1;
    statementMap[id] = { start: { line, column: 0 }, end: { line, column: 10 } };
  }
  const branchMap = {};
  for (const id of Object.keys(branchCounts)) {
    const line = Number(id) + 10;
    branchMap[id] = {
      type: 'if',
      locations: [
        { start: { line, column: 0 }, end: { line, column: 5 } },
        { start: { line, column: 6 }, end: { line, column: 10 } },
      ],
    };
  }
  const fnMap = {};
  for (const id of Object.keys(fnCounts)) {
    const line = Number(id) + 20;
    fnMap[id] = {
      name: `fn_${id}`,
      decl: { start: { line, column: 0 }, end: { line, column: 5 } },
      loc: { start: { line, column: 0 }, end: { line, column: 10 } },
    };
  }
  return {
    [filePath]: {
      path: filePath,
      statementMap,
      fnMap,
      branchMap,
      s: stmtCounts,
      f: fnCounts,
      b: branchCounts,
    },
  };
}

afterEach(() => {
  while (tempDirs.length > 0) {
    rmSync(tempDirs.pop(), { recursive: true, force: true });
  }
});

describe('merge-vitest-coverage', () => {
  it('merges hit counts across shards for shared and distinct files', () => {
    const root = createTempDir();
    const s1 = path.join(root, 'shard1', 'coverage-final.json');
    const s2 = path.join(root, 'shard2', 'coverage-final.json');
    mkdirSync(path.dirname(s1), { recursive: true });
    mkdirSync(path.dirname(s2), { recursive: true });

    // Shard 1 covers stmt 0 of a.ts (50% of a.ts) and nothing in b.ts
    writeFileSync(
      s1,
      JSON.stringify({
        ...makeFileCoverage('/repo/src/a.ts', { 0: 1, 1: 0 }, { 0: [1, 0] }, { 0: 1, 1: 0 }),
      }),
    );
    // Shard 2 covers stmt 1 of a.ts and all of b.ts
    writeFileSync(
      s2,
      JSON.stringify({
        ...makeFileCoverage('/repo/src/a.ts', { 0: 0, 1: 1 }, { 0: [0, 1] }, { 0: 0, 1: 1 }),
        ...makeFileCoverage('/repo/src/b.ts', { 0: 1 }, { 0: [1, 1] }, { 0: 1 }),
      }),
    );

    const thresholds = { statements: 100, branches: 100, functions: 100, lines: 100 };
    const result = mergeCoverageFiles([s1, s2], thresholds);
    expect(result.passed).toBe(true);
    for (const row of result.rows) {
      expect(row.pct).toBe(100);
    }
  });

  it('fails when merged coverage is below any threshold', () => {
    const root = createTempDir();
    const s1 = path.join(root, 'shard1', 'coverage-final.json');
    mkdirSync(path.dirname(s1), { recursive: true });
    writeFileSync(
      s1,
      JSON.stringify(
        makeFileCoverage('/repo/src/a.ts', { 0: 1, 1: 0 }, { 0: [1, 0] }, { 0: 1, 1: 0 }),
      ),
    );

    const result = mergeCoverageFiles([s1], {
      statements: 60,
      branches: 40,
      functions: 40,
      lines: 40,
    });
    expect(result.passed).toBe(false);
    const stmts = result.rows.find((r) => r.metric === 'statements');
    expect(stmts?.pct).toBe(50);
    expect(stmts?.passed).toBe(false);
  });

  it('fails closed when shard count mismatches --expected-shards', () => {
    const root = createTempDir();
    const s1 = path.join(root, 'shard1', 'coverage-final.json');
    mkdirSync(path.dirname(s1), { recursive: true });
    writeFileSync(s1, JSON.stringify(makeFileCoverage('/repo/src/a.ts', { 0: 1 }, { 0: [1, 1] }, { 0: 1 })));

    const code = main(['--dir', root, '--expected-shards', '3']);
    expect(code).toBe(1);
  });

  it('passes CLI threshold gate using canonical vitest.config.ts thresholds when coverage meets them', () => {
    const root = createTempDir();
    const s1 = path.join(root, 'shard1', 'coverage-final.json');
    const s2 = path.join(root, 'shard2', 'coverage-final.json');
    mkdirSync(path.dirname(s1), { recursive: true });
    mkdirSync(path.dirname(s2), { recursive: true });

    writeFileSync(s1, JSON.stringify(makeFileCoverage('/repo/src/a.ts', { 0: 1 }, { 0: [1, 1] }, { 0: 1 })));
    writeFileSync(s2, JSON.stringify(makeFileCoverage('/repo/src/b.ts', { 0: 1 }, { 0: [1, 1] }, { 0: 1 })));

    const code = main(['--dir', root, '--expected-shards', '2']);
    expect(code).toBe(0);
  });
});
