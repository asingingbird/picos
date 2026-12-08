/**
 * What the QR sheets show of a code's content and offer to do with it
 * (DESIGN.md §6.6). Reading and writing codes happens in Rust
 * (`picos_core::qr`).
 */
import type { QrContent } from '../../lib/ipc/api';

export type QrKind = QrContent['kind'];

/** The content types the generator offers, in its order. */
export const CREATABLE: readonly QrKind[] = ['url', 'text', 'wifi', 'vcard', 'email', 'phone'];

/** The line a result is listed under: the address, network, name, or the text itself. */
export function headline(content: QrContent): string {
  switch (content.kind) {
    case 'text':
      return content.text;
    case 'url':
      return content.url;
    case 'wifi':
      return content.ssid;
    case 'vcard':
      return content.name;
    case 'email':
      return content.address;
    case 'phone':
      return content.number;
  }
}

/** What Copy puts on the clipboard: a network's password, an address or number, else the code's whole text. */
export function copied(content: QrContent, text: string): string {
  switch (content.kind) {
    case 'wifi':
      return content.password || content.ssid;
    case 'email':
      return content.address;
    case 'phone':
      return content.number;
    case 'url':
      return content.url;
    default:
      return text;
  }
}

/** Whether a result's address can be opened in the browser. */
export function opensInBrowser(content: QrContent): content is Extract<QrContent, { kind: 'url' }> {
  return content.kind === 'url' && /^https?:\/\//i.test(content.url);
}

/** A blank content of `kind`, for the generator's fields. */
export function blank(kind: QrKind): QrContent {
  switch (kind) {
    case 'text':
      return { kind, text: '' };
    case 'url':
      return { kind, url: 'https://' };
    case 'wifi':
      return { kind, ssid: '', password: '', security: 'wpa', hidden: false };
    case 'vcard':
      return { kind, name: '', phone: null, email: null, organization: null, url: null };
    case 'email':
      return { kind, address: '', subject: null, body: null };
    case 'phone':
      return { kind, number: '' };
  }
}

/** An optional field as the content carries it: empty text is no value. */
export const optional = (value: string): string | null => (value.trim() === '' ? null : value);
