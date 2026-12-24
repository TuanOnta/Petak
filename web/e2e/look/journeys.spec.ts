// What people come to petak for.

import { expect, test } from '../petak';

test('legacy-fraud-vm is down, who do you call?', async ({ page }) => {
  await page.goto('/');
  // The field has the focus by itself, so people can type at once.
  await expect(page.getByRole('combobox')).toBeFocused();
  await page.keyboard.type('legacy fraud VM');
  // Straight away, as people do. It waits for the right results by itself.
  await page.keyboard.press('Enter');

  await expect(page.getByRole('heading', { level: 1 })).toHaveText('legacy-fraud-vm is holding up 630 assets');
  await expect(page.getByText('If this server fails, everything in yellow is affected')).toBeVisible();
  await expect(page.getByRole('heading', { name: /^Call / })).toHaveText([
    'Call Payment',
    'Call Merchant',
    'Call Platform',
    'Call Mobile',
  ]);
  await expect(page.getByRole('button', { name: /^payment, 96 pods, owned by Payment, affected/ })).toBeVisible();

  await page.getByRole('button', { name: 'Copy who to call' }).click();
  await expect(page.getByRole('button', { name: 'Copied' })).toBeVisible();
  const copied = await page.evaluate(() => navigator.clipboard.readText());
  // Windows writes its own line endings into the clipboard.
  expect(copied.split(/\r?\n/).slice(0, 2)).toEqual([
    'legacy-fraud-vm is down. 630 assets affected.',
    'Payment (#team-payment): payment, payment-api',
  ]);
});

test('Enter never picks a result of an older text', async ({ page }) => {
  await page.goto('/city');
  // The answer for the first letters arrives late, after the answer for all of them was asked for.
  await page.route('**/api/search?q=pa*', async (route) => {
    const whole = new URL(route.request().url()).searchParams.get('q') === 'partner-gw';
    await new Promise((done) => setTimeout(done, whole ? 500 : 50));
    await route.continue();
  });
  const field = page.getByRole('combobox', { name: 'Find an asset or team' });
  await field.pressSequentially('pa', { delay: 10 });
  await expect(page.getByRole('option').first()).toBeVisible();
  await field.pressSequentially('rtner-gw', { delay: 5 });
  await field.press('Enter');
  await expect(page.getByRole('heading', { level: 1 })).toContainText('partner-gw');
});

test('one exact pod, as pasted from an alert', async ({ page, petak }) => {
  const { items } = (await petak.get(`/api/assets/${await petak.asset('payment')}/members`)) as {
    items: { name: string }[];
  };
  const pod = items[7]?.name ?? '';
  await page.goto(`/?q=${pod}`);
  await expect(page.getByRole('option', { name: `${pod} One of 96 pods in payment` })).toBeVisible();
  await page.getByRole('button', { name: 'Find it' }).click();
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('payment is 96 pods');
  await expect(page.getByRole('row')).toHaveCount(2);
  await expect(page.getByRole('rowheader', { name: pod })).toBeVisible();
});

test('a team looks at what it owns', async ({ page }) => {
  await page.goto('/city');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('1,347 assets, eight teams');
  await page.getByRole('button', { name: 'Payment 243 assets' }).click();
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Payment runs 243 assets');
  await expect(page.getByText('#team-payment')).toBeVisible();
  await page.getByRole('link', { name: 'Open Payment' }).click();
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Payment and what it touches');
  await page.getByRole('button', { name: /^payment, 96 pods/ }).click();
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('payment is holding up 534 assets');
  await page.getByRole('link', { name: 'See all 96 pods' }).click();
  await expect(page.getByText('1 to 11 of 96')).toBeVisible();
});

test('a link, a reload, and Back all bring back the same view', async ({ page, petak }) => {
  const [team, asset] = [await petak.team('Payment'), await petak.asset('refund')];
  await page.goto(`/teams/${team}?asset=${asset}`);
  const heading = page.getByRole('heading', { level: 1 });
  await expect(heading).toContainText('refund');
  await page.reload();
  await expect(heading).toContainText('refund');
  await page.getByRole('button', { name: /^checkout, 64 pods/ }).click();
  await expect(heading).toContainText('checkout');
  await page.goBack();
  await expect(heading).toContainText('refund');
  await page.goBack();
  await page.goForward();
  await expect(heading).toContainText('refund');
});

test('selecting only changes colours', async ({ page, petak }) => {
  await page.goto(`/teams/${await petak.team('Data')}`);
  const labels = page.locator('figure button');
  await expect(labels).toHaveCount(11);
  // The picture arrives with a short movement, so wait until it stands still.
  await page.waitForTimeout(400);
  const places = async () => {
    const boxes = await labels.evaluateAll((all) =>
      all.map((one) => `${one.getAttribute('title')?.split(',')[0]} ${one.getAttribute('style')}`),
    );
    return boxes.sort();
  };
  const before = await places();
  await page.getByRole('button', { name: /^pg-ledger/ }).click();
  await expect(page.getByRole('heading', { level: 1 })).toContainText('pg-ledger');
  expect(await places()).toEqual(before);
});

test('how one asset reaches another', async ({ page, petak }) => {
  await page.goto(`/routes?from=${await petak.asset('lb-public')}&to=${await petak.asset('pg-transactions')}`);
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('lb-public reaches pg-transactions');
  await expect(page.getByText('There are two routes. They share nothing in between')).toBeVisible();
  await expect(page.getByRole('row', { name: 'payment-api payment TCP 8080 Service selector' })).toBeVisible();

  await page.getByRole('button', { name: 'Swap them' }).click();
  await expect(page.getByText('It runs the other way round from what you picked')).toBeVisible();

  await page.locator('[aria-describedby="end-To"]').click();
  await page.keyboard.type('kafka');
  await expect(page.getByRole('option', { name: /kafka-events/ })).toContainText('No route');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('pg-transactions has no route to kafka-events');
  await expect(page.getByText(/Neither calls the other, but both receive requests through/)).toBeVisible();
});

test('members can be filtered and paged', async ({ page, petak }) => {
  await page.goto(`/assets/${await petak.asset('payment')}/members`);
  await page.getByRole('button', { name: 'Next' }).click();
  await expect(page.getByText('12 to 22 of 96')).toBeVisible();
  await page.getByRole('button', { name: 'Previous' }).click();
  await expect(page.getByText('1 to 11 of 96')).toBeVisible();
  await page.getByLabel('Filter by name or node').fill('node-03');
  await expect(page).toHaveURL(/q=node-03/);
  await expect(page.getByText(/ of 96$/)).toHaveCount(0);
  for (const row of await page.getByRole('row').all()) await expect(row).toContainText(/node-03|Runs on/);

  await page.goto(`/assets/${await petak.asset('search-index')}/members`);
  await page.getByLabel('Only missing').check();
  await expect(page.getByText(/^Not seen since/)).toHaveCount(1);
  await page.getByLabel('Filter by name or node').fill('nothing like this');
  await expect(page.getByText('Nothing here matches.')).toBeVisible();
});

test('the map says the same as the list', async ({ page, petak }) => {
  await page.goto(`/teams/${await petak.team('Payment')}`);
  await expect(page.locator('figure button')).toHaveCount(18);
  const onMap = await page
    .locator('figure button')
    .evaluateAll((all) => all.map((one) => one.getAttribute('title')?.split(',')[0] ?? ''));
  await page.getByRole('button', { name: 'List' }).click();
  await expect(page).toHaveURL(/as=list/);
  const inList = await page.getByRole('rowheader').allTextContents();
  expect(inList.map((name) => name.trim()).sort()).toEqual(onMap.sort());
  await expect(page.getByRole('row', { name: /^payment, 96 pods/ })).toContainText(
    'ledger-api, legacy-fraud-vm, pg-transactions',
  );
});

test('a viewer sees everything and changes nothing', async ({ page, petak }) => {
  await page.goto('/no-owner');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('3 assets have no owner');
  await expect(page.getByRole('button', { name: 'Assign' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Accept/ })).toHaveCount(0);
  await page.goto('/manage/sources');
  await expect(page.getByRole('rowheader', { name: /Demo company/ })).toBeVisible();
  await expect(page.getByRole('link', { name: 'Add a source' })).toHaveCount(0);
  await expect(page.getByRole('link', { name: /History/ })).toHaveCount(0);
  await page.goto('/manage/history');
  await expect(page.getByRole('heading', { name: 'You do not have access' })).toBeVisible();
  await page.goto(`/teams/${await petak.team('Payment')}?asset=${await petak.asset('payment')}`);
  await page.getByText('What we know about it').click();
  await expect(page.getByText('Rule: namespace payment-*')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Change' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Add a connection' })).toHaveCount(0);
});

test('addresses that lead nowhere say so', async ({ page, petak }) => {
  const nothing = '00000000-0000-0000-0000-000000000000';
  await page.goto('/nonsense');
  await expect(page.getByRole('heading', { name: 'There is no such page' })).toBeVisible();
  await page.goto(`/teams/${nothing}`);
  await expect(page.getByText('This team does not exist any more.')).toBeVisible();
  await page.goto(`/teams/${await petak.team('Payment')}?asset=${nothing}`);
  await expect(page.getByText('This asset does not exist any more.')).toBeVisible();
  await page.goto(`/assets/${nothing}/members`);
  await expect(page.getByText('This asset does not exist any more.')).toBeVisible();
});
