import { describe, expect, it } from 'vitest';

import type { BatchItem, BatchPlan, BatchSummary } from '../../lib/ipc/api';
import {
  canRun,
  existing,
  formatOf,
  insertToken,
  issueMessage,
  noteworthy,
  planErrorMessage,
  resizeOf,
  rowState,
  tally,
  toggle,
  whole,
} from './batch';

function item(name: string, extra: Partial<BatchItem> = {}): BatchItem {
  return {
    source: `C:\\Photos\\${name}.jpg`,
    sourceWidth: 4000,
    sourceHeight: 3000,
    name: `${name}.jpg`,
    width: 1600,
    height: 1200,
    format: 'jpeg',
    exists: false,
    animated: false,
    issue: null,
    ...extra,
  };
}

function plan(items: BatchItem[], extra: Partial<BatchPlan> = {}): BatchPlan {
  return { folder: 'C:\\Photos\\picos-batch', error: null, items, ...extra };
}

describe('options', () => {
  it('keeps each format as null and names the others', () => {
    expect(formatOf('keep')).toBeNull();
    expect(formatOf('webp')).toBe('webp');
  });

  it('sends whole pixels, and 0 for a field that holds no number, which Rust refuses', () => {
    const fields = { longEdge: 1599.6, percent: 33.3, width: Number.NaN, height: 1080 };
    expect(resizeOf('none', fields)).toEqual({ kind: 'none' });
    expect(resizeOf('longEdge', fields)).toEqual({ kind: 'longEdge', pixels: 1600 });
    expect(resizeOf('percent', fields)).toEqual({ kind: 'percent', percent: 33.3 });
    expect(resizeOf('fit', fields)).toEqual({ kind: 'fit', width: 0, height: 1080 });
    expect(resizeOf('percent', { ...fields, percent: Number.NaN })).toEqual({ kind: 'percent', percent: 0 });
  });

  it('keeps numbers within what Rust reads as a u32', () => {
    expect(whole(-5)).toBe(0);
    expect(whole(1e12)).toBe(0xffff_ffff);
    expect(whole(Number.POSITIVE_INFINITY)).toBe(0);
  });
});

describe('choosing files', () => {
  const entries = ['a', 'b', 'c', 'd'].map((name) => ({ path: `/p/${name}.jpg` }));

  it('adds and removes files, keeping the folder order', () => {
    expect(toggle(['/p/c.jpg'], '/p/a.jpg', entries)).toEqual(['/p/a.jpg', '/p/c.jpg']);
    expect(toggle(['/p/a.jpg', '/p/c.jpg'], '/p/a.jpg', entries)).toEqual(['/p/c.jpg']);
    expect(toggle([], '/p/d.jpg', entries)).toEqual(['/p/d.jpg']);
  });
});

describe('insertToken', () => {
  it('replaces the selection and puts the caret after the token', () => {
    expect(insertToken('photo-', '{n:3}', 6, 6)).toEqual({ text: 'photo-{n:3}', caret: 11 });
    expect(insertToken('a-XX-b', '{date}', 2, 4)).toEqual({ text: 'a-{date}-b', caret: 8 });
    expect(insertToken('abc', '{name}', 99, 99)).toEqual({ text: 'abc{name}', caret: 9 });
  });
});

describe('the preview', () => {
  it('marks rows that cannot be written before rows whose name is taken', () => {
    expect(rowState(item('a'))).toBe('ready');
    expect(rowState(item('a', { exists: true }))).toBe('exists');
    expect(rowState(item('a', { exists: true, issue: { kind: 'duplicate' } }))).toBe('issue');
  });

  it('lets a batch run only when every result can be written as planned', () => {
    expect(canRun(null)).toBe(false);
    expect(canRun(plan([]))).toBe(false);
    expect(canRun(plan([item('a'), item('b', { exists: true })]))).toBe(true);
    expect(canRun(plan([item('a'), item('b', { issue: { kind: 'tooLarge' } })]))).toBe(false);
    expect(canRun(plan([], { error: { kind: 'unclosed' } }))).toBe(false);
  });

  it('counts the names taken in the folder, which Convert asks about once', () => {
    expect(existing(null)).toBe(0);
    expect(existing(plan([item('a', { exists: true }), item('b'), item('c', { exists: true })]))).toBe(2);
  });

  it('explains pattern errors and issues with what caused them', () => {
    expect(planErrorMessage({ kind: 'unknownToken', token: 'nam' })).toEqual({
      key: 'batch.error.unknownToken',
      params: { token: '{nam}' },
    });
    expect(planErrorMessage({ kind: 'badSize' })).toEqual({ key: 'batch.error.badSize' });
    expect(planErrorMessage({ kind: 'refusedCharacter', character: '\t' })).toEqual({
      key: 'batch.error.refusedCharacter',
      params: { character: 'U+0009' },
    });
    expect(issueMessage({ kind: 'refusedCharacter', character: ':' })).toEqual({
      key: 'batch.issue.refusedCharacter',
      params: { character: ':' },
    });
    expect(issueMessage({ kind: 'unreadable', message: 'damaged' })).toEqual({ key: 'batch.issue.unreadable' });
  });
});

describe('the summary', () => {
  const items = [item('a'), item('b'), item('c'), item('d'), item('e')];

  it('counts what a run did, with files a cancel left as not converted', () => {
    const summary: BatchSummary = {
      folder: 'C:\\Photos\\picos-batch',
      outcomes: [
        { kind: 'done', path: 'C:\\Photos\\picos-batch\\a.jpg', replaced: false },
        { kind: 'skipped', path: 'C:\\Photos\\picos-batch\\b.jpg' },
        { kind: 'failed', reason: { kind: 'decode', message: 'unexpected end of file' } },
        { kind: 'cancelled' },
        null,
      ],
      cancelled: true,
    };
    expect(tally(summary)).toEqual({ done: 1, checked: 0, wouldAsk: 0, skipped: 1, failed: 1, notDone: 2 });
    expect(noteworthy(summary, items)).toEqual([
      { source: items[1]?.source, message: { key: 'batch.skippedItem' } },
      {
        source: items[2]?.source,
        message: { key: 'batch.failure.decode' },
        detail: 'unexpected end of file',
      },
      { source: items[3]?.source, message: { key: 'batch.cancelledItem' } },
    ]);
  });

  it('counts what a dry run found, and the names a run would ask about', () => {
    const summary: BatchSummary = {
      folder: 'C:\\Photos\\picos-batch',
      outcomes: [
        { kind: 'checked', path: 'a.jpg', exists: false },
        { kind: 'checked', path: 'b.jpg', exists: true },
        { kind: 'failed', reason: { kind: 'denied', message: 'Access is denied.' } },
      ],
      cancelled: false,
    };
    expect(tally(summary)).toEqual({ done: 0, checked: 2, wouldAsk: 1, skipped: 0, failed: 1, notDone: 0 });
  });
});
