import { expect, test, type BrowserContext, type Page } from '@playwright/test';
import {
  attachErrorGuards,
  futureDateOffset,
  navigateStaffSpa,
  openAuthenticatedStaffContext,
  syncStaffSessionCookies,
  TINY_PNG_BUFFER,
  type ErrorGuard,
} from './helpers';

test.describe.serial('Admin, RBAC, Settings, eKYC, Audit Log, Data Transfer, Health, Help & Profile', () => {
  let context: BrowserContext;
  let page: Page;
  let guard: ErrorGuard;

  test.beforeAll(async ({ browser }) => {
    const session = await openAuthenticatedStaffContext(browser, '/rbac');
    context = session.context;
    page = session.page;
    guard = attachErrorGuards(page);
  });

  test.afterAll(async () => {
    guard?.detach();
    if (page) {
      await syncStaffSessionCookies(page);
    }
    await context?.close();
  });

  test('RBAC roles & permissions, users & page access policy editor preview', async () => {
    await expect(page.getByRole('heading', { level: 1, name: 'Roles & Permissions' })).toBeVisible();
    await expect(page.getByPlaceholder('Search roles…')).toBeVisible();

    await page.getByRole('button', { name: /^Users\s+\d+$/i }).click();
    await page.getByPlaceholder(/Search users/i).fill('frontdesk_amy');
    await expect(page.getByText('frontdesk_amy').first()).toBeVisible();

    await page.getByRole('button', { name: /^Page access\b/i }).click();
    const bookingsRow = page.getByTestId('page-access-row-bookings');
    await expect(bookingsRow).toBeVisible();
    await bookingsRow.getByRole('button', { name: /Edit access/i }).click();

    const dialog = page.getByRole('dialog');
    await expect(dialog).toBeVisible();
    await expect(dialog.getByTestId('page-access-can-open')).toBeVisible();
    await expect(dialog.getByTestId('page-access-in-menu')).toBeVisible();
    await dialog.getByRole('button', { name: 'Cancel' }).click();
    await expect(dialog).toBeHidden();
    guard.assertNoRuntimeErrors();
  });

  test('settings 7 tabs, PDPA retention dry run & seasonal theme preview', async () => {
    await navigateStaffSpa(page, '/settings');
    await expect(page.getByRole('heading', { level: 1, name: 'Hotel Settings' })).toBeVisible();

    for (const tabName of ['Charges & Tax', 'Reports', 'Guest Policies', 'Code Lists']) {
      await page.getByRole('tab', { name: tabName }).click();
      await expect(page.getByRole('tab', { name: tabName, selected: true })).toBeVisible();
    }

    // Security tab -> PDPA retention dry-run preview
    await page.getByRole('tab', { name: 'Security' }).click();
    await expect(page.getByText('PDPA Data Retention & Purging')).toBeVisible();
    await page.getByRole('button', { name: 'Preview eligible records (Dry run)' }).click();
    await expect(page.getByText(/Dry run:.*eKYC verification\(s\)/i)).toBeVisible();

    // Appearance tab -> session-only seasonal preview + topbar switcher inspect
    await page.getByRole('tab', { name: 'Appearance' }).click();
    const christmasPreview = page
      .locator('[role="group"][aria-label="Seasonal Theme"]')
      .getByRole('button', { name: 'Preview' })
      .first();
    await christmasPreview.click();
    await expect(page.getByTestId('seasonal-preview-banner')).toBeVisible();

    // Exit preview so live state stays Normal
    const exitPreviewBtn = page
      .getByTestId('seasonal-preview-banner')
      .getByRole('button', { name: /Exit|Reset|Normal|Close/i })
      .first();
    if (await exitPreviewBtn.isVisible().catch(() => false)) {
      await exitPreviewBtn.click();
    }

    const themeSwitcher = page.getByRole('button', { name: 'Seasonal theme' });
    await expect(themeSwitcher).toBeVisible();
    await themeSwitcher.click();
    await expect(page.getByRole('menu', { name: 'Seasonal theme' })).toBeVisible();
    await page.keyboard.press('Escape');

    guard.assertNoRuntimeErrors();
  });

  test('eKYC Admin create verification with documents & inspect review dialog', async () => {
    await navigateStaffSpa(page, '/ekyc-admin');
    await expect(page.getByRole('heading', { name: 'eKYC Admin' })).toBeVisible();

    const uniqueId = `E2EPASS${String(Date.now()).slice(-6)}`;
    await page.getByRole('button', { name: 'Create eKYC' }).click();
    const dialog = page.getByRole('dialog');
    await expect(dialog).toBeVisible();

    await dialog.getByPlaceholder('Search by name, email, or phone').fill('Aisha');
    await page.getByRole('option', { name: /Aisha/i }).first().click();

    await dialog.getByLabel(/^Full name/i).fill('Aisha R. E2E');
    await dialog.getByLabel(/^Date of birth/i).fill('1992-05-14');
    await dialog.getByLabel(/^ID number/i).fill(uniqueId);
    await dialog.getByLabel(/^Expiry date/i).fill(futureDateOffset(730));

    const fileInputs = dialog.locator('input[type="file"]');
    // 0: ID front (required), 2: Selfie (required)
    await fileInputs.nth(0).setInputFiles({
      name: 'id-front.png',
      mimeType: 'image/png',
      buffer: TINY_PNG_BUFFER,
    });
    await fileInputs.nth(2).setInputFiles({
      name: 'selfie.png',
      mimeType: 'image/png',
      buffer: TINY_PNG_BUFFER,
    });

    await dialog.getByRole('button', { name: 'Create & approve' }).click();
    await expect(dialog).toBeHidden({ timeout: 20_000 });

    const searchField = page.getByLabel('Search', { exact: true }).first();
    await searchField.fill(uniqueId);
    await expect(page.getByText(new RegExp(uniqueId.slice(-4))).first()).toBeVisible();

    await page.getByRole('button', { name: 'View application' }).first().click();
    const detailDialog = page.getByRole('dialog');
    await expect(detailDialog).toBeVisible();
    await expect(detailDialog).toContainText('Aisha R. E2E');
    await page.keyboard.press('Escape');
    guard.assertNoRuntimeErrors();
  });

  test('audit log activity streams, search & event detail expansion', async () => {
    await navigateStaffSpa(page, '/audit-log');
    await expect(page.getByText('Audit Log', { exact: true }).first()).toBeVisible();

    await page.getByRole('button', { name: /Booking Activity/i }).click();
    await page.getByRole('button', { name: /All activity/i }).click();

    const expandRow = page.getByRole('button', { name: 'Show event details' }).first();
    await expect(expandRow).toBeVisible();
    await expandRow.click();
    await expect(page.getByText('Event details').first()).toBeVisible();
    guard.assertNoRuntimeErrors();
  });

  test('data transfer export preview counts & sensitive warning gate', async () => {
    await navigateStaffSpa(page, '/data-transfer');
    await expect(page.getByRole('heading', { name: 'Data Transfer' })).toBeVisible();

    await page.getByRole('button', { name: 'Preview counts' }).first().click();
    await expect(page.getByText(/rows|records|tables/i).first()).toBeVisible();

    // Full export triggers sensitive acknowledgement dialog before step-up
    const downloadButtons = page.getByRole('button', { name: 'Download' });
    if ((await downloadButtons.count()) >= 2) {
      await downloadButtons.nth(1).click();
      const sensitiveDialog = page.getByRole('dialog');
      await expect(sensitiveDialog).toBeVisible();
      await expect(sensitiveDialog).toContainText(/confidential data/i);
      await sensitiveDialog.getByRole('button', { name: 'Cancel' }).click();
      await expect(sensitiveDialog).toBeHidden();
    }

    await page.getByRole('button', { name: 'History', exact: true }).click();
    await page.getByRole('button', { name: 'Import', exact: true }).click();
    guard.assertNoRuntimeErrors();
  });

  test('system health, jobs, help center, profile & topbar language switcher', async () => {
    await navigateStaffSpa(page, '/system-health');
    await expect(page.getByRole('heading', { name: 'System Health' })).toBeVisible();
    await expect(page.getByText('Connected').first()).toBeVisible();

    await navigateStaffSpa(page, '/jobs');
    await expect(page.getByRole('heading', { name: 'Jobs' })).toBeVisible();
    await expect(page.getByText(/Night Audit|Email Delivery Worker/i).first()).toBeVisible();

    await navigateStaffSpa(page, '/help');
    await expect(page.getByRole('heading', { level: 1, name: 'How can we help?' })).toBeVisible();
    await page.goto('/help/sign-in-and-security');
    await syncStaffSessionCookies(page);
    await expect(page.getByText('Was this helpful?')).toBeVisible();

    await page.goto('/profile');
    await syncStaffSessionCookies(page);
    await expect(page.getByText('Signed-in devices')).toBeVisible();

    // Language switcher round-trip (en -> ms -> en)
    await page.getByRole('button', { name: 'Language: English' }).click();
    await page.getByRole('menuitem', { name: 'Bahasa Melayu' }).click();
    await expect(page.getByRole('button', { name: /Bahasa Melayu/i })).toBeVisible();

    await page.getByRole('button', { name: /Bahasa Melayu/i }).click();
    await page.getByRole('menuitem', { name: 'English' }).click();
    await expect(page.getByRole('button', { name: 'Language: English' })).toBeVisible();

    guard.assertNoRuntimeErrors();
  });
});
