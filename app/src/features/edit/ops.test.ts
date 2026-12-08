import { describe, expect, it } from 'vitest';

import { en, type MessageKey } from '../../lib/i18n/en';
import { format, type Params } from '../../lib/i18n/format';
import { formatDegrees, opForAction, opLabel } from './ops';

const t = (key: MessageKey, params?: Params) => (params ? format(en[key], params) : en[key]);

describe('opForAction', () => {
  it('turns the view actions into operations on the image', () => {
    expect(opForAction('rotateRight')).toEqual({ kind: 'rotate90', turns: 1 });
    expect(opForAction('rotateLeft')).toEqual({ kind: 'rotate90', turns: 3 });
    expect(opForAction('flipHorizontal')).toEqual({ kind: 'flip', horizontal: true });
    expect(opForAction('flipVertical')).toEqual({ kind: 'flip', horizontal: false });
    expect(opForAction('next')).toBeNull();
  });
});

describe('opLabel', () => {
  it('names each operation in the history', () => {
    expect(opLabel({ kind: 'rotate90', turns: 1 }, t)).toBe('Rotate Right');
    expect(opLabel({ kind: 'rotate90', turns: 2 }, t)).toBe('Rotate 180°');
    expect(opLabel({ kind: 'rotate90', turns: 3 }, t)).toBe('Rotate Left');
    expect(opLabel({ kind: 'flip', horizontal: false }, t)).toBe('Flip Vertical');
    expect(opLabel({ kind: 'crop', x: 4, y: 2, width: 300, height: 200 }, t)).toBe('Crop to 300 × 200');
    expect(opLabel({ kind: 'resize', width: 64, height: 48, filter: 'nearest' }, t)).toBe('Resize to 64 × 48');
    expect(opLabel({ kind: 'straighten', tenths: -25 }, t)).toBe('Straighten −2.5°');
  });
});

describe('formatDegrees', () => {
  it('shows one decimal and a true minus sign', () => {
    expect(formatDegrees(0)).toBe('0.0°');
    expect(formatDegrees(450)).toBe('45.0°');
    expect(formatDegrees(-3)).toBe('−0.3°');
  });
});
