import type { Metadata } from "next";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { notFound } from "next/navigation";
import {
  DocsBody,
  DocsPage,
  DocsTitle,
  EditOnGitHub,
} from "fumadocs-ui/layouts/docs/page";
import type { CalloutLabels } from "@/components/guide/mdx";
import { GuideBreadcrumbs } from "@/components/guide/layout";
import {
  getGuideLinkOptions,
  getGuideLocales,
  getGuidePage,
  getGuidePages,
} from "@/lib/guide";
import { renderGuidePage } from "@/lib/guide/render";

const EDIT_BASE_URL = "https://github.com/OGKevin/cadmus/edit/master/docs/src";

type GuideRouteParams = {
  locale: string;
  slug?: string[];
};

function isLocale(value: string): boolean {
  return getGuideLocales().includes(value);
}

export function generateStaticParams({
  params,
}: {
  params: { locale: string };
}) {
  if (!isLocale(params.locale)) {
    return [];
  }
  return getGuidePages(params.locale).map((page) => ({ slug: page.slug }));
}

export async function generateMetadata({
  params,
}: {
  params: Promise<GuideRouteParams>;
}): Promise<Metadata> {
  const { locale, slug } = await params;
  if (!isLocale(locale)) {
    return {};
  }
  const page = getGuidePage(locale, slug ?? []);
  return page ? { title: page.title } : {};
}

export default async function GuideRoute({
  params,
}: {
  params: Promise<GuideRouteParams>;
}) {
  const { locale, slug } = await params;
  if (!isLocale(locale)) {
    notFound();
  }
  const page = getGuidePage(locale, slug ?? []);
  if (!page) {
    notFound();
  }
  setRequestLocale(locale);

  const t = await getTranslations({ locale, namespace: "guide" });
  const contentLocale = locale === "en" || page.translated ? locale : "en";
  const calloutT = await getTranslations({
    locale: contentLocale,
    namespace: "guide.callouts",
  });
  const callouts: CalloutLabels = {
    note: calloutT("note"),
    tip: calloutT("tip"),
    important: calloutT("important"),
    warning: calloutT("warning"),
    caution: calloutT("caution"),
  };
  const content = await renderGuidePage(
    page.body,
    page.sourcePath,
    getGuideLinkOptions(locale, page.sourcePath),
    callouts,
  );
  const isUserGuide =
    page.section === "userGuide" || page.section === "overview";

  return (
    <DocsPage toc={page.toc} breadcrumb={{ enabled: false }}>
      <GuideBreadcrumbs locale={locale} currentPath={page.url} />
      <DocsTitle>{page.title}</DocsTitle>
      {!page.translated && locale !== "en" && isUserGuide ? (
        <p
          role="note"
          className="rounded-lg border border-kumo-line bg-kumo-tint px-3 py-2 text-sm text-kumo-subtle"
        >
          {t("notTranslated")}
        </p>
      ) : null}
      <EditOnGitHub
        href={`${EDIT_BASE_URL}/${page.sourcePath}`}
        className="w-fit"
      />
      <DocsBody>{content}</DocsBody>
    </DocsPage>
  );
}
