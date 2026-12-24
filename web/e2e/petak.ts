// What all tests share.

import { type APIRequestContext, test as base, expect, type Page } from '@playwright/test';

export { expect };

export const PASSWORD = 'correct horse battery';
export type Role = 'viewer' | 'editor' | 'admin';
export const stateOf = (role: Role) => `test-results/${role}.json`;

/** Looks up what the tests only know by name. */
export class Petak {
  private readonly request: APIRequestContext;

  constructor(request: APIRequestContext) {
    this.request = request;
  }

  async get(path: string): Promise<Record<string, unknown>> {
    const reply = await this.request.get(path);
    expect(reply.ok(), `${path} answered ${reply.status()}`).toBe(true);
    return reply.json();
  }

  async asset(name: string): Promise<string> {
    const { items } = (await this.get(`/api/search?q=${encodeURIComponent(name)}`)) as {
      items: { kind: string; group: { id: string; name: string } }[];
    };
    const found = items.find((item) => item.kind === 'group' && item.group.name === name);
    if (!found) throw new Error(`there is no ${name}`);
    return found.group.id;
  }

  async team(name: string): Promise<string> {
    const { items } = (await this.get('/api/teams')) as { items: { id: string; name: string }[] };
    const found = items.find((team) => team.name === name);
    if (!found) throw new Error(`there is no team ${name}`);
    return found.id;
  }
}

/** Waits until everything that moves once has arrived. The dashes on a line never stop, so nobody waits for them. */
export const settled = async (page: Page): Promise<void> => {
  await page.waitForTimeout(450);
  await page.evaluate(async () => {
    const once = document.getAnimations().filter((one) => one.effect?.getComputedTiming().iterations !== Infinity);
    await Promise.allSettled(once.map((one) => one.finished));
  });
};

/** Fails a test when the page breaks, or when it asks anyone but petak for something. */
const watch = (page: Page, wrong: string[]) => {
  page.on('pageerror', (error) => wrong.push(`the page broke: ${error.message}`));
  page.on('console', (message) => {
    // The browser writes this line for every refused request, and some tests want one refused.
    if (message.type() === 'error' && !message.text().startsWith('Failed to load resource'))
      wrong.push(`the console says: ${message.text()}`);
  });
  page.on('request', (request) => {
    const url = new URL(request.url());
    if (!['127.0.0.1', ''].includes(url.hostname)) wrong.push(`a request to ${url.host}`);
  });
};

export const test = base.extend<{ petak: Petak; role: Role; sound: undefined }>({
  role: ['viewer', { option: true }],
  storageState: async ({ role }, use) => use(stateOf(role)),
  petak: async ({ page }, use) => use(new Petak(page.request)),
  sound: [
    async ({ page }, use) => {
      const wrong: string[] = [];
      watch(page, wrong);
      await use(undefined);
      expect(wrong).toEqual([]);
    },
    { auto: true },
  ],
});
