/**
 * One use of the annotate tool, from opening it to Apply or Cancel
 * (DESIGN.md §6.4). The stage draws and edits `shapes`; the edit panel
 * picks the kind of shape and the style. Inside the tool, undo and redo
 * step through the drawing, not the document.
 */
import type { EditOp, OpenedImage, RedactMode, Shape } from '../../lib/ipc/api';
import {
  COLORS,
  layerSvg,
  lineWidthOf,
  lineWidths,
  MAGNIFIER_ZOOMS,
  nextBadgeNumber,
  restyle,
  textSizeOf,
  textSizes,
  type Range,
  type Style,
} from './annotate';
import type { Size } from './crop';

export type AnnotateKind =
  | 'select'
  | 'arrow'
  | 'line'
  | 'rect'
  | 'ellipse'
  | 'pen'
  | 'highlighter'
  | 'text'
  | 'badge'
  | 'redact'
  | 'magnifier';

/** The kinds in the order the panel lists them, with the key that picks each inside the tool. */
export const KINDS: readonly { kind: AnnotateKind; key: string }[] = [
  { kind: 'select', key: 'V' },
  { kind: 'arrow', key: 'A' },
  { kind: 'line', key: 'L' },
  { kind: 'rect', key: 'R' },
  { kind: 'ellipse', key: 'O' },
  { kind: 'pen', key: 'P' },
  { kind: 'highlighter', key: 'H' },
  { kind: 'text', key: 'T' },
  { kind: 'badge', key: 'N' },
  { kind: 'redact', key: 'X' },
  { kind: 'magnifier', key: 'M' },
];

/** The step `trailingAnnotation` takes back, or none. */
export type EarlierAnnotation = Shape[] | null;

/**
 * The shapes of the document's last step when it is an annotation, which opening the tool again
 * edits: a plain copy, since the edit state the app keeps is reactive.
 */
export function trailingAnnotation(ops: readonly EditOp[]): EarlierAnnotation {
  const last = ops.at(-1);
  return last?.kind === 'annotate' ? ($state.snapshot(last.shapes) as Shape[]) : null;
}

/** Text being typed: a new text shape at `at`, or the existing one at `index`. */
export interface TextEdit {
  index: number | null;
  at: { x: number; y: number };
  text: string;
  color: string;
  size: number;
  font?: string;
  italic?: boolean;
}

export class AnnotateTool {
  /** The image annotated: the edit's state before the annotation the tool reopened, if any. */
  readonly image: OpenedImage;
  /** 1 when the document's last step was taken back to edit it here; Cancel puts it back. */
  readonly reopened: 0 | 1;
  readonly size: Size;
  /** The line width and text size sliders' ranges for this image. */
  readonly widths: Range;
  readonly textSizes: Range;

  shapes = $state<Shape[]>([]);
  /** The shape the selection handles are on. */
  selected = $state<number | null>(null);
  kind = $state<AnnotateKind>('arrow');
  color = $state<string>(COLORS[0]);
  width = $state(0);
  textSize = $state(0);
  font = $state<string>('Inter');
  italic = $state(false);
  zoom = $state(MAGNIFIER_ZOOMS.initial);
  fill = $state(false);
  redactMode = $state<RedactMode>('solid');
  editing = $state<TextEdit | null>(null);

  #past = $state<Shape[][]>([]);
  #future = $state<Shape[][]>([]);
  /** The shapes before a change in progress (a drag), recorded once it ends. */
  #before: Shape[] | null = null;
  /** The step a color pick made, which its later colors join while nothing else changed (`setStyle`). */
  #picking: { index: number; shapes: Shape[]; steps: number } | null = null;
  readonly #initial: string;

  constructor(image: OpenedImage, earlier: EarlierAnnotation = null) {
    this.image = image;
    this.reopened = earlier ? 1 : 0;
    this.size = { width: image.info.width, height: image.info.height };
    this.widths = lineWidths(this.size);
    this.textSizes = textSizes(this.size);
    this.width = this.widths.initial;
    this.textSize = this.textSizes.initial;
    this.shapes = earlier ?? [];
    this.#initial = JSON.stringify(this.shapes);
  }

  get style(): Style {
    return {
      color: this.color,
      width: this.width,
      textSize: this.textSize,
      font: this.font,
      italic: this.italic,
      zoom: this.zoom,
      fill: this.fill,
      redactMode: this.redactMode,
    };
  }

  get canUndo(): boolean {
    return this.#past.length > 0;
  }

  get canRedo(): boolean {
    return this.#future.length > 0;
  }

  /** Whether Apply would change the document. */
  get changed(): boolean {
    return this.reopened === 1 || JSON.stringify(this.shapes) !== this.#initial;
  }

  /** What Apply adds: everything drawn as one step, or nothing when nothing is drawn. */
  get op(): EditOp | null {
    if (this.shapes.length === 0) return null;
    const shapes = $state.snapshot(this.shapes) as Shape[];
    return { kind: 'annotate', shapes, svg: layerSvg(shapes, this.size) };
  }

  get nextBadge(): number {
    return nextBadgeNumber(this.shapes);
  }

  /** Replaces the shapes as one step of the drawing's history. */
  commit(next: Shape[]): void {
    this.#past.push($state.snapshot(this.shapes) as Shape[]);
    this.#future = [];
    this.shapes = next;
  }

  add(shape: Shape): void {
    this.commit([...this.shapes, shape]);
    this.selected = this.shapes.length - 1;
  }

  remove(index: number): void {
    this.commit(this.shapes.filter((_, at) => at !== index));
    this.selected = null;
  }

  /** Starts a change made over many events (a drag), recorded as one step when it ends. */
  begin(): void {
    this.#before ??= $state.snapshot(this.shapes) as Shape[];
  }

  /** Changes a shape during `begin` … `end` without recording it. */
  set(index: number, shape: Shape): void {
    this.shapes[index] = shape;
  }

  end(): void {
    const before = this.#before;
    this.#before = null;
    if (before && JSON.stringify(before) !== JSON.stringify(this.shapes)) {
      this.#past.push(before);
      this.#future = [];
    }
  }

  undo(): void {
    const previous = this.#past.pop();
    if (!previous) return;
    this.#future.push($state.snapshot(this.shapes) as Shape[]);
    this.shapes = previous;
    this.selected = null;
  }

  redo(): void {
    const next = this.#future.pop();
    if (!next) return;
    this.#past.push($state.snapshot(this.shapes) as Shape[]);
    this.shapes = next;
    this.selected = null;
  }

  /**
   * Sets part of the style for new shapes, and for the selected one. A
   * `live` change, a color still being picked or a slider still moving,
   * joins the step its first change made, so it undoes at once.
   */
  setStyle(change: Partial<Style>, live = false): void {
    if (change.color !== undefined) this.color = change.color;
    if (change.width !== undefined) this.width = change.width;
    if (change.textSize !== undefined) this.textSize = change.textSize;
    if (change.font !== undefined) this.font = change.font;
    if (change.italic !== undefined) this.italic = change.italic;
    if (change.zoom !== undefined) this.zoom = change.zoom;
    if (change.fill !== undefined) this.fill = change.fill;
    if (change.redactMode !== undefined) this.redactMode = change.redactMode;
    if (this.editing) {
      if (change.color !== undefined) this.editing.color = change.color;
      if (change.textSize !== undefined) this.editing.size = change.textSize;
      if (change.font !== undefined) this.editing.font = change.font === 'Inter' ? undefined : change.font;
      if (change.italic !== undefined) this.editing.italic = change.italic;
    }
    const index = this.selected;
    const shape = index === null ? undefined : this.shapes[index];
    if (index === null || !shape) return;
    const next = restyle(shape, change);
    if (JSON.stringify(next) === JSON.stringify(shape)) return;
    const picking = this.#picking;
    if (live && picking?.index === index && picking.shapes === this.shapes && picking.steps === this.#past.length) {
      this.shapes[index] = next;
      return;
    }
    this.commit(this.shapes.map((old, at) => (at === index ? next : old)));
    this.#picking = live ? { index, shapes: this.shapes, steps: this.#past.length } : null;
  }

  choose(kind: AnnotateKind): void {
    this.kind = kind;
    if (kind !== 'select') this.selected = null;
  }

  /** The kind of shape the style section is about: active text edit, selected shape, else next shape. */
  get styleKind(): AnnotateKind {
    if (this.editing !== null) return 'text';
    const shape = this.selected === null ? undefined : this.shapes[this.selected];
    return shape?.kind ?? this.kind;
  }

  get #selectedShape(): Shape | undefined {
    return this.selected === null ? undefined : this.shapes[this.selected];
  }

  /** The color the style section shows: active text edit's, selected shape's, else next shape's. */
  get shownColor(): string {
    if (this.editing) return this.editing.color;
    const shape = this.#selectedShape;
    if (shape && 'color' in shape) return shape.color;
    return this.color;
  }

  /** The line width the style section shows: the selected shape's, else the one drawn next. */
  get shownWidth(): number {
    const shape = this.#selectedShape;
    return (shape && lineWidthOf(shape)) ?? this.width;
  }

  /** The text size the style section shows, as `shownWidth` does. */
  get shownTextSize(): number {
    if (this.editing) return this.editing.size;
    const shape = this.#selectedShape;
    return (shape && textSizeOf(shape)) ?? this.textSize;
  }

  /** The text font the style section shows. */
  get shownFont(): string {
    if (this.editing) return this.editing.font ?? 'Inter';
    const shape = this.#selectedShape;
    return shape?.kind === 'text' ? (shape.font ?? 'Inter') : this.font;
  }

  /** Whether italic is active for the selected/editing text or next text. */
  get shownItalic(): boolean {
    if (this.editing) return Boolean(this.editing.italic);
    const shape = this.#selectedShape;
    return shape?.kind === 'text' ? Boolean(shape.italic) : this.italic;
  }

  /** Whether fill is active for the selected rect/ellipse or next one. */
  get shownFill(): boolean {
    const shape = this.#selectedShape;
    if (shape && (shape.kind === 'rect' || shape.kind === 'ellipse')) return shape.fill;
    return this.fill;
  }

  /** The redaction mode for the selected redaction shape or next one. */
  get shownRedactMode(): RedactMode {
    const shape = this.#selectedShape;
    return shape?.kind === 'redact' ? shape.mode : this.redactMode;
  }

  /** The magnifier zoom the style section shows, as `shownWidth` does. */
  get shownZoom(): number {
    const shape = this.#selectedShape;
    return shape?.kind === 'magnifier' ? shape.zoom : this.zoom;
  }

  /**
   * Takes a key the tool uses, named as `chordFromEvent` names it: a
   * kind's letter, Delete or Backspace for the selected shape, and Escape
   * to deselect. Anything else (Escape with nothing selected cancels the
   * tool) is left to the app.
   */
  key(chord: string | null): boolean {
    if (chord === 'Delete' || chord === 'Backspace' || chord === 'Escape') {
      if (this.selected === null) return false;
      if (chord === 'Escape') this.selected = null;
      else this.remove(this.selected);
      return true;
    }
    const kind = KINDS.find((entry) => entry.key === chord)?.kind;
    if (!kind) return false;
    this.choose(kind);
    return true;
  }
}
