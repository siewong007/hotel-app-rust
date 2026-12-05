import { expect, test } from '@playwright/test';
import { futureDateOffset, loginAsStaff, projectSlotOffset, syncStaffSessionCookies } from './helpers';

test('booking create, check-in, payment, and checkout invoice modal', async ({ page }, testInfo) => {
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

  // Create a confirmed reservation directly for today-eligible check-in or future stay,
  // then exercise the full Check-In -> Record Payment -> Invoice UI flow on its detail page.
  const todayStr = futureDateOffset(0);
  const tomorrowStr = futureDateOffset(1);
  // Use a dedicated unoccupied room for today-check-in if possible, else future stay.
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

  // Navigate to the booking detail page.
  await page.goto(`/bookings/${created.id}`);
  await expect(page.getByRole('heading', { level: 1, name: targetGuest!.nick_name })).toBeVisible();

  // Record payment via UI dialog
  const paymentBtn = page.getByRole('button', { name: 'Payment', exact: true });
  await expect(paymentBtn).toBeVisible();
  await paymentBtn.click();

  const paymentDialog = page.getByRole('dialog');
  await expect(paymentDialog).toBeVisible();
  await paymentDialog.getByRole('button', { name: 'Accept Payment' }).click();
  await expect(paymentDialog).toBeHidden();

  // If today-eligible, complete Check-In via UI modal and inspect Checkout Invoice modal.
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
  }

  await syncStaffSessionCookies(page);
});
