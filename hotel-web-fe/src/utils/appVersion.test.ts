import { afterEach, describe, expect, it, vi } from 'vitest';

const kyGetMock = vi.hoisted(() => vi.fn());

vi.mock('ky', () => ({
  default: {
    get: kyGetMock,
  },
}));

import {
  fetchRemoteVersionManifest,
  formatVersionBadge,
  isNewerBuild,
  parseVersionManifest,
  requestWebVersionCheck,
  WEB_VERSION_CHECK_EVENT,
  type AppVersionManifest,
} from './appVersion';

describe('appVersion', () => {
  afterEach(() => {
    kyGetMock.mockReset();
  });

  it('parses valid version manifests and rejects malformed payloads', () => {
    expect(
      parseVersionManifest({
        version: '0.3.1',
        commit: 'abc12345',
        buildId: '0.3.1+abc12345',
        builtAt: '2026-12-05T12:00:00Z',
      }),
    ).toEqual({
      version: '0.3.1',
      commit: 'abc12345',
      buildId: '0.3.1+abc12345',
      builtAt: '2026-12-05T12:00:00Z',
    });

    expect(
      parseVersionManifest({ version: '0.3.0', commit: null, buildId: '0.3.0+dev' }),
    ).toEqual({
      version: '0.3.0',
      commit: null,
      buildId: '0.3.0+dev',
      builtAt: '',
    });

    expect(parseVersionManifest(null)).toBeNull();
    expect(parseVersionManifest([])).toBeNull();
    expect(parseVersionManifest({ version: '0.3.0' })).toBeNull();
    expect(parseVersionManifest({ version: '', buildId: '0.3.0' })).toBeNull();
    expect(parseVersionManifest({ version: '0.3.0', buildId: 'x', commit: 123 })).toBeNull();
  });

  it('detects newer builds when buildId or version changes', () => {
    const current: AppVersionManifest = {
      version: '0.3.0',
      commit: '1111111',
      buildId: '0.3.0+1111111',
      builtAt: '2026-12-05T10:00:00Z',
    };

    expect(isNewerBuild(current, { ...current })).toBe(false);
    expect(
      isNewerBuild(current, {
        ...current,
        commit: '2222222',
        buildId: '0.3.0+2222222',
      }),
    ).toBe(true);
    expect(
      isNewerBuild(current, {
        ...current,
        version: '0.3.1',
        buildId: '0.3.1+1111111',
      }),
    ).toBe(true);
    expect(isNewerBuild(current, { ...current, buildId: '' })).toBe(false);
  });

  it('formats version badges concisely', () => {
    expect(formatVersionBadge('0.3.0')).toBe('v0.3.0');
    expect(formatVersionBadge('0.3.0', 'c009dafb1234')).toBe('v0.3.0 (c009daf)');
    expect(formatVersionBadge('  ')).toBe('—');
  });

  it('fetches /version.json with no-store via ky and validates the shape', async () => {
    kyGetMock.mockReturnValue({
      json: vi.fn().mockResolvedValue({
        version: '0.4.0',
        commit: 'deadbeef',
        buildId: '0.4.0+deadbeef',
        builtAt: '2026-12-05T13:00:00Z',
      }),
    });

    const manifest = await fetchRemoteVersionManifest();
    expect(manifest.version).toBe('0.4.0');
    expect(kyGetMock).toHaveBeenCalledWith(
      '/version.json',
      expect.objectContaining({
        cache: 'no-store',
        retry: 0,
      }),
    );

    kyGetMock.mockReturnValue({
      json: vi.fn().mockResolvedValue({ bad: true }),
    });
    await expect(fetchRemoteVersionManifest()).rejects.toThrow('Invalid version manifest');
  });

  it('dispatches the web version check custom event on window', () => {
    const listener = vi.fn();
    window.addEventListener(WEB_VERSION_CHECK_EVENT, listener);
    requestWebVersionCheck();
    window.removeEventListener(WEB_VERSION_CHECK_EVENT, listener);
    expect(listener).toHaveBeenCalledTimes(1);
  });
});
