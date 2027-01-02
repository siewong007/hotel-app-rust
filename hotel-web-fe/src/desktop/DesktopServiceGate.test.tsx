import { ThemeProvider } from '@mui/material/styles';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createAppTheme } from '../theme';
import type { DesktopAppStatus } from './runtimeApi';

const api = vi.hoisted(() => ({
  shouldUseDesktopRuntime: vi.fn(() => true),
  getDesktopStatus: vi.fn(),
  getTauriCoreApi: vi.fn(),
  getTauriEventApi: vi.fn(),
  openDataFolder: vi.fn(),
  openLogsFolder: vi.fn(),
  setDesktopWindowTheme: vi.fn(),
  setRuntimeApiBaseUrl: vi.fn(),
  upgradeDatabaseFromBackup: vi.fn(),
}));

vi.mock('./runtimeApi', () => ({ ...api }));

import { DesktopServiceGate } from './DesktopServiceGate';

const unavailableStatus: DesktopAppStatus = {
  backend_running: false,
  backend_starting: false,
  backend_url: '',
  data_directory: '/tmp/hotel-data',
  version: '0.3.0',
};

const upgradeStatus: DesktopAppStatus = {
  ...unavailableStatus,
  postgres: {
    needs_upgrade: true,
    data_dir_major: '18',
    bundled_major: '19',
    latest_backup: null,
  },
};

describe('DesktopServiceGate', () => {
  beforeEach(() => {
    Object.values(api).forEach((fn) => fn.mockReset());
    delete document.documentElement.dataset.season;
    api.shouldUseDesktopRuntime.mockReturnValue(true);
    api.getDesktopStatus.mockResolvedValue(unavailableStatus);
    api.getTauriCoreApi.mockResolvedValue({ invoke: vi.fn().mockResolvedValue(undefined) });
    api.getTauriEventApi.mockResolvedValue({ listen: vi.fn().mockResolvedValue(() => {}) });
    api.openDataFolder.mockResolvedValue(undefined);
    api.openLogsFolder.mockResolvedValue(undefined);
    api.setDesktopWindowTheme.mockResolvedValue(undefined);
  });

  afterEach(() => {
    cleanup();
    delete document.documentElement.dataset.season;
  });

  it('wires separate Open data folder and Open logs folder actions on the service unavailable screen', async () => {
    render(
      <ThemeProvider theme={createAppTheme('dark')}>
        <DesktopServiceGate>
          <div>App Content</div>
        </DesktopServiceGate>
      </ThemeProvider>,
    );

    await screen.findByText('Desktop services are unavailable');
    const dataButton = screen.getByRole('button', { name: 'Open data folder' });
    const logsButton = screen.getByRole('button', { name: 'Open logs folder' });

    fireEvent.click(dataButton);
    await waitFor(() => expect(api.openDataFolder).toHaveBeenCalledTimes(1));
    expect(api.openLogsFolder).not.toHaveBeenCalled();

    fireEvent.click(logsButton);
    await waitFor(() => expect(api.openLogsFolder).toHaveBeenCalledTimes(1));
    expect(api.openDataFolder).toHaveBeenCalledTimes(1);
  });

  it('wires separate Open data folder and Open logs folder actions on the upgrade dialog', async () => {
    api.getDesktopStatus.mockResolvedValue(upgradeStatus);

    render(
      <ThemeProvider theme={createAppTheme('dark')}>
        <DesktopServiceGate>
          <div>App Content</div>
        </DesktopServiceGate>
      </ThemeProvider>,
    );

    await screen.findByText('Database upgrade required');
    const dataButton = screen.getByRole('button', { name: 'Open data folder' });
    const logsButton = screen.getByRole('button', { name: 'Open logs folder' });

    fireEvent.click(dataButton);
    await waitFor(() => expect(api.openDataFolder).toHaveBeenCalledTimes(1));

    fireEvent.click(logsButton);
    await waitFor(() => expect(api.openLogsFolder).toHaveBeenCalledTimes(1));
  });

  it('syncs native window theme and season on theme mode and data-season changes', async () => {
    api.getDesktopStatus.mockResolvedValue({
      ...unavailableStatus,
      backend_running: true,
    });
    document.documentElement.dataset.season = 'hari_raya';

    const { rerender } = render(
      <ThemeProvider theme={createAppTheme('dark')}>
        <DesktopServiceGate>
          <div>App Content</div>
        </DesktopServiceGate>
      </ThemeProvider>,
    );

    await waitFor(() =>
      expect(api.setDesktopWindowTheme).toHaveBeenCalledWith('dark', 'hari_raya'),
    );

    document.documentElement.dataset.season = 'christmas';
    await waitFor(() =>
      expect(api.setDesktopWindowTheme).toHaveBeenCalledWith('dark', 'christmas'),
    );

    rerender(
      <ThemeProvider theme={createAppTheme('light')}>
        <DesktopServiceGate>
          <div>App Content</div>
        </DesktopServiceGate>
      </ThemeProvider>,
    );

    await waitFor(() =>
      expect(api.setDesktopWindowTheme).toHaveBeenCalledWith('light', 'christmas'),
    );
  });
});
