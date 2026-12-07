import { describe, expect, it } from 'vitest';

import { detectLocale, format } from './format';

describe('format', () => {
  it('fills named placeholders and keeps unknown ones', () => {
    expect(format('{index} of {total}', { index: 3, total: 20 })).toBe('3 of 20');
    expect(format('{missing} stays', {})).toBe('{missing} stays');
  });
});

describe('detectLocale', () => {
  it('maps any Chinese variant to Simplified Chinese', () => {
    expect(detectLocale(['zh-CN'])).toBe('zh-CN');
    expect(detectLocale(['zh-Hans-SG', 'en-US'])).toBe('zh-CN');
  });

  it('uses the first supported language and falls back to English', () => {
    expect(detectLocale(['fr-FR', 'en-GB', 'zh-CN'])).toBe('en');
    expect(detectLocale(['de-DE'])).toBe('en');
    expect(detectLocale([])).toBe('en');
  });
});
