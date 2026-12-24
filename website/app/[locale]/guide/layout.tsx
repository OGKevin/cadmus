import { RootProvider } from "fumadocs-ui/provider/next";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { GuideFrame } from "@/components/guide/layout";
import { GuideSearchDialog } from "@/components/guide/search/dialog";
import { fumadocsTranslations } from "@/lib/fumadocs-labels";
import { guideSearchHotKey } from "@/lib/guide-search-hotkey";
import "../../../components/guide/layout/guide.css";

export default async function GuideLayout({
  children,
  params,
}: {
  children: React.ReactNode;
  params: Promise<{ locale: string }>;
}) {
  const { locale } = await params;
  setRequestLocale(locale);
  const guide = await getTranslations({ locale, namespace: "guide" });
  const search = await getTranslations({ locale, namespace: "guideSearch" });
  const translations = fumadocsTranslations(
    {
      onThisPage: guide("onThisPage"),
      editPage: guide("editPage"),
      previousPage: guide("previousPage"),
      nextPage: guide("nextPage"),
      skipToContent: guide("skipToContent"),
      noHeadings: guide("noHeadings"),
    },
    { trigger: search("trigger") },
  );

  return (
    <RootProvider
      search={{ SearchDialog: GuideSearchDialog, hotKey: guideSearchHotKey }}
      i18n={{ translations }}
      theme={{
        hotKey: false,
        attribute: ["class", "data-mode"],
        defaultTheme: "system",
        enableSystem: true,
      }}
    >
      <GuideFrame locale={locale}>{children}</GuideFrame>
    </RootProvider>
  );
}
