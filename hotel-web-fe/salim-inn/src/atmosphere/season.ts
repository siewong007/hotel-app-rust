// Hotel-wide seasonal theme state for the Salim Inn landing page.
// Kept free of three.js so main.ts can load it post-FCP alongside
// atmosphere/index.ts with zero impact on LCP, and film.ts can subscribe.

export const SEASONS = [
  'normal',
  'christmas',
  'hari_raya',
  'chinese_new_year',
  'deepavali',
] as const;

export type Season = (typeof SEASONS)[number];

export const HOTEL_SETTINGS_KEY = 'hotelSettings';
export const SEASONAL_EFFECTS_KEY = 'seasonalEffectsEnabled';
const PUBLIC_SETTINGS_URL = '/api/settings/public';
const PUBLIC_SETTINGS_TIMEOUT_MS = 3000;
const VISIBILITY_REFRESH_COOLDOWN_MS = 30_000;

const SEASON_SET = new Set<string>(SEASONS);

export function normalizeSeason(value: unknown): Season {
  if (typeof value !== 'string') return 'normal';
  const normalized = value.trim().toLowerCase();
  return SEASON_SET.has(normalized) ? (normalized as Season) : 'normal';
}

function readStoredSeason(): Season {
  try {
    const raw = localStorage.getItem(HOTEL_SETTINGS_KEY);
    if (!raw) return 'normal';
    const parsed = JSON.parse(raw) as { seasonal_theme?: unknown } | null;
    return normalizeSeason(parsed?.seasonal_theme);
  } catch {
    return 'normal';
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

function writeStoredEffectsEnabled(enabled: boolean): void {
  try {
    localStorage.setItem(SEASONAL_EFFECTS_KEY, enabled ? 'true' : 'false');
  } catch {
    /* Private windows may block storage; state still updates in memory. */
  }
}

function applyDataset(state: SeasonState): void {
  if (typeof document === 'undefined') return;
  document.documentElement.dataset.season = state.season;
  document.documentElement.dataset.seasonEffects = state.effectsEnabled ? 'on' : 'off';
}

export interface SeasonState {
  season: Season;
  effectsEnabled: boolean;
}

export class SeasonController {
  private current: Season;
  private effects: boolean;
  private visitPinned = false;
  private listeners = new Set<(state: SeasonState) => void>();
  private started = false;
  private lastRefreshAt = 0;

  constructor() {
    this.current = readStoredSeason();
    this.effects = readStoredEffectsEnabled();
  }

  get season(): Season {
    return this.current;
  }

  get effectsEnabled(): boolean {
    return this.effects;
  }

  get state(): SeasonState {
    return { season: this.current, effectsEnabled: this.effects };
  }

  /** `rememberOverride = false` pins a ?season= URL preview for this visit only. */
  setSeason(next: Season, rememberOverride = true): void {
    const normalized = normalizeSeason(next);
    if (!rememberOverride) {
      this.visitPinned = true;
    }
    if (normalized === this.current) {
      applyDataset(this.state);
      return;
    }
    this.current = normalized;
    this.emit();
  }

  setEffectsEnabled(enabled: boolean): void {
    writeStoredEffectsEnabled(enabled);
    if (enabled === this.effects) return;
    this.effects = enabled;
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
    if (typeof fetch !== 'function' || this.visitPinned) return null;
    const controller = typeof AbortController === 'function' ? new AbortController() : undefined;
    const timer = typeof setTimeout === 'function'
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
      const entry = rows.find((row) => row?.key === 'seasonal_theme');
      if (!entry) return null;
      const next = normalizeSeason(entry.value);
      if (!this.visitPinned && next !== this.current) {
        this.current = next;
        this.emit();
      } else {
        applyDataset(this.state);
      }
      return next;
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
          const next = readStoredSeason();
          if (next !== this.current) {
            this.current = next;
            this.emit();
          }
        }
        if (event.key === null || event.key === SEASONAL_EFFECTS_KEY) {
          const nextEffects = readStoredEffectsEnabled();
          if (nextEffects !== this.effects) {
            this.effects = nextEffects;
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
