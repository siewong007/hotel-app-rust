import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AppVersionManifest } from '../../utils/appVersion';

const mocks = vi.hoisted(() => ({
  shouldUseDesktopRuntime: vi.fn(),
  fetchRemoteVersionManifest: vi.fn(),
  reloadDocument: vi.fn(),
}));

vi.mock('../../desktop/runtimeApi', () => ({
  shouldUseDesktopRuntime: mocks.shouldUseDesktopRuntime,
}));

vi.mock('../../utils/appVersion', async () => {
  const actual = await vi.importActual<typeof import('../../utils/appVersion')>(
    '../../utils/appVersion',
  );
  return {
    ...actual,
    fetchRemoteVersionManifest: mocks.fetchRemoteVersionManifest,
  };
});

vi.mock('../../utils/documentLocation', () => ({
  reloadDocument: mocks.reloadDocument,
}));

import { requestWebVersionCheck } from '../../utils/appVersion';
import { WebUpdateNotifier } from './WebUpdateNotifier';

const currentManifest: AppVersionManifest = {
  version: '0.3.0',
  commit: '1111111',
  buildId: '0.3.0+1111111',
  builtAt: '2026-12-05T10:00:00Z',
};

const newerSameVersion: AppVersionManifest = {
  version: '0.3.0',
  commit: '2222222',
  buildId: '0.3.0+2222222',
  builtAt: '2026-12-05T12:00:00Z',
};

const newerRelease: AppVersionManifest = {
  version: '0.4.0',
  commit: '3333333',
  buildId: '0.4.0+3333333',
  builtAt: '2026-12-05T13:00:00Z',
};

describe('WebUpdateNotifier', () => {
  beforeEach(() => {
    mocks.shouldUseDesktopRuntime.mockReset().mockReturnValue(false);
    mocks.fetchRemoteVersionManifest.mockReset().mockResolvedValue(currentManifest);
    mocks.reloadDocument.mockReset();
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it('stays inert in the desktop Tauri runtime', async () => {
    mocks.shouldUseDesktopRuntime.mockReturnValue(true);
    const { container } = render(
      <WebUpdateNotifier initialDelayMs={0} currentVersion={currentManifest} />,
    );
    expect(container.firstChild).toBeNull();
    await new Promise((resolve) => setTimeout(resolve, 10));
    expect(mocks.fetchRemoteVersionManifest).not.toHaveBeenCalled();
  });

  it('stays quiet when the remote build matches and on network errors', async () => {
    mocks.fetchRemoteVersionManifest.mockRejectedValueOnce(new Error('offline'));
    render(<WebUpdateNotifier initialDelayMs={0} currentVersion={currentManifest} />);
    await waitFor(() => expect(mocks.fetchRemoteVersionManifest).toHaveBeenCalledTimes(1));
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('shows the update popup for a new build and reloads on Update now', async () => {
    mocks.fetchRemoteVersionManifest.mockResolvedValue(newerRelease);
    render(<WebUpdateNotifier initialDelayMs={0} currentVersion={currentManifest} />);

    expect(await screen.findByText('Version 0.4.0 of the website is live.')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Update now' }));
    expect(mocks.reloadDocument).toHaveBeenCalledTimes(1);
  });

  it('announces same-version hotfix builds and re-opens if a newer build deploys after Later', async () => {
    vi.useFakeTimers();
    mocks.fetchRemoteVersionManifest.mockResolvedValue(newerSameVersion);
    render(
      <WebUpdateNotifier
        initialDelayMs={0}
        intervalMs={1000}
        minCheckGapMs={0}
        currentVersion={currentManifest}
      />,
    );

    await act(() => vi.advanceTimersByTimeAsync(0));
    expect(screen.getByText('A new version of the website is available.')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Later' }));
    expect(screen.queryByRole('button', { name: 'Update now' })).toBeNull();

    await act(() => vi.advanceTimersByTimeAsync(1000));
    expect(mocks.fetchRemoteVersionManifest).toHaveBeenCalledTimes(2);
    expect(screen.queryByRole('button', { name: 'Update now' })).toBeNull();

    mocks.fetchRemoteVersionManifest.mockResolvedValue(newerRelease);
    await act(() => vi.advanceTimersByTimeAsync(1000));
    expect(screen.getByText('Version 0.4.0 of the website is live.')).toBeTruthy();
  });

  it('re-checks shortly after a WebSocket reconnect request event', async () => {
    vi.useFakeTimers();
    mocks.fetchRemoteVersionManifest.mockResolvedValueOnce(currentManifest);
    render(
      <WebUpdateNotifier
        initialDelayMs={0}
        intervalMs={60_000}
        reconnectDelayMs={500}
        currentVersion={currentManifest}
      />,
    );

    await act(() => vi.advanceTimersByTimeAsync(0));
    expect(mocks.fetchRemoteVersionManifest).toHaveBeenCalledTimes(1);

    mocks.fetchRemoteVersionManifest.mockResolvedValueOnce(newerRelease);
    act(() => {
      requestWebVersionCheck();
    });
    await act(() => vi.advanceTimersByTimeAsync(500));

    expect(mocks.fetchRemoteVersionManifest).toHaveBeenCalledTimes(2);
    expect(screen.getByText('Version 0.4.0 of the website is live.')).toBeTruthy();
  });
});
