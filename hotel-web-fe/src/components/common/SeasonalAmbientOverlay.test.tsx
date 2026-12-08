import { act, cleanup, render, screen } from '@testing-library/react';
import { ThemeProvider } from '@mui/material/styles';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { SeasonalThemeContext } from '../../router/SeasonalThemeContext';
import { createAppTheme, type SeasonalTheme } from '../../theme';
import { SeasonalAmbientOverlay } from './SeasonalAmbientOverlay';

function stubMatchMedia(reducedMotion: boolean) {
  vi.stubGlobal(
    'matchMedia',
    vi.fn().mockImplementation((query: string) => ({
      matches: query.includes('prefers-reduced-motion') ? reducedMotion : false,
      media: query,
      onchange: null,
      addListener: vi.fn(),
      removeListener: vi.fn(),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      dispatchEvent: vi.fn(),
    })),
  );
}

function mockCanvas2D() {
  return vi
    .spyOn(HTMLCanvasElement.prototype, 'getContext')
    .mockReturnValue({
      setTransform: vi.fn(),
      clearRect: vi.fn(),
      save: vi.fn(),
      restore: vi.fn(),
      translate: vi.fn(),
      rotate: vi.fn(),
      scale: vi.fn(),
      fillRect: vi.fn(),
      beginPath: vi.fn(),
      moveTo: vi.fn(),
      lineTo: vi.fn(),
      quadraticCurveTo: vi.fn(),
      arc: vi.fn(),
      ellipse: vi.fn(),
      closePath: vi.fn(),
      stroke: vi.fn(),
      fill: vi.fn(),
      createRadialGradient: vi.fn(() => ({ addColorStop: vi.fn() })),
      createLinearGradient: vi.fn(() => ({ addColorStop: vi.fn() })),
    } as unknown as CanvasRenderingContext2D);
}

function renderOverlay(seasonalTheme: SeasonalTheme, effectsEnabled = true) {
  return render(
    <ThemeProvider theme={createAppTheme('dark', seasonalTheme)}>
      <SeasonalThemeContext.Provider
        value={{
          seasonalTheme,
          effectsEnabled,
          onEffectsEnabledChange: vi.fn(),
        }}
      >
        <SeasonalAmbientOverlay />
      </SeasonalThemeContext.Provider>
    </ThemeProvider>,
  );
}

describe('SeasonalAmbientOverlay', () => {
  beforeEach(() => {
    stubMatchMedia(false);
  });

  afterEach(async () => {
    vi.useRealTimers();
    await act(async () => {
      await vi.dynamicImportSettled();
    });
    cleanup();
    vi.unstubAllGlobals();
  });

  it('renders nothing for normal theme', () => {
    renderOverlay('normal', true);
    expect(screen.queryByTestId('seasonal-ambient-overlay')).toBeNull();
    expect(screen.queryByTestId('seasonal-decor-layer')).toBeNull();
  });

  it('renders nothing when festive animations are locally muted', () => {
    renderOverlay('christmas', false);
    expect(screen.queryByTestId('seasonal-ambient-overlay')).toBeNull();
    expect(screen.queryByTestId('seasonal-decor-layer')).toBeNull();
  });

  it('renders nothing when prefers-reduced-motion is enabled', () => {
    stubMatchMedia(true);
    renderOverlay('christmas', true);
    expect(screen.queryByTestId('seasonal-ambient-overlay')).toBeNull();
    expect(screen.queryByTestId('seasonal-decor-layer')).toBeNull();
  });

  it.each([
    'christmas',
    'hari_raya',
    'chinese_new_year',
    'deepavali',
    'new_year',
    'merdeka',
  ] as const)(
    'mounts non-interactive ambient canvas and event decor layer behind content for %s without initial toast',
    (season) => {
      renderOverlay(season, true);
      const canvas = screen.getByTestId('seasonal-ambient-overlay');
      const decor = screen.getByTestId('seasonal-decor-layer');
      expect(canvas.tagName).toBe('CANVAS');
      expect(canvas.getAttribute('data-season')).toBe(season);
      expect(canvas.getAttribute('aria-hidden')).toBe('true');
      expect(decor.getAttribute('data-season')).toBe(season);
      expect(decor.getAttribute('aria-hidden')).toBe('true');
      expect(window.getComputedStyle(canvas).pointerEvents).toBe('none');
      expect(window.getComputedStyle(decor).pointerEvents).toBe('none');
      expect(screen.queryByTestId('seasonal-greeting-toast')).toBeNull();
    },
  );

  it('shows transient greeting toast on live hot-swap to a festival and unmounts cleanly on normal', () => {
    vi.useFakeTimers();
    const rafMock = vi.fn(() => 42);
    const cancelMock = vi.fn();
    vi.stubGlobal('requestAnimationFrame', rafMock);
    vi.stubGlobal('cancelAnimationFrame', cancelMock);
    const getContextSpy = mockCanvas2D();

    const { rerender } = renderOverlay('normal', true);
    expect(screen.queryByTestId('seasonal-greeting-toast')).toBeNull();

    rerender(
      <ThemeProvider theme={createAppTheme('dark', 'christmas')}>
        <SeasonalThemeContext.Provider
          value={{
            seasonalTheme: 'christmas',
            effectsEnabled: true,
            onEffectsEnabledChange: vi.fn(),
          }}
        >
          <SeasonalAmbientOverlay />
        </SeasonalThemeContext.Provider>
      </ThemeProvider>,
    );

    act(() => {
      vi.advanceTimersByTime(10);
    });

    expect(screen.getByTestId('seasonal-ambient-overlay')).toBeTruthy();
    expect(screen.getByTestId('seasonal-decor-layer')).toBeTruthy();
    expect(screen.getByTestId('seasonal-greeting-toast').textContent).toContain('Christmas');
    expect(rafMock).toHaveBeenCalled();

    act(() => {
      vi.advanceTimersByTime(3650);
    });
    expect(screen.queryByTestId('seasonal-greeting-toast')).toBeNull();

    rerender(
      <ThemeProvider theme={createAppTheme('dark', 'normal')}>
        <SeasonalThemeContext.Provider
          value={{
            seasonalTheme: 'normal',
            effectsEnabled: true,
            onEffectsEnabledChange: vi.fn(),
          }}
        >
          <SeasonalAmbientOverlay />
        </SeasonalThemeContext.Provider>
      </ThemeProvider>,
    );

    expect(screen.queryByTestId('seasonal-ambient-overlay')).toBeNull();
    expect(screen.queryByTestId('seasonal-decor-layer')).toBeNull();
    expect(cancelMock).toHaveBeenCalledWith(42);
    getContextSpy.mockRestore();
  });
});
