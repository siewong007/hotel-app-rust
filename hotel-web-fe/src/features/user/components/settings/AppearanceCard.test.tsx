import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import AppearanceCard from './AppearanceCard';
import type { ThemeMode } from '../../../../theme';

function renderCard({
  themeMode = 'light' as ThemeMode,
  onThemeModeChange = vi.fn(),
  glassBlur = 10,
  onGlassBlurChange = vi.fn(),
} = {}) {
  render(
    <AppearanceCard
      themeMode={themeMode}
      onThemeModeChange={onThemeModeChange}
      glassBlur={glassBlur}
      onGlassBlurChange={onGlassBlurChange}
    />,
  );
  return { onThemeModeChange, onGlassBlurChange };
}

describe('AppearanceCard', () => {
  afterEach(cleanup);

  it('marks the active theme mode as pressed', () => {
    renderCard({ themeMode: 'dark' });

    // The toggle button exposes both an aria-label and visible text.
    const dark = screen.getAllByRole('button', { name: 'Dark mode' })[0];
    const light = screen.getAllByRole('button', { name: 'Light mode' })[0];
    expect(dark.getAttribute('aria-pressed')).toBe('true');
    expect(light.getAttribute('aria-pressed')).toBe('false');
  });

  it('calls onThemeModeChange with the picked mode', () => {
    const { onThemeModeChange } = renderCard({ themeMode: 'light' });

    fireEvent.click(screen.getAllByRole('button', { name: 'Dark mode' })[0]);

    expect(onThemeModeChange).toHaveBeenCalledWith('dark');
  });

  it('ignores the null value the exclusive group emits on deselect', () => {
    const { onThemeModeChange } = renderCard({ themeMode: 'light' });

    // Clicking the already-selected button produces null in an exclusive
    // ToggleButtonGroup — the card must not forward it.
    fireEvent.click(screen.getAllByRole('button', { name: 'Light mode' })[0]);

    expect(onThemeModeChange).not.toHaveBeenCalled();
  });

  it('renders the blur slider at the current value', () => {
    renderCard({ glassBlur: 14 });

    const slider = screen.getByRole('slider', { name: 'Background blur' });
    expect(slider.getAttribute('aria-valuenow')).toBe('14');
  });

  it('calls onGlassBlurChange when the slider moves', () => {
    const { onGlassBlurChange } = renderCard({ glassBlur: 10 });

    fireEvent.change(screen.getByRole('slider', { name: 'Background blur' }), {
      target: { value: '4' },
    });

    expect(onGlassBlurChange).toHaveBeenCalledWith(4);
  });

  it('renders all 5 seasonal themes and hot-swaps when admin clicks a season', () => {
    const onSeasonalThemeChange = vi.fn();
    const onEffectsEnabledChange = vi.fn();
    render(
      <AppearanceCard
        themeMode="dark"
        onThemeModeChange={vi.fn()}
        glassBlur={10}
        onGlassBlurChange={vi.fn()}
        seasonalTheme="normal"
        onSeasonalThemeChange={onSeasonalThemeChange}
        canManageSeason
        effectsEnabled
        onEffectsEnabledChange={onEffectsEnabledChange}
      />,
    );

    const normalBtn = screen.getByRole('button', { name: /Normal \(Classic\)/i });
    const christmasBtn = screen.getByRole('button', { name: /Christmas/i });
    expect(normalBtn.getAttribute('aria-pressed')).toBe('true');
    expect(christmasBtn.getAttribute('aria-pressed')).toBe('false');
    expect(screen.getByRole('button', { name: /Hari Raya Aidilfitri/i })).toBeTruthy();
    expect(screen.getByRole('button', { name: /Chinese New Year/i })).toBeTruthy();
    expect(screen.getByRole('button', { name: /Deepavali/i })).toBeTruthy();

    fireEvent.click(christmasBtn);
    expect(onSeasonalThemeChange).toHaveBeenCalledWith('christmas');

    fireEvent.click(screen.getByRole('switch', { name: /Festive animations/i }));
    expect(onEffectsEnabledChange).toHaveBeenCalledWith(false);
  });

  it('disables seasonal switching when canManageSeason is false', () => {
    const onSeasonalThemeChange = vi.fn();
    render(
      <AppearanceCard
        themeMode="dark"
        onThemeModeChange={vi.fn()}
        glassBlur={10}
        onGlassBlurChange={vi.fn()}
        seasonalTheme="christmas"
        onSeasonalThemeChange={onSeasonalThemeChange}
        canManageSeason={false}
      />,
    );

    const rayaBtn = screen.getByRole('button', { name: /Hari Raya Aidilfitri/i });
    expect((rayaBtn as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(rayaBtn);
    expect(onSeasonalThemeChange).not.toHaveBeenCalled();
  });
});
