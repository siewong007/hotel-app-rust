import { beforeEach, describe, expect, it } from 'vitest';
import {
  clearPortalToken,
  getValidPortalToken,
  getPortalToken,
  getPortalTokenExpiresAt,
  isPortalTokenExpired,
  setPortalToken,
} from './portalTokenStore';

describe('portalTokenStore', () => {
  beforeEach(() => {
    window.sessionStorage.clear();
  });

  it('round-trips token and expiry through sessionStorage', () => {
    setPortalToken('abc123', '2026-07-08T00:00:00Z');
    expect(getPortalToken()).toBe('abc123');
    expect(getPortalTokenExpiresAt()).toBe('2026-07-08T00:00:00Z');
  });

  it('returns null when no session has been stored', () => {
    expect(getPortalToken()).toBeNull();
    expect(getPortalTokenExpiresAt()).toBeNull();
  });

  it('clears both token and expiry together', () => {
    setPortalToken('abc123', '2026-07-08T00:00:00Z');
    clearPortalToken();
    expect(getPortalToken()).toBeNull();
    expect(getPortalTokenExpiresAt()).toBeNull();
  });

  it('rejects and clears an expired session token', () => {
    setPortalToken('expired', '2000-01-01T00:00:00Z');

    expect(isPortalTokenExpired()).toBe(true);
    expect(getValidPortalToken()).toBeNull();
    expect(getPortalToken()).toBeNull();
  });

  it('keeps a future session token available', () => {
    setPortalToken('current', '2999-01-01T00:00:00Z');

    expect(isPortalTokenExpired()).toBe(false);
    expect(getValidPortalToken()).toBe('current');
  });

  it('binds stored token to ownerUserId and clears it on owner mismatch', () => {
    setPortalToken('user-101-token', '2999-01-01T00:00:00Z', 101);
    expect(getValidPortalToken(101)).toBe('user-101-token');

    expect(getValidPortalToken(202)).toBeNull();
    expect(getPortalToken()).toBeNull();
  });

  it('fails closed when expectedOwnerUserId is provided for an unowned portal token', () => {
    setPortalToken('unowned-token', '2999-01-01T00:00:00Z');
    expect(getValidPortalToken(101)).toBeNull();
    expect(getPortalToken()).toBeNull();

    setPortalToken('anonymous-token', '2999-01-01T00:00:00Z');
    expect(getValidPortalToken()).toBe('anonymous-token');
  });
});
