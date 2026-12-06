import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import {
  expect,
  type Browser,
  type BrowserContext,
  type Cookie,
  type Page,
  type Response,
  type TestInfo,
} from '@playwright/test';
import { E2E_SESSION_CACHE_PATH } from './global-setup';

export const STAFF_USERNAME = process.env.E2E_STAFF_USERNAME || 'manager_stg';
export const STAFF_PASSWORD = process.env.E2E_STAFF_PASSWORD || 'Ci-Ephemeral-Seed-Pass-2026!';

// Minimal valid 1x1 transparent PNG for image upload flows (e.g. eKYC Create dialog).
export const TINY_PNG_BUFFER = Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=',
  'base64',
);

interface SessionEntry {
  cookies: Cookie[];
  accessToken: string;
  issuedAt: number;
  user?: Record<string, unknown>;
}

type SessionStore = Record<string, SessionEntry>;

const urgentHandlerInstalled = new WeakSet<Page>();

function readSessionStore(): SessionStore {
  try {
    if (!fs.existsSync(E2E_SESSION_CACHE_PATH)) {
      return {};
    }
    const raw = fs.readFileSync(E2E_SESSION_CACHE_PATH, 'utf8');
    const parsed = JSON.parse(raw) as unknown;
    return parsed && typeof parsed === 'object' ? (parsed as SessionStore) : {};
  } catch {
    return {};
  }
}

function writeSessionStore(store: SessionStore): void {
  fs.mkdirSync(path.dirname(E2E_SESSION_CACHE_PATH), { recursive: true });
  fs.writeFileSync(E2E_SESSION_CACHE_PATH, JSON.stringify(store, null, 2), 'utf8');
}

async function seedCachedUser(page: Page, user?: Record<string, unknown>): Promise<void> {
  if (!user) return;
  await page.addInitScript((cachedUser) => {
    try {
      if (!window.localStorage.getItem('user')) {
        window.localStorage.setItem('user', JSON.stringify(cachedUser));
      }
    } catch {
      // Ignore non-origin pages such as about:blank before navigation.
    }
  }, user);
}

/**
 * Auto-minimise the blocking UrgentTransferAlert modal if it opens during any
 * Playwright interaction on desktop staff pages.
 */
export async function installUrgentTransferHandler(page: Page): Promise<void> {
  if (urgentHandlerInstalled.has(page)) return;
  urgentHandlerInstalled.add(page);
  const urgentDialog = page.getByRole('dialog', {
    name: /Urgent: guest bank transfers awaiting confirmation/i,
  });
  await page.addLocatorHandler(urgentDialog, async (dialog) => {
    const minimiseBtn = dialog.getByRole('button', { name: 'Minimise' });
    if (await minimiseBtn.isVisible().catch(() => false)) {
      await minimiseBtn.click();
    }
  });
}

/**
 * Wait for a staff page to render and minimise `UrgentTransferAlert` if the
 * seeded pending bank-transfer modal opened on boot (`!isPhone` desktop).
 */
export async function dismissUrgentTransferModal(page: Page): Promise<void> {
  const urgentDialog = page.getByRole('dialog', {
    name: /Urgent: guest bank transfers awaiting confirmation/i,
  });
  await expect(page.getByRole('main').or(urgentDialog).first()).toBeVisible({ timeout: 25_000 });

  if (!(await urgentDialog.isVisible().catch(() => false))) {
    await urgentDialog.waitFor({ state: 'visible', timeout: 1500 }).catch(() => undefined);
  }
  if (await urgentDialog.isVisible().catch(() => false)) {
    // Use page.evaluate (not a Playwright Locator call) so addLocatorHandler does
    // not intercept the dismiss action and stall waiting for its own target.
    await page.evaluate(() => {
      const dlg = document.querySelector('[role="dialog"]');
      if (!dlg) return;
      const btn = Array.from(dlg.querySelectorAll('button')).find((b) =>
        /minimise/i.test(b.textContent ?? ''),
      );
      if (btn instanceof HTMLElement) btn.click();
    });
    await expect(urgentDialog).toBeHidden({ timeout: 10_000 });
  }
  await expect(page.getByRole('main')).toBeVisible({ timeout: 25_000 });
}

/** Perform a full UI sign-in through `/login` (used by auth-and-navigation). */
export async function loginAsStaffViaUi(
  page: Page,
  username = STAFF_USERNAME,
  password = STAFF_PASSWORD,
): Promise<void> {
  await installUrgentTransferHandler(page);

  for (let attempt = 0; attempt < 2; attempt += 1) {
    await page.goto('/login');
    await page.locator('input[name="username"]').fill(username);
    await page.locator('input[name="password"]').fill(password);

    const lookupPromise = page.waitForResponse(
      (res) =>
        new URL(res.url()).pathname === '/api/auth/login/lookup' &&
        res.request().method() === 'POST',
    );
    const loginResPromise = page.waitForResponse(
      (res) =>
        new URL(res.url()).pathname === '/api/auth/login' &&
        res.request().method() === 'POST',
    );

    await page.getByRole('button', { name: 'Login', exact: true }).click();

    const lookupRes = await lookupPromise;
    if (lookupRes.status() === 429 && attempt === 0) {
      const retryAfter = Number(lookupRes.headers()['retry-after'] || '15');
      await page.waitForTimeout(Math.min(retryAfter + 1, 65) * 1000);
      continue;
    }

    const loginRes = await loginResPromise;
    if (loginRes.status() === 429 && attempt === 0) {
      const retryAfter = Number(loginRes.headers()['retry-after'] || '15');
      await page.waitForTimeout(Math.min(retryAfter + 1, 65) * 1000);
      continue;
    }

    expect(loginRes.status(), 'staff UI login should succeed').toBe(200);
    await expect(page).toHaveURL(/\/admin-portal/);
    await dismissUrgentTransferModal(page);
    return;
  }
}

/**
 * Establish an authenticated session for `username` and return a bearer access
 * token for API setup, reusing and rotating the HttpOnly refresh cookie via
 * disk cache across specs (`workers: 1`).
 */
export async function loginAs(
  page: Page,
  username: string,
  password = STAFF_PASSWORD,
): Promise<string> {
  const store = readSessionStore();
  const cached = store[username];

  if (cached && cached.cookies.length > 0) {
    await page.context().addCookies(cached.cookies);
    await seedCachedUser(page, cached.user);

    // Verify cached bearer via non-rate-limited `/api/auth/access` to avoid burning refresh quota.
    if (cached.accessToken && Date.now() - cached.issuedAt < 20 * 60_000) {
      const accessCheck = await page.request.get('/api/auth/access', {
        headers: { Authorization: `Bearer ${cached.accessToken}` },
      });
      if (accessCheck.status() === 200) {
        return cached.accessToken;
      }
    }

    const refreshRes = await page.request.post('/api/auth/refresh');
    if (refreshRes.status() === 200) {
      const body = (await refreshRes.json()) as { access_token?: string };
      if (body.access_token) {
        const updatedCookies = await page.context().cookies();
        store[username] = {
          cookies: updatedCookies,
          accessToken: body.access_token,
          issuedAt: Date.now(),
          user: cached.user,
        };
        writeSessionStore(store);
        return body.access_token;
      }
    }
    delete store[username];
    writeSessionStore(store);
    await page.context().clearCookies();
  }

  for (let attempt = 0; attempt < 2; attempt += 1) {
    const loginRes = await page.request.post('/api/auth/login', {
      data: { username, password },
    });
    if (loginRes.status() === 429 && attempt === 0) {
      const retryAfter = Number(loginRes.headers()['retry-after'] || '15');
      await page.waitForTimeout(Math.min(retryAfter + 1, 65) * 1000);
      continue;
    }
    expect(loginRes.status(), `API login for ${username} should succeed`).toBe(200);
    const body = (await loginRes.json()) as {
      access_token?: string;
      user?: Record<string, unknown>;
    };
    expect(body.access_token).toBeTruthy();
    const cookies = await page.context().cookies();
    const nextStore = readSessionStore();
    nextStore[username] = {
      cookies,
      accessToken: body.access_token as string,
      issuedAt: Date.now(),
      user: body.user,
    };
    writeSessionStore(nextStore);
    await seedCachedUser(page, body.user);
    return body.access_token as string;
  }

  throw new Error(`Exhausted retries waiting for login (${username})`);
}

/** Establish an authenticated default staff session and return a bearer token. */
export async function loginAsStaff(page: Page): Promise<string> {
  return loginAs(page, STAFF_USERNAME, STAFF_PASSWORD);
}

/** Persist the latest rotated refresh cookie after browser page navigations. */
export async function syncSessionCookies(page: Page, username = STAFF_USERNAME): Promise<void> {
  const cookies = await page.context().cookies();
  const hasRefreshCookie = cookies.some((c) => c.name.includes('refresh'));
  if (!hasRefreshCookie) return;

  const store = readSessionStore();
  const existing = store[username];
  store[username] = {
    cookies,
    accessToken: existing?.accessToken ?? '',
    issuedAt: existing?.issuedAt ?? Date.now(),
    user: existing?.user,
  };
  writeSessionStore(store);
}

export async function syncStaffSessionCookies(page: Page): Promise<void> {
  await syncSessionCookies(page, STAFF_USERNAME);
}

/**
 * Navigate to a staff route with automatic rotated-cookie sync (even on failure),
 * stale-session recovery, and `UrgentTransferAlert` dismissal.
 */
export async function gotoStaffPage(
  page: Page,
  targetPath: string,
  username = STAFF_USERNAME,
  password = STAFF_PASSWORD,
): Promise<void> {
  await installUrgentTransferHandler(page);
  try {
    await page.goto(targetPath);
    await page.waitForLoadState('networkidle').catch(() => undefined);
    if (new URL(page.url()).pathname === '/login') {
      const store = readSessionStore();
      delete store[username];
      writeSessionStore(store);
      await page.context().clearCookies();
      await loginAs(page, username, password);
      await page.goto(targetPath);
    }
    await dismissUrgentTransferModal(page);
  } finally {
    await syncSessionCookies(page, username);
  }
}

export interface StaffSessionContext {
  context: BrowserContext;
  page: Page;
  token: string;
}

/**
 * Open a shared authenticated staff BrowserContext + Page and boot onto
 * `initialPath` so sequential tests in a file reuse one SPA session without
 * burning `/api/auth/refresh` or `/api/auth/login` rate-limit buckets.
 */
export async function openAuthenticatedStaffContext(
  browser: Browser,
  initialPath = '/admin-portal',
  username = STAFF_USERNAME,
  password = STAFF_PASSWORD,
): Promise<StaffSessionContext> {
  const context = await browser.newContext();
  const page = await context.newPage();
  const token = await loginAs(page, username, password);
  await gotoStaffPage(page, initialPath, username, password);
  return { context, page, token };
}

/**
 * Navigate between staff routes inside an already-mounted SPA via sidebar
 * link click (zero `/api/auth/refresh` calls), falling back to `gotoStaffPage`
 * only for non-nav routes (e.g. detail pages or `/profile`).
 */
export async function navigateStaffSpa(
  page: Page,
  targetPath: string,
  username = STAFF_USERNAME,
): Promise<void> {
  const normalizedTarget = targetPath.split('?')[0] || targetPath;
  const sidebarLink = page
    .locator(`nav a[href="${normalizedTarget}"], aside a[href="${normalizedTarget}"]`)
    .first();
  if (!targetPath.includes('?') && (await sidebarLink.isVisible().catch(() => false))) {
    await sidebarLink.click();
    await expect(page).toHaveURL(new RegExp(`${escapeRegExp(normalizedTarget)}(?:\\?|$)`));
    await dismissUrgentTransferModal(page);
    return;
  }

  await gotoStaffPage(page, targetPath, username);
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

export interface ErrorGuard {
  assertNoRuntimeErrors: () => void;
  reset: () => void;
  detach: () => void;
}

/**
 * Watch for uncaught browser `pageerror` exceptions and HTTP >=500 API/gRPC
 * responses during a test or serial suite.
 */
export function attachErrorGuards(
  page: Page,
  opts?: { allowStatuses?: number[]; ignorePaths?: RegExp[] },
): ErrorGuard {
  const pageErrors: string[] = [];
  const serverErrors: string[] = [];
  const allowed = new Set(opts?.allowStatuses ?? []);
  const ignored = opts?.ignorePaths ?? [];

  const onPageError = (err: Error) => {
    const message = err.message || String(err);
    console.error('[E2E pageerror]', message);
    pageErrors.push(message);
  };

  const onResponse = (res: Response) => {
    const status = res.status();
    if (status < 500 || allowed.has(status)) return;
    let pathname = '';
    try {
      pathname = new URL(res.url()).pathname;
    } catch {
      return;
    }
    if (!pathname.startsWith('/api/') && !pathname.startsWith('/hotel.')) return;
    if (ignored.some((re) => re.test(pathname))) return;
    const summary = `${res.request().method()} ${pathname} -> ${status}`;
    console.error('[E2E 5xx response]', summary);
    serverErrors.push(summary);
  };

  page.on('pageerror', onPageError);
  page.on('response', onResponse);

  return {
    assertNoRuntimeErrors() {
      expect(pageErrors, `Uncaught pageerror(s): ${pageErrors.join('; ')}`).toEqual([]);
      expect(serverErrors, `HTTP 5xx API error(s): ${serverErrors.join('; ')}`).toEqual([]);
    },
    reset() {
      pageErrors.length = 0;
      serverErrors.length = 0;
    },
    detach() {
      page.off('pageerror', onPageError);
      page.off('response', onResponse);
    },
  };
}

/** Decode base32 secret and generate a 6-digit RFC 6238 TOTP code. */
export function generateTotp(base32Secret: string, nowMs = Date.now()): string {
  const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
  const cleaned = base32Secret.toUpperCase().replace(/[^A-Z2-7]/g, '');
  let bits = 0;
  let value = 0;
  const bytes: number[] = [];

  for (const char of cleaned) {
    const idx = alphabet.indexOf(char);
    if (idx === -1) continue;
    value = (value << 5) | idx;
    bits += 5;
    if (bits >= 8) {
      bytes.push((value >>> (bits - 8)) & 0xff);
      bits -= 8;
    }
  }

  const key = Buffer.from(bytes);
  const step = Math.floor(nowMs / 1000 / 30);
  const counter = Buffer.alloc(8);
  counter.writeBigUInt64BE(BigInt(step));

  const digest = crypto.createHmac('sha1', key).update(counter).digest();
  const offset = (digest[digest.length - 1] ?? 0) & 0x0f;
  const binary =
    (((digest[offset] ?? 0) & 0x7f) << 24) |
    (((digest[offset + 1] ?? 0) & 0xff) << 16) |
    (((digest[offset + 2] ?? 0) & 0xff) << 8) |
    ((digest[offset + 3] ?? 0) & 0xff);

  return String(binary % 1_000_000).padStart(6, '0');
}

/** Avoid generating a TOTP code right on a 30-second window boundary. */
export async function generateSafeTotp(page: Page, base32Secret: string): Promise<string> {
  const remainingMs = 30_000 - (Date.now() % 30_000);
  if (remainingMs < 2500) {
    await page.waitForTimeout(remainingMs + 250);
  }
  return generateTotp(base32Secret);
}

export function futureDateOffset(daysFromToday: number): string {
  const d = new Date();
  d.setDate(d.getDate() + daysFromToday);
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

export function projectSlotOffset(testInfo: TestInfo): number {
  return testInfo.project.name.includes('mobile') ? 10 : 0;
}
