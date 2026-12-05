// Hotel-wide seasonal theme state for the Salim Inn landing page.
// Kept free of three.js so main.ts can load it post-FCP alongside
// atmosphere/index.ts with zero impact on LCP, and film.ts can subscribe.

export const SEASONS = [
  'normal',
  'christmas',
  'hari_raya',
  'chinese_new_year',
  'deepavali',
  'new_year',
  'merdeka',
] as const;

export type Season = (typeof SEASONS)[number];

export const SEASON_INTENSITIES = ['subtle', 'standard', 'festive'] as const;
export type SeasonIntensity = (typeof SEASON_INTENSITIES)[number];

export interface SeasonalPromoBanner {
  enabled: boolean;
  custom_message: string;
  promo_code: string;
  cta_label: string;
}

const DEFAULT_PROMO_BANNER: SeasonalPromoBanner = {
  enabled: false,
  custom_message: '',
  promo_code: '',
  cta_label: '',
};

export const HOTEL_SETTINGS_KEY = 'hotelSettings';
export const SEASONAL_EFFECTS_KEY = 'seasonalEffectsEnabled';
export const SEASONAL_INTENSITY_KEY = 'seasonalEffectsIntensity';
const PUBLIC_SETTINGS_URL = '/api/settings/public';
const PUBLIC_SETTINGS_TIMEOUT_MS = 3000;
const VISIBILITY_REFRESH_COOLDOWN_MS = 30_000;

const SEASON_SET = new Set<string>(SEASONS);
const INTENSITY_SET = new Set<string>(SEASON_INTENSITIES);

export function normalizeSeason(value: unknown): Season {
  if (typeof value !== 'string') return 'normal';
  const normalized = value.trim().toLowerCase();
  return SEASON_SET.has(normalized) ? (normalized as Season) : 'normal';
}

export function normalizeSeasonIntensity(value: unknown): SeasonIntensity {
  if (typeof value !== 'string') return 'standard';
  const normalized = value.replace(/["\s]/g, '').toLowerCase();
  return INTENSITY_SET.has(normalized) ? (normalized as SeasonIntensity) : 'standard';
}

export function intensityScaleFor(intensity: SeasonIntensity): number {
  switch (intensity) {
    case 'subtle':
      return 0.48;
    case 'festive':
      return 1.35;
    default:
      return 1.0;
  }
}

function parseLandingSurfaceEnabled(value: unknown): boolean {
  let obj: unknown = value;
  if (typeof value === 'string') {
    try {
      obj = JSON.parse(value);
    } catch {
      return true;
    }
  }
  if (!obj || typeof obj !== 'object') return true;
  const flag = (obj as Record<string, unknown>).guest_landing;
  return typeof flag === 'boolean' ? flag : true;
}

function parsePromoBanner(value: unknown): SeasonalPromoBanner {
  let obj: unknown = value;
  if (typeof value === 'string') {
    try {
      obj = JSON.parse(value);
    } catch {
      return { ...DEFAULT_PROMO_BANNER };
    }
  }
  if (!obj || typeof obj !== 'object') return { ...DEFAULT_PROMO_BANNER };
  const record = obj as Record<string, unknown>;
  return {
    enabled: Boolean(record.enabled),
    custom_message: typeof record.custom_message === 'string' ? record.custom_message.trim() : '',
    promo_code:
      typeof record.promo_code === 'string' ? record.promo_code.trim().toUpperCase() : '',
    cta_label: typeof record.cta_label === 'string' ? record.cta_label.trim() : '',
  };
}

interface StoredSeasonalConfig {
  season: Season;
  landingEnabled: boolean;
  hotelIntensity: SeasonIntensity;
  promoBanner: SeasonalPromoBanner;
}

function readStoredConfig(): StoredSeasonalConfig {
  try {
    const raw = localStorage.getItem(HOTEL_SETTINGS_KEY);
    if (!raw) {
      return {
        season: 'normal',
        landingEnabled: true,
        hotelIntensity: 'standard',
        promoBanner: { ...DEFAULT_PROMO_BANNER },
      };
    }
    const parsed = JSON.parse(raw) as {
      seasonal_theme?: unknown;
      seasonal_theme_surfaces?: unknown;
      seasonal_effects_intensity?: unknown;
      seasonal_promo_banner?: unknown;
    } | null;
    const landingEnabled = parseLandingSurfaceEnabled(parsed?.seasonal_theme_surfaces);
    return {
      season: normalizeSeason(parsed?.seasonal_theme),
      landingEnabled,
      hotelIntensity: normalizeSeasonIntensity(parsed?.seasonal_effects_intensity),
      promoBanner: parsePromoBanner(parsed?.seasonal_promo_banner),
    };
  } catch {
    return {
      season: 'normal',
      landingEnabled: true,
      hotelIntensity: 'standard',
      promoBanner: { ...DEFAULT_PROMO_BANNER },
    };
  }
}

function readStoredEffectsEnabled(): boolean {
  try {
    const raw = localStorage.getItem(SEASONAL_EFFECTS_KEY);
    if (raw === null) return true;
    const normalized = raw.trim().toLowerCase();
    return normalized !== 'false' && normalized !== '0' && normalized !== 'off';
  } catch {
    return true;
  }
}

function readStoredLocalIntensity(): SeasonIntensity | null {
  try {
    const raw = localStorage.getItem(SEASONAL_INTENSITY_KEY);
    if (!raw) return null;
    const normalized = raw.replace(/["\s]/g, '').toLowerCase();
    return INTENSITY_SET.has(normalized) ? (normalized as SeasonIntensity) : null;
  } catch {
    return null;
  }
}

function writeStoredEffectsEnabled(enabled: boolean): void {
  try {
    localStorage.setItem(SEASONAL_EFFECTS_KEY, enabled ? 'true' : 'false');
  } catch {
    /* Private windows may block storage; state still updates in memory. */
  }
}

function writeStoredIntensity(intensity: SeasonIntensity): void {
  try {
    localStorage.setItem(SEASONAL_INTENSITY_KEY, intensity);
  } catch {
    /* Ignore private browsing storage failures. */
  }
}

function applyDataset(state: SeasonState): void {
  if (typeof document === 'undefined') return;
  document.documentElement.dataset.season = state.season;
  document.documentElement.dataset.seasonEffects = state.effectsEnabled ? 'on' : 'off';
  document.documentElement.dataset.seasonIntensity = state.intensity;
}

export interface SeasonState {
  season: Season;
  effectsEnabled: boolean;
  intensity: SeasonIntensity;
  audioEnabled: boolean;
  promoBanner: SeasonalPromoBanner;
}

export class SeasonController {
  private liveSeason: Season;
  private landingEnabled: boolean;
  private effects: boolean;
  private localIntensity: SeasonIntensity | null;
  private hotelIntensity: SeasonIntensity;
  private audio = false;
  private promo: SeasonalPromoBanner;
  private visitPinned = false;
  private listeners = new Set<(state: SeasonState) => void>();
  private started = false;
  private lastRefreshAt = 0;

  constructor() {
    const stored = readStoredConfig();
    this.liveSeason = stored.season;
    this.landingEnabled = stored.landingEnabled;
    this.hotelIntensity = stored.hotelIntensity;
    this.promo = stored.promoBanner;
    this.effects = readStoredEffectsEnabled();
    this.localIntensity = readStoredLocalIntensity();
  }

  get season(): Season {
    if (this.visitPinned) return this.liveSeason;
    return this.landingEnabled ? this.liveSeason : 'normal';
  }

  get effectsEnabled(): boolean {
    return this.effects;
  }

  get intensity(): SeasonIntensity {
    return this.localIntensity ?? this.hotelIntensity;
  }

  get audioEnabled(): boolean {
    return this.audio;
  }

  get promoBanner(): SeasonalPromoBanner {
    return this.promo;
  }

  get state(): SeasonState {
    return {
      season: this.season,
      effectsEnabled: this.effects,
      intensity: this.intensity,
      audioEnabled: this.audio,
      promoBanner: this.promo,
    };
  }

  /** `rememberOverride = false` pins a ?season= URL preview for this visit only. */
  setSeason(next: Season, rememberOverride = true): void {
    const normalized = normalizeSeason(next);
    if (!rememberOverride) {
      this.visitPinned = true;
    }
    const prevEffective = this.season;
    this.liveSeason = normalized;
    if (prevEffective === this.season) {
      applyDataset(this.state);
      return;
    }
    this.emit();
  }

  setEffectsEnabled(enabled: boolean): void {
    writeStoredEffectsEnabled(enabled);
    if (enabled === this.effects) return;
    this.effects = enabled;
    this.emit();
  }

  setIntensity(intensity: SeasonIntensity): void {
    const normalized = normalizeSeasonIntensity(intensity);
    writeStoredIntensity(normalized);
    if (this.localIntensity === normalized && this.intensity === normalized) return;
    this.localIntensity = normalized;
    this.emit();
  }

  setAudioEnabled(enabled: boolean): void {
    if (enabled === this.audio) return;
    this.audio = enabled;
    this.emit();
  }

  subscribe(listener: (state: SeasonState) => void): () => void {
    this.listeners.add(listener);
    listener(this.state);
    return () => {
      this.listeners.delete(listener);
    };
  }

  async refreshFromServer(): Promise<Season | null> {
    if (typeof fetch !== 'function') return null;
    const controller = typeof AbortController === 'function' ? new AbortController() : undefined;
    const timer =
      typeof setTimeout === 'function'
        ? setTimeout(() => controller?.abort(), PUBLIC_SETTINGS_TIMEOUT_MS)
        : undefined;
    try {
      const response = await fetch(PUBLIC_SETTINGS_URL, {
        cache: 'no-store',
        headers: { Accept: 'application/json' },
        signal: controller?.signal,
      });
      if (!response.ok) return null;
      const rows = (await response.json()) as Array<{ key?: unknown; value?: unknown }>;
      if (!Array.isArray(rows)) return null;

      const beforeJson = JSON.stringify(this.state);
      const map = new Map<string, unknown>();
      for (const row of rows) {
        if (typeof row?.key === 'string') map.set(row.key, row.value);
      }

      if (!this.visitPinned && map.has('seasonal_theme')) {
        this.liveSeason = normalizeSeason(map.get('seasonal_theme'));
      }
      if (map.has('seasonal_theme_surfaces')) {
        this.landingEnabled = parseLandingSurfaceEnabled(map.get('seasonal_theme_surfaces'));
      }
      if (map.has('seasonal_effects_intensity')) {
        this.hotelIntensity = normalizeSeasonIntensity(map.get('seasonal_effects_intensity'));
      }
      if (map.has('seasonal_promo_banner')) {
        this.promo = parsePromoBanner(map.get('seasonal_promo_banner'));
      }

      if (JSON.stringify(this.state) !== beforeJson) {
        this.emit();
      } else {
        applyDataset(this.state);
      }
      return this.season;
    } catch {
      return null;
    } finally {
      if (timer !== undefined && typeof clearTimeout === 'function') clearTimeout(timer);
    }
  }

  start(): void {
    applyDataset(this.state);
    if (this.started) return;
    this.started = true;

    void this.refreshFromServer();

    if (typeof window !== 'undefined' && typeof window.addEventListener === 'function') {
      window.addEventListener('storage', (event: StorageEvent) => {
        if ((event.key === null || event.key === HOTEL_SETTINGS_KEY) && !this.visitPinned) {
          const next = readStoredConfig();
          const before = JSON.stringify(this.state);
          this.liveSeason = next.season;
          this.landingEnabled = next.landingEnabled;
          this.hotelIntensity = next.hotelIntensity;
          this.promo = next.promoBanner;
          if (JSON.stringify(this.state) !== before) this.emit();
        }
        if (event.key === null || event.key === SEASONAL_EFFECTS_KEY) {
          const nextEffects = readStoredEffectsEnabled();
          if (nextEffects !== this.effects) {
            this.effects = nextEffects;
            this.emit();
          }
        }
        if (event.key === null || event.key === SEASONAL_INTENSITY_KEY) {
          const nextInt = readStoredLocalIntensity();
          if (nextInt !== this.localIntensity) {
            this.localIntensity = nextInt;
            this.emit();
          }
        }
      });
    }

    if (typeof document !== 'undefined' && typeof document.addEventListener === 'function') {
      document.addEventListener('visibilitychange', () => {
        if (document.hidden || this.visitPinned) return;
        const now = Date.now();
        if (now - this.lastRefreshAt < VISIBILITY_REFRESH_COOLDOWN_MS) return;
        this.lastRefreshAt = now;
        void this.refreshFromServer();
      });
    }
  }

  private emit(): void {
    const s = this.state;
    applyDataset(s);
    for (const listener of this.listeners) listener(s);
  }
}

export const seasonController = new SeasonController();
