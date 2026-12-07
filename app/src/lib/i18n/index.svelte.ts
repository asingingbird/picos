import { en, type MessageKey, type Messages } from './en';
import { detectLocale, format, type Locale, type Params } from './format';
import { zhCN } from './zh-CN';

const catalogs: Record<Locale, Messages> = { en, 'zh-CN': zhCN };

let locale = $state<Locale>(detectLocale(navigator.languages));
document.documentElement.lang = locale;

export const i18n = {
  get locale(): Locale {
    return locale;
  },
  set locale(value: Locale) {
    locale = value;
    document.documentElement.lang = value;
  },
};

/** The message for `key` in the current locale. Reactive inside templates. */
export function t(key: MessageKey, params?: Params): string {
  const template = catalogs[locale][key];
  return params ? format(template, params) : template;
}

export type { MessageKey };
