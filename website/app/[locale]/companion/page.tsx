import { Suspense } from "react";
import type { Viewport } from "next";
import { setRequestLocale } from "next-intl/server";
import { CompanionPage, CompanionQuery } from "@/components/pages/companion";
import { routing } from "@/i18n/routing";

export const viewport: Viewport = {
  width: "device-width",
  initialScale: 1,
  maximumScale: 1,
  userScalable: false,
};

export function generateStaticParams() {
  return routing.locales.map((locale) => ({ locale }));
}

export default async function CompanionRoute({
  params,
}: {
  params: Promise<{ locale: string }>;
}) {
  const { locale } = await params;
  setRequestLocale(locale);

  return (
    <Suspense fallback={<CompanionPage />}>
      <CompanionQuery />
    </Suspense>
  );
}
