import { defineConfig, devices } from '@playwright/test';

const PORT = Number(process.env.PETAK_E2E_PORT ?? 8099);

export default defineConfig({
  testDir: 'e2e',
  outputDir: 'test-results',
  fullyParallel: true,
  forbidOnly: Boolean(process.env.CI),
  retries: 0,
  // More browsers than this only wait for each other.
  workers: 4,
  reporter: process.env.CI ? [['github'], ['html', { open: 'never' }]] : 'list',
  timeout: 20_000,
  expect: { timeout: 6_000 },
  use: {
    ...devices['Desktop Chrome'],
    baseURL: `http://127.0.0.1:${PORT}`,
    viewport: { width: 1440, height: 900 },
    trace: 'retain-on-failure',
    permissions: ['clipboard-read', 'clipboard-write'],
  },
  webServer: {
    command: 'node e2e/serve.mjs',
    url: `http://127.0.0.1:${PORT}/api/health`,
    env: { PETAK_E2E_PORT: String(PORT) },
    reuseExistingServer: false,
    timeout: 120_000,
    stdout: 'pipe',
  },
  projects: [
    { name: 'setup', testMatch: 'accounts.setup.ts' },
    // These only look, so they can run at the same time.
    { name: 'look', testMatch: 'look/*.spec.ts', dependencies: ['setup'] },
    // These change the demo company, one after the other, when nobody looks at it any more.
    { name: 'change', testMatch: 'change/*.spec.ts', dependencies: ['look'], fullyParallel: false, workers: 1 },
  ],
});
