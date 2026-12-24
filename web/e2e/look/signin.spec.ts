// What people see before they have signed in.

import AxeBuilder from '@axe-core/playwright';
import { expect, settled, test } from '../petak';

test.use({ storageState: { cookies: [], origins: [] } });

test('the small city shows what petak is for', async ({ page }) => {
  await page.goto('/city');
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
  // The first failure starts by itself.
  await expect(page.getByText('If legacy-fraud-vm fails, 4 more are affected.')).toBeVisible();
  await page.getByRole('button', { name: 'What happens when pg-transactions fails?' }).click();
  await expect(page.getByText('If pg-transactions fails, 6 more are affected.')).toBeVisible();
  await page.getByRole('button', { name: 'What happens when lb-public fails?' }).click();
  await expect(page.getByText('If lb-public fails, nothing else is affected.')).toBeVisible();
  // It must not get in the way of signing in.
  await expect(page.getByLabel('Password')).toBeVisible();
});

test('it leaves the field alone in which someone types', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Email').fill('someone@example.com');
  await expect(page.getByText('If legacy-fraud-vm fails')).toBeVisible();
  await expect(page.getByLabel('Email')).toBeFocused();
});

test('everyone can use it', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('If legacy-fraud-vm fails')).toBeVisible();
  await settled(page);
  const { violations } = await new AxeBuilder({ page }).analyze();
  expect(violations.filter(({ impact }) => impact === 'serious' || impact === 'critical').map(({ id }) => id)).toEqual(
    [],
  );
});
