import { cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { SeasonalThemeContext } from '../../router/SeasonalThemeContext';
import type { SeasonalTheme } from '../../theme';

const mocks = vi.hoisted(() => ({
  permissions: new Set<string>(['settings:update']),
  onSeasonalThemeChange: vi.fn(),
  onEffectsEnabledChange: vi.fn(),
}));

vi.mock('../../auth/AuthContext', () => ({
  useAuth: () => ({
    hasPermission: (p: string) => mocks.permissions.has(p),
  }),
}));

import { SeasonalThemeSwitcher } from './SeasonalThemeSwitcher';

function renderSwitcher(seasonalTheme: SeasonalTheme = 'normal', effectsEnabled = true) {
  return render(
    <SeasonalThemeContext.Provider
      value={{
        seasonalTheme,
        onSeasonalThemeChange: mocks.onSeasonalThemeChange,
        effectsEnabled,
        onEffectsEnabledChange: mocks.onEffectsEnabledChange,
      }}
    >
      <SeasonalThemeSwitcher />
    </SeasonalThemeContext.Provider>,
  );
}

describe('SeasonalThemeSwitcher', () => {
  beforeEach(() => {
    mocks.permissions = new Set(['settings:update']);
    mocks.onSeasonalThemeChange.mockReset();
    mocks.onEffectsEnabledChange.mockReset();
  });

  afterEach(cleanup);

  it('renders nothing for staff without settings permission', () => {
    mocks.permissions = new Set();
    const { container } = renderSwitcher();
    expect(container.firstChild).toBeNull();
  });

  it('opens menu with all 5 seasons and hot-swaps on selection', async () => {
    renderSwitcher('normal', true);
    fireEvent.click(screen.getByRole('button', { name: 'Seasonal theme' }));

    const menu = await screen.findByRole('menu');
    expect(within(menu).getByText('Normal (Classic)')).toBeTruthy();
    expect(within(menu).getByText('Christmas')).toBeTruthy();
    expect(within(menu).getByText('Hari Raya Aidilfitri')).toBeTruthy();
    expect(within(menu).getByText('Chinese New Year')).toBeTruthy();
    expect(within(menu).getByText('Deepavali')).toBeTruthy();

    fireEvent.click(within(menu).getByText('Christmas'));
    expect(mocks.onSeasonalThemeChange).toHaveBeenCalledWith('christmas');
  });

  it('toggles local festive animations from the menu', async () => {
    renderSwitcher('christmas', true);
    fireEvent.click(screen.getByRole('button', { name: 'Seasonal theme' }));

    const menu = await screen.findByRole('menu');
    fireEvent.click(within(menu).getByText('Festive animations'));
    expect(mocks.onEffectsEnabledChange).toHaveBeenCalledWith(false);
  });
});
