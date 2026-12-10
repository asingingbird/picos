import { describe, expect, it } from 'vitest';

import type { ActionId } from './shortcuts';
import { barLayout, DEFAULT_TITLE_BAR, placeTool, removeTool, shelfTools, stepTool } from './title-bar';

const everywhere = () => true;
const noOcr = (id: ActionId) => id !== 'recognizeText';

describe('title bar layout', () => {
  it('is the default one until the user changes it, without what this system lacks', () => {
    expect(barLayout(null, everywhere)).toEqual(DEFAULT_TITLE_BAR);
    expect(barLayout(null, noOcr).leading).toEqual(['open', 'screenshot', 'scanQr']);
  });

  it('keeps a stored layout in order, each known tool once', () => {
    const stored = { leading: ['pin', 'future', 'open', 'pin'], trailing: ['open', 'info', 'about'] };
    expect(barLayout(stored, everywhere)).toEqual({ leading: ['pin', 'open'], trailing: ['info'] });
  });

  it('puts on the shelf every offered tool the bar lacks', () => {
    const layout = { leading: ['open'], trailing: ['info'] } satisfies Parameters<typeof shelfTools>[0];
    const shelf = shelfTools(layout, noOcr);
    expect(shelf).not.toContain('open');
    expect(shelf).not.toContain('info');
    expect(shelf).not.toContain('recognizeText');
    expect(shelf).toContain('screenshot');
  });

  it('places, moves, and removes tools', () => {
    const layout = barLayout(null, everywhere);
    expect(placeTool(layout, 'pin', 'trailing', 0).trailing).toEqual(['pin', ...DEFAULT_TITLE_BAR.trailing]);
    const moved = placeTool(layout, 'open', 'trailing', 99);
    expect(moved.leading).toEqual(['screenshot', 'scanQr', 'recognizeText']);
    expect(moved.trailing.at(-1)).toBe('open');
    expect(removeTool(layout, 'edit').trailing).toEqual(['copyImage', 'trash', 'commandPalette', 'info']);
  });

  it('steps a tool one place, across the title, and not past either end', () => {
    const layout = { leading: ['open', 'screenshot'], trailing: ['copyImage', 'info'] } as const;
    const bar = { leading: [...layout.leading], trailing: [...layout.trailing] };
    expect(stepTool(bar, 'open', 1).leading).toEqual(['screenshot', 'open']);
    expect(stepTool(bar, 'screenshot', 1)).toEqual({ leading: ['open'], trailing: ['screenshot', 'copyImage', 'info'] });
    expect(stepTool(bar, 'copyImage', -1)).toEqual({ leading: ['open', 'screenshot', 'copyImage'], trailing: ['info'] });
    expect(stepTool(bar, 'open', -1)).toEqual(bar);
    expect(stepTool(bar, 'info', 1)).toEqual(bar);
  });
});
