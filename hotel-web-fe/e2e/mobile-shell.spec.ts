import { expect, test } from '@playwright/test';
import { loginAsStaff, syncStaffSessionCookies } from './helpers';

test('mobile shell navigation, sheets, and zero horizontal overflow', async ({ page, isMobile }) => {
  test.skip(!isMobile, 'mobile viewport only');
  await loginAsStaff(page);
  await page.goto('/admin-portal');

  const nav = page.getByRole('navigation', { name: 'Primary navigation' });
  await expect(nav).toBeVisible();

  const routes = ['/admin-portal', '/bookings', '/room-management', '/housekeeping', '/notifications'];
  for (const route of routes) {
    await page.goto(route);
    await expect(page.getByRole('main')).toBeVisible();
    const overflow = await page.evaluate(() => {
      return document.documentElement.scrollWidth - window.innerWidth;
    });
    expect(overflow, `horizontal overflow on ${route}`).toBeLessThanOrEqual(2);
  }

  // Open More bottom sheet from mobile bottom nav
  await nav.getByRole('button', { name: 'More' }).click();
  await expect(page.getByRole('presentation').or(page.getByRole('dialog')).first()).toBeVisible();
  await syncStaffSessionCookies(page);
});
