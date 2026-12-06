import { expect, test, type BrowserContext, type Page } from '@playwright/test';
import {
  attachErrorGuards,
  futureDateOffset,
  navigateStaffSpa,
  openAuthenticatedStaffContext,
  syncStaffSessionCookies,
  type ErrorGuard,
} from './helpers';

test.describe.serial('Campaigns, Vouchers, Segments, Communications, Loyalty & Insights', () => {
  let context: BrowserContext;
  let page: Page;
  let guard: ErrorGuard;

  test.beforeAll(async ({ browser }) => {
    const session = await openAuthenticatedStaffContext(browser, '/campaigns');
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

  test('campaigns, performance drawer, draft creation & vouchers tab', async () => {
    await expect(page.getByRole('heading', { level: 1, name: 'Campaigns' })).toBeVisible();
    await expect(page.getByText('Weekend Escape 15%').first()).toBeVisible();

    await page.getByRole('button', { name: 'Live', exact: true }).click();
    await page.getByRole('button', { name: 'All', exact: true }).click();

    // Open performance drawer on seeded promotion
    const weekendRow = page.getByRole('row').filter({ hasText: 'Weekend Escape 15%' }).first();
    await weekendRow.getByRole('button', { name: 'Campaign performance' }).click();
    await expect(page.getByRole('presentation').last()).toBeVisible();
    await page.keyboard.press('Escape');

    // Create a draft promotion
    const suffix = String(Date.now()).slice(-6);
    const dealName = `E2E Deal ${suffix}`;
    await page.getByRole('button', { name: 'Create campaign' }).click();
    const createDialog = page.getByRole('dialog');
    await expect(createDialog).toBeVisible();
    await createDialog.getByLabel(/^Promotion name/i).fill(dealName);
    await createDialog.getByLabel(/^Offer code/i).fill(`E2E${suffix}`);
    await createDialog.getByLabel(/^Discount percentage/i).fill('10');
    await createDialog.getByRole('button', { name: 'Create draft' }).click();
    await expect(createDialog).toBeHidden();

    await page.getByRole('button', { name: 'Draft', exact: true }).click();
    await expect(page.getByText(dealName)).toBeVisible();

    // Vouchers tab
    await page.getByRole('tab', { name: 'Vouchers' }).click();
    await expect(page.getByRole('heading', { level: 1, name: 'Vouchers' })).toBeVisible();
    await page.getByRole('button', { name: 'Available', exact: true }).click();
    await expect(page.getByText(/••••000\d|Window Closed Voucher/i).first()).toBeVisible();

    guard.assertNoRuntimeErrors();
  });

  test('guest segments preview, live rule evaluation & cleanup', async () => {
    await navigateStaffSpa(page, '/segments');
    await expect(page.getByRole('heading', { level: 1, name: 'Guest segments' })).toBeVisible();
    await expect(page.getByText('VIP & High Spenders').first()).toBeVisible();

    await page
      .getByRole('row')
      .filter({ hasText: 'VIP & High Spenders' })
      .getByRole('button', { name: 'Preview' })
      .click();
    const previewDialog = page.getByRole('dialog');
    await expect(previewDialog).toBeVisible();
    await expect(previewDialog).toContainText(/active guests? match|active guest\(s\) match/i);
    await previewDialog.getByRole('button', { name: 'Close' }).click();

    const segName = `E2E Malaysia ${Date.now()}`;
    await page.getByRole('button', { name: 'New segment' }).click();
    const editorDialog = page.getByRole('dialog');
    await expect(editorDialog).toBeVisible();
    await editorDialog.getByLabel(/^Name/i).fill(segName);
    await editorDialog.getByRole('combobox', { name: 'Value' }).click();
    await page.getByRole('option', { name: 'Malaysia' }).or(page.getByRole('option').first()).first().click();
    await editorDialog.getByRole('button', { name: 'Preview members' }).click();
    await expect(editorDialog).toContainText(/active guests? match|active guest\(s\) match/i);
    await editorDialog.getByRole('button', { name: 'Save', exact: true }).click();
    await expect(editorDialog).toBeHidden();

    const segRow = page.getByRole('row').filter({ hasText: segName }).first();
    await expect(segRow).toBeVisible();
    await segRow.getByRole('button', { name: 'Delete' }).click();
    const confirmDelete = page.getByRole('dialog');
    if (await confirmDelete.isVisible().catch(() => false)) {
      await confirmDelete.getByRole('button', { name: 'Delete', exact: true }).click();
      await expect(confirmDelete).toBeHidden();
    }
    guard.assertNoRuntimeErrors();
  });

  test('communications campaigns, Template Studio preview & suppressions', async () => {
    await navigateStaffSpa(page, '/communications');
    await expect(page.getByRole('heading', { level: 1, name: 'Communications' })).toBeVisible();

    const launchRow = page.getByRole('row').filter({ hasText: 'Weekend Escape Launch' }).first();
    await expect(launchRow).toBeVisible();
    await launchRow.getByRole('button', { name: 'Preview' }).click();
    const previewDialog = page.getByRole('dialog');
    await expect(previewDialog).toBeVisible();
    await previewDialog.getByRole('button', { name: 'Close' }).click();

    await launchRow.getByRole('button', { name: 'Deliveries' }).click();
    const deliveriesDialog = page.getByRole('dialog');
    await expect(deliveriesDialog).toBeVisible();
    await deliveriesDialog.getByRole('button', { name: 'Close' }).click();

    // Templates tab (Template Studio)
    await page.getByRole('tab', { name: 'Templates' }).click();
    await expect(page.getByText('Transactional email templates')).toBeVisible();
    await page.getByRole('combobox', { name: 'Language' }).click();
    await page.getByRole('option', { name: /Bahasa Melayu|ms/i }).click();
    await page.getByRole('combobox', { name: 'Language' }).click();
    await page.getByRole('option', { name: /English|en/i }).click();

    const bookingConfRow = page.getByRole('row').filter({ hasText: 'Booking Confirmation' }).first();
    await bookingConfRow.getByRole('button', { name: 'Edit' }).click();
    const tplDialog = page.getByRole('dialog');
    await expect(tplDialog).toBeVisible();
    await tplDialog.getByRole('button', { name: 'Render preview' }).click();
    await expect(tplDialog.locator('iframe')).toBeVisible();
    await tplDialog.getByRole('button', { name: 'Close' }).click();

    // Suppressions tab
    await page.getByRole('tab', { name: 'Suppressions' }).click();
    await expect(page.getByText('daniel.leigh@staging.hotel-app.test')).toBeVisible();
    guard.assertNoRuntimeErrors();
  });

  test('loyalty admin overview, members detail, rewards, redemptions & rules', async () => {
    await navigateStaffSpa(page, '/loyalty');
    await expect(page.getByRole('heading', { level: 1, name: 'Loyalty' })).toBeVisible();
    await expect(page.getByText('Total members')).toBeVisible();

    await page.getByRole('tab', { name: 'Members' }).click();
    await page.getByRole('textbox', { name: 'Search name, email or member #' }).fill('LM-STG-0001');
    await page.getByText('LM-STG-0001').first().click();
    const memberDialog = page.getByRole('dialog');
    await expect(memberDialog).toBeVisible();
    await expect(memberDialog).toContainText('Member details');
    await memberDialog.getByRole('button', { name: 'Close' }).click();

    await page.getByRole('tab', { name: 'Rewards' }).click();
    await expect(page.getByText('Free Night').first()).toBeVisible();

    await page.getByRole('tab', { name: 'Redemptions' }).click();
    await expect(page.getByText('LM-STG-0003').first()).toBeVisible();

    await page.getByRole('tab', { name: 'Rules' }).click();
    await expect(page.getByText('Program rules')).toBeVisible();
    guard.assertNoRuntimeErrors();
  });

  test('insights report catalog execution for Revenue & Daily Operations', async () => {
    await navigateStaffSpa(page, '/insights');
    for (const category of ['Operations', 'Financial', 'Analytics', 'Accounting']) {
      await expect(page.getByText(category, { exact: true }).first()).toBeVisible();
    }

    await page.getByRole('main').getByText('Revenue', { exact: true }).first().click();
    await expect(page.getByRole('button', { name: '← All reports' })).toBeVisible();
    await page.getByLabel('Start date').fill(futureDateOffset(-30));
    await page.getByLabel('End date').fill(futureDateOffset(0));
    await page.getByRole('button', { name: 'Run report' }).click();
    await expect(page.getByRole('button', { name: 'Print report' })).toBeVisible();

    await page.getByRole('button', { name: '← All reports' }).click();
    await page.getByRole('main').getByText('Daily Operations', { exact: true }).first().click();
    await page.getByRole('button', { name: 'Run report' }).click();
    await expect(page.getByRole('button', { name: 'Print report' })).toBeVisible();

    guard.assertNoRuntimeErrors();
  });
});
