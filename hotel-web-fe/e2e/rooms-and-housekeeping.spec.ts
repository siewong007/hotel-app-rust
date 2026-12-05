import { expect, test } from '@playwright/test';
import { loginAsStaff, syncStaffSessionCookies } from './helpers';

test('room management and housekeeping board/tasks (gRPC-Web enabled)', async ({ page }) => {
  await loginAsStaff(page);

  await page.goto('/room-management');
  await expect(page.getByRole('main')).toContainText(/800|Room|Standard|Deluxe/i);

  await page.goto('/housekeeping');
  const boardTab = page.getByRole('tab', { name: 'Board' });
  const tasksTab = page.getByRole('tab', { name: 'Tasks' });
  await expect(boardTab).toBeVisible();
  await expect(tasksTab).toBeVisible();

  await tasksTab.click();
  await expect(page.getByRole('tabpanel')).toBeVisible();
  await syncStaffSessionCookies(page);
});
