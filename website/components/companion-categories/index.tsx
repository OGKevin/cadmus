"use client";

import { useState } from "react";
import { Tabs } from "@cloudflare/kumo/components/tabs";
import { useTranslations } from "next-intl";
import { GeneralPage, ImportPage, PowerPage, TelemetryPage } from "./system";
import { IntermissionsPage, LibrariesPage, ReaderPage } from "./reading";
import type { SectionProps } from "./types";

const PAGES = [
  "general",
  "power",
  "reader",
  "libraries",
  "intermissions",
  "telemetry",
  "import",
] as const;

type PageId = (typeof PAGES)[number];

export function SettingsSections(props: SectionProps) {
  const t = useTranslations("companion");
  const [selected, setSelected] = useState<PageId>("general");
  const tabs = PAGES.map((id) => ({ value: id, label: t(`pages.${id}`) }));

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="shrink-0 bg-kumo-base pb-6">
        <Tabs
          tabs={tabs}
          value={selected}
          variant="underline"
          onValueChange={(value) => {
            const page = PAGES.find((id) => id === value);
            if (page) {
              setSelected(page);
            }
          }}
        />
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
        <div className="flex flex-col gap-3 p-0.5">
          {selected === "general" && <GeneralPage {...props} />}
          {selected === "power" && <PowerPage {...props} />}
          {selected === "reader" && <ReaderPage {...props} />}
          {selected === "libraries" && <LibrariesPage {...props} />}
          {selected === "intermissions" && <IntermissionsPage {...props} />}
          {selected === "telemetry" && <TelemetryPage {...props} />}
          {selected === "import" && <ImportPage {...props} />}
        </div>
      </div>
    </div>
  );
}
