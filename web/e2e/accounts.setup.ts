import { expect, test } from '@playwright/test';
import { PASSWORD, stateOf } from './petak';

test('everyone signs in once', async ({ playwright, baseURL }) => {
  const origin = baseURL ?? '';
  const signIn = async (role: 'admin' | 'editor' | 'viewer') => {
    const request = await playwright.request.newContext({ baseURL: origin, extraHTTPHeaders: { origin } });
    const reply = await request.post('/api/session', { data: { email: `${role}@example.com`, password: PASSWORD } });
    expect(reply.ok(), await reply.text()).toBe(true);
    await request.storageState({ path: stateOf(role) });
    return request;
  };
  const admin = await signIn('admin');
  for (const role of ['editor', 'viewer'] as const) {
    await admin.post('/api/users', {
      data: {
        email: `${role}@example.com`,
        name: role === 'editor' ? 'Eva Editor' : 'Vic Viewer',
        role,
        password: PASSWORD,
      },
    });
    await signIn(role);
  }
});
