"use client";

import { useState } from "react";
import { Button } from "@cloudflare/kumo/components/button";
import { Input } from "@cloudflare/kumo/components/input";
import { Text } from "@cloudflare/kumo/components/text";
import { useTranslations } from "next-intl";

export function TokenPrompt({
  invalid,
  onToken,
}: {
  invalid?: boolean;
  onToken: (token: string) => void;
}) {
  const t = useTranslations("companion");
  const [draft, setDraft] = useState("");

  return (
    <form
      className="mx-auto flex w-full max-w-sm flex-col gap-4"
      onSubmit={(event) => {
        event.preventDefault();
        const next = draft.trim();
        if (/^\d{6}$/.test(next)) onToken(next);
      }}
    >
      <Text>{invalid ? t("tokenInvalid") : t("tokenPrompt")}</Text>
      <Input
        aria-label={t("tokenPrompt")}
        className="w-full sm:w-auto"
        autoComplete="one-time-code"
        inputMode="numeric"
        maxLength={6}
        passwordManagerIgnore
        value={draft}
        onChange={(event) => {
          const next = event.target.value.replace(/\D/g, "").slice(0, 6);
          setDraft(next);
        }}
      />
      <Button disabled={!/^\d{6}$/.test(draft)} type="submit" variant="primary">
        {t("tokenSubmit")}
      </Button>
    </form>
  );
}
