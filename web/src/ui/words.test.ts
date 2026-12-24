import { describe, expect, it } from 'vitest';
import {
  ago,
  and,
  count,
  few,
  fullName,
  inside,
  kind,
  kindAndOwner,
  number,
  since,
  span,
  spelled,
  when,
} from './words';

const now = new Date(2026, 11, 24, 12, 0);
const earlier = (minutes: number) => new Date(now.getTime() - minutes * 60_000).toISOString();

describe('words', () => {
  it('counts', () => {
    expect(number(12480)).toBe('12,480');
    expect(count(1, 'pod')).toBe('1 pod');
    expect(count(2, 'pod')).toBe('2 pods');
    expect(count(2, 'proxy', 'proxies')).toBe('2 proxies');
    expect(spelled(9)).toBe('nine');
    expect(spelled(40)).toBe('40');
  });

  it('tells the time', () => {
    expect(when(earlier(188), now)).toBe('Today, 08:52');
    expect(when(earlier(24 * 60 - 280), now)).toBe('Yesterday, 16:40');
    expect(when(earlier(2 * 24 * 60), now)).toBe('2 days ago');
    expect(when(earlier(40 * 24 * 60), now)).toBe('14 Nov 2026');
    expect(since(earlier(188), now)).toBe('08:52');
    expect(since(earlier(40 * 24 * 60), now)).toBe('14 Nov 2026');
    expect(ago(earlier(0), now)).toBe('just now');
    expect(ago(earlier(4), now)).toBe('4 min ago');
    expect(ago(earlier(61), now)).toBe('1 hour ago');
    expect(ago(earlier(3 * 24 * 60), now)).toBe('3 days ago');
    expect(span(earlier(45), now)).toBe('45 min');
    expect(span(earlier(2 * 24 * 60), now)).toBe('2 days');
  });

  it('lists names', () => {
    expect(few(['a', 'b', 'c'], 2)).toBe('a, b, c');
    expect(few(['a', 'b', 'c', 'd'], 2)).toBe('a, b, and 2 more');
    expect(few(['a', 'b'], 2, 500)).toBe('a, b, and 498 more');
    expect(and(['a', 'b', 'c'])).toBe('a, b and c');
    expect(and(['a'])).toBe('a');
  });

  it('says where something is when others have the same name', () => {
    const asset = { name: 'payment', typeName: 'Deployment', team: { name: 'Payment' } };
    expect([fullName(asset), kind(asset), kindAndOwner(asset)]).toEqual([
      'payment',
      'Deployment',
      'Deployment, Payment',
    ]);
    const other = { ...asset, within: 'Staging', team: null };
    expect([fullName(other), kind(other), kindAndOwner(other)]).toEqual([
      'payment (Staging)',
      'Deployment in Staging',
      'Deployment in Staging, No owner',
    ]);
  });

  it('puts type names into sentences', () => {
    expect(inside('Load balancer')).toBe('load balancer');
    for (const name of ['DNS zone', 'StatefulSet', 'CronJob', 'Kubernetes service', 'IoT sensor', '']) {
      expect(inside(name)).toBe(name);
    }
  });
});
