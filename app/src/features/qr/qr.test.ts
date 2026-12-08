import { describe, expect, it } from 'vitest';

import { copied, opensInBrowser, optional } from './qr';

describe('copied', () => {
  it('copies a network’s password, or its name when it is open', () => {
    const wifi = { kind: 'wifi', ssid: 'Home', password: 'secret', security: 'wpa', hidden: false } as const;
    expect(copied(wifi, 'WIFI:T:WPA;S:Home;P:secret;;')).toBe('secret');
    expect(copied({ ...wifi, password: '', security: 'open' }, 'WIFI:T:nopass;S:Home;;')).toBe('Home');
  });

  it('copies the address or number, not the scheme the code wraps it in', () => {
    expect(copied({ kind: 'email', address: 'a@b.c', subject: 'Hi', body: null }, 'mailto:a@b.c?subject=Hi')).toBe('a@b.c');
    expect(copied({ kind: 'phone', number: '+1 555' }, 'tel:+1%20555')).toBe('+1 555');
  });

  it('copies a contact as the whole card', () => {
    const card = 'BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Ann\r\nEND:VCARD\r\n';
    const content = { kind: 'vcard', name: 'Ann', phone: null, email: null, organization: null, url: null } as const;
    expect(copied(content, card)).toBe(card);
  });
});

describe('opensInBrowser', () => {
  it('opens only web addresses', () => {
    expect(opensInBrowser({ kind: 'url', url: 'HTTPS://example.com' })).toBe(true);
    expect(opensInBrowser({ kind: 'url', url: 'javascript:alert(1)' })).toBe(false);
    expect(opensInBrowser({ kind: 'text', text: 'https://example.com' })).toBe(false);
  });
});

describe('optional', () => {
  it('leaves out a field holding only spaces', () => {
    expect(optional('  ')).toBeNull();
    expect(optional(' Ann ')).toBe(' Ann ');
  });
});
