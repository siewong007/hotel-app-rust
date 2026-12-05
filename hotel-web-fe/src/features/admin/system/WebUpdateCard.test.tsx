import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AppVersionManifest } from '../../../utils/appVersion';

const mocks = vi.hoisted(() => ({
  shouldUseDesktopRuntime: vi.fn(),
  fetchRemoteVersionManifest: vi.fn(),
  reloadDocument: vi.fn(),
}));

vi.mock('../../../desktop/runtimeApi', () => ({
  shouldUseDesktopRuntime: mocks.shouldUseDesktopRuntime,
}));

vi.mock('../../../utils/appVersion', async () => {
  const actual = await vi.importActual<typeof import('../../../utils/appVersion')>(
    '../../../utils/appVersion',
  );
  return {
    ...actual,
    fetchRemoteVersionManifest: mocks.fetchRemoteVersionManifest,
  };
});

vi.mock('../../../utils/documentLocation', () => ({
  reloadDocument: mocks.reloadDocument,
}));

import { WebUpdateCard } from './WebUpdateCard';

const currentManifest: AppVersionManifest = {
  version: '0.3.0',
  commit: 'abcdef12',
  buildId: '0.3.0+abcdef12',
  builtAt: '2026-12-05T10:00:00Z',
};

describe('WebUpdateCard', () => {
  beforeEach(() => {
    mocks.shouldUseDesktopRuntime.mockReset().mockReturnValue(false);
    mocks.fetchRemoteVersionManifest.mockReset().mockResolvedValue(currentManifest);
    mocks.reloadDocument.mockReset();
  });

  afterEach(cleanup);

  it('renders nothing in the desktop runtime', () => {
    mocks.shouldUseDesktopRuntime.mockReturnValue(true);
    const { container } = render(
      <WebUpdateCard backendVersion="0.3.0" currentVersion={currentManifest} />,
    );
    expect(container.firstChild).toBeNull();
  });

  it('shows web and backend versions and reports up-to-date on check', async () => {
    render(
      <WebUpdateCard
        backendVersion="0.3.0"
        backendCommit="1234567890"
        currentVersion={currentManifest}
      />,
    );

    expect(screen.getByText('v0.3.0 (abcdef1)')).toBeTruthy();
    expect(screen.getByText('v0.3.0 (1234567)')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
    expect(
      await screen.findByText("You're on the latest website version (0.3.0)."),
    ).toBeTruthy();
  });

  it('shows Update now and reloads when a newer release exists', async () => {
    mocks.fetchRemoteVersionManifest.mockResolvedValue({
      version: '0.4.0',
      commit: '9999999',
      buildId: '0.4.0+9999999',
      builtAt: '2026-12-05T14:00:00Z',
    });

    render(<WebUpdateCard backendVersion="0.4.0" currentVersion={currentManifest} />);
    fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));

    expect(await screen.findByText('Version 0.4.0 of the website is live.')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Update now' }));
    expect(mocks.reloadDocument).toHaveBeenCalledTimes(1);
  });

  it('shows an error alert when checking fails', async () => {
    mocks.fetchRemoteVersionManifest.mockRejectedValue(new Error('network error'));
    render(<WebUpdateCard backendVersion="0.3.0" currentVersion={currentManifest} />);

    fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
    await waitFor(() =>
      expect(screen.getByText('Could not check for website updates.')).toBeTruthy(),
    );
  });
});
