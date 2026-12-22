/// <reference types="vite/client" />

import enMessages from "../messages/en.json";
import { mergeMessages } from "../i18n/merge.ts";
import { defaultLocale, locales } from "../i18n/locales.generated";

type Messages = Record<string, unknown>;

const messageModules = import.meta.glob("../messages/*.json", {
  eager: true,
}) as Record<string, { default: Messages }>;

const messagesByLocale = Object.fromEntries(
  locales.map((locale) => {
    if (locale === defaultLocale) {
      return [locale, enMessages];
    }

    const messageModule = messageModules[`../messages/${locale}.json`];
    const localeMessages = messageModule?.default ?? {};
    return [locale, mergeMessages(enMessages, localeMessages)];
  }),
);

const nextIntl = {
  defaultLocale,
  messagesByLocale,
};

export default nextIntl;
