import { expect, test } from '@playwright/test';
import {
  attachErrorGuards,
  futureDateOffset,
  gotoStaffPage,
  loginAsStaff,
  projectSlotOffset,
  syncStaffSessionCookies,
} from './helpers';

test('group booking view and unified group payment', async ({ page }, testInfo) => {
  const guard = attachErrorGuards(page);
  const token = await loginAsStaff(page);
  const offset = 180 + projectSlotOffset(testInfo);
  const checkIn = futureDateOffset(offset);
  const checkOut = futureDateOffset(offset + 2);

  const roomsRes = await page.request.get('/api/rooms', {
    headers: { Authorization: `Bearer ${token}` },
  });
  expect(roomsRes.ok()).toBe(true);
  const allRooms = (await roomsRes.json()) as Array<{ id: number; room_number: string; status: string; is_active?: boolean }>;
  const rooms = allRooms.filter((r) => r.status === 'available' && r.is_active !== false);
  expect(rooms.length).toBeGreaterThanOrEqual(2);

  const guestsRes = await page.request.get('/api/guests?page=1&page_size=5', {
    headers: { Authorization: `Bearer ${token}` },
  });
  expect(guestsRes.ok()).toBe(true);
  const guestsPayload = (await guestsRes.json()) as { data?: Array<{ id: number }> };
  const guestId = guestsPayload.data?.[0]?.id;
  expect(guestId).toBeTruthy();

  const groupRes = await page.request.post('/api/bookings/group', {
    headers: { Authorization: `Bearer ${token}` },
    data: {
      bookings: [
        {
          guest_id: guestId,
          room_id: rooms[0].id,
          check_in_date: checkIn,
          check_out_date: checkOut,
          adults: 1,
          children: 0,
          source: 'walk_in',
        },
        {
          guest_id: guestId,
          room_id: rooms[1].id,
          check_in_date: checkIn,
          check_out_date: checkOut,
          adults: 1,
          children: 0,
          source: 'walk_in',
        },
      ],
    },
  });
  expect(groupRes.status(), `group booking API failed: ${await groupRes.text()}`).toBeLessThan(300);
  const groupData = (await groupRes.json()) as {
    group: { group_number: string };
    bookings: Array<{ id: number; booking_number: string }>;
  };
  expect(groupData.bookings.length).toBe(2);

  await gotoStaffPage(page, `/bookings/${groupData.bookings[0].id}`);
  const groupSection = page.getByTestId('staff-booking-group');
  await expect(groupSection).toBeVisible();
  await expect(groupSection).toContainText(groupData.group.group_number);
  await expect(groupSection).toContainText(groupData.bookings[0].booking_number);
  await expect(groupSection).toContainText(groupData.bookings[1].booking_number);

  const payGroupBtn = page.getByTestId('staff-booking-group-actions').getByRole('button', {
    name: 'Take payment',
  });
  await expect(payGroupBtn).toBeVisible();
  await payGroupBtn.click();

  const dialog = page.getByRole('dialog');
  await expect(dialog).toBeVisible();
  await dialog.getByRole('button', { name: 'Take payment' }).click();
  await expect(dialog).toBeHidden();
  await expect(groupSection).toContainText(/Payment recorded/i);
  await syncStaffSessionCookies(page);
  guard.assertNoRuntimeErrors();
});
