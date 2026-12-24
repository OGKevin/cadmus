"use client";

import type { ReactNode } from "react";
import { usePathname } from "@/i18n/navigation";
import { SiteHeader } from "@/components/site-header/index";

export function SiteChrome({ children }: { children: ReactNode }) {
  const pathname = usePathname();
  const onGuide = pathname === "/guide" || pathname.startsWith("/guide/");
  if (pathname === "/companion" || pathname === "/companion/") {
    return children;
  }
  if (onGuide) {
    return children;
  }

  return (
    <>
      <SiteHeader />
      {children}
    </>
  );
}
