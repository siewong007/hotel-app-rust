import { expect, test, type BrowserContext, type Page } from '@playwright/test';
import {
  attachErrorGuards,
  navigateStaffSpa,
  openAuthenticatedStaffContext,
  syncStaffSessionCookies,
  type ErrorGuard,
} from './helpers';

test.describe.serial('Revenue overview, Rates, Channels & Online Inventory', () => {
  let context: BrowserContext;
  let page: Page;
  let guard: ErrorGuard;

  test.beforeAll(async ({ browser }) => {
    const session = await openAuthenticatedStaffContext(browser, '/revenue');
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

  test('revenue overview KPI cards, charts & channel mix filter', async () => {
    await expect(page.getByRole('heading', { level: 1, name: 'Revenue Overview' })).toBeVisible();

    for (const label of [
      'Room Revenue',
      'Occupancy',
      'ADR',
      'RevPAR',
      'Avg Stay',
      'Bookings Created',
      'Direct Share',
    ]) {
      await expect(page.getByText(label, { exact: true }).first()).toBeVisible();
    }

    await expect(page.getByText('Occupancy & room nights')).toBeVisible();
    await expect(page.getByText('Channel contribution', { exact: true })).toBeVisible();

    // Change room type filter and reset back
    const roomTypeFilter = page.getByRole('combobox', { name: 'Room type' });
    await roomTypeFilter.click();
    await page.getByRole('option').nth(1).click();
    await expect(page.getByText('Room Revenue')).toBeVisible();
    await roomTypeFilter.click();
    await page.getByRole('option', { name: 'All room types' }).click();

    guard.assertNoRuntimeErrors();
  });

  test('rates calendar popover & rate plan CRUD lifecycle', async () => {
    await navigateStaffSpa(page, '/rates');
    await expect(page.getByRole('heading', { level: 1, name: 'Rates' })).toBeVisible();

    const grid = page.getByRole('grid', { name: /Rate calendar/i });
    await expect(grid).toBeVisible();

    const firstCellBtn = grid.getByRole('button').first();
    await expect(firstCellBtn).toBeVisible();
    await firstCellBtn.click();
    await expect(page.getByText(/Effective rate/i)).toBeVisible();
    await page.keyboard.press('Escape');

    await page.getByRole('button', { name: 'Next', exact: true }).click();
    await page.getByRole('button', { name: 'Previous', exact: true }).click();

    // Switch to Rate Plans tab and create -> edit -> delete a test plan
    await page.getByRole('tab', { name: 'Rate Plans' }).click();
    await expect(page.getByText('Rack Rate').first()).toBeVisible();

    const uniqueSuffix = String(Date.now()).slice(-5);
    const planName = `E2E Plan ${uniqueSuffix}`;
    const planCode = `E2E${uniqueSuffix}`;

    await page.getByRole('button', { name: 'New plan' }).click();
    const createDialog = page.getByRole('dialog');
    await expect(createDialog).toBeVisible();
    await createDialog.getByLabel(/^Name/i).fill(planName);
    await createDialog.getByLabel(/^Code/i).fill(planCode);
    await createDialog.getByRole('button', { name: 'Create plan' }).click();
    await expect(createDialog).toBeHidden();

    await expect(page.getByText(planName)).toBeVisible();

    // Edit to verify Rate bands editor opens cleanly
    await page.getByRole('button', { name: `Edit ${planName}` }).click();
    const editDialog = page.getByRole('dialog');
    await expect(editDialog).toBeVisible();
    await expect(editDialog).toContainText(/Rate bands/i);
    await editDialog.getByRole('button', { name: 'Save changes' }).click();
    await expect(editDialog).toBeHidden();

    // Delete test plan cleanly
    await page.getByRole('button', { name: `Delete ${planName}` }).click();
    const deleteDialog = page.getByRole('dialog');
    await expect(deleteDialog).toBeVisible();
    await deleteDialog.getByRole('button', { name: 'Delete', exact: true }).click();
    await expect(deleteDialog).toBeHidden();
    await expect(page.getByText(planName)).toBeHidden();

    guard.assertNoRuntimeErrors();
  });

  test('channels list, pricing matrix & channel detail preview', async () => {
    await navigateStaffSpa(page, '/channels');
    await expect(page.getByRole('heading', { level: 1, name: 'Channels' })).toBeVisible();
    await expect(page.getByText('Booking.com').first()).toBeVisible();
    await expect(page.getByText('Corporate Portal').first()).toBeVisible();

    await page.getByRole('tab', { name: 'Pricing matrix' }).click();
    await expect(page.getByText('Resolved selling price per channel for the selected date.')).toBeVisible();

    await page.getByRole('tab', { name: 'Channels' }).click();
    await page.getByRole('row').filter({ hasText: 'Corporate Portal' }).getByRole('button', { name: 'Open channel' }).click();
    await expect(page).toHaveURL(/\/channels\/800701/);
    await expect(page.getByRole('heading', { level: 1, name: 'Corporate Portal' })).toBeVisible();

    await page.getByRole('tab', { name: 'Commission' }).click();
    await page.getByRole('tab', { name: 'Mappings' }).click();
    await page.getByRole('tab', { name: 'Preview' }).click();
    await page.getByRole('combobox', { name: 'Room type' }).click();
    await page.getByRole('option').first().click();
    await page.getByRole('button', { name: 'Preview', exact: true }).click();

    await expect(page.getByText('Selling subtotal')).toBeVisible();
    await expect(page.getByText('Estimated net revenue')).toBeVisible();
    guard.assertNoRuntimeErrors();
  });

  test('online inventory grid navigation, cell staging, review & discard', async () => {
    await navigateStaffSpa(page, '/online-inventory');
    await expect(page.getByRole('heading', { level: 1, name: 'Online availability' })).toBeVisible();

    const grid = page.getByRole('grid', { name: /Online inventory/i });
    await expect(grid).toBeVisible();

    await page.getByRole('button', { name: 'Forward 14 days' }).click();
    await page.getByRole('button', { name: 'Today', exact: true }).click();

    // Double-click first grid cell to stage an override and then discard without mutating DB
    const firstCell = grid.getByRole('gridcell').first();
    await expect(firstCell).toBeVisible();
    await firstCell.dblclick();

    const popover = page.getByRole('presentation').filter({
      has: page.getByRole('switch', { name: 'Bookable online' }),
    });
    await expect(popover).toBeVisible();
    await popover.getByRole('button', { name: 'Increase walk-in hold' }).click();
    await popover.getByRole('button', { name: 'Apply', exact: true }).click();

    const unsavedRegion = page.getByRole('region', { name: 'Unsaved inventory changes' });
    await expect(unsavedRegion).toBeVisible();
    await expect(unsavedRegion).toContainText(/1 cell/i);

    await unsavedRegion.getByRole('button', { name: 'Review & apply' }).click();
    const reviewDialog = page.getByRole('dialog');
    await expect(reviewDialog).toBeVisible();
    await reviewDialog.getByRole('button', { name: 'Cancel' }).click();

    await unsavedRegion.getByRole('button', { name: 'Discard', exact: true }).click();
    const discardConfirm = page.getByRole('dialog');
    if (await discardConfirm.isVisible().catch(() => false)) {
      await discardConfirm.getByRole('button', { name: 'Discard changes' }).click();
    }
    await expect(unsavedRegion).toBeHidden();
    guard.assertNoRuntimeErrors();
  });
});
