import { NextIntlClientProvider, hasLocale } from "next-intl";
import { getMessages, setRequestLocale } from "next-intl/server";
import { notFound } from "next/navigation";
import { RootProvider } from "fumadocs-ui/provider/next";
import { routing } from "@/i18n/routing";
import { ThemeScript } from "@/components/theme-script/index";
import { GuideSearchDialog } from "@/components/guide/search/dialog";
import { fumadocsTranslations } from "@/lib/fumadocs-labels";
import { guideSearchHotKey } from "@/lib/guide-search-hotkey";
import "./explorer.css";

export function generateStaticParams() {
  return routing.locales.map((locale) => ({ locale }));
}

export default async function ExplorerLocaleLayout({
  children,
  params,
}: {
  children: React.ReactNode;
  params: Promise<{ locale: string }>;
}) {
  const { locale } = await params;

  if (!hasLocale(routing.locales, locale)) {
    notFound();
  }

  setRequestLocale(locale);
  const { apiExplorer, companion, docs, guide, guideSearch, language } =
    await getMessages();
  const translations = fumadocsTranslations(
    guide as Parameters<typeof fumadocsTranslations>[0],
    guideSearch as Parameters<typeof fumadocsTranslations>[1],
  );
  return (
    <html lang={locale} suppressHydrationWarning>
      <head>
        <ThemeScript />
      </head>
      <body className="min-h-screen bg-fd-background text-fd-foreground antialiased">
        <NextIntlClientProvider
          messages={{
            apiExplorer,
            companion,
            docs,
            guide,
            guideSearch,
            language,
          }}
        >
          <RootProvider
            search={{
              SearchDialog: GuideSearchDialog,
              hotKey: guideSearchHotKey,
            }}
            i18n={{ translations }}
            theme={{ hotKey: false, attribute: ["class", "data-mode"] }}
          >
            {children}
          </RootProvider>
        </NextIntlClientProvider>
      </body>
    </html>
  );
}
