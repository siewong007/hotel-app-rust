import { expect, test, type BrowserContext, type Page } from '@playwright/test';
import {
  attachErrorGuards,
  navigateStaffSpa,
  openAuthenticatedStaffContext,
  syncStaffSessionCookies,
  type ErrorGuard,
} from './helpers';

test.describe.serial('Finance: Company Ledger, Payment Approvals, Night Audit & Complimentary', () => {
  let context: BrowserContext;
  let page: Page;
  let guard: ErrorGuard;

  test.beforeAll(async ({ browser }) => {
    const session = await openAuthenticatedStaffContext(browser, '/company-ledger');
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

  test('company ledger filtering, manual entry creation & full settlement', async () => {
    await expect(page.getByRole('heading', { level: 1, name: 'Company Ledger' })).toBeVisible();
    await page.getByText('TechCorp Solutions Sdn Bhd').first().click();

    await page.getByRole('tab', { name: 'Company info' }).click();
    await page.getByRole('tab', { name: 'Ledger entries' }).click();
    await page.getByRole('button', { name: 'Outstanding', exact: true }).click();
    await page.getByRole('button', { name: 'All', exact: true }).click();

    const uniqueDesc = `E2E Catering ${Date.now()}`;
    await page.getByRole('button', { name: 'Create', exact: true }).click();
    await page.getByRole('menuitem', { name: 'New Ledger Entry' }).click();

    const createDialog = page.getByRole('dialog');
    await expect(createDialog).toBeVisible();
    await createDialog.getByPlaceholder('Type to search or add new company').fill('TechCorp Solutions Sdn Bhd');
    const techCorpOpt = page.getByRole('option', { name: /TechCorp Solutions/i }).first();
    if (await techCorpOpt.isVisible().catch(() => false)) {
      await techCorpOpt.click();
    }
    await createDialog.getByLabel(/^Description/i).fill(uniqueDesc);
    await createDialog.getByLabel(/^Amount/i).fill('150.00');
    await createDialog.getByRole('button', { name: 'Create Entry' }).click();
    await expect(createDialog).toBeHidden();

    // Settle the newly created entry via its Record Payment icon button
    const entrySearch = page.getByPlaceholder('Search ledger #, description, or invoice no...');
    await entrySearch.fill(uniqueDesc);
    const entryRow = page.getByRole('row').filter({ hasText: uniqueDesc }).first();
    await expect(entryRow).toBeVisible();
    await entryRow.getByRole('button', { name: 'Record Payment' }).click();

    const payDialog = page.getByRole('dialog');
    await expect(payDialog).toBeVisible();
    const fullChip = payDialog.getByRole('button', { name: /^Full/i });
    if (await fullChip.isVisible().catch(() => false)) {
      await fullChip.click();
    } else {
      await payDialog.getByLabel(/Payment Amount/i).fill('150.00');
    }
    await payDialog.getByRole('button', { name: 'Record Payment' }).click();
    await expect(payDialog).toBeHidden();

    guard.assertNoRuntimeErrors();
  });

  test('payment approvals queue, PayPal conflict alert, dialog inspect & history tab', async () => {
    await navigateStaffSpa(page, '/payment-approvals');
    await expect(page.getByRole('heading', { level: 1, name: 'Payment Approvals' })).toBeVisible();

    await expect(page.getByText(/PayPal payment conflict/i)).toBeVisible();
    await expect(page.getByText('B-STG-1011').first()).toBeVisible();

    // Inspect Approve dialog non-destructively
    await page.getByRole('button', { name: 'Approve', exact: true }).first().click();
    const dialog = page.getByRole('dialog');
    await expect(dialog).toBeVisible();
    await dialog.getByRole('button', { name: 'Cancel' }).click();
    await expect(dialog).toBeHidden();

    await page.getByRole('tab', { name: 'Approval history' }).click();
    await expect(page.getByRole('tab', { name: 'Approval history', selected: true })).toBeVisible();
    await expect(page.getByRole('table').or(page.getByText(/No approval history/i)).first()).toBeVisible();
    guard.assertNoRuntimeErrors();
  });

  test('night audit preview & historical audit journal drill-down', async () => {
    await navigateStaffSpa(page, '/night-audit');
    await expect(page.getByRole('heading', { level: 1, name: 'Night Audit' })).toBeVisible();

    await expect(page.getByText('Bookings to Post')).toBeVisible();
    await expect(page.getByText('Estimated Revenue')).toBeVisible();

    await page.getByRole('tab', { name: 'Audit History' }).click();
    await expect(page.getByText(/audits? found|audit\(s\) found/i)).toBeVisible();

    const expandBtn = page.getByRole('button', { name: 'Expand audit details' }).first();
    await expect(expandBtn).toBeVisible();
    await expandBtn.click();

    await expect(page.getByText('Journal Entries').first()).toBeVisible();
    await expect(page.getByText('Guest Ledger').first()).toBeVisible();
    guard.assertNoRuntimeErrors();
  });

  test('complimentary stays & guest credit allocation + cleanup', async () => {
    await navigateStaffSpa(page, '/complimentary');
    await expect(page.getByRole('heading', { level: 1, name: 'Complimentary Management' })).toBeVisible();
    await expect(page.getByText('Total Nights Given')).toBeVisible();

    await page.getByRole('tab', { name: /Guest Credits/i }).click();
    await expect(page.getByText('Guest Complimentary Credits by Room Type')).toBeVisible();

    await page.getByRole('button', { name: 'Add Credits' }).click();
    const addDialog = page.getByRole('dialog');
    await expect(addDialog).toBeVisible();

    const guestField = addDialog.getByLabel(/Select Guest/i);
    await guestField.fill('Marcus');
    await page.getByRole('option', { name: /Marcus/i }).first().click();

    await addDialog.getByRole('combobox').nth(1).click();
    await page.getByRole('option', { name: /Standard|Economy/i }).first().click();
    await addDialog.getByLabel(/Number of Nights/i).fill('1');
    await addDialog.getByLabel('Reason').fill('E2E credit test');
    await addDialog.getByRole('button', { name: 'Add Credits' }).click();
    await expect(addDialog).toBeHidden();

    // Delete the newly created credit for Marcus to keep seeded state clean
    const marcusRow = page.getByRole('row').filter({ hasText: 'Marcus' }).first();
    await expect(marcusRow).toBeVisible();
    await marcusRow.getByRole('button', { name: 'Delete credits' }).click();
    const deleteDialog = page.getByRole('dialog');
    await expect(deleteDialog).toBeVisible();
    await deleteDialog.getByRole('button', { name: 'Delete Credits' }).click();
    await expect(deleteDialog).toBeHidden();

    guard.assertNoRuntimeErrors();
  });
});
