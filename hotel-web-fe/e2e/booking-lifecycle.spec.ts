import { expect, test } from '@playwright/test';
import {
  attachErrorGuards,
  futureDateOffset,
  gotoStaffPage,
  loginAsStaff,
  projectSlotOffset,
  syncStaffSessionCookies,
} from './helpers';

test('booking create, payment, check-in, and full checkout invoice flow', async ({ page }, testInfo) => {
  const guard = attachErrorGuards(page);
  const token = await loginAsStaff(page);
  const offset = 120 + projectSlotOffset(testInfo);
  const checkIn = futureDateOffset(offset);
  const checkOut = futureDateOffset(offset + 2);

  // Pick a live available room via authenticated API so desktop and mobile never collide.
  const roomsRes = await page.request.get('/api/rooms', {
    headers: { Authorization: `Bearer ${token}` },
  });
  expect(roomsRes.ok()).toBe(true);
  const rooms = (await roomsRes.json()) as Array<{ id: number; room_number: string; status: string }>;
  const targetRoom = rooms.find((r) => r.status === 'available') ?? rooms[0];
  expect(targetRoom).toBeTruthy();

  const guestsRes = await page.request.get('/api/guests?page=1&page_size=5', {
    headers: { Authorization: `Bearer ${token}` },
  });
  expect(guestsRes.ok()).toBe(true);
  const guestsPayload = (await guestsRes.json()) as { data?: Array<{ id: number; nick_name: string }> };
  const targetGuest = guestsPayload.data?.[0];
  expect(targetGuest).toBeTruthy();

  const todayStr = futureDateOffset(0);
  const tomorrowStr = futureDateOffset(1);
  const freeTodayRoom =
    rooms.find((r) => r.status === 'available' && r.id >= 800305 && r.id <= 800310) ?? targetRoom;
  const useToday = freeTodayRoom.status === 'available';

  const createRes = await page.request.post('/api/bookings', {
    headers: { Authorization: `Bearer ${token}` },
    data: {
      guest_id: targetGuest!.id,
      room_id: useToday ? freeTodayRoom.id : targetRoom.id,
      check_in_date: useToday ? todayStr : checkIn,
      check_out_date: useToday ? tomorrowStr : checkOut,
      adults: 1,
      children: 0,
      source: 'walk_in',
      special_requests: `E2E lifecycle ${testInfo.project.name}`,
    },
  });
  expect(createRes.status(), 'create booking API should succeed').toBeLessThan(300);
  const created = (await createRes.json()) as { id: number; booking_number?: string };
  expect(created.id).toBeGreaterThan(0);

  await gotoStaffPage(page, `/bookings/${created.id}`);
  await expect(page.getByRole('heading', { level: 1, name: targetGuest!.nick_name })).toBeVisible();

  // Record payment via UI dialog
  const paymentBtn = page.getByRole('button', { name: 'Payment', exact: true });
  await expect(paymentBtn).toBeVisible();
  await paymentBtn.click();

  const paymentDialog = page.getByRole('dialog');
  await expect(paymentDialog).toBeVisible();
  await paymentDialog.getByRole('button', { name: 'Accept Payment' }).click();
  await expect(paymentDialog).toBeHidden();

  // Complete Check-In and full 2-step Checkout Invoice flow if today-eligible.
  const checkInBtn = page.getByRole('button', { name: /Early check-in|Check in/i });
  if (await checkInBtn.isVisible()) {
    await checkInBtn.click();
    const checkInDialog = page.getByRole('dialog');
    await expect(checkInDialog).toBeVisible();
    const icField = checkInDialog.getByLabel(/IC \/ Passport/i);
    if (await icField.isVisible() && !(await icField.inputValue())) {
      await icField.fill('900101-13-5544');
    }
    await checkInDialog.getByRole('button', { name: /Check-In Now|Check In/i }).last().click();
    await expect(checkInDialog).toBeHidden();

    const checkOutBtn = page.getByRole('button', { name: 'Check out', exact: true });
    await expect(checkOutBtn).toBeVisible();
    await checkOutBtn.click();

    const invoiceDialog = page.getByRole('dialog');
    await expect(invoiceDialog).toBeVisible();
    await expect(invoiceDialog).toContainText(/Invoice Preview/i);

    const proceedBtn = invoiceDialog.getByRole('button', { name: 'Proceed to Checkout' });
    // Check-in collects a default keycard deposit, which must be resolved before checkout is enabled.
    const refundRadio = invoiceDialog.getByRole('radio', { name: /Refund deposit/i });
    await invoiceDialog.getByText(/Security deposit|Deposit/i).first().waitFor({ state: 'visible', timeout: 5000 }).catch(() => undefined);
    if (await refundRadio.isVisible().catch(() => false)) {
      await refundRadio.click();
      await invoiceDialog.getByRole('button', { name: /^Refund\b/i }).click();
    }

    await expect(proceedBtn).toBeEnabled({ timeout: 15_000 });
    await proceedBtn.click();

    const confirmBtn = invoiceDialog.getByRole('button', { name: 'Confirm Checkout' });
    await expect(confirmBtn).toBeVisible();
    await confirmBtn.click();

    await expect(invoiceDialog).toBeHidden({ timeout: 20_000 });
    await expect(page.getByText(/Checked out/i).first()).toBeVisible();
  }

  await syncStaffSessionCookies(page);
  guard.assertNoRuntimeErrors();
});
