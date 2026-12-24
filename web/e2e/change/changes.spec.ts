// What people change. These run one after the other on the same demo company.

import { writeFileSync } from 'node:fs';
import { expect, PASSWORD, test } from '../petak';

test.describe('an editor', () => {
  test.use({ role: 'editor' });

  test('gives assets an owner, and takes it back', async ({ page, petak }) => {
    await page.goto('/no-owner');
    const row = page.getByRole('row', { name: /legacy-fraud-vm/ });
    await expect(row).toContainText('Only payment calls it');
    // Choose another team with the keyboard.
    await row.getByRole('button', { name: /Owner for legacy-fraud-vm, Payment/ }).click();
    await page.keyboard.type('dat');
    await page.keyboard.press('Enter');
    await row.getByRole('button', { name: 'Assign' }).click();
    await expect(row).toContainText('Now with Data');
    await expect(page.getByText('1 assigned just now, 2 still to go.')).toBeVisible();
    await row.getByRole('button', { name: 'Undo' }).click();
    await expect(row.getByRole('button', { name: 'Assign' })).toBeVisible();
    await expect(page.getByRole('heading', { level: 1 })).toHaveText('3 assets have no owner');

    await page.getByRole('button', { name: /^Accept/ }).click();
    await expect(page.getByRole('heading', { level: 1 })).toHaveText('0 assets have no owner');
    await page.goto(`/teams/${await petak.team('Payment')}?asset=${await petak.asset('legacy-fraud-vm')}`);
    await page.getByText('What we know about it').click();
    await expect(page.getByText(/^Chosen by Eva Editor/)).toBeVisible();
    // Let the rules decide again.
    await page.getByRole('button', { name: 'Change' }).first().click();
    await page.getByRole('option', { name: 'Let the rules decide again' }).click();
    await expect(page.getByText('No rule matches it, and nobody has chosen an owner')).toBeVisible();
    await page.goto('/no-owner');
    await expect(page.getByRole('heading', { level: 1 })).toHaveText('1 asset has no owner');
  });

  test('adds a connection, names a journey, and removes both', async ({ page, petak }) => {
    await page.goto(`/teams/${await petak.team('Payment')}?asset=${await petak.asset('notif')}`);
    await page.getByText('What we know about it').click();
    await page.getByRole('button', { name: 'Add a connection' }).click();
    await page.getByRole('combobox', { name: 'The other asset' }).fill('redis');
    await page.getByRole('option', { name: /redis-session/ }).click();
    await page.getByLabel('Over').fill('TCP 6379');
    await page.getByRole('button', { name: 'Add it' }).click();
    await expect(page.getByText('TCP 6379, Added by Eva Editor')).toBeVisible();

    await page.goto(`/routes?from=${await petak.asset('notif')}&to=${await petak.asset('redis-session')}`);
    await expect(page.getByText('They connect directly, with nothing in between.')).toBeVisible();
    await page.getByRole('button', { name: 'Name this journey' }).click();
    await page.getByLabel(/What do people use this route for/).fill('Reminders');
    await page.getByRole('button', { name: 'Save it' }).click();
    await expect(page.getByText('Reminders line')).toBeVisible();

    await page.goto('/manage/flows');
    const row = page.getByRole('row', { name: /Reminders/ });
    await expect(row).toContainText('1 connection');
    await row.getByRole('button', { name: 'Rename' }).click();
    await page.getByLabel('New name for Reminders').fill('Nudges');
    await page.keyboard.press('Enter');
    const renamed = page.getByRole('row', { name: /Nudges/ });
    await renamed.getByRole('button', { name: 'Delete' }).click();
    await renamed.getByRole('button', { name: 'Delete it' }).click();
    await expect(page.getByRole('row', { name: /Nudges/ })).toHaveCount(0);

    await page.goto(`/teams/${await petak.team('Payment')}?asset=${await petak.asset('notif')}`);
    await page.getByText('What we know about it').click();
    await page.getByRole('button', { name: 'Remove' }).click();
    await expect(page.getByText('TCP 6379, Added by Eva Editor')).toHaveCount(0);
  });
});

test.describe('an admin', () => {
  test.use({ role: 'admin' });

  test('loads a file, matches its columns, and finds the new servers on the map', async ({ page }, info) => {
    const file = info.outputPath('warehouse.csv');
    writeFileSync(
      file,
      'host,what,ip,unit,upstream\nsrv-warehouse-01,server,192.0.2.14,Merchant,merchant\ndb-warehouse,database,192.0.2.15,Merchant,srv-warehouse-01\nsrv-old,server,192.0.2.16,Nobody we know,\n',
    );
    await page.goto('/setup?kind=csv');
    await page.getByLabel('Choose a CSV file').setInputFiles(file);
    await expect(page.getByText('warehouse.csv, 3 rows. Check our guesses first.')).toBeVisible();
    await expect(page.getByText('Choose which column holds the name.')).toBeVisible();
    await expect(page.getByRole('button', { name: /^Import/ })).toBeDisabled();
    await page.getByLabel('What the host column becomes').selectOption({ label: 'Asset name' });
    await expect(page.getByText('Choose which column holds the type.')).toBeVisible();
    await page.getByLabel('What the what column becomes').selectOption({ label: 'Type' });
    await expect(page.getByText('1 row has a problem and will be left out.')).toBeVisible();
    await expect(page.getByText('Row 4: There is no team called Nobody we know')).toBeVisible();
    await page.getByRole('button', { name: 'Import 2 assets' }).click();

    await expect(page.getByRole('heading', { level: 1 })).toHaveText('Found 2 assets');
    await expect(page.getByText('nothing was marked as missing')).toBeVisible();
    await page.getByRole('link', { name: 'Continue' }).click();
    await expect(page.getByRole('heading', { level: 1 })).toHaveText('1,349 assets. Who owns them?');

    await page.goto('/?q=db-warehouse');
    await page.getByRole('option', { name: /db-warehouse/ }).click();
    await expect(page.getByRole('heading', { level: 1 })).toContainText('db-warehouse is holding up');
  });

  test('turns drafted rules off and on, and sees what that means', async ({ page }) => {
    await page.goto('/setup/teams');
    const sum = page.getByText(/have a team\./);
    const before = await sum.textContent();
    await page.getByLabel('Use the rule for Payment').uncheck();
    await expect(sum).not.toHaveText(before ?? '');
    await expect(page.getByRole('figure').getByText('Payment')).toHaveCount(0);
    await page.getByLabel('Use the rule for Payment').check();
    await expect(sum).toHaveText(before ?? '');
    await expect(page.getByRole('figure').getByText('Payment')).toHaveCount(1);
  });

  test('writes a rule with a new team', async ({ page }) => {
    await page.goto('/manage/rules');
    await expect(page.getByRole('row')).toHaveCount(9);
    await page.getByRole('button', { name: 'Add a rule' }).click();
    await expect(page.getByText('Fill in every rule to see what they find.')).toBeVisible();
    await page.getByLabel('What rule 9 looks at').selectOption('name');
    await page.getByLabel(/^Values of rule 9/).fill('legacy-*');
    await page.getByLabel('Team of rule 9').fill('Old things');
    await expect(page.getByRole('row').nth(9)).toContainText('1');
    await page.getByRole('button', { name: 'Move rule 9 up' }).click();
    await page.getByRole('button', { name: 'Save the rules' }).click();
    await expect(page.getByText('Saved')).toBeVisible();
    await page.reload();
    await expect(page.getByLabel('Team of rule 8')).toHaveValue('Old things');
    await page.goto('/city');
    await expect(page.getByRole('button', { name: /^Old things/ })).toBeVisible();

    await page.goto('/manage/teams');
    const row = page.getByRole('row', { name: /Old things/ });
    await row.getByRole('button', { name: 'Delete' }).click();
    await row.getByRole('button', { name: 'Delete it' }).click();
    await expect(page.getByRole('row', { name: /Old things/ })).toHaveCount(0);
    await page.goto('/manage/rules');
    await expect(page.getByRole('row')).toHaveCount(9);
  });

  test('connects a cluster, and sees the token only once', async ({ page }) => {
    await page.goto('/setup');
    await page.getByLabel('Name', { exact: true }).fill('Test cluster');
    await page.getByRole('button', { name: 'Create the file for it' }).click();
    const download = page.waitForEvent('download');
    await page.getByRole('button', { name: 'Download petak-collector.yaml' }).click();
    expect((await download).suggestedFilename()).toBe('petak-collector.yaml');
    await page.getByRole('button', { name: 'Start scanning' }).click();
    await expect(page.getByRole('heading', { level: 1 })).toHaveText('Waiting for the first scan');
    await page.goto('/manage/sources');
    const row = page.getByRole('row', { name: /Test cluster/ });
    await expect(row).toContainText('Nothing arrived yet');
    await row.getByRole('button', { name: 'Delete' }).click();
    await row.getByRole('button', { name: 'Keep it' }).click();
    await row.getByRole('button', { name: 'Delete' }).click();
    await row.getByRole('button', { name: 'Delete it' }).click();
    await expect(page.getByRole('row', { name: /Test cluster/ })).toHaveCount(0);
  });

  test('adds a person, who signs in and changes their password', async ({ page, browser, baseURL }) => {
    const email = `new-${Date.now()}@example.com`;
    await page.goto('/manage/people');
    await page.getByRole('button', { name: 'Add a person' }).click();
    await page.getByLabel('Name', { exact: true }).fill('Nia New');
    await page.getByLabel('Email').fill(email);
    await page.getByLabel(/First password/).fill('a long first password');
    await page.getByRole('button', { name: 'Add', exact: true }).click();
    await expect(page.getByRole('row', { name: new RegExp(email) })).toBeVisible();

    const other = await (
      await browser.newContext({ baseURL: baseURL ?? '', storageState: { cookies: [], origins: [] } })
    ).newPage();
    await other.goto('/city');
    await other.getByLabel('Email').fill(email);
    await other.getByLabel('Password').fill('not the password');
    await other.getByRole('button', { name: 'Sign in' }).click();
    await expect(other.getByRole('alert')).toHaveText('That email and password do not match.');
    await other.getByLabel('Password').fill('a long first password');
    await other.getByRole('button', { name: 'Sign in' }).click();
    // They end up where they wanted to go.
    await expect(other).toHaveURL(/\/city$/);
    await expect(other.getByRole('heading', { level: 1 })).toContainText('assets');
    await other.goto('/manage/account');
    await other.getByLabel('Current password').fill('a long first password');
    await other.getByLabel('New password').fill(PASSWORD);
    await other.getByRole('button', { name: 'Change it' }).click();
    await expect(other.getByRole('heading', { name: 'Sign in' })).toBeVisible();

    await page
      .getByRole('row', { name: new RegExp(email) })
      .getByRole('button', { name: 'Disable' })
      .click();
    await expect(
      page.getByRole('row', { name: new RegExp(email) }).getByRole('button', { name: 'Enable again' }),
    ).toBeVisible();
    await other.getByLabel('Email').fill(email);
    await other.getByLabel('Password').fill(PASSWORD);
    await other.getByRole('button', { name: 'Sign in' }).click();
    await expect(other.getByRole('alert')).toHaveText('That email and password do not match.');
    await page.goto('/manage/history');
    await expect(page.getByText('Disabled Nia New').first()).toBeVisible();
  });
});
