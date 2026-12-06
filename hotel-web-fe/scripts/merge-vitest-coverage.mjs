#!/usr/bin/env bun
import { appendFileSync, readdirSync, readFileSync, statSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import istanbulCoverage from 'istanbul-lib-coverage';
import vitestConfig from '../vitest.config.ts';

const METRICS = ['statements', 'branches', 'functions', 'lines'];

function collectCoverageFiles(rootDir) {
  const results = [];
  const stack = [rootDir];
  while (stack.length > 0) {
    const current = stack.pop();
    const entries = readdirSync(current, { withFileTypes: true }).sort((a, b) =>
      a.name.localeCompare(b.name),
    );
    for (const entry of entries) {
      const fullPath = path.join(current, entry.name);
      if (entry.isDirectory()) {
        stack.push(fullPath);
      } else if (entry.isFile() && entry.name === 'coverage-final.json') {
        results.push(fullPath);
      }
    }
  }
  return results.sort();
}

function loadCanonicalThresholds() {
  const raw = vitestConfig?.test?.coverage?.thresholds;
  if (!raw || typeof raw !== 'object') {
    throw new Error('Missing test.coverage.thresholds in vitest.config.ts');
  }
  const thresholds = {};
  for (const metric of METRICS) {
    const value = raw[metric];
    if (typeof value !== 'number' || Number.isNaN(value)) {
      throw new Error(`Missing numeric threshold for '${metric}' in vitest.config.ts`);
    }
    thresholds[metric] = value;
  }
  return thresholds;
}

export function mergeCoverageFiles(files, thresholds) {
  const map = istanbulCoverage.createCoverageMap({});
  for (const file of files) {
    const raw = readFileSync(file, 'utf8');
    const json = JSON.parse(raw);
    map.merge(json);
  }

  const summary = map.getCoverageSummary().toJSON();
  const rows = METRICS.map((metric) => {
    const entry = summary[metric];
    const pct = typeof entry?.pct === 'number' ? entry.pct : 0;
    const covered = entry?.covered ?? 0;
    const total = entry?.total ?? 0;
    const threshold = thresholds[metric];
    const passed = pct >= threshold;
    return { metric, pct, covered, total, threshold, passed };
  });

  return {
    passed: rows.every((row) => row.passed),
    rows,
  };
}

function parseArgs(argv) {
  let dir = '';
  let expectedShards = null;
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--dir') {
      dir = argv[i + 1] ?? '';
      i += 1;
    } else if (arg === '--expected-shards') {
      const parsed = Number.parseInt(argv[i + 1] ?? '', 10);
      expectedShards = Number.isFinite(parsed) ? parsed : NaN;
      i += 1;
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }
  if (!dir) {
    throw new Error('Missing required --dir <path>');
  }
  if (expectedShards === null || Number.isNaN(expectedShards) || expectedShards < 1) {
    throw new Error('Missing or invalid --expected-shards <N>');
  }
  return { dir: path.resolve(dir), expectedShards };
}

function formatSummaryMarkdown(rows, shardCount) {
  const lines = [
    `### Frontend Merged Vitest Coverage (${shardCount} shards)`,
    '',
    '| Metric | Covered | Total | Coverage | Threshold | Status |',
    '|---|---:|---:|---:|---:|---|',
    ...rows.map(
      (r) =>
        `| ${r.metric} | ${r.covered} | ${r.total} | ${r.pct.toFixed(2)}% | ${r.threshold}% | ${r.passed ? 'PASS' : 'FAIL'} |`,
    ),
    '',
  ];
  return lines.join('\n');
}

export function main(argv = process.argv.slice(2)) {
  const { dir, expectedShards } = parseArgs(argv);
  if (!statSync(dir, { throwIfNoEntry: false })?.isDirectory()) {
    console.error(`Coverage directory does not exist: ${dir}`);
    return 1;
  }

  const files = collectCoverageFiles(dir);
  if (files.length !== expectedShards) {
    console.error(
      `Expected ${expectedShards} coverage-final.json shard file(s) under ${dir}, found ${files.length}`,
    );
    return 1;
  }

  const thresholds = loadCanonicalThresholds();
  const result = mergeCoverageFiles(files, thresholds);
  const markdown = formatSummaryMarkdown(result.rows, files.length);
  console.log(markdown);

  const summaryPath = process.env.GITHUB_STEP_SUMMARY?.trim();
  if (summaryPath) {
    appendFileSync(summaryPath, `${markdown}\n`);
  }

  if (!result.passed) {
    const failed = result.rows
      .filter((r) => !r.passed)
      .map((r) => `${r.metric}: ${r.pct.toFixed(2)}% < ${r.threshold}%`)
      .join(', ');
    console.error(`Merged coverage failed threshold gate: ${failed}`);
    return 1;
  }
  return 0;
}

if (fileURLToPath(import.meta.url) === path.resolve(process.argv[1] ?? '')) {
  process.exitCode = main();
}
