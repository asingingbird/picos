import type { Language } from '../ipc/api';
import { en, type MessageKey, type Messages } from './en';
import { detectLocale, format, type Locale, type Params } from './format';
import { zhCN } from './zh-CN';

const catalogs: Record<Locale, Messages> = { en, 'zh-CN': zhCN };

const detected = detectLocale(navigator.languages);
let locale = $state<Locale>(detected);
document.documentElement.lang = detected;

export const i18n = {
  get locale(): Locale {
    return locale;
  },
  set locale(value: Locale) {
    locale = value;
    document.documentElement.lang = value;
  },
};

/** Shows the interface in `language`, the one chosen in Settings; `system` follows the system's preferred languages. */
export function setLanguage(language: Language): void {
  i18n.locale = language === 'system' ? detectLocale(navigator.languages) : language;
}

/** The message for `key` in the current locale. Reactive inside templates. */
export function t(key: MessageKey, params?: Params): string {
  const template = catalogs[locale][key];
  return params ? format(template, params) : template;
}

export type { MessageKey };
