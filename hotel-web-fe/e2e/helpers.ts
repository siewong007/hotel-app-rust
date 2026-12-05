import { expect, type Cookie, type Page, type TestInfo } from '@playwright/test';

export const STAFF_USERNAME = process.env.E2E_STAFF_USERNAME || 'manager_stg';
export const STAFF_PASSWORD = process.env.E2E_STAFF_PASSWORD || 'Ci-Ephemeral-Seed-Pass-2026!';

// Reuse the rotated HttpOnly refresh cookie across sequential non-logout specs
// (workers: 1) so the E2E suite stays well within the 5/min IP login budget
// while still exercising real UI login/logout in auth-and-navigation.spec.ts.
let cachedCookies: Cookie[] | null = null;
let cachedAccessToken: string | null = null;

/** Perform a full UI sign-in through `/login` (used by auth-and-navigation). */
export async function loginAsStaffViaUi(page: Page): Promise<void> {
  for (let attempt = 0; attempt < 2; attempt += 1) {
    await page.goto('/login');
    await page.locator('input[name="username"]').fill(STAFF_USERNAME);
    await page.locator('input[name="password"]').fill(STAFF_PASSWORD);

    const loginResPromise = page.waitForResponse(
      (res) => new URL(res.url()).pathname === '/api/auth/login' && res.request().method() === 'POST',
    );
    await page.getByRole('button', { name: 'Login', exact: true }).click();
    const loginRes = await loginResPromise;

    if (loginRes.status() === 429 && attempt === 0) {
      const retryAfter = Number(loginRes.headers()['retry-after'] || '15');
      await page.waitForTimeout(Math.min(retryAfter + 1, 30) * 1000);
      continue;
    }

    expect(loginRes.status(), 'staff UI login should succeed').toBe(200);
    await expect(page).toHaveURL(/\/admin-portal/);
    return;
  }
}

/**
 * Establish an authenticated staff session and return a bearer access token for
 * API test setup, reusing and rotating the refresh cookie across specs.
 */
export async function loginAsStaff(page: Page): Promise<string> {
  if (cachedCookies && cachedCookies.length > 0) {
    await page.context().addCookies(cachedCookies);
    const refreshRes = await page.request.post('/api/auth/refresh');
    if (refreshRes.status() === 200) {
      const body = (await refreshRes.json()) as { access_token?: string };
      if (body.access_token) {
        cachedAccessToken = body.access_token;
        cachedCookies = await page.context().cookies();
        return cachedAccessToken;
      }
    }
    cachedCookies = null;
    cachedAccessToken = null;
  }

  for (let attempt = 0; attempt < 2; attempt += 1) {
    const loginRes = await page.request.post('/api/auth/login', {
      data: { username: STAFF_USERNAME, password: STAFF_PASSWORD },
    });
    if (loginRes.status() === 429 && attempt === 0) {
      const retryAfter = Number(loginRes.headers()['retry-after'] || '15');
      await page.waitForTimeout(Math.min(retryAfter + 1, 30) * 1000);
      continue;
    }
    expect(loginRes.status(), 'staff API login should succeed').toBe(200);
    const body = (await loginRes.json()) as { access_token?: string };
    expect(body.access_token).toBeTruthy();
    cachedAccessToken = body.access_token as string;
    cachedCookies = await page.context().cookies();
    return cachedAccessToken;
  }

  throw new Error('Exhausted retries waiting for staff login');
}

/** Persist the latest rotated refresh cookie after browser page navigations. */
export async function syncStaffSessionCookies(page: Page): Promise<void> {
  cachedCookies = await page.context().cookies();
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
