import fs from 'node:fs';
import path from 'node:path';

export const E2E_SESSION_CACHE_PATH = path.resolve(
  import.meta.dirname,
  '../test-results/.e2e-sessions.json',
);

export default async function globalSetup(): Promise<void> {
  fs.rmSync(E2E_SESSION_CACHE_PATH, { force: true });
}
