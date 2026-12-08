/**
 * One use of the resize tool, from opening it to Apply or Cancel; the edit
 * panel shows and changes it.
 */
import type { EditOp, ResizeFilter } from '../../lib/ipc/api';
import type { Size } from './crop';
import { matchingSide, resizeTarget, type ResizeMode } from './resize';

export class ResizeTool {
  /** The size of the image as edited so far. */
  readonly source: Size;
  mode = $state<ResizeMode>('pixels');
  width = $state(0);
  height = $state(0);
  /** Changing one side changes the other to keep the proportions. */
  locked = $state(true);
  percent = $state(100);
  longEdge = $state(0);
  filter = $state<ResizeFilter>('lanczos3');

  constructor(source: Size) {
    this.source = source;
    this.width = source.width;
    this.height = source.height;
    this.longEdge = Math.max(source.width, source.height);
  }

  /** The size Apply resizes to, or null when the input is not one. */
  get target(): Size | null {
    return resizeTarget(this.source, this.mode, this);
  }

  /** The operation Apply adds, or null when there is nothing to change. */
  get op(): EditOp | null {
    const target = this.target;
    if (!target || (target.width === this.source.width && target.height === this.source.height)) return null;
    return { kind: 'resize', width: target.width, height: target.height, filter: this.filter };
  }

  setWidth(width: number): void {
    this.width = width;
    if (this.locked && Number.isFinite(width) && width >= 1) this.height = matchingSide(this.source, width, 'width');
  }

  setHeight(height: number): void {
    this.height = height;
    if (this.locked && Number.isFinite(height) && height >= 1) {
      this.width = matchingSide(this.source, height, 'height');
    }
  }

  setLocked(locked: boolean): void {
    this.locked = locked;
    if (locked) this.setWidth(this.width);
  }
}
