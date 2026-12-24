import { hasLocale } from "next-intl";
import { getRequestConfig } from "next-intl/server";
import enMessages from "../messages/en.json";
import { mergeMessages } from "./merge.ts";
import { routing } from "./routing";

export default getRequestConfig(async ({ requestLocale }) => {
  const requested = await requestLocale;
  const locale = hasLocale(routing.locales, requested)
    ? requested
    : routing.defaultLocale;

  const messages =
    locale === routing.defaultLocale
      ? enMessages
      : mergeMessages(
          enMessages,
          (await import(`../messages/${locale}.json`)).default,
        );

  return {
    locale,
    messages,
  };
});
