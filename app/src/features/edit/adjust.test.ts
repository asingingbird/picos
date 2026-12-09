import { describe, expect, it } from 'vitest';

import { en, type MessageKey } from '../../lib/i18n/en';
import { format, type Params } from '../../lib/i18n/format';
import type { EditOp, OpenedImage } from '../../lib/ipc/api';
import { adjustOp, formatSetting, NO_ADJUSTMENTS, settingValue, trailingAdjustment } from './adjust';
import { AdjustTool } from './adjust-tool.svelte';
import { opLabel } from './ops';

const t = (key: MessageKey, params?: Params) => (params ? format(en[key], params) : en[key]);

function image(id: number): OpenedImage {
  return {
    id,
    path: 'C:/photos/a.jpg',
    name: 'a.jpg',
    info: { format: 'jpeg', width: 6000, height: 4000, orientation: 1, fileSize: 1, animated: false, iccProfile: false },
    webviewNative: false,
  } as OpenedImage;
}

interface Request {
  op: EditOp;
  answer: (image: OpenedImage) => void;
}

/** A previewer whose answers the test gives by hand, in the order requests were made. */
function previews() {
  const requests: Request[] = [];
  const waiters = new Map<number, (request: Request) => void>();
  const previewer = (op: EditOp) =>
    new Promise<OpenedImage>((answer) => {
      const request = { op, answer };
      waiters.get(requests.push(request) - 1)?.(request);
    });
  /** Resolves with request `index` once it has been made. */
  const requested = (index: number) => {
    const made = requests[index];
    return made ? Promise.resolve(made) : new Promise<Request>((resolve) => waiters.set(index, resolve));
  };
  return { requests, previewer, requested };
}

describe('adjustment settings', () => {
  it('are whole numbers in range, and make no operation when all are 0', () => {
    expect(settingValue('exposure', 250)).toBe(200);
    expect(settingValue('contrast', -100.4)).toBe(-100);
    expect(settingValue('tint', 12.6)).toBe(13);
    expect(settingValue('saturation', Number.NaN)).toBe(0);
    expect(adjustOp(NO_ADJUSTMENTS)).toBeNull();
    expect(adjustOp({ ...NO_ADJUSTMENTS, temperature: -5 })).toEqual({
      kind: 'adjust',
      exposure: 0,
      contrast: 0,
      saturation: 0,
      temperature: -5,
      tint: 0,
    });
  });

  it('show stops for exposure and steps for the rest, with true minus signs', () => {
    expect(formatSetting('exposure', 50)).toBe('+0.50');
    expect(formatSetting('exposure', -125)).toBe('−1.25');
    expect(formatSetting('exposure', 0)).toBe('0.00');
    expect(formatSetting('contrast', 25)).toBe('+25');
    expect(formatSetting('tint', -7)).toBe('−7');
  });

  it('name the settings an adjustment changes in the history', () => {
    const op: EditOp = { kind: 'adjust', exposure: 30, contrast: 0, saturation: -20, temperature: 0, tint: 0 };
    expect(opLabel(op, t)).toBe('Adjust Exposure, Saturation');
  });

  it('are taken from the last step only when it is an adjustment', () => {
    const adjust: EditOp = { kind: 'adjust', exposure: 0, contrast: 10, saturation: 0, temperature: 0, tint: 3 };
    expect(trailingAdjustment([{ kind: 'flip', horizontal: true }, adjust])).toEqual({
      exposure: 0,
      contrast: 10,
      saturation: 0,
      temperature: 0,
      tint: 3,
    });
    expect(trailingAdjustment([adjust, { kind: 'flip', horizontal: true }])).toBeNull();
    expect(trailingAdjustment([])).toBeNull();
  });
});

describe('AdjustTool', () => {
  it('builds the operation from its settings and resets them one by one or all at once', () => {
    const tool = new AdjustTool(image(1), previews().previewer);
    expect(tool.op).toBeNull();
    expect(tool.changed).toBe(false);
    tool.set('exposure', 75);
    tool.set('saturation', -300);
    expect(tool.op).toEqual({ kind: 'adjust', exposure: 75, contrast: 0, saturation: -100, temperature: 0, tint: 0 });
    expect(tool.changed).toBe(true);
    tool.reset('exposure');
    expect(tool.settings.exposure).toBe(0);
    expect(tool.op).not.toBeNull();
    tool.resetAll();
    expect(tool.op).toBeNull();
    expect(tool.changed).toBe(false);
  });

  it('sends one preview request at a time, then only the newest settings, and shows each answer', async () => {
    const { requests, previewer, requested } = previews();
    const tool = new AdjustTool(image(1), previewer);
    const first = tool.set('exposure', 10);
    const passedOver = tool.set('exposure', 20);
    const newest = tool.set('exposure', 30);
    await passedOver;
    expect(requests.map((request) => request.op)).toEqual([expect.objectContaining({ exposure: 10 })]);

    requests[0]!.answer(image(2));
    await first;
    // An older preview shows while the newest is made.
    expect(tool.preview?.id).toBe(2);
    const second = await requested(1);
    expect(second.op).toEqual(expect.objectContaining({ exposure: 30 }));

    second.answer(image(3));
    await newest;
    expect(tool.preview?.id).toBe(3);
    expect(requests).toHaveLength(2);
  });

  it('shows the image itself once the settings are back at 0, even if a preview arrives later', async () => {
    const { requests, previewer } = previews();
    const tool = new AdjustTool(image(1), previewer);
    const late = tool.set('contrast', 40);
    await tool.reset('contrast');
    expect(tool.preview).toBeNull();
    requests[0]!.answer(image(2));
    await late;
    expect(tool.preview).toBeNull();
  });

  it('edits a reopened step: its settings, shown as they were, and always a change', () => {
    const settings = { ...NO_ADJUSTMENTS, exposure: -40, tint: 12 };
    const tool = new AdjustTool(image(1), previews().previewer, { settings, shown: image(9) });
    expect(tool.reopened).toBe(1);
    expect(tool.settings).toEqual(settings);
    expect(tool.preview?.id).toBe(9);
    // Applied as it is, the step goes back in.
    expect(tool.changed).toBe(true);
    expect(tool.op).toEqual({ kind: 'adjust', ...settings });
    // Reset to nothing, Apply leaves it out.
    tool.resetAll();
    expect(tool.op).toBeNull();
    expect(tool.preview).toBeNull();
  });
});
