"use client";

import { Button } from "@cloudflare/kumo/components/button";
import { Input } from "@cloudflare/kumo/components/input";
import { Text } from "@cloudflare/kumo/components/text";
import { useTranslations } from "next-intl";
import { useState } from "react";

export function PrNumberLookup({
  busy,
  error,
  onFind,
}: {
  busy: boolean;
  error: string | null;
  onFind: (number: number) => void;
}) {
  const t = useTranslations("companion.ota");
  const [draft, setDraft] = useState("");
  const number = Number(draft);
  const valid =
    draft !== "" &&
    Number.isSafeInteger(number) &&
    number > 0 &&
    number <= 0xffffffff;
  return (
    <form
      className="flex flex-col gap-1"
      onSubmit={(event) => {
        event.preventDefault();
        if (!valid) return;
        onFind(number);
      }}
    >
      <div className="flex gap-2">
        <Input
          aria-label={t("findPlaceholder")}
          className="flex-1"
          inputMode="numeric"
          placeholder={t("findPlaceholder")}
          value={draft}
          onChange={(event) => setDraft(event.target.value.replace(/\D/g, ""))}
        />
        <Button disabled={!valid || busy} type="submit" variant="primary">
          {t("find")}
        </Button>
      </div>
      {error ? (
        <Text variant="error" size="sm">
          {error}
        </Text>
      ) : null}
    </form>
  );
}
