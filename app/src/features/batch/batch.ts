/**
 * Choices behind the Batch sheet (DESIGN.md §6.10). Names and sizes are
 * planned in Rust (`picos_core::batch::plan`); this turns the sheet's fields
 * into options and the answers into what the sheet shows.
 */
import type { MessageKey } from '../../lib/i18n/index.svelte';
import type {
  BatchFailure,
  BatchIssue,
  BatchItem,
  BatchPlan,
  BatchPlanError,
  BatchResize,
  BatchSummary,
  ExportFormat,
} from '../../lib/ipc/api';

/** A message and what fills it in. */
export interface Message {
  key: MessageKey;
  params?: Record<string, string | number>;
}

/** The format choices: each file's own, or one for all. */
export type FormatChoice = 'keep' | ExportFormat;
export const FORMAT_CHOICES: readonly FormatChoice[] = ['keep', 'jpeg', 'png', 'webp', 'tiff'];

/** The format Rust is told: null keeps each file's own. */
export function formatOf(choice: FormatChoice): ExportFormat | null {
  return choice === 'keep' ? null : choice;
}

export type ResizeMode = BatchResize['kind'];
export const RESIZE_MODES: readonly ResizeMode[] = ['none', 'longEdge', 'percent', 'fit'];

/** The fields of every resize mode, kept while switching between modes. */
export interface ResizeFields {
  longEdge: number;
  percent: number;
  width: number;
  height: number;
}

export const DEFAULT_RESIZE: ResizeFields = { longEdge: 1600, percent: 50, width: 1920, height: 1080 };

/** Results keep their names unless the user asks otherwise; they go to a folder of their own. */
export const DEFAULT_PATTERN = '{name}';

/** Tokens the sheet offers to insert, each with what it stands for. */
export const TOKENS: readonly { token: string; label: MessageKey }[] = [
  { token: '{name}', label: 'batch.token.name' },
  { token: '{n:3}', label: 'batch.token.counter' },
  { token: '{date}', label: 'batch.token.date' },
  { token: '{width}', label: 'batch.token.width' },
  { token: '{height}', label: 'batch.token.height' },
  { token: '{ext}', label: 'batch.token.ext' },
];

/**
 * `value` as a whole number Rust takes as a `u32`. An empty field or one
 * that holds no number becomes 0, which Rust refuses as a size (`badSize`).
 */
export function whole(value: number): number {
  return Number.isFinite(value) ? Math.min(Math.max(Math.round(value), 0), 0xffff_ffff) : 0;
}

/** What `mode` makes of `fields`. */
export function resizeOf(mode: ResizeMode, fields: ResizeFields): BatchResize {
  switch (mode) {
    case 'none':
      return { kind: 'none' };
    case 'longEdge':
      return { kind: 'longEdge', pixels: whole(fields.longEdge) };
    case 'percent':
      return { kind: 'percent', percent: Number.isFinite(fields.percent) ? fields.percent : 0 };
    case 'fit':
      return { kind: 'fit', width: whole(fields.width), height: whole(fields.height) };
  }
}

/** `chosen` with `path` added or removed, in the folder's order. */
export function toggle(chosen: readonly string[], path: string, entries: readonly { path: string }[]): string[] {
  const set = new Set(chosen);
  if (set.has(path)) set.delete(path);
  else set.add(path);
  return entries.map((entry) => entry.path).filter((each) => set.has(each));
}

/** `text` with `token` put in place of the selection from `start` to `end`, and where the caret goes after it. */
export function insertToken(text: string, token: string, start: number, end: number): { text: string; caret: number } {
  const from = Math.min(Math.max(start, 0), text.length);
  const to = Math.min(Math.max(end, from), text.length);
  return { text: text.slice(0, from) + token + text.slice(to), caret: from + token.length };
}

/** How a preview row is marked. */
export type RowState = 'ready' | 'exists' | 'issue';

export function rowState(item: BatchItem): RowState {
  if (item.issue) return 'issue';
  return item.exists ? 'exists' : 'ready';
}

/** Whether a run or a dry run can start: files chosen, options valid, and every result writable as planned. */
export function canRun(plan: BatchPlan | null): plan is BatchPlan {
  return plan !== null && plan.error === null && plan.items.length > 0 && plan.items.every((item) => !item.issue);
}

/** How many results have a file of their name in the folder already, which Run asks about. */
export function existing(plan: BatchPlan | null): number {
  return plan?.items.filter((item) => item.exists).length ?? 0;
}

/** Why the options name or size nothing. */
export function planErrorMessage(error: BatchPlanError): Message {
  switch (error.kind) {
    case 'unknownToken':
    case 'badPadding':
      return { key: `batch.error.${error.kind}`, params: { token: `{${error.token}}` } };
    case 'refusedCharacter':
      return { key: 'batch.error.refusedCharacter', params: { character: shown(error.character) } };
    default:
      return { key: `batch.error.${error.kind}` };
  }
}

/** Why one result cannot be written. */
export function issueMessage(issue: BatchIssue): Message {
  if (issue.kind === 'refusedCharacter') {
    return { key: 'batch.issue.refusedCharacter', params: { character: shown(issue.character) } };
  }
  return { key: `batch.issue.${issue.kind}` };
}

/** Why one file failed in a run. */
export function failureMessage(failure: BatchFailure): MessageKey {
  return `batch.failure.${failure.kind}`;
}

/** A character as a message can show it: control characters by their code. */
function shown(character: string): string {
  const code = character.codePointAt(0) ?? 0;
  return code < 0x20 ? `U+${code.toString(16).toUpperCase().padStart(4, '0')}` : character;
}

/** What a run or a dry run did, counted. */
export interface Tally {
  done: number;
  /** Dry run: files that decoded and would be written. */
  checked: number;
  /** Dry run: of those, files whose name is taken, which a run asks about. */
  wouldAsk: number;
  skipped: number;
  failed: number;
  /** Files a cancel stopped or left unstarted. */
  notDone: number;
}

export function tally(summary: BatchSummary): Tally {
  const counts: Tally = { done: 0, checked: 0, wouldAsk: 0, skipped: 0, failed: 0, notDone: 0 };
  for (const outcome of summary.outcomes) {
    switch (outcome?.kind) {
      case 'done':
        counts.done += 1;
        break;
      case 'checked':
        counts.checked += 1;
        if (outcome.exists) counts.wouldAsk += 1;
        break;
      case 'skipped':
        counts.skipped += 1;
        break;
      case 'failed':
        counts.failed += 1;
        break;
      default:
        counts.notDone += 1;
    }
  }
  return counts;
}

/** A file the summary lists by name, with why, and the error in English when there is one. */
export interface Noted {
  source: string;
  message: Message;
  detail?: string;
}

/** The files the summary lists by name: each one skipped, failed, or stopped. */
export function noteworthy(summary: BatchSummary, items: readonly BatchItem[]): Noted[] {
  return summary.outcomes.flatMap((outcome, index): Noted[] => {
    const source = items[index]?.source ?? '';
    switch (outcome?.kind) {
      case 'skipped':
        return [{ source, message: { key: 'batch.skippedItem' } }];
      case 'failed':
        return [{ source, message: { key: failureMessage(outcome.reason) }, detail: outcome.reason.message }];
      case 'cancelled':
        return [{ source, message: { key: 'batch.cancelledItem' } }];
      default:
        return [];
    }
  });
}
