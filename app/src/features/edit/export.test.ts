import { describe, expect, it } from 'vitest';

import { fileName, onlyTurns, savingFormat, suggestedPath } from './export';

describe('suggestedPath', () => {
  const edited = (stem: string) => `${stem}-edited`;

  it('keeps the folder and swaps the extension', () => {
    expect(suggestedPath('C:\\Photos\\IMG_0231.JPG', 'png')).toBe('C:\\Photos\\IMG_0231.png');
    expect(suggestedPath('/home/me/scan.tif', 'jpeg', edited)).toBe('/home/me/scan-edited.jpg');
  });

  it('handles names with no extension, several dots, or a leading dot', () => {
    expect(suggestedPath('/tmp/photo', 'webp')).toBe('/tmp/photo.webp');
    expect(suggestedPath('/tmp/trip.2026.06.heic', 'tiff')).toBe('/tmp/trip.2026.06.tiff');
    expect(suggestedPath('/tmp/.hidden', 'png')).toBe('/tmp/.hidden.png');
  });
});

describe('fileName', () => {
  it('takes the last part of either kind of path', () => {
    expect(fileName('C:\\a\\b.jpg')).toBe('b.jpg');
    expect(fileName('/a/b/c.png')).toBe('c.png');
  });
});

describe('savingFormat', () => {
  it('saves the formats picos writes back as themselves', () => {
    expect(savingFormat('jpeg')).toBe('jpeg');
    expect(savingFormat('tiff')).toBe('tiff');
    expect(savingFormat('gif')).toBeNull();
    expect(savingFormat('avif')).toBeNull();
  });
});

describe('onlyTurns', () => {
  it('is true only for turns and flips', () => {
    expect(onlyTurns([])).toBe(true);
    expect(onlyTurns([{ kind: 'rotate90', turns: 1 }, { kind: 'flip', horizontal: false }])).toBe(true);
    expect(onlyTurns([{ kind: 'rotate90', turns: 1 }, { kind: 'straighten', tenths: 5 }])).toBe(false);
  });
});
