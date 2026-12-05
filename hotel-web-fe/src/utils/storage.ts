/**
 * Efficient localStorage wrapper with per-key TTL caching.
 */

// NOTE: 'accessToken'/'refreshToken' are intentionally NOT storage keys.
// The access token lives only in memory (src/auth/tokenStore.ts) and the refresh
// token lives in an HttpOnly cookie, so neither is ever written to Web Storage.
type StorageKey =
  | 'user'
  | 'permissions'
  | 'roles'
  | 'routePolicies'
  | 'themeMode'
  | 'guestThemeMode'
  | 'seasonalEffectsEnabled'
  | 'seasonalEffectsIntensity'
  | 'glassBlur'
  | 'locale'
  | 'cmdRecents'
  | 'notificationHistory'
  | 'ekycAdminFilters'
  | 'dataTransferHistory'
  | 'helpRecentSearches'
  | 'helpArticleFeedback'
  | 'navCollapsed'
  | 'grpcContexts';

interface CacheEntry {
  value: unknown;
  expiresAt: number;
}

class StorageManager {
  private cache = new Map<StorageKey, CacheEntry>();
  private cacheTimeout = 5000; // 5 seconds per-key cache validity

  /**
   * Get item from cache or localStorage
   */
  getItem<T = string>(key: StorageKey): T | null {
    const now = Date.now();
    const cached = this.cache.get(key);
    if (cached && now < cached.expiresAt) {
      return cached.value as T;
    }
    if (cached) {
      this.cache.delete(key);
    }

    // Fetch from localStorage
    try {
      const item = localStorage.getItem(key);
      if (item === null) {
        return null;
      }

      // Try to parse JSON, fallback to string
      let parsed: unknown;
      try {
        parsed = JSON.parse(item);
      } catch {
        parsed = item;
      }
      return parsed as T;
    } catch (error) {
      console.error(`Error reading from localStorage: ${key}`, error);
      return null;
    }
  }

  /**
   * Set item in localStorage and update cache
   */
  setItem(key: StorageKey, value: unknown): void {
    try {
      const serialized = typeof value === 'string' ? value : JSON.stringify(value);
      localStorage.setItem(key, serialized);
      this.cache.set(key, { value, expiresAt: Date.now() + this.cacheTimeout });
    } catch (error) {
      console.error(`Error writing to localStorage: ${key}`, error);
    }
  }

  /**
   * Remove item from localStorage and cache
   */
  removeItem(key: StorageKey): void {
    try {
      localStorage.removeItem(key);
      this.cache.delete(key);
    } catch (error) {
      console.error(`Error removing from localStorage: ${key}`, error);
    }
  }

  /**
   * Clear all items
   */
  clear(): void {
    try {
      localStorage.clear();
      this.cache.clear();
    } catch (error) {
      console.error('Error clearing localStorage', error);
    }
  }

  /**
   * Batch set multiple items efficiently
   */
  setItems(items: Partial<Record<StorageKey, unknown>>): void {
    Object.entries(items).forEach(([key, value]) => {
      this.setItem(key as StorageKey, value);
    });
  }

  /**
   * Batch get multiple items efficiently
   */
  getItems<T = unknown>(keys: StorageKey[]): Record<string, T | null> {
    const result: Record<string, T | null> = {};
    keys.forEach(key => {
      result[key] = this.getItem<T>(key);
    });
    return result;
  }

  /**
   * Invalidate cache to force fresh reads
   */
  invalidateCache(): void {
    this.cache.clear();
  }
}

// Export singleton instance
export const storage = new StorageManager();
