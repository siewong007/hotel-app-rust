import { expect, test, type BrowserContext, type Page } from '@playwright/test';
import {
  attachErrorGuards,
  navigateStaffSpa,
  openAuthenticatedStaffContext,
  syncStaffSessionCookies,
  type ErrorGuard,
} from './helpers';

test.describe.serial('Room management, room config bulk preview, housekeeping & maintenance', () => {
  let context: BrowserContext;
  let page: Page;
  let guard: ErrorGuard;

  test.beforeAll(async ({ browser }) => {
    const session = await openAuthenticatedStaffContext(browser, '/room-management');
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

  test('room management status update to dirty and restore via mark clean', async () => {
    await expect(page.getByRole('main')).toContainText(/Room|Standard|Deluxe/i);

    await page.getByRole('button', { name: /^Vacant\b/i }).click();
    const vacantCardAction = page.getByRole('button', { name: /Vacant — open actions/i }).first();
    await expect(vacantCardAction).toBeVisible();

    const ariaLabel = (await vacantCardAction.getAttribute('aria-label')) ?? '';
    const roomMatch = ariaLabel.match(/^Room\s+([^,]+),/);
    const roomNumber = roomMatch?.[1] ?? '';
    expect(roomNumber.length).toBeGreaterThan(0);

    await vacantCardAction.click();
    await page.getByRole('menuitem', { name: /Update status \/ block/i }).click();

    const dialog = page.getByRole('dialog');
    await expect(dialog).toBeVisible();
    await dialog.getByLabel(/New status/i).click();
    await page.getByRole('option', { name: /Dirty/i }).click();
    await dialog.getByLabel(/Notes/i).fill('E2E status transition check');
    await dialog.getByRole('button', { name: 'Update Status' }).click();
    await expect(dialog).toBeHidden();

    // Switch filter to Dirty and restore room back to available/clean
    await page.getByRole('button', { name: /^Dirty\b/i }).click();
    const dirtyCard = page.getByRole('button', { name: new RegExp(`^Room ${roomNumber},`) }).first();
    await expect(dirtyCard).toBeVisible();
    const markAvailBtn = dirtyCard.getByRole('button', { name: 'Mark available' });
    if (await markAvailBtn.isVisible().catch(() => false)) {
      await markAvailBtn.click();
    } else {
      await dirtyCard.click();
      await page.getByRole('menuitem', { name: /Mark clean/i }).click();
    }

    await page.getByRole('button', { name: /^All\b/i }).first().click();
    guard.assertNoRuntimeErrors();
  });

  test('room configuration view toggle and bulk price preview wizard', async () => {
    await navigateStaffSpa(page, '/room-config');
    await expect(page.getByRole('button', { name: 'Bulk update prices' })).toBeVisible();

    await page.getByRole('tab', { name: 'Rooms', exact: true }).click();
    await page.getByRole('button', { name: 'By floor' }).click();
    await page.getByRole('button', { name: 'By type' }).click();

    await page.getByRole('button', { name: 'Bulk update prices' }).click();
    const dialog = page.getByRole('dialog');
    await expect(dialog).toBeVisible();
    await expect(dialog).toContainText('Bulk update room prices');

    await dialog.getByLabel('Value').fill('5');
    await dialog.getByRole('button', { name: 'Next' }).click();

    await expect(dialog.getByRole('table', { name: 'Preview' })).toBeVisible();
    await dialog.getByRole('button', { name: 'Back' }).click();
    await dialog.getByRole('button', { name: 'Cancel' }).click();
    await expect(dialog).toBeHidden();
    guard.assertNoRuntimeErrors();
  });

  test('housekeeping task creation, start, edit, void & maintenance ticket creation', async () => {
    await navigateStaffSpa(page, '/housekeeping');
    await expect(page.getByRole('heading', { level: 1, name: 'Housekeeping' })).toBeVisible();

    const uniqueNote = `E2E HK ${Date.now()}`;
    await page.getByRole('button', { name: 'New task' }).click();
    const newTaskDialog = page.getByRole('dialog');
    await expect(newTaskDialog).toBeVisible();

    await newTaskDialog.getByLabel('Room').click();
    const firstRoomOpt = page.getByRole('option').first();
    const hkRoomLabel = (await firstRoomOpt.textContent()) ?? '';
    const hkRoomNumber = hkRoomLabel.match(/\d+/)?.[0] ?? '';
    await firstRoomOpt.click();
    await newTaskDialog.getByLabel('Notes').fill(uniqueNote);
    await newTaskDialog.getByRole('button', { name: 'Create task' }).click();
    await expect(newTaskDialog).toBeHidden();

    // Switch to Tasks tab and walk lifecycle (Start -> Edit -> Void)
    await page.getByRole('tab', { name: 'Tasks' }).click();
    const searchTasks = page.getByRole('textbox', { name: 'Search tasks' }).or(
      page.getByLabel('Search tasks'),
    ).first();
    if (hkRoomNumber) {
      await searchTasks.fill(hkRoomNumber);
    }

    const taskTable = page.getByRole('table', { name: 'Housekeeping tasks' });
    const taskRow = taskTable
      .getByRole('row')
      .filter({ has: page.getByRole('button', { name: `Room ${hkRoomNumber} details` }) })
      .first();
    await expect(taskRow).toBeVisible();

    await taskRow.getByRole('button', { name: /^Start/i }).first().click();
    await taskRow.getByRole('button', { name: /^Edit task for room/i }).first().click();
    const editDialog = page.getByRole('dialog');
    await expect(editDialog).toBeVisible();
    await expect(editDialog.getByLabel('Notes')).toHaveValue(uniqueNote);
    await editDialog.getByLabel('Notes').fill(`${uniqueNote} edited`);
    await editDialog.getByRole('button', { name: 'Save changes' }).click();
    await expect(editDialog).toBeHidden();

    await taskRow.getByRole('button', { name: /^Void task for room/i }).first().click();
    const voidConfirm = page.getByRole('dialog');
    await expect(voidConfirm).toBeVisible();
    await voidConfirm.getByRole('button', { name: 'Void task' }).click();
    await expect(voidConfirm).toBeHidden();

    // Switch to Maintenance tab and create a ticket
    await page.getByRole('tab', { name: 'Maintenance' }).click();
    await expect(page.getByRole('table', { name: 'Maintenance tickets' })).toBeVisible();

    const ticketTitle = `E2E AC filter ${Date.now()}`;
    await page.getByRole('button', { name: 'New ticket' }).click();
    const ticketDialog = page.getByRole('dialog');
    await expect(ticketDialog).toBeVisible();
    await ticketDialog.getByLabel('Title').fill(ticketTitle);
    await ticketDialog.getByRole('button', { name: 'Create ticket' }).click();
    await expect(ticketDialog).toBeHidden();

    await expect(page.getByRole('table', { name: 'Maintenance tickets' })).toContainText(ticketTitle);
    guard.assertNoRuntimeErrors();
  });
});
