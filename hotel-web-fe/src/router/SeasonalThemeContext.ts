import { createContext, useContext } from 'react';
import {
  DEFAULT_SEASONAL_INTENSITY,
  DEFAULT_SEASONAL_PROMO_BANNER,
  DEFAULT_SEASONAL_SURFACES,
  DEFAULT_SEASONAL_THEME,
  type SeasonalIntensity,
  type SeasonalPromoBannerConfig,
  type SeasonalSurfaceConfig,
  type SeasonalTheme,
} from '../theme/seasons';

export interface SeasonalThemeContextValue {
  /** Effective season currently rendered on this surface (includes active session preview if any). */
  seasonalTheme: SeasonalTheme;
  /** Published hotel-wide season stored in backend settings. */
  liveSeasonalTheme?: SeasonalTheme;
  /** Session-only preview season overriding live display for this admin browser tab. */
  previewSeason?: SeasonalTheme | null;
  startPreview?: (season: SeasonalTheme) => void;
  clearPreview?: () => void;
  publishPreview?: () => Promise<void>;
  /** Admin-only hotel-wide mutation handler; undefined for guests or staff without settings permission. */
  onSeasonalThemeChange?: (season: SeasonalTheme) => Promise<void> | void;
  isUpdatingSeason?: boolean;
  /** Local device toggle for ambient seasonal animations. */
  effectsEnabled: boolean;
  onEffectsEnabledChange: (enabled: boolean) => void;
  /** Effective intensity on this device (local override or hotel default). */
  effectsIntensity?: SeasonalIntensity;
  /** Published hotel-wide default intensity stored in backend settings. */
  hotelIntensity?: SeasonalIntensity;
  onEffectsIntensityChange?: (intensity: SeasonalIntensity) => void;
  onHotelIntensityChange?: (intensity: SeasonalIntensity) => Promise<void>;
  surfaces?: SeasonalSurfaceConfig;
  onSurfacesChange?: (surfaces: SeasonalSurfaceConfig) => Promise<void>;
  promoBanner?: SeasonalPromoBannerConfig;
  onPromoBannerChange?: (banner: SeasonalPromoBannerConfig) => Promise<void>;
}

export const SeasonalThemeContext = createContext<SeasonalThemeContextValue | undefined>(undefined);

const FALLBACK_CONTEXT: SeasonalThemeContextValue = {
  seasonalTheme: DEFAULT_SEASONAL_THEME,
  liveSeasonalTheme: DEFAULT_SEASONAL_THEME,
  previewSeason: null,
  effectsEnabled: true,
  onEffectsEnabledChange: () => undefined,
  effectsIntensity: DEFAULT_SEASONAL_INTENSITY,
  hotelIntensity: DEFAULT_SEASONAL_INTENSITY,
  surfaces: { ...DEFAULT_SEASONAL_SURFACES },
  promoBanner: { ...DEFAULT_SEASONAL_PROMO_BANNER },
};

export function useSeasonalTheme(): SeasonalThemeContextValue {
  const ctx = useContext(SeasonalThemeContext);
  if (!ctx) {
    throw new Error('useSeasonalTheme must be used within SeasonalThemeContext.Provider');
  }
  return ctx;
}

/** Non-throwing variant for isolated unit tests and standalone theme islands. */
export function useOptionalSeasonalTheme(): SeasonalThemeContextValue {
  return useContext(SeasonalThemeContext) ?? FALLBACK_CONTEXT;
}
