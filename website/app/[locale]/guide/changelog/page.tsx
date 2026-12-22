import type { Metadata } from "next";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { notFound } from "next/navigation";
import {
  DocsBody,
  DocsPage,
  DocsTitle,
  EditOnGitHub,
} from "fumadocs-ui/layouts/docs/page";
import { ChangelogTimeline } from "@/components/changelog/timeline";
import { GuideBreadcrumbs } from "@/components/guide/layout";
import { changelogEntryAnchor, changelogForClient } from "@/lib/changelog/data";
import { getChangelogDocument } from "@/lib/changelog";
import { getGuideLocales } from "@/lib/guide";

const RELEASES_URL = "https://github.com/OGKevin/cadmus/releases";

type ChangelogParams = { locale: string };

export function generateStaticParams() {
  return getGuideLocales().map((locale) => ({ locale }));
}

export async function generateMetadata({
  params,
}: {
  params: Promise<ChangelogParams>;
}): Promise<Metadata> {
  const { locale } = await params;
  const t = await getTranslations({ locale, namespace: "changelog" });
  return { title: t("title") };
}

export default async function ChangelogRoute({
  params,
}: {
  params: Promise<ChangelogParams>;
}) {
  const { locale } = await params;
  if (!getGuideLocales().includes(locale)) {
    notFound();
  }
  setRequestLocale(locale);

  const t = await getTranslations({ locale, namespace: "changelog" });
  const document = getChangelogDocument();
  const data = changelogForClient(document);
  const currentPath = `/${locale}/guide/changelog/`;
  const toc = document.releases.map((release) => ({
    title: release.title,
    url: `#${changelogEntryAnchor(release)}`,
    depth: 2,
  }));

  return (
    <DocsPage toc={toc} breadcrumb={{ enabled: false }}>
      <GuideBreadcrumbs locale={locale} currentPath={currentPath} />
      <DocsTitle>{t("title")}</DocsTitle>
      <EditOnGitHub href={RELEASES_URL} className="w-fit">
        {t("viewOnGithub")}
      </EditOnGitHub>
      <DocsBody className="not-prose">
        <ChangelogTimeline data={data} locale={locale} />
      </DocsBody>
    </DocsPage>
  );
}
