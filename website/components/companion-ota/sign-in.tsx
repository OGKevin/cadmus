"use client";

import { Button } from "@cloudflare/kumo/components/button";
import { Loader } from "@cloudflare/kumo/components/loader";
import { Text } from "@cloudflare/kumo/components/text";
import {
  ArrowSquareOutIcon,
  CopyIcon,
  GithubLogoIcon,
} from "@phosphor-icons/react";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { Section } from "@/components/section";
import type { OtaSignIn } from "@/lib/companion";
import { copyText } from "@/lib/companion-logs";
import { relativeTime } from "@/lib/companion-ota";
import { Card } from "./card";

const DEVICE_LOGIN_URL = "https://github.com/login/device";

export function SignInCard({
  signIn,
  rejected,
  onStart,
}: {
  signIn: OtaSignIn | null;
  rejected: boolean;
  onStart: () => void;
}) {
  const t = useTranslations("companion.ota");
  const locale = useLocale();
  const [copiedCode, setCopiedCode] = useState<string | null>(null);
  const pending = signIn?.state === "pending";
  const userCode = signIn?.userCode ?? null;
  const userCodeRef = useRef(userCode);

  useEffect(() => {
    userCodeRef.current = userCode;
  }, [userCode]);

  function markCopied(code: string, copied: boolean) {
    if (code !== userCodeRef.current) return;
    setCopiedCode(copied ? code : null);
  }

  async function copyAndOpen() {
    const code = signIn?.userCode ?? "";
    const copying = copyText(code);
    window.open(
      signIn?.verificationUri || DEVICE_LOGIN_URL,
      "_blank",
      "noopener,noreferrer",
    );
    markCopied(code, await copying);
  }

  const message =
    signIn?.state === "expired"
      ? t("signInExpired")
      : signIn?.state === "failed"
        ? t("signInFailed", {
            message: signIn.message || t("installFailed"),
          })
        : rejected
          ? t("signInRejected")
          : t("signInIntro");

  return (
    <Section icon={<GithubLogoIcon size={18} />} title={t("signInTitle")}>
      <Card>
        {pending ? (
          <>
            <Text>{t("signInPending")}</Text>
            <div className="flex items-center gap-3">
              <code className="rounded-lg bg-kumo-tint px-3 py-2 text-2xl tracking-widest">
                {signIn.userCode}
              </code>
              <Button
                icon={CopyIcon}
                type="button"
                variant="secondary"
                onClick={() => {
                  const code = signIn.userCode;
                  void copyText(code).then((copied) =>
                    markCopied(code, copied),
                  );
                }}
              >
                {copiedCode === signIn.userCode ? t("copied") : t("copy")}
              </Button>
            </div>
            <div className="flex flex-wrap gap-2">
              <Button
                icon={ArrowSquareOutIcon}
                type="button"
                variant="secondary"
                onClick={() => void copyAndOpen()}
              >
                {t("copyAndOpen")}
              </Button>
            </div>
            <div className="flex items-center gap-2">
              <Loader size="sm" />
              <Text variant="secondary" size="sm">
                {t("waiting", {
                  time: relativeTime(signIn.expiresAt, locale),
                })}
              </Text>
            </div>
          </>
        ) : (
          <>
            <Text>{message}</Text>
            <Button
              icon={GithubLogoIcon}
              type="button"
              variant="primary"
              onClick={onStart}
            >
              {signIn?.state === "expired" ||
              signIn?.state === "failed" ||
              rejected
                ? t("signInAgain")
                : t("signIn")}
            </Button>
          </>
        )}
      </Card>
    </Section>
  );
}
