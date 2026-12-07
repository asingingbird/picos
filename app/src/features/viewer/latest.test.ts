import { describe, expect, it } from 'vitest';

import { LatestLoader, SKIPPED } from './latest';

/** A load whose promises the test settles by hand. */
function controlledLoad() {
  const started: string[] = [];
  const pending = new Map<string, { resolve: (value: string) => void; reject: (error: Error) => void }>();
  const waiters = new Map<string, () => void>();
  const load = (target: string) =>
    new Promise<string>((resolve, reject) => {
      started.push(target);
      pending.set(target, { resolve, reject });
      waiters.get(target)?.();
    });
  /** Resolves once the loader has started loading `target`. */
  const startOf = (target: string) =>
    started.includes(target)
      ? Promise.resolve()
      : new Promise<void>((resolve) => waiters.set(target, resolve));
  return { load, started, pending, startOf };
}

describe('LatestLoader', () => {
  it('starts a load at once when idle', async () => {
    const { load, started, pending } = controlledLoad();
    const loader = new LatestLoader(load);
    const result = loader.request('a');
    expect(started).toEqual(['a']);
    pending.get('a')!.resolve('A');
    expect(await result).toBe('A');
  });

  it('skips the targets passed over while a load runs and loads only the newest', async () => {
    const { load, started, pending, startOf } = controlledLoad();
    const loader = new LatestLoader(load);
    const a = loader.request('a');
    const b = loader.request('b');
    const c = loader.request('c');
    const d = loader.request('d');

    expect(await b).toBe(SKIPPED);
    expect(await c).toBe(SKIPPED);
    expect(started).toEqual(['a']);

    pending.get('a')!.resolve('A');
    expect(await a).toBe('A');
    await startOf('d');
    expect(started).toEqual(['a', 'd']);
    pending.get('d')!.resolve('D');
    expect(await d).toBe('D');
  });

  it('passes a failure to its caller and keeps going', async () => {
    const { load, started, pending, startOf } = controlledLoad();
    const loader = new LatestLoader(load);
    const a = loader.request('a');
    const b = loader.request('b');

    pending.get('a')!.reject(new Error('broken file'));
    await expect(a).rejects.toThrow('broken file');
    await startOf('b');
    expect(started).toEqual(['a', 'b']);
    pending.get('b')!.resolve('B');
    expect(await b).toBe('B');
  });
});
