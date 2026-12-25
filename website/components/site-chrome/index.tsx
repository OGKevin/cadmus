"use client";

import type { ReactNode } from "react";
import { ThemeProvider, type ThemeProviderProps } from "next-themes";
import { usePathname } from "@/i18n/navigation";
import { SiteHeader } from "@/components/site-header/index";

const THEME_PROVIDER_PROPS: Omit<ThemeProviderProps, "children"> = {
  attribute: ["class", "data-mode"],
  defaultTheme: "system",
  enableSystem: true,
  disableTransitionOnChange: true,
};

export function SiteChrome({ children }: { children: ReactNode }) {
  const pathname = usePathname();
  const onGuide = pathname === "/guide" || pathname.startsWith("/guide/");
  const onCompanion =
    pathname === "/companion" || pathname.startsWith("/companion/");
  if (onGuide) {
    return children;
  }

  return (
    <ThemeProvider {...THEME_PROVIDER_PROPS}>
      {onCompanion ? null : <SiteHeader />}
      {children}
    </ThemeProvider>
  );
}
