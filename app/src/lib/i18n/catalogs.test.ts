import { describe, expect, it } from 'vitest';

import { en, type MessageKey } from './en';
import { zhCN } from './zh-CN';

/** The `{name}` placeholders a message fills in, sorted. */
function placeholders(message: string): string[] {
  return [...message.matchAll(/\{(\w+)\}/g)].map((match) => match[1]!).sort();
}

describe('message catalogs', () => {
  it('fill in the same placeholders in every language', () => {
    for (const key of Object.keys(en) as MessageKey[]) {
      expect(placeholders(zhCN[key]), key).toEqual(placeholders(en[key]));
    }
  });
});
