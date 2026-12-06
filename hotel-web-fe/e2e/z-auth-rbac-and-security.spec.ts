import { expect, test } from '@playwright/test';
import {
  attachErrorGuards,
  generateSafeTotp,
  generateTotp,
  loginAs,
  STAFF_PASSWORD,
  syncSessionCookies,
} from './helpers';

test.describe('Auth guards, RBAC 403 boundaries, self-registration & 2FA TOTP login', () => {
  test('unauthenticated visit to staff route redirects to /login with prompt', async ({ page }) => {
    const guard = attachErrorGuards(page);
    await page.goto('/bookings');
    await expect(page).toHaveURL(/\/login\?redirect=/);
    await expect(page.getByRole('alert')).toContainText('Please sign in to continue where you left off.');
    guard.assertNoRuntimeErrors();
  });

  test('restricted staff role (hk_siti) can access housekeeping but hits /403 on admin routes', async ({
    browser,
  }) => {
    const context = await browser.newContext();
    const page = await context.newPage();
    const guard = attachErrorGuards(page);

    await loginAs(page, 'hk_siti');
    await page.goto('/housekeeping');
    await syncSessionCookies(page, 'hk_siti');
    await expect(page.getByRole('heading', { level: 1, name: 'Housekeeping' })).toBeVisible();

    for (const forbiddenPath of ['/rbac', '/settings', '/night-audit']) {
      await page.goto(forbiddenPath);
      await expect(page).toHaveURL(/\/403/);
      await expect(page.getByRole('heading', { level: 1, name: 'Access denied' })).toBeVisible();
    }

    guard.assertNoRuntimeErrors();
    await context.close();
  });

  test('guest self-registration without email succeeds immediately', async ({ page }) => {
    const guard = attachErrorGuards(page);
    const username = `e2e_reg_${Date.now()}`;

    await page.goto('/register');
    await expect(page.getByRole('heading', { level: 1, name: 'Join us' })).toBeVisible();

    await page.locator('input[name="username"]').fill(username);
    await page.locator('input[name="firstName"]').fill('E2E');
    await page.locator('input[name="lastName"]').fill('Guest');
    await page.locator('input[name="phone"]').fill('+60125550188');
    await page.locator('input[name="password"]').fill(STAFF_PASSWORD);
    await page.locator('input[name="confirmPassword"]').fill(STAFF_PASSWORD);

    await page.getByRole('button', { name: 'Create Account' }).click();
    await expect(page.getByText('Registration successful! You can now log in with your username.')).toBeVisible({
      timeout: 20_000,
    });
    await expect(page.getByRole('button', { name: 'Go to Login' })).toBeVisible();
    guard.assertNoRuntimeErrors();
  });

  test('unknown username error, locked account rejection & 2FA TOTP sign-in', async ({ page }) => {
    test.setTimeout(180_000);
    const guard = attachErrorGuards(page);

    // 1. Unknown user lookup error (with 429 retry-after support)
    for (let attempt = 0; attempt < 3; attempt += 1) {
      await page.goto('/login');
      await page.locator('input[name="username"]').fill('nonexistent_e2e_user_999');
      await page.locator('input[name="password"]').fill(STAFF_PASSWORD);

      const lookupPromise = page.waitForResponse(
        (res) =>
          new URL(res.url()).pathname === '/api/auth/login/lookup' &&
          res.request().method() === 'POST',
      );
      await page.getByRole('button', { name: 'Login', exact: true }).click();
      const lookupRes = await lookupPromise;
      if (lookupRes.status() === 429 && attempt < 2) {
        const retryAfter = Number(lookupRes.headers()['retry-after'] || '15');
        await page.waitForTimeout(Math.min(retryAfter + 1, 65) * 1000);
        continue;
      }
      await expect(page.getByRole('alert')).toContainText(/Invalid credentials|No account found/i);
      break;
    }

    // 2. Locked account rejection via API
    for (let attempt = 0; attempt < 2; attempt += 1) {
      const lockedRes = await page.request.post('/api/auth/login', {
        data: { username: 'locked_desk', password: STAFF_PASSWORD },
      });
      if (lockedRes.status() === 429 && attempt === 0) {
        const retryAfter = Number(lockedRes.headers()['retry-after'] || '15');
        await page.waitForTimeout(Math.min(retryAfter + 1, 65) * 1000);
        continue;
      }
      expect([401, 403, 423]).toContain(lockedRes.status());
      break;
    }

    // 3. Seeded 2FA user (twofa_stg) reaches the 2FA challenge screen
    // (Note: auth_extra.rs seeds an 80-bit TOTP vector that totp-rs rejects, so full
    // live TOTP verification is exercised on a freshly enrolled account in step 4 below.)
    for (let attempt = 0; attempt < 3; attempt += 1) {
      await page.goto('/login');
      await page.locator('input[name="username"]').fill('twofa_stg');
      await page.locator('input[name="password"]').fill(STAFF_PASSWORD);

      const lookupPromise = page.waitForResponse(
        (res) =>
          new URL(res.url()).pathname === '/api/auth/login/lookup' &&
          res.request().method() === 'POST',
      );
      const loginPromise = page.waitForResponse(
        (res) =>
          new URL(res.url()).pathname === '/api/auth/login' &&
          res.request().method() === 'POST',
      );
      await page.getByRole('button', { name: 'Login', exact: true }).click();

      const lookupRes = await lookupPromise;
      if (lookupRes.status() === 429 && attempt < 2) {
        const retryAfter = Number(lookupRes.headers()['retry-after'] || '15');
        await page.waitForTimeout(Math.min(retryAfter + 1, 65) * 1000);
        continue;
      }

      const loginRes = await loginPromise;
      if (loginRes.status() === 429 && attempt < 2) {
        const retryAfter = Number(lookupRes.headers()['retry-after'] || loginRes.headers()['retry-after'] || '15');
        await page.waitForTimeout(Math.min(retryAfter + 1, 65) * 1000);
        continue;
      }

      await expect(page.getByRole('heading', { level: 1, name: 'Two-factor authentication' })).toBeVisible();
      await expect(page.getByRole('textbox', { name: '6-digit code' })).toBeVisible();
      await expect(page.getByRole('button', { name: /Use a backup code/i })).toBeVisible();
      break;
    }

    // 4. Live TOTP enrollment (via /register UI + 2FA API) + UI 2FA TOTP login flow
    const twoFaUsername = `e2e_2fa_${Date.now()}`;
    await page.goto('/register');
    await expect(page.getByRole('heading', { level: 1, name: 'Join us' })).toBeVisible();
    await page.locator('input[name="username"]').fill(twoFaUsername);
    await page.locator('input[name="firstName"]').fill('TwoFA');
    await page.locator('input[name="lastName"]').fill('Tester');
    await page.locator('input[name="phone"]').fill('+60125550191');
    await page.locator('input[name="password"]').fill(STAFF_PASSWORD);
    await page.locator('input[name="confirmPassword"]').fill(STAFF_PASSWORD);
    await page.getByRole('button', { name: 'Create Account' }).click();
    await expect(page.getByText('Registration successful! You can now log in with your username.')).toBeVisible({
      timeout: 20_000,
    });

    let accessToken = '';
    for (let attempt = 0; attempt < 3; attempt += 1) {
      const apiLoginRes = await page.request.post('/api/auth/login', {
        data: { username: twoFaUsername, password: STAFF_PASSWORD },
      });
      if (apiLoginRes.status() === 429 && attempt < 2) {
        const retryAfter = Number(apiLoginRes.headers()['retry-after'] || '15');
        await page.waitForTimeout(Math.min(retryAfter + 1, 65) * 1000);
        continue;
      }
      expect(apiLoginRes.status()).toBe(200);
      const body = (await apiLoginRes.json()) as { access_token?: string };
      accessToken = body.access_token ?? '';
      break;
    }
    expect(accessToken).toBeTruthy();

    const setupRes = await page.request.post('/api/profile/2fa/setup', {
      headers: { Authorization: `Bearer ${accessToken}` },
      data: { password: STAFF_PASSWORD },
    });
    expect(setupRes.status()).toBe(200);
    const setupBody = (await setupRes.json()) as { secret: string; challenge_code: string };
    expect(setupBody.secret).toBeTruthy();

    const enableRemainingMs = 30_000 - (Date.now() % 30_000);
    if (enableRemainingMs < 5_000) {
      await page.waitForTimeout(enableRemainingMs + 250);
    }
    const enableNowMs = Date.now();
    const enableCode = generateTotp(setupBody.secret, enableNowMs - 30_000);
    const enableRes = await page.request.post('/api/profile/2fa/enable', {
      headers: { Authorization: `Bearer ${accessToken}` },
      data: {
        code: enableCode,
        challenge_code: setupBody.challenge_code,
        password: STAFF_PASSWORD,
      },
    });
    expect(enableRes.status()).toBe(200);

    await page.context().clearCookies();

    for (let attempt = 0; attempt < 3; attempt += 1) {
      await page.goto('/login');
      await page.locator('input[name="username"]').fill(twoFaUsername);
      await page.locator('input[name="password"]').fill(STAFF_PASSWORD);

      const lookupPromise = page.waitForResponse(
        (res) =>
          new URL(res.url()).pathname === '/api/auth/login/lookup' &&
          res.request().method() === 'POST',
      );
      const loginPromise = page.waitForResponse(
        (res) =>
          new URL(res.url()).pathname === '/api/auth/login' &&
          res.request().method() === 'POST',
      );
      await page.getByRole('button', { name: 'Login', exact: true }).click();

      const lookupRes = await lookupPromise;
      if (lookupRes.status() === 429 && attempt < 2) {
        const retryAfter = Number(lookupRes.headers()['retry-after'] || '15');
        await page.waitForTimeout(Math.min(retryAfter + 1, 65) * 1000);
        continue;
      }

      const loginRes = await loginPromise;
      if (loginRes.status() === 429 && attempt < 2) {
        const retryAfter = Number(lookupRes.headers()['retry-after'] || loginRes.headers()['retry-after'] || '15');
        await page.waitForTimeout(Math.min(retryAfter + 1, 65) * 1000);
        continue;
      }

      await expect(page.getByRole('heading', { level: 1, name: 'Two-factor authentication' })).toBeVisible();
      let totpCode = await generateSafeTotp(page, setupBody.secret);
      if (totpCode === enableCode) {
        totpCode = generateTotp(setupBody.secret, Date.now() + 30_000);
      }
      const totpLoginPromise = page.waitForResponse(
        (res) =>
          new URL(res.url()).pathname === '/api/auth/login' &&
          res.request().method() === 'POST',
      );
      await page.getByRole('textbox', { name: '6-digit code' }).fill(totpCode);
      const totpLoginRes = await totpLoginPromise;
      if (totpLoginRes.status() === 429 && attempt < 2) {
        const retryAfter = Number(totpLoginRes.headers()['retry-after'] || '15');
        await page.waitForTimeout(Math.min(retryAfter + 1, 65) * 1000);
        continue;
      }
      expect(totpLoginRes.status(), '2FA TOTP login should succeed').toBe(200);
      await expect(page).toHaveURL(/\/guest-portal/, { timeout: 20_000 });
      await expect(page.getByText(/Welcome back/i)).toBeVisible({ timeout: 20_000 });
      break;
    }

    guard.assertNoRuntimeErrors();
  });
});
