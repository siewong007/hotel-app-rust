import { expect, test } from '@playwright/test';
import {
  attachErrorGuards,
  gotoStaffPage,
  loginAsStaff,
  syncStaffSessionCookies,
} from './helpers';

test('room management and housekeeping board/tasks/maintenance (gRPC-Web enabled)', async ({ page }) => {
  const guard = attachErrorGuards(page);
  await loginAsStaff(page);

  await gotoStaffPage(page, '/room-management');
  await expect(page.getByRole('main')).toContainText(/800|Room|Standard|Deluxe/i);

  const vacantFilter = page.getByRole('button', { name: 'Vacant', exact: true });
  if (await vacantFilter.isVisible().catch(() => false)) {
    await vacantFilter.click();
    await page.getByRole('button', { name: 'All', exact: true }).first().click();
  }

  await gotoStaffPage(page, '/housekeeping');
  const boardTab = page.getByRole('tab', { name: 'Board' });
  const tasksTab = page.getByRole('tab', { name: 'Tasks' });
  const maintenanceTab = page.getByRole('tab', { name: 'Maintenance' });
  await expect(boardTab).toBeVisible();
  await expect(tasksTab).toBeVisible();
  await expect(maintenanceTab).toBeVisible();

  await tasksTab.click();
  await expect(page.getByRole('tabpanel')).toBeVisible();

  await maintenanceTab.click();
  await expect(page.getByRole('tabpanel')).toBeVisible();

  await boardTab.click();
  await expect(page.getByRole('tabpanel')).toBeVisible();

  await syncStaffSessionCookies(page);
  guard.assertNoRuntimeErrors();
});
