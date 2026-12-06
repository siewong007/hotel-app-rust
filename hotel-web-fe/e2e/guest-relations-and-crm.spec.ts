import { expect, test, type BrowserContext, type Page } from '@playwright/test';
import {
  attachErrorGuards,
  futureDateOffset,
  navigateStaffSpa,
  openAuthenticatedStaffContext,
  syncStaffSessionCookies,
  type ErrorGuard,
} from './helpers';

test.describe.serial('Guest relations overview, directory, Guest 360 & follow-up queue', () => {
  let context: BrowserContext;
  let page: Page;
  let guard: ErrorGuard;

  test.beforeAll(async ({ browser }) => {
    const session = await openAuthenticatedStaffContext(browser, '/guest-relations');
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

  test('guest relations overview & directory drawer navigation', async () => {
    await expect(page.getByRole('heading', { level: 1, name: 'Guest Relations' })).toBeVisible();
    await expect(page.getByText('Arrivals today', { exact: true })).toBeVisible();

    await page.getByRole('button', { name: 'Guest directory' }).click();
    await expect(page).toHaveURL(/\/guest-relations\/guests/);
    await expect(page.getByRole('heading', { level: 1, name: 'Guests' })).toBeVisible();

    const searchInput = page.getByPlaceholder(/Search by ID, name, phone/i);
    await searchInput.fill('Aisha');
    await expect(page.getByText(/Aisha/i).first()).toBeVisible();

    // Open GuestDetailDrawer
    await page.getByText(/Aisha/i).first().click();
    const drawer = page.getByRole('dialog').filter({
      has: page.getByRole('button', { name: 'Open guest 360' }),
    });
    await expect(drawer).toBeVisible();
    await drawer.getByRole('button', { name: 'Open guest 360' }).click();
    await expect(page).toHaveURL(/\/guest-relations\/guests\/\d+/);
    guard.assertNoRuntimeErrors();
  });

  test('create new guest via directory dialog', async () => {
    await navigateStaffSpa(page, '/guest-relations/guests');
    const uniqueTag = Date.now();
    const firstName = `E2EGuest${uniqueTag}`;

    await page.getByRole('button', { name: 'Add guest' }).click();
    const dialog = page.getByRole('dialog');
    await expect(dialog).toBeVisible();

    await dialog.getByRole('textbox', { name: 'First Name' }).fill(firstName);
    await dialog.getByRole('textbox', { name: 'Last Name' }).fill('Tester');
    await dialog.getByRole('textbox', { name: 'Email' }).fill(`e2e.crm.${uniqueTag}@example.com`);
    await dialog.getByRole('textbox', { name: 'Phone' }).fill('+60125550199');

    await dialog.getByRole('button', { name: 'Create Guest' }).click();
    await expect(dialog).toBeHidden();

    const searchInput = page.getByPlaceholder(/Search by ID, name, phone/i);
    await searchInput.fill(firstName);
    await expect(page.getByText(new RegExp(firstName))).toBeVisible();
    guard.assertNoRuntimeErrors();
  });

  test('Guest 360 tabs, preferences save/restore, interaction follow-up & follow-up queue', async () => {
    await page.goto('/guest-relations/guests/801001');
    await syncStaffSessionCookies(page);
    await expect(page.getByRole('main')).toContainText(/Aisha/i);

    // Stays tab
    await page.getByRole('tab', { name: 'Stays' }).click();
    await expect(page.getByRole('tabpanel')).toBeVisible();

    // Preferences tab: add & save a preference under Other, then remove & save to clean up
    await page.getByRole('tab', { name: 'Preferences' }).click();
    const addOtherBtn = page.getByRole('button', { name: 'Add row' }).last();
    await addOtherBtn.click();
    const prefPanel = page.getByRole('tabpanel');
    await prefPanel.getByLabel('Key').last().fill('e2e_pref');
    await prefPanel.getByLabel('Value').last().fill('quiet_floor');
    await page.getByRole('button', { name: 'Save Other preferences' }).click();
    await expect(prefPanel.locator('input[value="quiet_floor"]').first()).toBeVisible();

    await page.getByRole('button', { name: 'Remove Other preference row' }).last().click();
    await page.getByRole('button', { name: 'Save Other preferences' }).click();

    // Interactions tab: add a follow-up interaction and mark done on /guest-relations/follow-ups
    const subject = `E2E Follow-Up ${Date.now()}`;
    await page.getByRole('tab', { name: 'Interactions' }).click();
    await page.getByLabel('Subject (optional)').fill(subject);
    await page.getByLabel(/Note content/i).fill('Verify E2E follow-up workflow');
    await page.getByLabel('Follow-up date (optional)').fill(futureDateOffset(0));
    await page.getByRole('tabpanel', { name: 'Interactions' }).getByRole('button', { name: 'Add note', exact: true }).click();
    await expect(page.getByText(subject)).toBeVisible();

    await page.goto('/guest-relations/follow-ups');
    await syncStaffSessionCookies(page);
    await expect(page.getByRole('heading', { level: 1, name: 'Follow-up queue' })).toBeVisible();
    await page.getByRole('button', { name: 'All', exact: true }).click();
    const row = page.getByRole('row').filter({ hasText: subject });
    await expect(row).toBeVisible();
    await row.getByRole('button', { name: 'Mark done' }).click();
    await expect(row).toBeHidden();

    guard.assertNoRuntimeErrors();
  });
});
