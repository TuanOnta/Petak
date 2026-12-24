// What people come to petak for.

import { readFileSync } from 'node:fs';
import AxeBuilder from '@axe-core/playwright';
import { expect, settled, test } from '../petak';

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
      all.map((one) => {
        const { left, top, width, height } = one instanceof HTMLElement ? one.style : new CSSStyleDeclaration();
        return `${one.getAttribute('title')?.split(',')[0]} ${left} ${top} ${width} ${height}`;
      }),
    );
    return boxes.sort();
  };
  const before = await places();
  await page.getByRole('button', { name: /^pg-ledger/ }).click();
  await expect(page.getByRole('heading', { level: 1 })).toContainText('pg-ledger');
  expect(await places()).toEqual(before);
});

test('a failure spreads in the order in which it reaches the others', async ({ page, petak }) => {
  await page.goto(`/teams/${await petak.team('Payment')}`);
  await page.getByRole('button', { name: /^legacy-fraud-vm/ }).click();
  await expect(page.getByRole('heading', { level: 1 })).toContainText('is holding up 630 assets');
  const steps = await page
    .locator('figure button[style*="--step"]')
    .evaluateAll((all) =>
      all.map(
        (one) => `${getComputedStyle(one).getPropertyValue('--step')} ${one.getAttribute('title')?.split(',')[0]}`,
      ),
    );
  expect(steps.sort()).toEqual(['1 payment', '2 payment-api', '3 ing-checkout', '3 merchant']);
  // The words are there at once. Nobody waits for the colours to read them.
  await expect(page.getByRole('heading', { name: 'Call Payment' })).toBeVisible();
});

test('a hand over a building shows only its own lines', async ({ page, petak }) => {
  await page.goto(`/teams/${await petak.team('Payment')}`);
  await page.getByRole('button', { name: /^payment, 96 pods/ }).hover();
  const wires = page.locator('figure [data-from]');
  const bright = async () =>
    wires.evaluateAll(
      (all) =>
        all.filter((one) => {
          const line = one.querySelector('[class*="_line_"]');
          return line && Number(getComputedStyle(line).opacity) > 0.9;
        }).length,
    );
  const own = await wires.evaluateAll((all) => all.filter((one) => one.hasAttribute('data-hot')).length);
  expect(own).toBeGreaterThan(2);
  await expect.poll(bright).toBe(own);
  // Dashes run along them, from who calls to who is called.
  const dashes = page.locator('figure [class*="_hint_"]:visible');
  await expect(dashes).toHaveCount(own);
  await page.mouse.move(5, 5);
  await expect.poll(bright).toBe(await wires.count());
  await expect(dashes).toHaveCount(0);
  // The Tab key shows the same.
  await page.getByRole('button', { name: /^payment, 96 pods/ }).focus();
  await page.keyboard.press('Shift+Tab');
  await page.keyboard.press('Tab');
  await expect.poll(bright).toBe(own);
  await expect(dashes).toHaveCount(own);
  // After a click the hand is still there. The lines that carry the failure stay bright all the same.
  await page.getByRole('button', { name: /^legacy-fraud-vm/ }).click();
  await expect(page.locator('figure [data-from][data-on]')).toHaveCount(4);
  await expect.poll(bright).toBe(4);
});

test('an alert leads to the people to call', async ({ page }) => {
  // The pod in it was replaced long ago.
  await page.goto('/open?q=payment-prod/payment-7d9f8b6c5d-x2x9k');
  await expect(page.getByRole('heading', { level: 1 })).toContainText('is holding up 534 assets');
  await expect(page.getByRole('heading', { name: 'Call Merchant' })).toBeVisible();
  // Going back does not lead to the link again.
  await page.goto('/');
  const field = page.getByRole('combobox', { name: 'What are you looking into?' });
  await field.fill('[FIRING:1] checkout-api cannot reach ledger-api:443');
  await expect(page.getByRole('heading', { name: 'This is about' })).toBeVisible();
  await expect(page.getByRole('option')).toHaveText([/^checkout-api/, /^ledger-api/]);
  await field.fill('paymnet');
  await expect(page.getByRole('heading', { name: 'Nothing matches “paymnet”. Did you mean' })).toBeVisible();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { level: 1 })).toContainText('payment');
  // A link that can mean several things shows them.
  await page.goto('/open?q=payment-');
  await expect(page).toHaveURL(/\/\?q=payment-/);
  await expect(page.getByRole('option', { name: 'payment-api Service, Payment' })).toBeVisible();
});

test.describe('an editor', () => {
  test.use({ role: 'editor' });

  test('what policies allow is one click away', async ({ page }) => {
    // The demo company has no network policies, so these come from here.
    const ref = (name: string, type = 'deployment') => ({
      id: name,
      name,
      type,
      typeName: type === 'deployment' ? 'Deployment' : 'Service',
      assets: 2,
      unit: { one: 'pod', many: 'pods' },
    });
    const clue = (name: string, allowed: boolean) => ({
      asset: ref(name, 'service'),
      reason: allowed ? 'Network policy allow-shop allows it' : 'The only Redis in shop',
      over: allowed ? 'TCP 8080' : null,
      allowed,
    });
    const rows = [
      { group: ref('storefront'), holdsAssets: 9, clues: [clue('cart', true), clue('catalog', true)] },
      { group: ref('cart-worker'), holdsAssets: 2, clues: [clue('cart', true), clue('redis', false)] },
      { group: ref('mailer'), holdsAssets: 0, clues: [] },
    ];
    const described = new Set<string>();
    await page.route('**/api/unknown-calls*', (route) => {
      const items = rows.filter((row) => !described.has(row.group.id));
      return route.fulfill({ json: { items, next: null, total: items.length, software: 5, graphVersion: 1 } });
    });
    let sent: { from: string; to: string; over: string | null }[] = [];
    await page.route('**/api/edges/batch', (route) => {
      sent = route.request().postDataJSON().items;
      for (const { from } of sent) described.add(from);
      return route.fulfill({ status: 201, json: { ids: sent.map((_, i) => `edge-${i}`) } });
    });
    await page.goto('/calls');
    await expect(page.getByText('Known for 2 of 5')).toBeVisible();
    // Two clues with the same reason share it.
    const first = page.getByRole('row', { name: /^storefront/ });
    await expect(first.getByText('Network policy allow-shop allows it, TCP 8080')).toHaveCount(1);
    await page.getByRole('button', { name: 'Add all 3 that policies allow' }).click();
    await expect(page.getByText('Known for 4 of 5')).toBeVisible();
    expect(sent.map(({ from, to, over }) => `${from} ${to} ${over}`)).toEqual([
      'storefront cart TCP 8080',
      'storefront catalog TCP 8080',
      'cart-worker cart TCP 8080',
    ]);
    await expect(first.getByRole('list', { name: 'What storefront calls' }).getByRole('listitem')).toHaveCount(2);
    // What is only near by still waits for somebody to say it.
    const second = page.getByRole('row', { name: /^cart-worker/ });
    await expect(second.getByRole('button', { name: 'redis' })).toBeVisible();
    await expect(page.getByRole('button', { name: /^Add all/ })).toHaveCount(0);
    await settled(page);
    const { violations } = await new AxeBuilder({ page }).analyze();
    const serious = violations.filter((one) => one.impact === 'serious' || one.impact === 'critical');
    expect(serious.map((one) => `${one.id}: ${one.nodes[0]?.html}`)).toEqual([]);
  });

  test('the next page of a list that gets shorter leaves nobody out', async ({ page }) => {
    // 60 assets without an owner. The list on the server gets shorter with every owner that somebody chooses.
    let left = Array.from({ length: 60 }, (_, i) => `vm-${String(i).padStart(2, '0')}`);
    const item = (name: string) => ({
      group: {
        id: name,
        name,
        type: 'server',
        typeName: 'Server',
        assets: 1,
        unit: { one: 'server', many: 'servers' },
      },
      with: [],
      holdsAssets: 1,
      suggestion: { team: { id: 'data', name: 'Data' }, reason: 'Only ledger calls it' },
    });
    await page.route('**/api/unowned?*', async (route) => {
      const query = new URL(route.request().url()).searchParams;
      const start = Number(query.get('cursor') ?? 0);
      const items = left.slice(start, start + Number(query.get('limit'))).map(item);
      const next = left.length > start + items.length ? String(start + items.length) : null;
      await route.fulfill({ json: { items, next, total: left.length, assets: left.length, graphVersion: 1 } });
    });
    await page.route('**/api/owners/batch', async (route) => {
      const taken = route
        .request()
        .postDataJSON()
        .items.map((one: { assetId: string }) => one.assetId);
      left = left.filter((name) => !taken.includes(name));
      await route.fulfill({ status: 204 });
    });
    await page.goto('/no-owner?all=yes');
    await expect(page.getByText('1 to 50 of 60')).toBeVisible();
    for (const name of ['vm-00', 'vm-07']) {
      await page
        .getByRole('row', { name: new RegExp(`^${name}`) })
        .getByRole('button', { name: 'Assign' })
        .click();
      await expect(page.getByRole('row', { name: new RegExp(`^${name}`) })).toContainText('Now with Data');
    }
    await expect(page.getByText('1 to 50 of 60')).toBeVisible();
    await page.getByRole('button', { name: 'Next' }).click();
    await expect(page.getByRole('row', { name: /^vm-50/ })).toBeVisible();
    await expect(page.getByRole('row', { name: /^vm-59/ })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Next' })).toBeDisabled();
  });
});

test('someone looks at only one day of changes', async ({ page }) => {
  await page.goto('/changes');
  await expect(page.getByText('4 changes')).toBeVisible();
  const days = page.getByRole('slider', { name: 'Day' });
  await expect(days).toHaveAttribute('aria-valuetext', /^Today: /);
  // The arrows walk from day to day, and Enter takes one.
  await days.focus();
  const seen: string[] = [];
  for (let back = 0; back < 4; back++) {
    seen.push((await days.getAttribute('aria-valuetext')) ?? '');
    await page.keyboard.press('ArrowLeft');
  }
  const changes = seen.map((day) => Number(/: (\d+) changes?$/.exec(day)?.[1] ?? 0));
  expect(
    changes.reduce((sum, some) => sum + some, 0),
    seen.join(', '),
  ).toBe(4);
  const busy = changes.findIndex((some) => some > 0);
  await page.keyboard.press('End');
  for (let back = 0; back < busy; back++) await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(/day=\d{4}-\d{2}-\d{2}/);
  await expect(page.getByText(`Only ${seen[busy]?.split(':')[0]}`)).toBeVisible();
  await expect(page.locator('main li')).toHaveCount(changes[busy] ?? 0);
  const file = await page.getByRole('link', { name: 'Download as CSV' }).getAttribute('href');
  expect(file).toMatch(/from=.+&to=/);
  // It can be found again with the link, and left again.
  await page.reload();
  await expect(page.locator('main li')).toHaveCount(changes[busy] ?? 0);
  await page.getByRole('button', { name: 'See all days' }).click();
  await expect(page.getByText('4 changes')).toBeVisible();
});

test('someone plans a maintenance', async ({ page }) => {
  await page.goto('/city');
  await page.getByRole('link', { name: 'Plan a maintenance' }).click();
  const field = page.getByRole('combobox', { name: 'Add an asset that fails' });
  await field.fill('legacy-fraud');
  await page.getByRole('option', { name: /^legacy-fraud-vm/ }).click();
  await expect(page.getByText('630 assets in 4 teams are affected.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Payment, 100 of 243 assets affected' })).toBeVisible();
  // The failure leaves the server, and goes on to Payment, Platform, Merchant, and Mobile.
  await expect(page.locator('figure [data-from][data-on]')).toHaveCount(5);
  await expect(page.locator('figure [data-from="nobody"][data-on], figure [data-to="nobody"][data-on]')).toHaveCount(1);
  // One more, with the keyboard. Nobody has to click the field again.
  await expect(field).toBeFocused();
  await field.fill('redis');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('list', { name: 'These fail' }).getByRole('listitem')).toHaveCount(2);
  await expect(page).toHaveURL(/fail=[^&]+(,|%2C)/);
  await page.getByRole('button', { name: 'Copy a message for them' }).click();
  const message = await page.evaluate(() => navigator.clipboard.readText());
  expect(message).toContain('We plan to take down legacy-fraud-vm and redis-session.');
  expect(message).toContain('(#team-payment): ');
  await page.getByRole('button', { name: 'List' }).click();
  await expect(page.getByRole('row', { name: /^payment-api Service Payment 4 2$/ })).toBeVisible();
  await page.getByRole('button', { name: 'Take legacy-fraud-vm out' }).click();
  await expect(page.getByRole('list', { name: 'These fail' }).getByRole('listitem')).toHaveCount(1);
});

test('nobody takes an old map for the present', async ({ page, petak }) => {
  // The collector of the demo company stopped two hours ago.
  await page.route('**/api/sources', async (route) => {
    const reply = await route.fetch();
    const body = await reply.json();
    body.items[0].quietSince = new Date(Date.now() - 125 * 60_000).toISOString();
    await route.fulfill({ response: reply, json: body });
  });
  const warning = page.getByText('Demo company has sent nothing for 2 hours. This is how it looked before.');
  await page.goto('/');
  await expect(warning).toBeVisible();
  await expect(page.getByRole('img', { name: 'A source needs attention' })).toBeVisible();
  await page.goto(`/teams/${await petak.team('Payment')}?asset=${await petak.asset('payment')}`);
  await expect(warning).toBeVisible();
  await warning.getByRole('link', { name: 'See sources' }).click();
  await expect(page.getByText('Nothing has arrived for 2 hours')).toBeVisible();
});

test('a map leaves petak as a picture', async ({ page, petak }) => {
  await page.goto(`/teams/${await petak.team('Payment')}?asset=${await petak.asset('legacy-fraud-vm')}`);
  await page.getByRole('button', { name: 'Copy as picture' }).click();
  await expect(page.getByRole('button', { name: 'Copied' })).toBeVisible();
  const { width, height, colours } = await page.evaluate(async () => {
    const [item] = await navigator.clipboard.read();
    const image = await createImageBitmap((await item?.getType('image/png')) ?? new Blob());
    const canvas = new OffscreenCanvas(image.width, image.height);
    const pen = canvas.getContext('2d');
    pen?.drawImage(image, 0, 0);
    const data = pen?.getImageData(0, 0, image.width, image.height).data ?? new Uint8ClampedArray();
    const found = new Set<string>();
    for (let i = 0; i < data.length; i += 4 * 7) found.add(`${data[i]} ${data[i + 1]} ${data[i + 2]}`);
    return { width: image.width, height: image.height, colours: [...found] };
  });
  expect(width).toBeGreaterThan(1200);
  expect(height).toBeGreaterThan(800);
  // Yellow for what is affected, and red for what fails.
  expect(colours).toContain('255 225 74');
  expect(colours).toContain('255 138 120');
});

test('a list leaves petak as a file', async ({ page, petak }) => {
  await page.goto(`/teams/${await petak.team('Payment')}?asset=${await petak.asset('legacy-fraud-vm')}&as=list`);
  const [file] = await Promise.all([
    page.waitForEvent('download'),
    page.getByRole('link', { name: 'Download as CSV' }).click(),
  ]);
  expect(file.suggestedFilename()).toMatch(/^petak-impact-\d{4}-\d\d-\d\d\.csv$/);
  const rows = readFileSync(await file.path(), 'utf8')
    .trim()
    .split('\n');
  // All 13 of them, although this view shows only four.
  expect(rows).toHaveLength(14);
});

test('where one failure is enough', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('link', { name: 'See where one failure is enough' }).click();
  await expect(page.getByRole('heading', { level: 1 })).toHaveText(/^\d+ weak spots$/);
  await expect(page.getByRole('row', { name: /legacy-fraud-vm Server There is only one 630 No owner/ })).toBeVisible();
  await page.getByLabel('Whose assets').selectOption('No owner');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('3 weak spots');
  await page.getByRole('link', { name: /legacy-fraud-vm/ }).click();
  await expect(page.getByRole('heading', { level: 1 })).toContainText('is holding up 630 assets');
});

test('what changed, and what changed in the things that an asset needs', async ({ page, petak }) => {
  await page.goto('/');
  await page.getByRole('link', { name: 'See everything that changed' }).click();
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('What changed');
  const rows = page.getByRole('main').getByRole('listitem');
  await expect(rows).toHaveCount(4);
  await page.getByLabel('Whose assets').selectOption('Payment');
  await expect(rows).toHaveCount(2);
  await page.getByLabel('Filter by name').fill('fraud');
  await expect(rows).toHaveCount(1);
  await expect(page).toHaveURL(/q=fraud/);
  await rows.getByRole('link').click();
  await expect(page.getByRole('heading', { level: 1 })).toContainText('legacy-fraud-vm');

  // From the other side: something that relies on it says why it may have trouble.
  await page.goto(`/teams/${await petak.team('Payment')}?asset=${await petak.asset('payment-api')}`);
  await expect(page.getByRole('link', { name: 'payment started calling legacy-fraud-vm' })).toBeVisible();
  await expect(page.getByText(/in something it needs$/)).toBeVisible();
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
