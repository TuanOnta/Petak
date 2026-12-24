// Every page, at both sizes: it fits, it is accessible, and it works with the keyboard.

import AxeBuilder from '@axe-core/playwright';
import { expect, type Petak, test } from '../petak';

const PAGES: readonly (readonly [string, (petak: Petak) => Promise<string> | string])[] = [
  ['home', () => '/'],
  ['search', () => '/?q=payment'],
  ['city', () => '/city'],
  ['city as a list', () => '/city?as=list'],
  ['team', async (petak) => `/teams/${await petak.team('Payment')}`],
  ['impact', async (petak) => `/teams/${await petak.team('Payment')}?asset=${await petak.asset('legacy-fraud-vm')}`],
  [
    'impact as a list',
    async (petak) => `/teams/${await petak.team('Payment')}?asset=${await petak.asset('legacy-fraud-vm')}&as=list`,
  ],
  ['no owner view', () => '/teams/nobody'],
  ['members', async (petak) => `/assets/${await petak.asset('payment')}/members`],
  ['groups', async (petak) => `/teams/${await petak.team('Payment')}/groups`],
  ['teams', () => '/teams'],
  [
    'routes',
    async (petak) => `/routes?from=${await petak.asset('lb-public')}&to=${await petak.asset('pg-transactions')}`,
  ],
  ['route picker', async (petak) => `/routes?from=${await petak.asset('lb-public')}`],
  ['no owner', () => '/no-owner'],
  ['setup', () => '/setup'],
  ['setup with a file', () => '/setup?kind=csv'],
  ['setup of teams', () => '/setup/teams'],
  ['sources', () => '/manage/sources'],
  ['rules', () => '/manage/rules'],
  ['manage teams', () => '/manage/teams'],
  ['flows', () => '/manage/flows'],
  ['people', () => '/manage/people'],
  ['history', () => '/manage/history'],
  ['account', () => '/manage/account'],
];

test.use({ role: 'admin' });

for (const [width, height] of [
  [1440, 900],
  [1280, 800],
] as const) {
  test.describe(`${width} x ${height}`, () => {
    test.use({ viewport: { width, height } });
    for (const [name, pathOf] of PAGES) {
      test(name, async ({ page, petak }) => {
        await page.goto(await pathOf(petak));
        await expect(page.getByRole('navigation', { name: 'Main' })).toBeVisible();
        await expect(page.getByRole('status').filter({ hasText: /Loading|Drawing|Looking|Opening/ })).toHaveCount(0);
        await page.waitForTimeout(450);

        const sideways = await page.evaluate(
          () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
        );
        expect(sideways, 'the page is wider than the window').toBeLessThanOrEqual(0);
        // Text that people need must be large enough. The ground of a map is only decoration for its labels.
        const tiny = await page.evaluate(() =>
          [...document.querySelectorAll('body *')]
            .filter(
              (one) =>
                !one.closest('svg') &&
                [...one.childNodes].some((node) => node.nodeType === 3 && node.textContent?.trim()),
            )
            .filter((one) => Number.parseFloat(getComputedStyle(one).fontSize) < 12)
            .map((one) => one.textContent),
        );
        expect(tiny).toEqual([]);

        const { violations } = await new AxeBuilder({ page }).analyze();
        const serious = violations.filter((one) => one.impact === 'serious' || one.impact === 'critical');
        expect(
          serious.map((one) => `${one.id}: ${one.nodes.map((node) => node.html.slice(0, 160)).join(' | ')}`),
        ).toEqual([]);
      });
    }
  });
}

test('the map works without a mouse', async ({ page, petak }) => {
  await page.goto(`/teams/${await petak.team('Payment')}`);
  await expect(page.locator('figure button')).toHaveCount(18);
  await page.getByRole('button', { name: 'List' }).focus();
  const reached: string[] = [];
  for (let i = 0; i < 18; i++) {
    await page.keyboard.press('Tab');
    const focused = page.locator(':focus');
    reached.push((await focused.getAttribute('aria-label')) ?? '');
    const outline = await focused.evaluate((one) => getComputedStyle(one).outlineStyle);
    expect(outline, 'the focus is visible').not.toBe('none');
  }
  expect(new Set(reached).size).toBe(18);
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { level: 1 })).toContainText(reached.at(-1)?.split(',')[0] ?? 'nothing');
});

test('the search works without a mouse', async ({ page }) => {
  await page.goto('/city');
  const field = page.getByRole('combobox', { name: 'Find an asset or team' });
  await field.focus();
  await page.keyboard.type('payment');
  await expect(page.getByRole('option').first()).toHaveAttribute('aria-selected', 'true');
  await page.keyboard.press('ArrowDown');
  await expect(page.getByRole('option').nth(1)).toHaveAttribute('aria-selected', 'true');
  await page.keyboard.press('Escape');
  await expect(field).toHaveValue('');
  await expect(page.getByRole('option')).toHaveCount(0);
  await page.keyboard.type('nothing like this');
  await expect(page.getByText('Nothing matches “nothing like this”')).toBeVisible();
});

test('nothing moves for people who do not want that', async ({ page, petak }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto(`/teams/${await petak.team('Payment')}?asset=${await petak.asset('legacy-fraud-vm')}`);
  await expect(page.locator('figure button')).toHaveCount(18);
  const moving = await page.evaluate(() => document.getAnimations().length);
  expect(moving).toBe(0);
});

test('names from outside are only text', async ({ page }) => {
  await page.goto(`/?q=${encodeURIComponent('<img src=x onerror=alert(1)>')}`);
  await expect(page.getByText('Nothing matches “<img src=x onerror=alert(1)>”')).toBeVisible();
  await expect(page.locator('img')).toHaveCount(0);
});
