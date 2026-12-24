// Starts petak on a database of its own, with the demo company in it.

import { execFileSync, spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const web = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const server = resolve(web, '../server');
// The same settings as every other command, also when this does not run through `just`.
if (existsSync(resolve(web, '../.env'))) process.loadEnvFile(resolve(web, '../.env'));
const base = process.env.DATABASE_URL ?? 'postgres://petak:petak@127.0.0.1:5432/petak';
const url = new URL(base);
url.pathname = '/petak_e2e';

const target = process.env.CARGO_TARGET_DIR ?? join(server, 'target');
const petak = join(target, 'debug', process.platform === 'win32' ? 'petak.exe' : 'petak');
if (!existsSync(petak)) throw new Error(`Build petak first: ${petak} does not exist`);

const env = {
  ...process.env,
  DATABASE_URL: url.href,
  PETAK_ADMIN_PASSWORD: 'correct horse battery',
  PETAK_LOG: 'warn',
};
// The name above makes sure that this is never a database with real data in it.
execFileSync('cargo', ['sqlx', 'database', 'drop', '-y', '--force'], { cwd: server, env, stdio: 'inherit' });
execFileSync('cargo', ['sqlx', 'database', 'create'], { cwd: server, env, stdio: 'inherit' });
execFileSync(petak, ['seed', 'demo'], { env, stdio: 'inherit' });
execFileSync(petak, ['admin', 'create', '--email', 'admin@example.com', '--name', 'Ada Admin'], {
  env,
  stdio: 'inherit',
});

const port = process.env.PETAK_E2E_PORT ?? '8099';
const running = spawn(petak, ['serve', '--listen', `127.0.0.1:${port}`, '--web', join(web, 'dist')], {
  env,
  stdio: 'inherit',
});
const stop = () => running.kill();
process.on('SIGTERM', stop);
process.on('SIGINT', stop);
process.on('exit', stop);
running.on('exit', (code) => process.exit(code ?? 1));
