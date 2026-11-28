/**
 * Guest portal session-token storage.
 *
 * The guest portal is an entirely separate, unauthenticated-by-staff-account
 * flow: a hotel guest authenticates with their regular account and gets a
 * short-lived bearer token scoped to `/api/guest-portal/me*` endpoints only.
 * That token must never be confused with the staff access token
 * (`src/auth/tokenStore.ts`, kept in memory) or written to the staff
 * `localStorage` keys (`src/utils/storage.ts`) — so this module owns its own
 * key in `sessionStorage` (cleared when the browser tab closes, unlike
 * localStorage) and nothing else touches it.
 */

const GUEST_PORTAL_TOKEN_KEY = 'guestPortalToken';
const GUEST_PORTAL_TOKEN_EXPIRES_KEY = 'guestPortalTokenExpiresAt';
const GUEST_PORTAL_TOKEN_OWNER_KEY = 'guestPortalTokenOwnerId';
/** Lets the guest shell react when the short-lived portal session is renewed. */
export const PORTAL_TOKEN_CHANGE_EVENT = 'guest-portal:token-changed';

function normalizeOwnerId(ownerUserId?: string | number | null): string | null {
  if (ownerUserId == null) return null;
  const trimmed = String(ownerUserId).trim();
  return trimmed.length > 0 ? trimmed : null;
}

export function getPortalTokenOwner(): string | null {
  try {
    return window.sessionStorage.getItem(GUEST_PORTAL_TOKEN_OWNER_KEY);
  } catch {
    return null;
  }
}

function notifyPortalTokenChange(): void {
  if (typeof window !== 'undefined') {
    window.dispatchEvent(new Event(PORTAL_TOKEN_CHANGE_EVENT));
  }
}

export function getPortalToken(): string | null {
  try {
    return window.sessionStorage.getItem(GUEST_PORTAL_TOKEN_KEY);
  } catch {
    return null;
  }
}

export function getPortalTokenExpiresAt(): string | null {
  try {
    return window.sessionStorage.getItem(GUEST_PORTAL_TOKEN_EXPIRES_KEY);
  } catch {
    return null;
  }
}

export function isPortalTokenExpired(expiresAt = getPortalTokenExpiresAt()): boolean {
  if (!expiresAt) return true;
  const timestamp = Date.parse(expiresAt);
  return Number.isNaN(timestamp) || timestamp <= Date.now();
}

export function getValidPortalToken(expectedOwnerUserId?: string | number | null): string | null {
  const token = getPortalToken();
  if (!token) return null;
  if (isPortalTokenExpired()) {
    clearPortalToken();
    return null;
  }
  const expectedOwner = normalizeOwnerId(expectedOwnerUserId);
  const storedOwner = getPortalTokenOwner();
  if (expectedOwner && storedOwner !== expectedOwner) {
    clearPortalToken();
    return null;
  }
  return token;
}

export function setPortalToken(
  token: string,
  expiresAt: string,
  ownerUserId?: string | number | null,
): void {
  try {
    window.sessionStorage.setItem(GUEST_PORTAL_TOKEN_KEY, token);
    window.sessionStorage.setItem(GUEST_PORTAL_TOKEN_EXPIRES_KEY, expiresAt);
    const normalizedOwner = normalizeOwnerId(ownerUserId);
    if (normalizedOwner) {
      window.sessionStorage.setItem(GUEST_PORTAL_TOKEN_OWNER_KEY, normalizedOwner);
    } else {
      window.sessionStorage.removeItem(GUEST_PORTAL_TOKEN_OWNER_KEY);
    }
    notifyPortalTokenChange();
  } catch {
    // sessionStorage unavailable (e.g. private browsing edge cases) — the
    // portal session simply won't persist across a reload in that case.
  }
}

export function clearPortalToken(): void {
  try {
    window.sessionStorage.removeItem(GUEST_PORTAL_TOKEN_KEY);
    window.sessionStorage.removeItem(GUEST_PORTAL_TOKEN_EXPIRES_KEY);
    window.sessionStorage.removeItem(GUEST_PORTAL_TOKEN_OWNER_KEY);
    notifyPortalTokenChange();
  } catch {
    // no-op
  }
}
