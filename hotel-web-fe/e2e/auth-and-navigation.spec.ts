import { expect, test } from '@playwright/test';
import { attachErrorGuards, loginAsStaffViaUi } from './helpers';

test('staff login, command palette route jump, and logout', async ({ page, isMobile }) => {
  const guard = attachErrorGuards(page);
  await loginAsStaffViaUi(page);

  await expect(page.getByRole('main')).toBeVisible();

  // Open command palette via topbar search button (or mobile quick-actions)
  if (isMobile) {
    await page.keyboard.press('ControlOrMeta+K');
  } else {
    await page.getByRole('button', { name: 'Search pages and actions' }).click();
  }

  const searchInput = page.getByPlaceholder(/search|bookings|guests|pages/i).first();
  await expect(searchInput).toBeVisible();
  await searchInput.fill('Bookings');

  const resultsBox = page.getByRole('listbox', { name: /Search results/i });
  const bookingsOption = resultsBox.getByRole('option', { name: /Bookings/i }).first();
  await expect(bookingsOption).toBeVisible();
  await bookingsOption.click();
  await expect(page).toHaveURL(/\/bookings/);

  // Logout (top bar button with aria-label="Log out" on both desktop and mobile)
  await page.getByRole('button', { name: 'Log out', exact: true }).click();

  await expect(page).toHaveURL(/\/salim-inn|\/login/);
  await expect(
    page.getByRole('link', { name: 'Sign in' }).or(page.getByRole('button', { name: 'Login' })).first(),
  ).toBeVisible();
  guard.assertNoRuntimeErrors();
});
