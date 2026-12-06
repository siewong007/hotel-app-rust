import { expect, test, type BrowserContext, type Page } from '@playwright/test';
import {
  attachErrorGuards,
  futureDateOffset,
  navigateStaffSpa,
  openAuthenticatedStaffContext,
  syncStaffSessionCookies,
  type ErrorGuard,
} from './helpers';

test.describe.serial('Bookings list, UI reservation, detail drawer & timeline', () => {
  let context: BrowserContext;
  let page: Page;
  let guard: ErrorGuard;

  test.beforeAll(async ({ browser }) => {
    const session = await openAuthenticatedStaffContext(browser, '/bookings');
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

  test('bookings search, filter chips, row detail drawer & quick edit', async () => {
    await expect(page.getByRole('heading', { level: 1, name: 'Bookings' })).toBeVisible();

    const searchInput = page.getByPlaceholder('Search booking, guest, invoice, or room number...');
    await expect(searchInput).toBeVisible();
    await searchInput.fill('B-STG-1001');
    await expect(page.getByRole('heading', { name: 'Aisha R.' }).first()).toBeVisible();

    // Clear search and exercise status filter chips
    await page.getByRole('button', { name: 'Clear search' }).click();
    await page.getByRole('button', { name: /^In House/i }).click();
    await page.getByRole('button', { name: /^All/i }).first().click();

    // Open row detail drawer on B-STG-1001
    await searchInput.fill('B-STG-1001');
    await page.getByRole('heading', { name: 'Aisha R.' }).first().click();

    const drawer = page.getByRole('dialog').filter({ has: page.getByTestId('booking-details-scroll') });
    await expect(drawer).toBeVisible();
    await expect(drawer).toContainText(/Stay|Charges/i);

    const remarksInput = drawer.getByLabel('Notes / Remarks');
    if (await remarksInput.isVisible().catch(() => false)) {
      const original = await remarksInput.inputValue();
      await remarksInput.fill(`${original ? `${original} ` : ''}[E2E note]`.trim());
      await drawer.getByRole('button', { name: 'Save changes' }).click();
      await expect(drawer.getByRole('button', { name: 'Save changes' })).toBeEnabled();
      // Restore original note
      await remarksInput.fill(original);
      await drawer.getByRole('button', { name: 'Save changes' }).click();
    }

    await drawer.getByRole('button', { name: 'Close details' }).click();
    await expect(drawer).toBeHidden();
    await page.getByRole('button', { name: 'Clear search' }).click();
    guard.assertNoRuntimeErrors();
  });

  test('UI create future reservation via UnifiedBookingModal and void cleanup', async () => {
    const checkIn = futureDateOffset(150);
    const checkOut = futureDateOffset(152);
    const uniqueNote = `E2E UI booking ${Date.now()}`;

    await page.getByRole('main').getByRole('button', { name: 'New booking' }).click();
    const dialog = page.getByRole('dialog');
    await expect(dialog).toBeVisible();

    await dialog.getByRole('button', { name: /^Reservation\b/i }).click();
    await dialog.getByRole('button', { name: /Walk-in/i }).click();

    const dateInputs = dialog.locator('input[type="date"]');
    await dateInputs.nth(0).fill(checkIn);
    await dateInputs.nth(1).fill(checkOut);

    const roomInput = dialog.getByPlaceholder(/Select one or more rooms|Pick rooms/i);
    await roomInput.click();
    const firstRoomOpt = page.getByRole('option').first();
    await expect(firstRoomOpt).toBeVisible();
    await firstRoomOpt.click();

    // Select an existing seeded guest (do not press Escape inside MUI Dialog)
    await dialog.getByRole('button', { name: 'Select Existing Guest' }).click();
    const guestInput = dialog.getByPlaceholder('Search by name or email');
    await guestInput.click();
    await guestInput.fill('Aisha');
    const aishaOption = page.getByRole('option', { name: /Aisha/i }).first();
    await expect(aishaOption).toBeVisible();
    await aishaOption.click();

    const notesBox = dialog.getByPlaceholder(/requests|notes/i).first();
    if (await notesBox.isVisible().catch(() => false)) {
      await notesBox.fill(uniqueNote);
    }

    const createResPromise = page.waitForResponse(
      (res) => new URL(res.url()).pathname === '/api/bookings' && res.request().method() === 'POST',
    );
    await dialog.getByRole('button', { name: /Create reservation/i }).click();
    const createRes = await createResPromise;
    expect(createRes.status()).toBeLessThan(300);
    const created = (await createRes.json()) as { id: number; booking_number?: string };
    await expect(dialog).toBeHidden({ timeout: 15_000 });

    // Clean up by voiding the created reservation on its detail page
    await page.goto(`/bookings/${created.id}`);
    await syncStaffSessionCookies(page);
    await expect(page.getByRole('main')).toBeVisible();

    const voidBtn = page.getByRole('button', { name: 'Void', exact: true });
    await expect(voidBtn).toBeVisible();
    await voidBtn.click();

    const voidDialog = page.getByRole('dialog');
    await expect(voidDialog).toBeVisible();
    await voidDialog.getByLabel(/Void Reason/i).fill('E2E cleanup');
    await voidDialog.getByRole('button', { name: 'Void Booking' }).click();
    await expect(voidDialog).toBeHidden();

    guard.assertNoRuntimeErrors();
  });

  test('reservation timeline window & navigation controls', async () => {
    await navigateStaffSpa(page, '/timeline');
    await expect(page.getByRole('main').getByText('Reservation Timeline', { exact: true })).toBeVisible();

    const daysSelect = page.getByRole('combobox', { name: 'Days to display' }).or(
      page.getByLabel('Days to display'),
    ).first();
    await daysSelect.click();
    await page.getByRole('option', { name: '14 Days' }).click();

    await page.getByRole('button', { name: '›' }).click();
    await page.getByRole('button', { name: 'Today', exact: true }).click();
    guard.assertNoRuntimeErrors();
  });
});
