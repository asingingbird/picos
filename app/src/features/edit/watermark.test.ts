import { describe, expect, it } from 'vitest';

import { en, type MessageKey } from '../../lib/i18n/en';
import { format, type Params } from '../../lib/i18n/format';
import type { Area, EditOp, OpenedImage, Watermark } from '../../lib/ipc/api';
import { opLabel } from './ops';
import {
  defaultSettings,
  dragPlacement,
  formatSetting,
  markText,
  MAX_TEXT,
  problem,
  settingValue,
  trailingWatermark,
  watermarkOp,
  type WatermarkSettings,
} from './watermark';
import { WatermarkTool } from './watermark-tool.svelte';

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

interface Location {
  mark: Watermark;
  answer: (area: Area | null) => void;
}

/** A previewer and a locator whose answers the test gives by hand, in the order requests were made. */
function previews() {
  const requests: Request[] = [];
  const previewer = (op: EditOp) => new Promise<OpenedImage>((answer) => void requests.push({ op, answer }));
  const located: Location[] = [];
  const locator = (mark: Watermark) => new Promise<Area | null>((answer) => void located.push({ mark, answer }));
  return { requests, previewer, located, locator };
}

/** Lets every answer given so far reach the tool, through the loader's and the tool's awaits. */
async function settle(): Promise<void> {
  for (let hop = 0; hop < 5; hop++) await Promise.resolve();
}

const LOGO = { key: '0123456789abcdef0123456789abcdef', name: 'logo.png' };

describe('watermark settings', () => {
  it('start as this year’s copyright sign in white, bottom right, and make that operation', () => {
    const settings = defaultSettings(2026);
    expect(watermarkOp(settings)).toEqual({
      kind: 'watermark',
      mark: { kind: 'text', text: '© 2026', weight: 'regular', color: '#ffffff', shadow: true },
      placement: { kind: 'corner', corner: 'bottomRight', margin: 30 },
      size: 250,
      opacity: 70,
    });
  });

  it('place the mark in the center or tile it, with only that placement’s settings', () => {
    const settings = defaultSettings(2026);
    expect(watermarkOp({ ...settings, position: 'center' })).toEqual(
      expect.objectContaining({ placement: { kind: 'center' } }),
    );
    expect(watermarkOp({ ...settings, position: 'tiled', angle: -20, spacing: 80 })).toEqual(
      expect.objectContaining({ placement: { kind: 'tiled', angle: -20, spacing: 80, offsetX: 0, offsetY: 0 } }),
    );
    expect(watermarkOp({ ...settings, position: 'tiled', offsetX: -150, offsetY: 320 })).toEqual(
      expect.objectContaining({ placement: { kind: 'tiled', angle: 30, spacing: 120, offsetX: -150, offsetY: 320 } }),
    );
    expect(watermarkOp({ ...settings, position: 'free', x: 620, y: 180, margin: 90 })).toEqual(
      expect.objectContaining({ placement: { kind: 'free', x: 620, y: 180 } }),
    );
    expect(watermarkOp({ ...settings, position: 'topLeft', margin: 0 })).toEqual(
      expect.objectContaining({ placement: { kind: 'corner', corner: 'topLeft', margin: 0 } }),
    );
  });

  it('make no operation without text or without a chosen image, and say which', () => {
    const settings = defaultSettings(2026);
    for (const text of ['', '   ', '\t\n']) {
      expect(problem({ ...settings, text })).toBe('emptyText');
      expect(watermarkOp({ ...settings, text })).toBeNull();
    }
    expect(problem({ ...settings, content: 'image' })).toBe('noImage');
    expect(watermarkOp({ ...settings, content: 'image' })).toBeNull();
    expect(watermarkOp({ ...settings, content: 'image', image: LOGO })).toEqual(
      expect.objectContaining({ mark: { kind: 'image', ...LOGO } }),
    );
    // An image chosen earlier does not hide that the text is empty.
    expect(problem({ ...settings, text: '', image: LOGO })).toBe('emptyText');
  });

  it('keep the text to one line Rust takes, of at most 500 characters', () => {
    expect(markText('© 2026\tAda\nphoto')).toBe('© 2026 Ada photo');
    const long = '水'.repeat(MAX_TEXT + 20);
    expect(Array.from(markText(long))).toHaveLength(MAX_TEXT);
    // Characters outside the BMP count once, as Rust counts them.
    expect(Array.from(markText('📷'.repeat(MAX_TEXT + 1)))).toHaveLength(MAX_TEXT);
  });

  it('are whole numbers in Rust’s ranges', () => {
    expect(settingValue('size', 5)).toBe(20);
    expect(settingValue('size', 1200)).toBe(1000);
    expect(settingValue('opacity', 0)).toBe(1);
    expect(settingValue('angle', -60)).toBe(-45);
    expect(settingValue('angle', 12.6)).toBe(13);
    expect(settingValue('spacing', Number.NaN)).toBe(0);
    expect(settingValue('margin', 250)).toBe(200);
  });

  it('show shares as percents and the angle with a true minus sign', () => {
    expect(formatSetting('size', 250, t)).toBe('25%');
    expect(formatSetting('margin', 35, t)).toBe('3.5%');
    expect(formatSetting('opacity', 70, t)).toBe('70%');
    expect(formatSetting('angle', -30, t)).toBe('−30°');
    expect(formatSetting('angle', 15, t)).toBe('15°');
  });

  it('come back from the document’s last step when it is a watermark', () => {
    const text: WatermarkSettings = {
      ...defaultSettings(2026),
      text: '© 2026 Ada',
      weight: 'bold',
      color: '#ff3b30',
      shadow: false,
      position: 'topLeft',
      margin: 50,
      size: 400,
      opacity: 35,
    };
    const op = watermarkOp(text)!;
    expect(trailingWatermark([{ kind: 'flip', horizontal: true }, op])).toEqual(text);
    const logo: WatermarkSettings = {
      ...defaultSettings(),
      content: 'image',
      image: LOGO,
      position: 'tiled',
      angle: 30,
      spacing: 150,
      offsetX: -150,
      offsetY: 320,
    };
    expect(trailingWatermark([watermarkOp(logo)!])).toEqual(logo);
    // Dragged, a mark keeps where it went, and the margin it had is forgotten.
    const moved: WatermarkSettings = { ...text, position: 'free', x: 620, y: 1000 };
    expect(trailingWatermark([watermarkOp(moved)!])).toEqual({ ...moved, margin: defaultSettings().margin });
    expect(trailingWatermark([op, { kind: 'flip', horizontal: true }])).toBeNull();
    expect(trailingWatermark([])).toBeNull();
  });

  it('move a dragged mark from where Rust laid it out, its center on the image, and dragged tiles together', () => {
    const settings = defaultSettings(2026);
    // Bottom right, centered at 82.5 % and 90 % of the image.
    const area = { x: 0.7, y: 0.85, width: 0.25, height: 0.1 };
    expect(dragPlacement(settings, area, -0.1, 0.02)).toEqual({ position: 'free', x: 725, y: 920 });
    expect(dragPlacement(settings, area, 0.5, -1.5)).toEqual({ position: 'free', x: 1000, y: 0 });
    // Nothing moves before Rust says where the mark is.
    expect(dragPlacement(settings, null, 0.1, 0.1)).toEqual({});
    // A dragged mark moves on from its own center.
    const free: WatermarkSettings = { ...settings, position: 'free', x: 300, y: 400 };
    expect(dragPlacement(free, area, 0.0504, -0.2)).toEqual({ position: 'free', x: 350, y: 200 });
    const tiles: WatermarkSettings = { ...settings, position: 'tiled', offsetX: 100, offsetY: -950 };
    expect(dragPlacement(tiles, null, 0.25, -0.2)).toEqual({ offsetX: 350, offsetY: -1000 });
  });

  it('name the step in the history by its text or its image', () => {
    const settings = { ...defaultSettings(2026), text: '© 2026 Ada' };
    expect(opLabel(watermarkOp(settings)!, t)).toBe('Watermark “© 2026 Ada”');
    expect(opLabel(watermarkOp({ ...settings, content: 'image', image: LOGO })!, t)).toBe('Watermark “logo.png”');
    expect(opLabel(watermarkOp({ ...settings, position: 'free', x: 120, y: 40 })!, t)).toBe('Watermark “© 2026 Ada”');
    const long = watermarkOp({ ...settings, text: 'All rights reserved by Ada Lovelace, 1843' })!;
    // 31 characters and an ellipsis.
    expect(opLabel(long, t)).toBe('Watermark “All rights reserved by Ada Love…”');
  });
});

describe('WatermarkTool', () => {
  it('previews its first mark at once, then each change, and the image itself without text', async () => {
    const { requests, previewer, locator } = previews();
    const tool = new WatermarkTool(image(1), previewer, locator);
    expect(tool.reopened).toBe(0);
    expect(requests).toHaveLength(1);
    expect(requests[0]!.op).toEqual(watermarkOp(tool.settings));
    requests[0]!.answer(image(2));
    await Promise.resolve();
    await Promise.resolve();
    expect(tool.preview?.id).toBe(2);

    const typed = tool.set({ text: '© 2026 Ada' });
    expect(requests[1]!.op).toEqual(
      expect.objectContaining({ mark: expect.objectContaining({ text: '© 2026 Ada' }) }),
    );
    requests[1]!.answer(image(3));
    await typed;
    expect(tool.preview?.id).toBe(3);

    await tool.set({ text: '' });
    expect(tool.op).toBeNull();
    expect(tool.problem).toBe('emptyText');
    expect(tool.preview).toBeNull();
    expect(requests).toHaveLength(2);
  });

  it('keeps settings in Rust’s ranges and asks for nothing when nothing changes', async () => {
    const { requests, previewer, locator } = previews();
    const tool = new WatermarkTool(image(1), previewer, locator);
    void tool.set({ size: 2000, angle: -90 });
    expect(tool.settings.size).toBe(1000);
    expect(tool.settings.angle).toBe(-45);
    expect(requests).toHaveLength(1);
    await tool.set({ size: 1000 });
    expect(requests).toHaveLength(1);
  });

  it('edits a reopened step: its settings, shown as it was until it changes', () => {
    const { requests, previewer, locator } = previews();
    const settings: WatermarkSettings = { ...defaultSettings(2026), content: 'image', image: LOGO, position: 'center' };
    const tool = new WatermarkTool(image(1), previewer, locator, { settings, shown: image(9) });
    expect(tool.reopened).toBe(1);
    expect(tool.settings).toEqual(settings);
    expect(tool.preview?.id).toBe(9);
    expect(requests).toHaveLength(0);
    expect(tool.op).toEqual(watermarkOp(settings));
    void tool.set({ content: 'text', text: 'Ada' });
    expect(requests).toHaveLength(1);
    expect(requests[0]!.op).toEqual(expect.objectContaining({ mark: expect.objectContaining({ text: 'Ada' }) }));
  });

  it('learns where Rust lays out the mark, a reopened one at once, and never from a stale answer', async () => {
    const { previewer, located, locator } = previews();
    const settings: WatermarkSettings = { ...defaultSettings(2026), position: 'free', x: 300, y: 400 };
    const tool = new WatermarkTool(image(1), previewer, locator, { settings, shown: image(9) });
    expect(located).toHaveLength(1);
    expect(located[0]!.mark).toEqual(watermarkOp(settings));
    const area = { x: 0.175, y: 0.38, width: 0.25, height: 0.04 };
    located[0]!.answer(area);
    await settle();
    expect(tool.area).toEqual(area);

    // Emptied before Rust answers for the larger mark, the text leaves nothing to drag.
    void tool.set({ size: 400 });
    expect(located).toHaveLength(2);
    void tool.set({ text: '' });
    expect(tool.area).toBeNull();
    located[1]!.answer({ ...area, width: 0.4 });
    await settle();
    expect(tool.area).toBeNull();
  });

  it('puts a dragged mark back at a spot, and centers dragged tiles again', () => {
    const { previewer, locator } = previews();
    const tool = new WatermarkTool(image(1), previewer, locator);
    void tool.set({ position: 'free', x: 120, y: 900 });
    void tool.place('topLeft');
    expect(tool.op?.placement).toEqual({ kind: 'corner', corner: 'topLeft', margin: 30 });
    void tool.set({ position: 'tiled', offsetX: 200, offsetY: -50 });
    void tool.place('tiled');
    expect(tool.op?.placement).toEqual({ kind: 'tiled', angle: 30, spacing: 120, offsetX: 0, offsetY: 0 });
  });
});
