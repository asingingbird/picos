/**
 * Video playback helpers and reactive lossless container-edit document
 * (`picos_core::video_edit::VideoEditPlan`).
 */
import type { MessageKey } from '../../lib/i18n/index.svelte';
import type { Params } from '../../lib/i18n/format';
import type { VideoEditPlan, VideoFormat } from '../../lib/ipc/api';
import {
  flipHorizontal,
  flipVertical,
  isUpright,
  rotate,
  UPRIGHT,
  type Orientation,
} from '../viewer/orientation';

export const SPEED_STEPS = [0.25, 0.5, 0.75, 1, 1.25, 1.5, 2, 4] as const;

export const MIN_TRIM_SPAN_SECS = 0.05;

/** Formats seconds as `MM:SS.cc` or `H:MM:SS.cc`. */
export function formatTimecode(seconds: number): string {
  const safe = Number.isFinite(seconds) && seconds > 0 ? seconds : 0;
  const totalCs = Math.round(safe * 100);
  const cs = totalCs % 100;
  const totalSecs = Math.floor(totalCs / 100);
  const secs = totalSecs % 60;
  const totalMins = Math.floor(totalSecs / 60);
  const mins = totalMins % 60;
  const hours = Math.floor(totalMins / 60);
  const pad = (n: number) => String(n).padStart(2, '0');
  if (hours > 0) return `${hours}:${pad(mins)}:${pad(secs)}.${pad(cs)}`;
  return `${pad(mins)}:${pad(secs)}.${pad(cs)}`;
}

/** Finds the largest keyframe time `<= target + 0.001`, or `0` if none precede `target`. */
export function snapKeyframeStart(keyframes: readonly number[], target: number): number {
  if (!Number.isFinite(target) || target <= 0) return 0;
  let chosen = 0;
  for (const kf of keyframes) {
    if (kf <= target + 0.001) chosen = kf;
    else break;
  }
  return chosen;
}

/** Steps playback speed up or down along `SPEED_STEPS`. */
export function stepSpeedRate(current: number, delta: -1 | 1): number {
  let idx = 0;
  let bestDist = Infinity;
  for (let i = 0; i < SPEED_STEPS.length; i++) {
    const dist = Math.abs(SPEED_STEPS[i]! - current);
    if (dist < bestDist) {
      bestDist = dist;
      idx = i;
    }
  }
  const next = Math.max(0, Math.min(SPEED_STEPS.length - 1, idx + delta));
  return SPEED_STEPS[next]!;
}

/** Computes the target timestamp for stepping one frame forward or backward. */
export function frameStepTime(
  current: number,
  duration: number,
  fps: number,
  delta: -1 | 1,
): number {
  const safeFps = Number.isFinite(fps) && fps > 0 ? fps : 30;
  const frameDur = 1 / safeFps;
  const maxTime = Number.isFinite(duration) && duration > 0 ? duration : current;
  return Math.max(0, Math.min(maxTime, current + delta * frameDur));
}

function splitPath(path: string): { dir: string; stem: string; sep: string } {
  const sep = path.includes('\\') && !path.includes('/') ? '\\' : '/';
  const cut = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\'));
  const dir = cut >= 0 ? path.slice(0, cut + 1) : '';
  const name = cut >= 0 ? path.slice(cut + 1) : path;
  const dot = name.lastIndexOf('.');
  const stem = dot > 0 ? name.slice(0, dot) : name;
  return { dir, stem, sep };
}

/** Suggests a default path for exporting a losslessly edited video copy. */
export function suggestedVideoExportPath(
  sourcePath: string,
  format: VideoFormat,
  rename: (stem: string) => string,
): string {
  const { dir, stem } = splitPath(sourcePath);
  const ext = format === 'mov' ? 'mov' : 'mp4';
  return `${dir}${rename(stem)}.${ext}`;
}

/** Suggests a default path for saving a captured video frame. */
export function suggestedFramePath(
  sourcePath: string,
  seconds: number,
  format: 'png' | 'jpeg',
  rename: (stem: string, time: string) => string,
): string {
  const { dir, stem } = splitPath(sourcePath);
  const timeTag = formatTimecode(seconds).replace(/[:.]/g, '-');
  const ext = format === 'jpeg' ? 'jpg' : 'png';
  return `${dir}${rename(stem, timeTag)}.${ext}`;
}

interface Snapshot {
  trimStart: number;
  trimEnd: number;
  orientation: Orientation;
  muteAudio: boolean;
}

/** Reactive undoable edit state for a lossless MP4 / MOV container edit session. */
export class VideoEditDocument {
  readonly duration: number;
  readonly keyframes: readonly number[];
  readonly hasAudio: boolean;
  readonly editable: boolean;

  trimStart = $state(0);
  trimEnd = $state(0);
  orientation = $state<Orientation>(UPRIGHT);
  muteAudio = $state(false);

  #history = $state<Snapshot[]>([]);
  #future = $state<Snapshot[]>([]);
  #dragOrigin: Snapshot | null = null;

  constructor(options: {
    duration: number;
    keyframes: readonly number[];
    hasAudio: boolean;
    editable: boolean;
  }) {
    const safeDur = Number.isFinite(options.duration) && options.duration > 0 ? options.duration : 0;
    this.duration = safeDur;
    this.keyframes = options.keyframes;
    this.hasAudio = options.hasAudio;
    this.editable = options.editable;
    this.trimEnd = safeDur;
  }

  get canUndo(): boolean {
    return this.#history.length > 0;
  }

  get canRedo(): boolean {
    return this.#future.length > 0;
  }

  get hasTrim(): boolean {
    return this.trimStart > 0.001 || (this.duration > 0 && this.trimEnd < this.duration - 0.001);
  }

  get snappedStart(): number {
    if (this.trimStart <= 0.001) return 0;
    return snapKeyframeStart(this.keyframes, this.trimStart);
  }

  get trimmedDuration(): number {
    return Math.max(0, this.trimEnd - this.trimStart);
  }

  get changed(): boolean {
    return this.hasTrim || !isUpright(this.orientation) || this.muteAudio;
  }

  #snapshot(): Snapshot {
    return {
      trimStart: this.trimStart,
      trimEnd: this.trimEnd,
      orientation: { turns: this.orientation.turns, mirrored: this.orientation.mirrored },
      muteAudio: this.muteAudio,
    };
  }

  #restore(snap: Snapshot): void {
    this.trimStart = snap.trimStart;
    this.trimEnd = snap.trimEnd;
    this.orientation = { turns: snap.orientation.turns, mirrored: snap.orientation.mirrored };
    this.muteAudio = snap.muteAudio;
  }

  #isSame(a: Snapshot, b: Snapshot): boolean {
    return (
      Math.abs(a.trimStart - b.trimStart) < 0.0005 &&
      Math.abs(a.trimEnd - b.trimEnd) < 0.0005 &&
      a.orientation.turns === b.orientation.turns &&
      a.orientation.mirrored === b.orientation.mirrored &&
      a.muteAudio === b.muteAudio
    );
  }

  #commit(next: Partial<Snapshot>): void {
    const prev = this.#snapshot();
    const candidate: Snapshot = {
      trimStart: next.trimStart ?? prev.trimStart,
      trimEnd: next.trimEnd ?? prev.trimEnd,
      orientation: next.orientation ?? prev.orientation,
      muteAudio: next.muteAudio ?? prev.muteAudio,
    };
    if (this.#isSame(candidate, prev)) return;
    this.#history = [...this.#history, prev];
    this.#future = [];
    this.#restore(candidate);
  }

  #clampTrim(start: number, end: number): { trimStart: number; trimEnd: number } {
    if (this.duration <= 0) return { trimStart: 0, trimEnd: 0 };
    const minSpan = Math.min(MIN_TRIM_SPAN_SECS, this.duration);
    const s = Math.max(0, Math.min(this.duration - minSpan, start));
    const e = Math.max(s + minSpan, Math.min(this.duration, end));
    return { trimStart: s, trimEnd: e };
  }

  /** Begins a trim-handle drag so all intermediate moves coalesce into one undo step. */
  beginTrimDrag(): void {
    if (!this.editable) return;
    this.#dragOrigin = this.#snapshot();
  }

  previewIn(time: number): void {
    if (!this.editable) return;
    const minSpan = Math.min(MIN_TRIM_SPAN_SECS, this.duration);
    const s = Math.max(0, Math.min(this.trimEnd - minSpan, time));
    const clamped = this.#clampTrim(s, this.trimEnd);
    this.trimStart = clamped.trimStart;
    this.trimEnd = clamped.trimEnd;
  }

  previewOut(time: number): void {
    if (!this.editable) return;
    const minSpan = Math.min(MIN_TRIM_SPAN_SECS, this.duration);
    const e = Math.min(this.duration, Math.max(this.trimStart + minSpan, time));
    const clamped = this.#clampTrim(this.trimStart, e);
    this.trimStart = clamped.trimStart;
    this.trimEnd = clamped.trimEnd;
  }

  commitTrimDrag(): void {
    const origin = this.#dragOrigin;
    this.#dragOrigin = null;
    if (!this.editable || !origin) return;
    if (this.#isSame(origin, this.#snapshot())) return;
    this.#history = [...this.#history, origin];
    this.#future = [];
  }

  setTrim(start: number, end: number): void {
    if (!this.editable) return;
    this.#commit(this.#clampTrim(start, end));
  }

  setIn(time: number): void {
    if (!this.editable) return;
    const minSpan = Math.min(MIN_TRIM_SPAN_SECS, this.duration);
    const s = Math.max(0, Math.min(this.trimEnd - minSpan, time));
    this.#commit(this.#clampTrim(s, this.trimEnd));
  }

  setOut(time: number): void {
    if (!this.editable) return;
    const minSpan = Math.min(MIN_TRIM_SPAN_SECS, this.duration);
    const e = Math.min(this.duration, Math.max(this.trimStart + minSpan, time));
    this.#commit(this.#clampTrim(this.trimStart, e));
  }

  clearTrim(): void {
    if (!this.editable) return;
    this.#commit({ trimStart: 0, trimEnd: this.duration });
  }

  turn(direction: 1 | -1): void {
    if (!this.editable) return;
    this.#commit({ orientation: rotate(this.orientation, direction) });
  }

  flip(axis: 'horizontal' | 'vertical'): void {
    if (!this.editable) return;
    this.#commit({
      orientation: axis === 'horizontal' ? flipHorizontal(this.orientation) : flipVertical(this.orientation),
    });
  }

  setMuteAudio(muted: boolean): void {
    if (!this.editable || !this.hasAudio) return;
    this.#commit({ muteAudio: muted });
  }

  undo(): void {
    if (!this.editable) return;
    const prev = this.#history[this.#history.length - 1];
    if (!prev) return;
    this.#future = [...this.#future, this.#snapshot()];
    this.#history = this.#history.slice(0, -1);
    this.#restore(prev);
  }

  redo(): void {
    if (!this.editable) return;
    const next = this.#future[this.#future.length - 1];
    if (!next) return;
    this.#history = [...this.#history, this.#snapshot()];
    this.#future = this.#future.slice(0, -1);
    this.#restore(next);
  }

  reset(): void {
    if (!this.editable) return;
    this.#commit({
      trimStart: 0,
      trimEnd: this.duration,
      orientation: UPRIGHT,
      muteAudio: false,
    });
  }

  toPlan(): VideoEditPlan {
    const plan: VideoEditPlan = {
      rotateQuarters: this.orientation.turns % 4,
      mirrorHorizontal: this.orientation.mirrored,
      muteAudio: this.muteAudio,
    };
    if (this.trimStart > 0.001) plan.trimStartSecs = this.trimStart;
    if (this.duration > 0 && this.trimEnd < this.duration - 0.001) plan.trimEndSecs = this.trimEnd;
    return plan;
  }

  summaryItems(t: (key: MessageKey, params?: Params) => string): string[] {
    const items: string[] = [];
    if (this.hasTrim) {
      items.push(
        t('video.summaryTrim', {
          start: formatTimecode(this.snappedStart),
          end: formatTimecode(this.trimEnd),
        }),
      );
    }
    if (this.orientation.turns > 0) {
      items.push(t('video.summaryRotate', { degrees: this.orientation.turns * 90 }));
    }
    if (this.orientation.mirrored) {
      items.push(t('video.summaryFlipH'));
    }
    if (this.muteAudio) {
      items.push(t('video.summaryMute'));
    }
    return items;
  }
}
