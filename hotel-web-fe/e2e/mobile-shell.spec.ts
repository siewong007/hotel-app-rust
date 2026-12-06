import { expect, test, type Page } from '@playwright/test';
import {
  attachErrorGuards,
  gotoStaffPage,
  loginAsStaff,
  syncStaffSessionCookies,
} from './helpers';

async function expectNoHorizontalOverflow(page: Page, label: string): Promise<void> {
  await expect(page.getByRole('main')).toBeVisible();
  const overflow = await page.evaluate(() => {
    return document.documentElement.scrollWidth - window.innerWidth;
  });
  expect(overflow, `horizontal overflow on ${label}`).toBeLessThanOrEqual(2);
}

test('mobile shell navigation, sheets, and zero horizontal overflow across staff & public routes', async ({
  page,
  browser,
  isMobile,
}) => {
  test.skip(!isMobile, 'mobile viewport only');
  const guard = attachErrorGuards(page);
  await loginAsStaff(page);
  await gotoStaffPage(page, '/admin-portal');
  await expectNoHorizontalOverflow(page, '/admin-portal');
  await syncStaffSessionCookies(page);

  const nav = page.getByRole('navigation', { name: 'Primary navigation' });
  await expect(nav).toBeVisible();
  await expect(page.getByRole('button', { name: 'Log out', exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: /Language:/i })).toBeVisible();

  // Navigate via bottom nav tabs (SPA routing, zero extra refresh requests)
  for (const [tabName, urlPattern] of [
    ['Bookings', /\/bookings/],
    ['Guests', /\/guest-relations/],
    ['Rooms', /\/room-management/],
  ] as const) {
    await nav.getByRole('button', { name: tabName, exact: true }).click();
    await expect(page).toHaveURL(urlPattern);
    await expectNoHorizontalOverflow(page, tabName);
  }

  // Navigate via More bottom sheet for remaining staff modules
  for (const [sheetLabel, urlPattern] of [
    ['Timeline', /\/timeline/],
    ['Housekeeping', /\/housekeeping/],
    ['Support', /\/support/],
    ['Deliveries', /\/notifications/],
    ['Insights', /\/insights/],
  ] as const) {
    await nav.getByRole('button', { name: 'More', exact: true }).click();
    const sheet = page.getByRole('presentation').or(page.getByRole('dialog')).first();
    await expect(sheet).toBeVisible();
    await sheet.getByRole('button', { name: sheetLabel, exact: true }).click();
    await expect(page).toHaveURL(urlPattern);
    await expectNoHorizontalOverflow(page, sheetLabel);
  }

  // Navigate via Command Palette for collapsed groups (Settings, Revenue)
  for (const [paletteQuery, urlPattern] of [
    ['Hotel Settings', /\/settings/],
    ['Revenue', /\/revenue/],
  ] as const) {
    await page.keyboard.press('ControlOrMeta+K');
    const searchInput = page.getByPlaceholder(/search|bookings|guests|pages/i).first();
    await expect(searchInput).toBeVisible();
    await searchInput.fill(paletteQuery);
    const resultsBox = page.getByRole('listbox', { name: /Search results/i });
    await resultsBox.getByRole('option', { name: new RegExp(paletteQuery, 'i') }).first().click();
    await expect(page).toHaveURL(urlPattern);
    await expectNoHorizontalOverflow(page, paletteQuery);
  }

  // Public mobile routes (unauthenticated context so PortalBookingPage does not redirect signed-in staff)
  const publicContext = await browser.newContext({
    viewport: { width: 390, height: 844 },
    hasTouch: true,
  });
  try {
    const publicPage = await publicContext.newPage();
    const publicGuard = attachErrorGuards(publicPage);

    await publicPage.goto('/portal/book');
    await expect(publicPage.getByLabel('Check-in')).toBeVisible();
    const bookOverflow = await publicPage.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(bookOverflow, 'horizontal overflow on /portal/book').toBeLessThanOrEqual(2);

    await publicPage.goto('/offers');
    await expect(publicPage.getByRole('heading', { name: /A better stay for less/i })).toBeVisible();
    const offersOverflow = await publicPage.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(offersOverflow, 'horizontal overflow on /offers').toBeLessThanOrEqual(2);

    await publicPage.goto('/legal/terms');
    await expect(publicPage.getByRole('heading', { name: /Booking Terms and Conditions/i })).toBeVisible();
    const legalOverflow = await publicPage.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(legalOverflow, 'horizontal overflow on /legal/terms').toBeLessThanOrEqual(2);

    publicGuard.assertNoRuntimeErrors();
  } finally {
    await publicContext.close();
  }

  guard.assertNoRuntimeErrors();
});
