import ky from 'ky';

export interface AppVersionManifest {
  version: string;
  commit: string | null;
  buildId: string;
  builtAt: string;
}

export const WEB_VERSION_CHECK_EVENT = 'app:check-web-version';

const FALLBACK_APP_VERSION: AppVersionManifest = {
  version: '0.0.0',
  commit: null,
  buildId: '0.0.0+dev',
  builtAt: '',
};

export const CURRENT_APP_VERSION: AppVersionManifest =
  typeof __APP_VERSION_MANIFEST__ !== 'undefined' && __APP_VERSION_MANIFEST__
    ? __APP_VERSION_MANIFEST__
    : FALLBACK_APP_VERSION;

export function parseVersionManifest(input: unknown): AppVersionManifest | null {
  if (typeof input !== 'object' || input === null || Array.isArray(input)) {
    return null;
  }
  const raw = input as Record<string, unknown>;
  const version = typeof raw.version === 'string' ? raw.version.trim() : '';
  const buildId = typeof raw.buildId === 'string' ? raw.buildId.trim() : '';
  if (!version || !buildId) {
    return null;
  }

  let commit: string | null = null;
  if (typeof raw.commit === 'string') {
    const trimmed = raw.commit.trim();
    commit = trimmed ? trimmed : null;
  } else if (raw.commit !== undefined && raw.commit !== null) {
    return null;
  }

  const builtAt = typeof raw.builtAt === 'string' ? raw.builtAt.trim() : '';
  return {
    version,
    commit,
    buildId,
    builtAt,
  };
}

export function isNewerBuild(
  current: AppVersionManifest,
  remote: AppVersionManifest,
): boolean {
  if (!current.buildId || !remote.buildId) {
    return false;
  }
  return remote.buildId !== current.buildId || remote.version !== current.version;
}

export function formatVersionBadge(version: string, commit?: string | null): string {
  const cleanVersion = version.trim();
  if (!cleanVersion) return '—';
  const cleanCommit = commit?.trim();
  return cleanCommit ? `v${cleanVersion} (${cleanCommit.slice(0, 7)})` : `v${cleanVersion}`;
}

export async function fetchRemoteVersionManifest(): Promise<AppVersionManifest> {
  const payload = await ky
    .get('/version.json', {
      cache: 'no-store',
      retry: 0,
      timeout: 10_000,
      headers: { Accept: 'application/json' },
    })
    .json<unknown>();

  const parsed = parseVersionManifest(payload);
  if (!parsed) {
    throw new Error('Invalid version manifest');
  }
  return parsed;
}

export function requestWebVersionCheck(): void {
  if (typeof window === 'undefined') return;
  window.dispatchEvent(new CustomEvent(WEB_VERSION_CHECK_EVENT));
}
