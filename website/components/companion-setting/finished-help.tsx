"use client";

import { useTranslations } from "next-intl";

export function FinishedHelp({ inherit }: { inherit: boolean }) {
  const t = useTranslations("companion");
  return (
    <div className="flex flex-col gap-1">
      <span>{t("finishedHelp.intro")}</span>
      <ul className="list-disc pl-4">
        {inherit ? <li>{t("finishedHelp.default")}</li> : null}
        <li>{t("finishedHelp.notify")}</li>
        <li>{t("finishedHelp.close")}</li>
        <li>{t("finishedHelp.next")}</li>
      </ul>
    </div>
  );
}
