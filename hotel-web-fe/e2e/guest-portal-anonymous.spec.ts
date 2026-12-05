import { expect, test } from '@playwright/test';
import { futureDateOffset, projectSlotOffset } from './helpers';

test('anonymous guest booking flow with PDPA consent and portal link', async ({ page }, testInfo) => {
  const offset = 30 + projectSlotOffset(testInfo);
  const checkIn = futureDateOffset(offset);
  const checkOut = futureDateOffset(offset + 2);
  const uniqueSuffix = `${testInfo.project.name.replace(/[^a-z0-9]/gi, '')}-${Date.now()}`;

  await page.goto('/portal/book');
  await expect(page.getByLabel('Check-in')).toBeVisible();

  await page.getByLabel('Check-in').fill(checkIn);
  await page.getByLabel('Check-out').fill(checkOut);
  await page.getByRole('button', { name: 'Search', exact: true }).click();

  const addRoomButtons = page.getByRole('button', { name: /^Add a .* room$/ });
  await expect(addRoomButtons.first()).toBeVisible();
  await addRoomButtons.first().click();

  await page.getByRole('button', { name: 'Checkout' }).click();

  // Anonymous guest details + explicit PDPA consents (unchecked by default)
  await page.getByRole('textbox', { name: /First name|Nickname/i }).fill(`E2E Guest ${uniqueSuffix}`);
  await page.getByRole('textbox', { name: /Email/i }).fill(`e2e-${uniqueSuffix}@example.com`);

  const guestTypeSelect = page.getByRole('combobox', { name: /Guest type/i });
  await guestTypeSelect.click();
  await page.getByRole('option', { name: /Local/i }).click();

  const termsCheckbox = page.getByRole('checkbox', { name: /Booking Terms and Conditions/i });
  const privacyCheckbox = page.getByRole('checkbox', { name: /Privacy Notice/i });
  await expect(termsCheckbox).not.toBeChecked();
  await expect(privacyCheckbox).not.toBeChecked();
  await termsCheckbox.check();
  await privacyCheckbox.check();

  const continueBtn = page.getByRole('button', { name: 'Continue to payment' });
  await expect(continueBtn).toBeVisible();
  await continueBtn.click();

  await expect(page.getByText(/Complete your payment|Booking confirmed/i)).toBeVisible({ timeout: 20_000 });
});
