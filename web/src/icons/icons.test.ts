import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { SHAPES } from '../city/building';
import assets from './assets.json';
import { technologyIcon, typeIcon } from './index';
import technologies from './technologies.json';

const folder = import.meta.dirname;
const filesIn = (path: string): string[] =>
  readdirSync(join(folder, path)).flatMap((name) => {
    const inside = `${path}/${name}`;
    return statSync(join(folder, inside)).isDirectory() ? filesIn(inside) : [inside];
  });

describe.each([
  ['assets', assets],
  ['technologies', technologies],
])('%s', (name, entries) => {
  it('has one file for every entry and one entry for every file', () => {
    expect(entries.filter((entry) => !existsSync(join(folder, entry.file)))).toEqual([]);
    expect(filesIn(name).sort()).toEqual(entries.map((entry) => entry.file).sort());
  });

  it('never uses an ID twice', () => {
    expect(new Set(entries.map((entry) => entry.id)).size).toBe(entries.length);
  });

  it('draws every icon with one path', () => {
    for (const entry of entries)
      expect(readFileSync(join(folder, entry.file), 'utf8').match(/<path/g), entry.id).toHaveLength(1);
  });
});

describe('lookup', () => {
  it('gives every type a building and a path', () => {
    for (const { id } of assets) {
      expect(SHAPES).toContain(typeIcon(id).shape);
      expect(typeIcon(id).path, id).not.toBe('');
    }
    for (const { id } of technologies) expect(technologyIcon(id)?.path, id).toBeTruthy();
  });

  it('shows a type that nobody knows as unknown', () => {
    expect(typeIcon('quantum-toaster')).toEqual(typeIcon('unknown'));
  });

  it('knows every type that the Kubernetes collector can report', () => {
    const kinds = new Set(assets.map((entry) => entry.kubernetesKind));
    for (const kind of [
      'Deployment',
      'StatefulSet',
      'DaemonSet',
      'CronJob',
      'Job',
      'Pod',
      'Service',
      'Ingress',
      'Gateway',
      'HTTPRoute',
      'PersistentVolumeClaim',
      'Node',
    ]) {
      expect(kinds).toContain(kind);
    }
    for (const id of ['load-balancer', 'external-api', 'asset-group'])
      expect(typeIcon(id)).not.toEqual(typeIcon('unknown'));
  });
});
