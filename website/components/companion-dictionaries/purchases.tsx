"use client";

import { Banner } from "@cloudflare/kumo/components/banner";
import { Button, LinkButton } from "@cloudflare/kumo/components/button";
import { Dialog } from "@cloudflare/kumo/components/dialog";
import { Loader } from "@cloudflare/kumo/components/loader";
import { Radio } from "@cloudflare/kumo/components/radio";
import { Text } from "@cloudflare/kumo/components/text";
import { ArrowSquareOutIcon, WarningCircleIcon } from "@phosphor-icons/react";
import { useLocale, useTranslations } from "next-intl";
import {
  type ReactNode,
  type RefObject,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import {
  companionErrorCode,
  type DictionaryKind,
  type InstallOption,
} from "@/lib/companion";
import {
  formatBytes,
  formatPrice,
  formatTime,
} from "@/lib/companion-dictionaries";
import {
  classifyPurchaseFailure,
  livePurchasesApi,
  paymentLink,
  READER_DICT_SUPPORT_URL,
  type CompanionPurchasesApi,
  type PurchaseFailure,
  type Purchases,
} from "@/lib/companion-reader-dict";
import { ScrollArea } from "@/components/scroll-area";
import { useAnswerOrder } from "./use-answer-order";

const POLL_MS = 5000;

export const EMPTY_PURCHASES: Purchases = {
  dictionaries: [],
  pending: [],
  restore: null,
  licenseRejected: false,
};

export type PurchaseOutcome = "waiting" | "paid" | "expired" | "rejected";

export type RestoreOutcome =
  | { state: "waiting" }
  | { state: "found"; ids: string[] }
  | { state: "expired" }
  | { state: "rejected" };

export function purchaseOutcome(
  id: string,
  previous: Purchases,
  current: Purchases,
): PurchaseOutcome {
  if (current.licenseRejected && !previous.licenseRejected) return "rejected";
  if (current.pending.some((item) => item.id === id)) return "waiting";
  const purchased = current.dictionaries.find((item) => item.id === id);
  if (purchased?.status === "active") return "paid";
  return "expired";
}

export function restoreOutcome(
  previous: Purchases,
  current: Purchases,
): RestoreOutcome {
  if (current.licenseRejected && !previous.licenseRejected) {
    return { state: "rejected" };
  }
  if (current.restore) return { state: "waiting" };
  const before = new Set(
    previous.dictionaries
      .filter((item) => item.status === "active")
      .map((item) => item.id),
  );
  const ids = current.dictionaries
    .filter((item) => item.status === "active" && !before.has(item.id))
    .map((item) => item.id);
  if (ids.length > 0) return { state: "found", ids };
  return { state: "expired" };
}

export type UsePurchasesOptions = {
  token: string;
  api?: CompanionPurchasesApi;
  onTokenRejected?: () => void;
};

export type UsePurchasesResult = {
  purchases: Purchases | null;
  restoreBaseline: Purchases | null;
  error: PurchaseFailure | null;
  reload: () => Promise<void>;
  startPurchase: (
    id: string,
    locale: string,
  ) => Promise<PurchaseFailure | null>;
  startRestore: () => Promise<PurchaseFailure | null>;
  removePurchase: (id: string) => Promise<PurchaseFailure | null>;
};

export function usePurchases({
  token,
  api = livePurchasesApi,
  onTokenRejected,
}: UsePurchasesOptions): UsePurchasesResult {
  const alive = useRef(true);
  const answers = useAnswerOrder();
  const latest = useRef<Purchases | null>(null);
  const onTokenRejectedRef = useRef(onTokenRejected);
  const [purchases, setPurchases] = useState<Purchases | null>(null);
  const [restoreBaseline, setRestoreBaseline] = useState<Purchases | null>(
    null,
  );
  const [error, setError] = useState<PurchaseFailure | null>(null);

  const apply = useCallback((next: Purchases) => {
    latest.current = next;
    setPurchases(next);
    setError(null);
    setRestoreBaseline((current) => {
      if (!next.restore) return current;
      return current?.restore?.code !== next.restore.code ? next : current;
    });
  }, []);

  useEffect(() => {
    onTokenRejectedRef.current = onTokenRejected;
  }, [onTokenRejected]);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const reload = useCallback(async () => {
    const read = answers.begin();
    try {
      const next = await api.getPurchases(token);
      if (!alive.current || !answers.accept(read)) return;
      apply(next);
    } catch (failure) {
      if (!alive.current || answers.outdated(read)) return;
      const classified = classifyPurchaseFailure(failure);
      if (classified === "unauthorized") onTokenRejectedRef.current?.();
      setError(classified);
    }
  }, [api, token, apply, answers]);

  useEffect(() => {
    void (async () => {
      await reload();
    })();
  }, [reload]);

  const hasPending = Boolean(
    purchases && (purchases.pending.length > 0 || purchases.restore !== null),
  );

  useEffect(() => {
    if (!hasPending) return;
    let cancelled = false;
    let running = false;
    const poll = async () => {
      if (cancelled || !alive.current || running) return;
      if (document.visibilityState !== "visible") return;
      running = true;
      const read = answers.begin();
      try {
        const next = await api.getPurchases(token);
        if (cancelled || !alive.current || !answers.accept(read)) return;
        apply(next);
      } catch (failure) {
        if (cancelled || !alive.current || answers.outdated(read)) return;
        const classified = classifyPurchaseFailure(failure);
        if (classified === "unauthorized") onTokenRejectedRef.current?.();
        setError(classified);
      } finally {
        running = false;
      }
    };
    const timer = window.setInterval(() => void poll(), POLL_MS);
    const onVisibility = () => {
      if (document.visibilityState === "visible") void poll();
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [hasPending, api, token, apply, answers]);

  const run = useCallback(
    async (
      request: () => Promise<Purchases>,
      onAnswer?: (next: Purchases) => void,
    ): Promise<PurchaseFailure | null> => {
      try {
        const next = await request();
        if (!alive.current) return null;
        answers.accept(answers.begin());
        apply(next);
        onAnswer?.(next);
        return null;
      } catch (failure) {
        if (!alive.current) return null;
        const classified = classifyPurchaseFailure(failure);
        if (classified === "unauthorized") onTokenRejectedRef.current?.();
        if (classified === "rejected") void reload();
        return classified;
      }
    },
    [reload, apply, answers],
  );

  const startPurchase = useCallback(
    (id: string, locale: string) =>
      run(() => api.startPurchase(token, id, locale)),
    [api, token, run],
  );

  /**
   * The baseline tells which dictionaries the restore added. Without a code the
   * restore is over at once, so it is the purchases from before the request.
   */
  const startRestore = useCallback(() => {
    const before = latest.current ?? EMPTY_PURCHASES;
    return run(
      () => api.startRestore(token),
      (next) =>
        setRestoreBaseline(next.restore ? next : { ...before, restore: null }),
    );
  }, [api, token, run]);

  const removePurchase = useCallback(
    async (id: string): Promise<PurchaseFailure | null> => {
      try {
        const next = await api.removePurchase(token, id);
        if (!alive.current) return null;
        answers.accept(answers.begin());
        apply(next);
        return null;
      } catch (failure) {
        if (!alive.current) return null;
        if (companionErrorCode(failure) === "not_found") {
          void reload();
          return null;
        }
        const classified = classifyPurchaseFailure(failure);
        if (classified === "unauthorized") onTokenRejectedRef.current?.();
        if (classified === "rejected") void reload();
        return classified;
      }
    },
    [api, token, apply, reload, answers],
  );

  return {
    purchases,
    restoreBaseline,
    error,
    reload,
    startPurchase,
    startRestore,
    removePurchase,
  };
}

const KIND_KEYS: Record<DictionaryKind, string> = {
  monolingual: "monolingual",
  bilingual: "bilingual",
  universal: "universal",
  unspecified: "unknown",
};

const FAILURE_KEYS: Record<PurchaseFailure, string> = {
  unauthorized: "other",
  noKey: "noKey",
  unreachable: "unreachable",
  connection: "connection",
  service: "service",
  tooMany: "tooMany",
  rejected: "rejected",
  other: "other",
};

type PurchaseStep =
  "confirm" | "starting" | "waiting" | "paid" | "expired" | "failure";

type RestoreStep = "starting" | "waiting" | "found" | "expired" | "failure";

function DialogShell({ children }: { children: ReactNode }) {
  return (
    <Dialog
      className="top-1/2 flex max-h-[calc(100dvh-2rem)] -translate-y-1/2 flex-col overflow-hidden p-0 sm:top-1/2"
      size="base"
    >
      <ScrollArea contentClassName="p-6" edge="inside">
        {children}
      </ScrollArea>
    </Dialog>
  );
}

function DialogBody({
  children,
  bodyRef,
}: {
  children: ReactNode;
  bodyRef: RefObject<HTMLDivElement | null>;
}) {
  return (
    <div
      className="flex flex-col gap-4 outline-none"
      ref={bodyRef}
      tabIndex={-1}
    >
      {children}
    </div>
  );
}

function useStepFocus(open: boolean, step: string) {
  const ref = useRef<HTMLDivElement>(null);
  const previous = useRef<string | null>(null);
  useEffect(() => {
    if (!open) {
      previous.current = null;
      return;
    }
    if (previous.current !== null && previous.current !== step) {
      ref.current?.focus();
    }
    previous.current = step;
  }, [open, step]);
  return ref;
}

function LiveStatus({ children }: { children: ReactNode }) {
  return (
    <div aria-live="polite" className="sr-only">
      {children}
    </div>
  );
}

function Code({ code, label }: { code: string; label: string }) {
  return (
    <div className="flex flex-col items-center gap-1 rounded-lg bg-kumo-tint px-4 py-3">
      <Text size="sm" variant="secondary">
        {label}
      </Text>
      <span className="font-mono text-2xl font-semibold text-kumo-default">
        {code}
      </span>
    </div>
  );
}

function Waiting({ children }: { children: ReactNode }) {
  const t = useTranslations("companion.dictionaries.purchases");
  return (
    <div className="flex items-start gap-2 text-sm text-kumo-subtle">
      <span className="flex h-lh items-center">
        <Loader aria-label={t("loading")} size="sm" />
      </span>
      <span>{children}</span>
    </div>
  );
}

function Starting({ children }: { children: ReactNode }) {
  const t = useTranslations("companion.dictionaries.purchases");
  return (
    <div className="flex items-start gap-2 text-sm text-kumo-subtle">
      <span className="flex h-lh items-center">
        <Loader aria-label={t("loading")} size="sm" />
      </span>
      <span>{children}</span>
    </div>
  );
}

function Actions({ children }: { children: ReactNode }) {
  return <div className="flex flex-wrap justify-end gap-2">{children}</div>;
}

function VersionChoice({
  options,
  onInstall,
  onLater,
}: {
  options: InstallOption[] | null;
  onInstall: (etymologies: boolean) => void;
  onLater: () => void;
}) {
  const t = useTranslations("companion.dictionaries.purchases");
  const common = useTranslations("companion.dictionaries");
  const [choice, setChoice] = useState<"without" | "with">("without");
  const withoutBytes =
    options?.find((option) => !option.etymologies)?.downloadBytes ?? 0;
  const withBytes =
    options?.find((option) => option.etymologies)?.downloadBytes ?? 0;

  return (
    <>
      <Radio.Group
        appearance="card"
        legend={t("version.legend")}
        onValueChange={(value) =>
          setChoice(value === "with" ? "with" : "without")
        }
        value={choice}
      >
        <Radio.Item
          description={
            withoutBytes > 0
              ? t("version.withoutSize", { size: formatBytes(withoutBytes) })
              : t("version.withoutDefault")
          }
          label={t("version.without")}
          value="without"
        />
        <Radio.Item
          description={
            withBytes > 0
              ? t("version.withSize", { size: formatBytes(withBytes) })
              : t("version.withUnknown")
          }
          label={t("version.with")}
          value="with"
        />
      </Radio.Group>
      <Actions>
        <Button onClick={onLater} type="button" variant="ghost">
          {t("version.later")}
        </Button>
        <Button
          onClick={() => onInstall(choice === "with")}
          type="button"
          variant="primary"
        >
          {common("install")}
        </Button>
      </Actions>
    </>
  );
}

export type PurchaseDialogProps = {
  open: boolean;
  openingKey: number;
  onOpenChange: (open: boolean) => void;
  dictionary: { id: string; name: string; kind: DictionaryKind };
  price: { cents: number; currency: string } | null;
  purchases: Purchases;
  onStart: () => Promise<PurchaseFailure | null>;
  onRestore: () => void;
  onInstall: (etymologies: boolean) => void;
  loadOptions: () => Promise<InstallOption[]>;
};

type PurchaseDialogContentProps = Omit<PurchaseDialogProps, "openingKey">;

export function PurchaseDialog({
  open,
  openingKey,
  onOpenChange,
  ...props
}: PurchaseDialogProps) {
  return (
    <Dialog.Root open={open} onOpenChange={onOpenChange}>
      <DialogShell>
        <PurchaseDialogContent
          {...props}
          key={openingKey}
          onOpenChange={onOpenChange}
          open={open}
        />
      </DialogShell>
    </Dialog.Root>
  );
}

function PurchaseDialogContent({
  open,
  onOpenChange,
  dictionary,
  price,
  purchases,
  onStart,
  onRestore,
  onInstall,
  loadOptions,
}: PurchaseDialogContentProps) {
  const t = useTranslations("companion.dictionaries.purchases");
  const common = useTranslations("companion.dictionaries");
  const locale = useLocale();
  const alive = useRef(true);
  const loadOptionsRef = useRef(loadOptions);
  const [started, setStarted] = useState(
    () =>
      purchases.pending.some((item) => item.id === dictionary.id) ||
      purchases.dictionaries.some(
        (item) => item.id === dictionary.id && item.status === "active",
      ),
  );
  const [baseline, setBaseline] = useState<Purchases>(purchases);
  const [failure, setFailure] = useState<PurchaseFailure | null>(null);
  const [busy, setBusy] = useState(false);
  const [options, setOptions] = useState<InstallOption[] | null>(null);

  useEffect(() => {
    loadOptionsRef.current = loadOptions;
  }, [loadOptions]);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const begin = useCallback(async () => {
    setFailure(null);
    setBusy(true);
    setStarted(true);
    setBaseline(purchases);
    try {
      const result = await onStart();
      if (!alive.current) return;
      if (result !== null) setFailure(result);
    } catch (error) {
      if (!alive.current) return;
      setFailure(classifyPurchaseFailure(error));
    } finally {
      if (alive.current) setBusy(false);
    }
  }, [onStart, purchases]);

  const dictionaryPending =
    purchases.pending.find((item) => item.id === dictionary.id) ?? null;
  const dictionaryActive = purchases.dictionaries.some(
    (item) => item.id === dictionary.id && item.status === "active",
  );
  const effectiveStarted =
    started || dictionaryPending !== null || dictionaryActive;
  const outcome = purchaseOutcome(
    dictionary.id,
    baseline ?? purchases,
    purchases,
  );
  const effectiveFailure: PurchaseFailure | null =
    failure ?? (effectiveStarted && outcome === "rejected" ? "rejected" : null);

  let step: PurchaseStep;
  if (effectiveFailure) step = "failure";
  else if (!effectiveStarted) step = "confirm";
  else if (busy) step = "starting";
  else if (outcome === "waiting" && dictionaryPending) step = "waiting";
  else if (outcome === "paid") step = "paid";
  else step = "expired";

  const bodyRef = useStepFocus(open, step);

  useEffect(() => {
    if (!open || step !== "paid") return;
    let cancelled = false;
    loadOptionsRef.current().then(
      (next) => {
        if (cancelled || !alive.current) return;
        setOptions(next);
      },
      () => {
        if (cancelled || !alive.current) return;
        setOptions(null);
      },
    );
    return () => {
      cancelled = true;
    };
  }, [open, step, dictionary.id]);

  const pendingCode = dictionaryPending?.code ?? "";
  const pendingTime = dictionaryPending
    ? formatTime(dictionaryPending.expires, locale)
    : "";
  const pendingLink = dictionaryPending
    ? paymentLink(dictionaryPending.url)
    : null;
  const activeFailure: PurchaseFailure = effectiveFailure ?? "other";
  const failureKey = FAILURE_KEYS[activeFailure];
  const failureTitle = t(`failures.${failureKey}.title`);
  const failureDescription = t(`failures.${failureKey}.description`);

  let announcement = "";
  if (step === "failure") {
    announcement = `${failureTitle}. ${failureDescription}`;
  } else if (step === "starting") {
    announcement = t("starting");
  } else if (step === "waiting") {
    announcement = t("announce.purchaseWaiting", {
      code: pendingCode,
      time: pendingTime,
    });
  } else if (step === "paid") {
    announcement = t("announce.purchasePaid", { name: dictionary.name });
  } else if (step === "expired") {
    announcement = t("announce.purchaseExpired", { name: dictionary.name });
  }

  return (
    <DialogBody bodyRef={bodyRef}>
      <LiveStatus>{announcement}</LiveStatus>
      {step === "confirm" ? (
        <>
          <Dialog.Title className="text-lg font-semibold">
            {t("purchase.title", { name: dictionary.name })}
          </Dialog.Title>
          <Dialog.Description className="text-sm text-kumo-subtle">
            {t("purchase.description")}
          </Dialog.Description>
          <dl className="grid grid-cols-[7rem_minmax(0,1fr)] gap-x-4 gap-y-2 text-sm">
            <dt className="text-kumo-subtle">{t("purchase.typeLabel")}</dt>
            <dd>{t(`kinds.${KIND_KEYS[dictionary.kind]}`)}</dd>
            <dt className="text-kumo-subtle">{t("purchase.priceLabel")}</dt>
            <dd className="font-medium">
              {price ? formatPrice(price, locale) : common("unknown")}
            </dd>
          </dl>
          <Actions>
            <Button
              onClick={() => onOpenChange(false)}
              type="button"
              variant="ghost"
            >
              {common("cancel")}
            </Button>
            <Button
              onClick={() => void begin()}
              type="button"
              variant="primary"
            >
              {t("purchase.continue")}
            </Button>
          </Actions>
        </>
      ) : step === "starting" ? (
        <>
          <Dialog.Title className="text-lg font-semibold">
            {t("purchase.waitingTitle", { name: dictionary.name })}
          </Dialog.Title>
          <Starting>{t("starting")}</Starting>
        </>
      ) : step === "waiting" ? (
        <>
          <Dialog.Title className="text-lg font-semibold">
            {t("purchase.waitingTitle", { name: dictionary.name })}
          </Dialog.Title>
          <Dialog.Description className="text-sm text-kumo-subtle">
            {t("purchase.checkCode")}
          </Dialog.Description>
          <Code code={pendingCode} label={t("codeLabel")} />
          {pendingLink ? (
            <LinkButton
              className="self-start"
              external
              href={pendingLink}
              icon={ArrowSquareOutIcon}
              rel="noopener noreferrer"
              target="_blank"
              variant="primary"
            >
              {t("purchase.openPayment")}
            </LinkButton>
          ) : (
            <Text variant="error" size="sm">
              {t("purchase.unsafeLink")}
            </Text>
          )}
          <Waiting>{t("purchase.waiting", { time: pendingTime })}</Waiting>
          <Actions>
            <Button
              onClick={() => onOpenChange(false)}
              type="button"
              variant="ghost"
            >
              {common("close")}
            </Button>
          </Actions>
        </>
      ) : step === "paid" ? (
        <>
          <Dialog.Title className="text-lg font-semibold">
            {t("purchase.paidTitle", { name: dictionary.name })}
          </Dialog.Title>
          <Dialog.Description className="text-sm text-kumo-subtle">
            {t("purchase.paidDescription")}
          </Dialog.Description>
          <VersionChoice
            onInstall={(etymologies) => {
              onInstall(etymologies);
              onOpenChange(false);
            }}
            onLater={() => onOpenChange(false)}
            options={options}
          />
        </>
      ) : step === "expired" ? (
        <>
          <Dialog.Title className="text-lg font-semibold">
            {t("purchase.expiredTitle")}
          </Dialog.Title>
          <Dialog.Description className="text-sm text-kumo-subtle">
            {t("purchase.expiredDescription", { name: dictionary.name })}
          </Dialog.Description>
          <Actions>
            <Button
              onClick={() => onOpenChange(false)}
              type="button"
              variant="ghost"
            >
              {common("close")}
            </Button>
            <Button
              onClick={() => void begin()}
              type="button"
              variant="primary"
            >
              {t("purchase.newCode")}
            </Button>
          </Actions>
        </>
      ) : (
        <>
          <Dialog.Title className="text-lg font-semibold">
            {t("purchase.title", { name: dictionary.name })}
          </Dialog.Title>
          <Banner
            description={failureDescription}
            icon={<WarningCircleIcon size={18} />}
            size="sm"
            title={failureTitle}
            variant="error"
          />
          <Actions>
            <Button
              onClick={() => onOpenChange(false)}
              type="button"
              variant={activeFailure === "noKey" ? "secondary" : "ghost"}
            >
              {activeFailure === "noKey" ? common("close") : common("cancel")}
            </Button>
            {activeFailure === "noKey" ? null : activeFailure === "rejected" ? (
              <>
                <Button
                  onClick={() => void begin()}
                  type="button"
                  variant="secondary"
                >
                  {common("tryAgain")}
                </Button>
                <Button
                  onClick={() => {
                    onOpenChange(false);
                    onRestore();
                  }}
                  type="button"
                  variant="primary"
                >
                  {t("rejectedBanner.action")}
                </Button>
              </>
            ) : (
              <Button
                onClick={() => void begin()}
                type="button"
                variant="primary"
              >
                {common("tryAgain")}
              </Button>
            )}
          </Actions>
        </>
      )}
    </DialogBody>
  );
}

export type RestoreDialogProps = {
  open: boolean;
  openingKey: number;
  onOpenChange: (open: boolean) => void;
  purchases: Purchases;
  baseline: Purchases | null;
  installedIds: Set<string>;
  onStart: () => Promise<PurchaseFailure | null>;
  names: (ids: string[]) => string[];
  onShowPurchased: () => void;
};

type RestoreDialogContentProps = Omit<RestoreDialogProps, "openingKey">;

export function RestoreDialog({
  open,
  openingKey,
  onOpenChange,
  ...props
}: RestoreDialogProps) {
  return (
    <Dialog.Root open={open} onOpenChange={onOpenChange}>
      <DialogShell>
        <RestoreDialogContent
          {...props}
          key={openingKey}
          onOpenChange={onOpenChange}
          open={open}
        />
      </DialogShell>
    </Dialog.Root>
  );
}

function RestoreDialogContent({
  open,
  onOpenChange,
  purchases,
  baseline,
  installedIds,
  onStart,
  names,
  onShowPurchased,
}: RestoreDialogContentProps) {
  const t = useTranslations("companion.dictionaries.purchases");
  const common = useTranslations("companion.dictionaries");
  const locale = useLocale();
  const alive = useRef(true);
  const started = useRef(false);
  const [failure, setFailure] = useState<{
    reason: PurchaseFailure;
    /** A restore code was pending when the failed request started. */
    codePending: boolean;
  } | null>(null);
  const [busy, setBusy] = useState(() => !purchases.restore);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const begin = useCallback(async () => {
    const codePending = purchases.restore !== null;
    setFailure(null);
    setBusy(true);
    try {
      const result = await onStart();
      if (!alive.current) return;
      if (result !== null) setFailure({ reason: result, codePending });
    } catch (error) {
      if (!alive.current) return;
      setFailure({ reason: classifyPurchaseFailure(error), codePending });
    } finally {
      if (alive.current) setBusy(false);
    }
  }, [onStart, purchases.restore]);

  useEffect(() => {
    if (started.current) return;
    started.current = true;
    if (purchases.restore) return;
    void (async () => {
      await begin();
    })();
  }, [purchases.restore, begin]);

  const outcome = baseline ? restoreOutcome(baseline, purchases) : null;
  const replacedFailure = failure?.codePending && outcome?.state === "found";
  const effectiveFailure: PurchaseFailure | null =
    (failure && !replacedFailure ? failure.reason : null) ??
    (outcome?.state === "rejected" ? "rejected" : null);

  let step: RestoreStep;
  if (effectiveFailure) step = "failure";
  else if (!baseline) step = purchases.restore ? "waiting" : "starting";
  else if (outcome?.state === "waiting") step = "waiting";
  else if (busy) step = "starting";
  else if (outcome?.state === "found") step = "found";
  else step = "expired";

  const bodyRef = useStepFocus(open, step);

  const restore = purchases.restore;
  const restoreCode = restore?.code ?? "";
  const restoreTime = restore ? formatTime(restore.expires, locale) : "";
  const restoredIds = outcome?.state === "found" ? outcome.ids : [];
  const restoredNames = names(restoredIds);
  const readyNames = names(restoredIds.filter((id) => !installedIds.has(id)));
  const installedNames = names(
    restoredIds.filter((id) => installedIds.has(id)),
  );
  const activeFailure: PurchaseFailure = effectiveFailure ?? "other";
  const failureKey = FAILURE_KEYS[activeFailure];
  const failureTitle = t(`failures.${failureKey}.title`);
  const failureDescription =
    activeFailure === "rejected"
      ? t("restore.rejectedDescription")
      : activeFailure === "connection"
        ? t("restore.connectionDescription")
        : t(`failures.${failureKey}.description`);
  const nothingToRestore = baseline !== null && baseline.restore === null;
  const expiredTitle = nothingToRestore
    ? t("restore.nothingTitle")
    : t("restore.expiredTitle");
  const expiredDescription = nothingToRestore
    ? t("restore.nothingDescription")
    : t("restore.expiredDescription");

  let announcement = "";
  if (step === "failure") {
    announcement = `${failureTitle}. ${failureDescription}`;
  } else if (step === "starting") {
    announcement = t("restore.starting");
  } else if (step === "waiting") {
    announcement = t("announce.restoreWaiting", {
      code: restoreCode,
      time: restoreTime,
    });
  } else if (step === "found") {
    announcement = t("announce.restoreFound", {
      names: restoredNames.join(", "),
    });
  } else if (step === "expired") {
    announcement = nothingToRestore
      ? `${expiredTitle}. ${expiredDescription}`
      : t("announce.restoreExpired");
  }

  return (
    <DialogBody bodyRef={bodyRef}>
      <LiveStatus>{announcement}</LiveStatus>
      {step === "starting" ? (
        <>
          <Dialog.Title className="text-lg font-semibold">
            {t("restore.title")}
          </Dialog.Title>
          <Dialog.Description className="text-sm text-kumo-subtle">
            {t("restore.description")}
          </Dialog.Description>
          <Starting>{t("restore.starting")}</Starting>
          <Actions>
            <Button
              onClick={() => onOpenChange(false)}
              type="button"
              variant="ghost"
            >
              {common("close")}
            </Button>
          </Actions>
        </>
      ) : step === "waiting" ? (
        <>
          <Dialog.Title className="text-lg font-semibold">
            {t("restore.title")}
          </Dialog.Title>
          <Dialog.Description className="text-sm text-kumo-subtle">
            {t("restore.description")}
          </Dialog.Description>
          <ol className="flex list-decimal flex-col gap-2 pl-5 text-sm text-kumo-default">
            <li>{t("restore.step1")}</li>
            <li>{t("restore.step2")}</li>
            <li>{t("restore.step3")}</li>
          </ol>
          <Code code={restoreCode} label={t("codeLabel")} />
          <Waiting>{t("restore.waiting", { time: restoreTime })}</Waiting>
          <Actions>
            <Button
              onClick={() => onOpenChange(false)}
              type="button"
              variant="ghost"
            >
              {common("close")}
            </Button>
            <Button
              disabled={busy}
              onClick={() => void begin()}
              type="button"
              variant="secondary"
            >
              {t("restore.newCode")}
            </Button>
          </Actions>
        </>
      ) : step === "found" ? (
        <>
          <Dialog.Title className="text-lg font-semibold">
            {t("restore.foundTitle")}
          </Dialog.Title>
          {readyNames.length > 0 ? (
            <>
              <Dialog.Description className="text-sm text-kumo-subtle">
                {t("restore.foundDescription")}
              </Dialog.Description>
              <ul className="flex list-disc flex-col gap-1 pl-5 text-sm text-kumo-default">
                {readyNames.map((name) => (
                  <li key={name}>{name}</li>
                ))}
              </ul>
            </>
          ) : null}
          {installedNames.length > 0 ? (
            <>
              <p className="text-sm text-kumo-subtle">
                {t("restore.installedDescription")}
              </p>
              <ul className="flex list-disc flex-col gap-1 pl-5 text-sm text-kumo-default">
                {installedNames.map((name) => (
                  <li key={name}>{name}</li>
                ))}
              </ul>
            </>
          ) : null}
          <Actions>
            <Button
              onClick={() => onOpenChange(false)}
              type="button"
              variant="ghost"
            >
              {common("close")}
            </Button>
            <Button
              onClick={() => {
                onShowPurchased();
                onOpenChange(false);
              }}
              type="button"
              variant="primary"
            >
              {t("restore.showPurchased")}
            </Button>
          </Actions>
        </>
      ) : step === "expired" ? (
        <>
          <Dialog.Title className="text-lg font-semibold">
            {expiredTitle}
          </Dialog.Title>
          <Dialog.Description className="text-sm text-kumo-subtle">
            {expiredDescription}
          </Dialog.Description>
          <Actions>
            <Button
              onClick={() => onOpenChange(false)}
              type="button"
              variant="ghost"
            >
              {common("close")}
            </Button>
            {nothingToRestore ? null : (
              <Button
                onClick={() => void begin()}
                type="button"
                variant="primary"
              >
                {t("restore.newCode")}
              </Button>
            )}
          </Actions>
        </>
      ) : (
        <>
          <Dialog.Title className="text-lg font-semibold">
            {t("restore.title")}
          </Dialog.Title>
          <Banner
            description={failureDescription}
            icon={<WarningCircleIcon size={18} />}
            size="sm"
            title={failureTitle}
            variant="error"
          />
          <Actions>
            <Button
              onClick={() => onOpenChange(false)}
              type="button"
              variant={activeFailure === "noKey" ? "secondary" : "ghost"}
            >
              {activeFailure === "noKey" ? common("close") : common("cancel")}
            </Button>
            {activeFailure === "noKey" ? null : (
              <Button
                onClick={() => void begin()}
                type="button"
                variant="primary"
              >
                {common("tryAgain")}
              </Button>
            )}
          </Actions>
        </>
      )}
    </DialogBody>
  );
}

export type PendingPurchasesProps = {
  purchases: Purchases | null;
  nameOf: (id: string) => string;
  onShowPurchase: (id: string) => void;
  onShowRestore: () => void;
};

export function PendingPurchases({
  purchases,
  nameOf,
  onShowPurchase,
  onShowRestore,
}: PendingPurchasesProps) {
  const t = useTranslations("companion.dictionaries.purchases");
  if (!purchases) return null;
  if (purchases.pending.length === 0 && !purchases.restore) return null;

  return (
    <section
      aria-live="polite"
      className="flex flex-col gap-3 rounded-xl border border-kumo-line bg-kumo-base p-4"
    >
      <Text as="h2" variant="heading">
        {t("pending.title")}
      </Text>
      <ul className="flex flex-col divide-y divide-kumo-line">
        {purchases.pending.map((item) => (
          <li
            className="flex flex-wrap items-center justify-between gap-2 py-3 first:pt-0 last:pb-0"
            key={item.id}
          >
            <div className="flex min-w-0 flex-col gap-1">
              <Text bold>{nameOf(item.id)}</Text>
              <Text size="sm" variant="secondary">
                {t("pending.waiting", { code: item.code })}
              </Text>
            </div>
            <Button
              onClick={() => onShowPurchase(item.id)}
              size="sm"
              type="button"
              variant="secondary"
            >
              {t("pending.showPayment")}
            </Button>
          </li>
        ))}
        {purchases.restore ? (
          <li className="flex flex-wrap items-center justify-between gap-2 py-3 first:pt-0 last:pb-0">
            <div className="flex min-w-0 flex-col gap-1">
              <Text bold>{t("pending.restoreTitle")}</Text>
              <Text size="sm" variant="secondary">
                {t("pending.restoreCode", {
                  code: purchases.restore.code,
                })}
              </Text>
            </div>
            <Button
              onClick={onShowRestore}
              size="sm"
              type="button"
              variant="secondary"
            >
              {t("pending.showCode")}
            </Button>
          </li>
        ) : null}
      </ul>
    </section>
  );
}

export type RemovePurchaseDialogProps = {
  open: boolean;
  name: string;
  onOpenChange: (open: boolean) => void;
  onRemove: () => Promise<PurchaseFailure | null>;
};

export function RemovePurchaseDialog({
  open,
  name,
  onOpenChange,
  onRemove,
}: RemovePurchaseDialogProps) {
  return (
    <Dialog.Root open={open} role="alertdialog" onOpenChange={onOpenChange}>
      <DialogShell>
        <RemovePurchaseDialogContent
          key={String(open)}
          name={name}
          onOpenChange={onOpenChange}
          onRemove={onRemove}
        />
      </DialogShell>
    </Dialog.Root>
  );
}

function RemovePurchaseDialogContent({
  name,
  onOpenChange,
  onRemove,
}: Omit<RemovePurchaseDialogProps, "open">) {
  const t = useTranslations("companion.dictionaries.purchases.removeDialog");
  const common = useTranslations("companion.dictionaries");
  const alive = useRef(true);
  const bodyRef = useRef<HTMLDivElement>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<PurchaseFailure | null>(null);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const remove = useCallback(async () => {
    setFailure(null);
    setBusy(true);
    try {
      const result = await onRemove();
      if (!alive.current) return;
      if (result === null) {
        onOpenChange(false);
        return;
      }
      setFailure(result);
    } catch (error) {
      if (!alive.current) return;
      setFailure(classifyPurchaseFailure(error));
    } finally {
      if (alive.current) setBusy(false);
    }
  }, [onRemove, onOpenChange]);

  const showFailure = failure !== null && failure !== "unauthorized";

  return (
    <DialogBody bodyRef={bodyRef}>
      <Dialog.Title className="text-lg font-semibold">
        {t("title", { name })}
      </Dialog.Title>
      <Dialog.Description className="text-sm text-kumo-subtle">
        {t("description")}
      </Dialog.Description>
      {showFailure ? (
        <Banner
          description={t("failureDescription")}
          icon={<WarningCircleIcon size={18} />}
          size="sm"
          title={t("failureTitle")}
          variant="error"
        />
      ) : null}
      <Actions>
        <Button
          onClick={() => onOpenChange(false)}
          type="button"
          variant="secondary"
        >
          {common("cancel")}
        </Button>
        <Button
          disabled={busy}
          onClick={() => void remove()}
          type="button"
          variant="destructive"
        >
          {t("action")}
        </Button>
      </Actions>
    </DialogBody>
  );
}

export function LicenseRejectedBanner({
  state,
  restoring,
  stacked,
  onRestore,
}: {
  state: "rejected" | "needsRestore";
  restoring: boolean;
  stacked: boolean;
  onRestore: () => void;
}) {
  const t = useTranslations("companion.dictionaries.purchases.rejectedBanner");
  const title = state === "rejected" ? t("title") : t("needsRestore.title");
  const description = t.rich(
    state === "rejected" ? "description" : "needsRestore.description",
    {
      support: (chunks) => (
        <a
          className="text-kumo-link hover:underline"
          href={READER_DICT_SUPPORT_URL}
          rel="noreferrer"
          target="_blank"
        >
          {chunks}
        </a>
      ),
    },
  );
  const showAction = state === "rejected" || !restoring;
  const action = showAction ? (
    <Button onClick={onRestore} size="sm" type="button" variant="secondary">
      {t("action")}
    </Button>
  ) : null;

  return (
    <div aria-atomic="true" aria-live="polite">
      {stacked ? (
        <Banner
          description={
            <div className="flex w-full flex-col items-start gap-3">
              <p>{description}</p>
              {action}
            </div>
          }
          icon={<WarningCircleIcon size={18} />}
          title={title}
          variant="alert"
        />
      ) : (
        <Banner
          action={action}
          description={description}
          icon={<WarningCircleIcon size={18} />}
          title={title}
          variant="alert"
        />
      )}
    </div>
  );
}
