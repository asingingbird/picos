/**
 * Edit operations as the edit mode offers and names them (DESIGN.md §6.2).
 * The operations themselves are applied in Rust (`picos_core::edit`).
 */
import type { MessageKey } from '../../lib/i18n/index.svelte';
import type { Params } from '../../lib/i18n/format';
import type { EditOp } from '../../lib/ipc/api';
import type { ActionId } from '../../lib/shortcuts';
import { SETTINGS } from './adjust';
import { watermarkLabel } from './watermark';

/** The operation an action adds in edit mode, where turning and flipping change the image itself. */
export function opForAction(id: ActionId): EditOp | null {
  switch (id) {
    case 'rotateRight':
      return { kind: 'rotate90', turns: 1 };
    case 'rotateLeft':
      return { kind: 'rotate90', turns: 3 };
    case 'flipHorizontal':
      return { kind: 'flip', horizontal: true };
    case 'flipVertical':
      return { kind: 'flip', horizontal: false };
    default:
      return null;
  }
}

/** How the history list names `op`. */
export function opLabel(op: EditOp, t: (key: MessageKey, params?: Params) => string): string {
  switch (op.kind) {
    case 'rotate90':
      return t(op.turns === 1 ? 'action.rotateRight' : op.turns === 3 ? 'action.rotateLeft' : 'edit.op.rotate180');
    case 'flip':
      return t(op.horizontal ? 'action.flipHorizontal' : 'action.flipVertical');
    case 'crop':
      return t('edit.op.crop', { width: op.width, height: op.height });
    case 'straighten':
      return t('edit.op.straighten', { degrees: formatDegrees(op.tenths) });
    case 'resize':
      return t('edit.op.resize', { width: op.width, height: op.height });
    case 'annotate':
      return t('edit.op.annotate', { count: op.shapes.length });
    case 'adjust': {
      const changed = SETTINGS.filter((setting) => op[setting] !== 0).map((setting) => t(`adjust.${setting}`));
      return t('adjust.op', { settings: changed.join(t('adjust.separator')) });
    }
    case 'watermark':
      return watermarkLabel(op, t);
  }
}

/** Tenths of a degree as degrees with one decimal and a true minus sign: "−2.5°". */
export function formatDegrees(tenths: number): string {
  const degrees = (Math.abs(tenths) / 10).toFixed(1);
  return `${tenths < 0 ? '−' : ''}${degrees}°`;
}
