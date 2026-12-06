import { expect, test, type BrowserContext, type Page } from '@playwright/test';
import {
  attachErrorGuards,
  navigateStaffSpa,
  openAuthenticatedStaffContext,
  syncStaffSessionCookies,
  type ErrorGuard,
} from './helpers';

test.describe.serial('Support inbox workflow & Notifications hub', () => {
  let context: BrowserContext;
  let page: Page;
  let guard: ErrorGuard;

  test.beforeAll(async ({ browser }) => {
    const session = await openAuthenticatedStaffContext(browser, '/guest-relations/guests/801001');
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

  test('support conversation create, claim, internal note, guest reply, resolve & reopen', async () => {
    const ts = Date.now();
    const subject = `E2E Support ${ts}`;
    const firstMessage = `Initial E2E support message ${ts}`;
    await expect(page.getByRole('main')).toContainText(/Aisha/i);

    await page.getByRole('button', { name: 'Open support' }).click();
    const openDialog = page.getByRole('dialog');
    await expect(openDialog).toBeVisible();
    await openDialog.getByLabel('Subject').fill(subject);
    await openDialog.getByLabel('First message').fill(firstMessage);
    await openDialog.getByRole('button', { name: 'Open conversation' }).click();
    await expect(openDialog).toBeHidden();

    await navigateStaffSpa(page, '/support');
    await expect(page.getByRole('heading', { name: 'Guest support' })).toBeVisible();

    const searchInput = page.getByPlaceholder('Guest, booking, or conversation number');
    await searchInput.fill('Aisha');
    await page.getByRole('tab', { name: 'Unassigned' }).click();

    await expect(page.getByText(firstMessage).first()).toBeVisible();
    await page.getByText(firstMessage).first().click();

    const claimBtn = page.getByRole('button', { name: 'Claim', exact: true });
    if (await claimBtn.isVisible().catch(() => false)) {
      await claimBtn.click();
    }

    // Internal note
    await page.getByRole('tab', { name: 'Internal note' }).click();
    await page.getByPlaceholder('Add private context for the next staff member…').fill('E2E internal note');
    await page.getByRole('button', { name: 'Add internal note' }).click();
    await expect(page.getByText('E2E internal note')).toBeVisible();

    // Reply to guest
    await page.getByRole('tab', { name: 'Reply to guest' }).click();
    await page.getByPlaceholder('Write a response the guest will see…').fill('E2E staff reply');
    await page.getByRole('button', { name: 'Send reply' }).click();
    await expect(page.getByText('E2E staff reply')).toBeVisible();

    // Resolve and reopen
    await page.getByRole('button', { name: 'Resolve', exact: true }).click();
    const resolveDialog = page.getByRole('dialog');
    await expect(resolveDialog).toBeVisible();
    await resolveDialog.getByRole('textbox', { name: 'Resolution code' }).fill('request_completed');
    await resolveDialog.getByLabel(/Resolution summary/i).fill('Resolved during E2E test');
    await resolveDialog.getByRole('button', { name: 'Resolve', exact: true }).click();
    await expect(resolveDialog).toBeHidden();

    const reopenBtn = page.getByRole('button', { name: 'Reopen', exact: true });
    await expect(reopenBtn).toBeVisible();
    await reopenBtn.click();
    const reopenDialog = page.getByRole('dialog');
    await expect(reopenDialog).toBeVisible();
    await reopenDialog.getByRole('button', { name: 'Reopen', exact: true }).click();
    await expect(reopenDialog).toBeHidden();
    await expect(page.getByRole('button', { name: 'Resolve', exact: true })).toBeVisible();
    guard.assertNoRuntimeErrors();
  });

  test('notifications Action Inbox filters, mark as read & Guest Deliveries tab', async () => {
    await navigateStaffSpa(page, '/notifications');
    await expect(page.getByRole('tab', { name: 'Action Inbox' })).toBeVisible();

    await page.getByRole('button', { name: 'All', exact: true }).first().click();
    const searchAlerts = page.getByPlaceholder('Search alerts…');
    await searchAlerts.fill('B-STG');
    await expect(page.getByText(/B-STG/i).first()).toBeVisible();

    const markReadBtn = page.getByRole('button', { name: 'Mark as read' }).first();
    if (await markReadBtn.isVisible().catch(() => false)) {
      await markReadBtn.click();
    }

    await page.getByRole('tab', { name: 'Guest Deliveries' }).click();
    await expect(page.getByRole('heading', { name: 'Guest Deliveries' })).toBeVisible();
    await page.getByRole('tab', { name: 'Transactional' }).click();
    await page.getByRole('tab', { name: 'Marketing' }).click();
    await page.getByRole('tab', { name: 'All' }).click();

    guard.assertNoRuntimeErrors();
  });
});
