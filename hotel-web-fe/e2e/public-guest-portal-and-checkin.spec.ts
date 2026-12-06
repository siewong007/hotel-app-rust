import { expect, test } from '@playwright/test';
import {
  attachErrorGuards,
  futureDateOffset,
  loginAs,
  syncSessionCookies,
} from './helpers';

test.describe('Public landing, Offers, Legal, Anonymous Group Booking, Self Check-In & Guest Portal', () => {
  test('Salim Inn landing page headings, i18n picker & legal links', async ({ page }) => {
    const guard = attachErrorGuards(page);
    await page.route('**/salim-inn/weather.json', (route) =>
      route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({ properties: { timeseries: [] } }),
      }),
    );

    await page.goto('/salim-inn/index.html');
    await expect(page.locator('#about-us-title')).toHaveText('A welcoming base in Sibu');
    await expect(page.locator('#rooms-title')).toHaveText(/A room for every\s*kind of stay\./);
    await expect(page.locator('#bookingAction')).toHaveAttribute('href', '/guest-portal?view=booking');

    const langPicker = page.locator('#langPicker');
    await langPicker.selectOption('ms');
    await expect(langPicker).toHaveValue('ms');
    await langPicker.selectOption('en');
    await expect(langPicker).toHaveValue('en');

    for (const path of ['/legal/terms', '/legal/privacy', '/legal/payment-terms', '/legal/cookies']) {
      await expect(page.locator(`footer a[href="${path}"]`)).toBeVisible();
    }
    guard.assertNoRuntimeErrors();
  });

  test('public offers catalog and all 5 legal documents with language switch', async ({ page }) => {
    const guard = attachErrorGuards(page);

    await page.goto('/offers');
    await expect(page.getByRole('heading', { level: 1, name: 'A better stay for less' })).toBeVisible();
    await expect(page.getByText('Weekend Escape 15%').first()).toBeVisible();

    const legalDocs: Array<[string, RegExp]> = [
      ['/legal/terms', /Booking Terms and Conditions/i],
      ['/legal/privacy', /Privacy Notice/i],
      ['/legal/cookies', /Cookie Usage/i],
      ['/legal/payment-terms', /Payment Terms/i],
      ['/legal/identity-verification', /Identity Verification/i],
    ];

    for (const [path, headingRe] of legalDocs) {
      await page.goto(path);
      await expect(page.getByRole('heading', { name: headingRe }).first()).toBeVisible();
    }

    // Switch language on Privacy Notice and restore English
    await page.goto('/legal/privacy');
    await page.getByRole('button', { name: 'Language: English' }).click();
    await page.getByRole('menuitem', { name: 'Bahasa Melayu' }).click();
    await expect(page.getByRole('button', { name: /Bahasa Melayu/i })).toBeVisible();
    await page.getByRole('button', { name: /Bahasa Melayu/i }).click();
    await page.getByRole('menuitem', { name: 'English' }).click();

    guard.assertNoRuntimeErrors();
  });

  test('anonymous multi-room group booking at /portal/book with bank transfer', async ({ page }) => {
    const guard = attachErrorGuards(page);
    const checkIn = futureDateOffset(55);
    const checkOut = futureDateOffset(57);
    const uniqueSuffix = `grp-${Date.now()}`;

    await page.goto('/portal/book');
    await expect(page).toHaveURL(/\/guest-portal\?view=booking/);
    await page.getByLabel('Check-in').fill(checkIn);
    await page.getByLabel('Check-out').fill(checkOut);
    await page.getByRole('button', { name: 'Search', exact: true }).click();

    const addRoomButtons = page.getByRole('button', { name: /^Add a .* room$/ });
    await expect(addRoomButtons.first()).toBeVisible();
    await addRoomButtons.first().click();
    // Add a second room (from second type if available, else same type) to enter GroupCheckoutStage
    if ((await addRoomButtons.count()) > 1) {
      await addRoomButtons.nth(1).click();
    } else {
      await addRoomButtons.first().click();
    }

    await expect(page.getByTestId('cart-bar')).toBeVisible();
    await page.getByRole('button', { name: 'Checkout' }).click();
    await expect(page.getByText('Your rooms')).toBeVisible();

    await page.getByRole('textbox', { name: /First name|Nickname/i }).fill(`E2E Group ${uniqueSuffix}`);
    await page.getByRole('textbox', { name: /Email/i }).fill(`e2e-${uniqueSuffix}@example.com`);

    await page.getByRole('combobox', { name: /Guest type/i }).click();
    await page.getByRole('option', { name: /Local/i }).click();

    await page.getByRole('checkbox', { name: /Booking Terms and Conditions/i }).check();
    await page.getByRole('checkbox', { name: /Privacy Notice/i }).check();

    await page.getByRole('button', { name: 'Continue to payment' }).click();
    await expect(page.getByText(/Complete your payment|Booking confirmed/i)).toBeVisible({ timeout: 20_000 });

    await page.getByRole('radio', { name: /Offline banking \(bank transfer\)/i }).click();
    await page.getByRole('checkbox', { name: /Payment Terms/i }).check();
    await page.getByRole('button', { name: /I've paid via bank transfer/i }).click();
    await expect(page.getByText('Pending payment confirmation by our team.')).toBeVisible({ timeout: 20_000 });

    guard.assertNoRuntimeErrors();
  });

  test('guest self check-in via tokenized link and manual booking lookup', async ({ page }) => {
    const guard = attachErrorGuards(page);

    // Direct token link strips ?token= and loads booking 802203 (B-STG-0203) details
    await page.goto('/guest-checkin/verify?token=80220300-0000-4000-8000-000000802203');
    await expect(page.getByRole('heading', { level: 1, name: 'Your Booking Details' })).toBeVisible();
    await expect(page).toHaveURL(/\/guest-checkin\/verify$/);
    await expect(page.getByText('802203', { exact: true })).toBeVisible();
    await expect(page.getByText('anon.b@staging.hotel-app.test')).toBeVisible();

    await page.getByRole('button', { name: 'Continue to Update Information' }).click();
    await expect(page).toHaveURL(/\/guest-checkin\/form/);
    await expect(page.getByRole('button', { name: /Save and continue|Skip for now/i }).first()).toBeVisible();

    // Manual lookup on /guest-checkin for B-STG-1010 + Ravi (arriving today, email NULL)
    await page.goto('/guest-checkin');
    await expect(page.getByRole('heading', { level: 1, name: 'Online Pre-Check-In' })).toBeVisible();
    await page.getByPlaceholder('Enter your booking/folio number').fill('B-STG-1010');
    await page.getByPlaceholder('Enter the name on the booking').fill('Ravi');
    await page.getByRole('button', { name: 'Continue', exact: true }).click();

    await expect(page).toHaveURL(/\/guest-checkin\/verify/);
    await expect(page.getByText('802110', { exact: true })).toBeVisible();
    guard.assertNoRuntimeErrors();
  });

  test('authenticated guest_portal dashboard sections & staff route isolation', async ({ browser }) => {
    const context = await browser.newContext();
    const page = await context.newPage();
    const guard = attachErrorGuards(page);

    await loginAs(page, 'guest_portal');
    await page.goto('/guest-portal');
    await syncSessionCookies(page, 'guest_portal');
    await expect(page.getByText(/Welcome back/i)).toBeVisible({ timeout: 20_000 });

    await page.locator('a[href="/guest-portal?section=stays"]').first().click();
    await expect(page.getByText(/B-STG-1030|B-STG-1035|B-STG-1036/i).first()).toBeVisible();

    await page.locator('a[href="/guest-portal?section=points-history"]').first().click();
    await expect(page.getByText(/Points|LM-STG-0007/i).first()).toBeVisible();

    await page.getByRole('button', { name: 'Rewards' }).click();
    await page.getByRole('menuitem', { name: /Vouchers/i }).click();
    await expect(page.getByText(/STG-VCH-0011|Vouchers/i).first()).toBeVisible();

    await page.getByRole('button', { name: /Account|Portal Guest/i }).click();
    await page.getByRole('menuitem', { name: /Profile/i }).click();
    await expect(page.getByRole('heading', { name: /Profile/i }).first()).toBeVisible();

    // Guest account must never render staff ERP bookings
    await page.goto('/bookings');
    await expect(page).toHaveURL(/\/guest-portal|\/403/);

    guard.assertNoRuntimeErrors();
    await context.close();
  });
});
