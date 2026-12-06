import { zhCN, type TranslationKey } from './zh-CN';
import { en } from './en';

export type Language = 'zh-CN' | 'en';
export type { TranslationKey };

const DICTIONARIES: Record<Language, Record<TranslationKey, string>> = {
  'zh-CN': zhCN,
  en,
};

export function translate(
  lang: Language,
  key: TranslationKey,
  vars?: Record<string, string | number>,
): string {
  const dict = DICTIONARIES[lang] ?? zhCN;
  let text = dict[key] ?? zhCN[key] ?? key;
  if (vars) {
    for (const [k, v] of Object.entries(vars)) {
      text = text.replaceAll(`{${k}}`, String(v));
    }
  }
  return text;
}
