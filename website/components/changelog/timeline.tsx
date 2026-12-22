"use client";

import {
  CaretDownIcon,
  CheckIcon,
  CopyIcon,
  WarningIcon,
} from "@phosphor-icons/react";
import {
  useEffect,
  useState,
  type LiHTMLAttributes,
  type ReactNode,
} from "react";
import { useTranslations } from "next-intl";
import {
  changelogEntryAnchor,
  type ClientChangelogDocument,
  type ClientRelease,
} from "@/lib/changelog/data";
import { copyText } from "@/lib/companion-logs";
import type {
  ChangelogProseSection,
  ChangelogSection,
} from "@/lib/changelog/parse.ts";

const COLLAPSE_THRESHOLD = 8;
const COLLAPSED_VISIBLE = 6;
const COPIED_RESET_MS = 2000;
const RELEASE_DATE_FORMATS: Record<string, Intl.DateTimeFormat> = {
  en: new Intl.DateTimeFormat("en-US", {
    day: "numeric",
    month: "short",
    year: "numeric",
    timeZone: "UTC",
  }),
  fr: new Intl.DateTimeFormat("fr-FR", {
    day: "numeric",
    month: "short",
    year: "numeric",
    timeZone: "UTC",
  }),
  it: new Intl.DateTimeFormat("it-IT", {
    day: "numeric",
    month: "short",
    year: "numeric",
    timeZone: "UTC",
  }),
};

const INLINE_MARKDOWN =
  /\[([^\[\]]+)\]\(([^)\s]+)\)|\*\*([^*]+)\*\*|`([^`]+)`/g;

function formatReleaseDate(date: string, locale: string): string {
  const language = locale.split("-")[0] ?? "en";
  const format = RELEASE_DATE_FORMATS[language] ?? RELEASE_DATE_FORMATS.en;
  return format.format(new Date(date));
}

function renderInlineMarkdown(markdown: string): ReactNode[] {
  const nodes: ReactNode[] = [];
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  INLINE_MARKDOWN.lastIndex = 0;

  while ((match = INLINE_MARKDOWN.exec(markdown)) !== null) {
    if (match.index > lastIndex) {
      nodes.push(markdown.slice(lastIndex, match.index));
    }
    if (match[1] && match[2]) {
      const href = match[2];
      const external = /^https?:\/\//i.test(href);
      nodes.push(
        <a
          className="text-kumo-link underline underline-offset-2"
          href={href}
          key={match.index}
          rel={external ? "noreferrer" : undefined}
          target={external ? "_blank" : undefined}
        >
          {match[1]}
        </a>,
      );
    } else if (match[3]) {
      nodes.push(
        <strong className="font-medium text-kumo-default" key={match.index}>
          {match[3]}
        </strong>,
      );
    } else if (match[4]) {
      nodes.push(
        <code
          className="rounded bg-kumo-tint px-1 py-0.5 font-mono text-[0.9em] text-kumo-default"
          key={match.index}
        >
          {match[4]}
        </code>,
      );
    }
    lastIndex = INLINE_MARKDOWN.lastIndex;
  }
  if (lastIndex < markdown.length) {
    nodes.push(markdown.slice(lastIndex));
  }
  return nodes;
}

function BulletItem({
  markdown,
  tone = "default",
  ...props
}: {
  markdown: string;
  tone?: "default" | "danger";
} & LiHTMLAttributes<HTMLLIElement>) {
  return (
    <li
      {...props}
      className={`flex items-start gap-2 ${props.className ?? ""}`}
    >
      <span
        aria-hidden
        className={`mt-2 size-1.5 shrink-0 rounded-full ${
          tone === "danger" ? "bg-kumo-danger" : "bg-kumo-line"
        }`}
      />
      <span className="min-w-0 flex-1 break-words text-base text-kumo-default">
        {renderInlineMarkdown(markdown)}
      </span>
    </li>
  );
}

function CountBadge({ count, danger }: { count: number; danger?: boolean }) {
  return (
    <span
      className={`shrink-0 rounded-full px-2 py-0.5 text-base font-medium tabular-nums ${
        danger
          ? "bg-kumo-base text-kumo-danger"
          : "bg-kumo-tint text-kumo-subtle"
      }`}
    >
      {count}
    </span>
  );
}

function BreakingSection({
  section,
  anchor,
}: {
  section: ChangelogSection;
  anchor: string;
}) {
  const t = useTranslations("changelog");
  return (
    <section className="flex flex-col gap-3 rounded-xl bg-kumo-danger-tint px-5 py-4 ring ring-kumo-danger/30">
      <div className="flex items-center gap-2">
        <span aria-hidden className="h-lh flex items-center text-kumo-danger">
          <WarningIcon size={16} weight="fill" />
        </span>
        <h3 className="text-base font-semibold text-kumo-danger">
          {t("breaking")}
        </h3>
        <CountBadge count={section.items.length} danger />
      </div>
      <ul className="flex flex-col gap-2" data-changelog-group={section.id}>
        {section.items.map((item, index) => (
          <BulletItem
            data-changelog-item=""
            id={`${anchor}-${section.id}-${index}`}
            key={index}
            markdown={item}
            tone="danger"
          />
        ))}
      </ul>
    </section>
  );
}

function CollapsibleSection({
  section,
  anchor,
}: {
  section: ChangelogSection;
  anchor: string;
}) {
  const t = useTranslations("changelog");
  const [open, setOpen] = useState(false);
  const long = section.items.length > COLLAPSE_THRESHOLD;
  const visible = long
    ? section.items.slice(0, COLLAPSED_VISIBLE)
    : section.items;
  const hidden = long ? section.items.slice(COLLAPSED_VISIBLE) : [];

  return (
    <section className="flex flex-col gap-2">
      <div className="flex items-center gap-2">
        <h3 className="text-base font-semibold text-kumo-default">
          {section.title}
        </h3>
        <CountBadge count={section.items.length} />
      </div>
      <ul className="flex flex-col gap-2" data-changelog-group={section.id}>
        {visible.map((item, index) => (
          <BulletItem
            data-changelog-item=""
            id={`${anchor}-${section.id}-${index}`}
            key={index}
            markdown={item}
          />
        ))}
      </ul>
      {long ? (
        <details
          className="group"
          data-changelog-collapse={section.id}
          onToggle={(event) => setOpen(event.currentTarget.open)}
          open={open}
        >
          <summary className="inline-flex w-fit cursor-pointer items-center gap-1.5 rounded-md px-1 py-0.5 text-base font-medium text-kumo-link focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-kumo-brand">
            <span aria-hidden className="h-lh flex items-center">
              <CaretDownIcon size={16} />
            </span>
            {open
              ? t("showLess")
              : t("showAll", { count: section.items.length })}
          </summary>
          <ul className="mt-2 flex flex-col gap-2">
            {hidden.map((item, index) => (
              <BulletItem
                data-changelog-item=""
                id={`${anchor}-${section.id}-${COLLAPSED_VISIBLE + index}`}
                key={COLLAPSED_VISIBLE + index}
                markdown={item}
              />
            ))}
          </ul>
        </details>
      ) : null}
    </section>
  );
}

function CopyAnchorButton({ release }: { release: ClientRelease }) {
  const t = useTranslations("changelog");
  const [copied, setCopied] = useState(false);
  const anchor = changelogEntryAnchor(release);
  const label = t("copyAnchor", { title: release.title });

  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(false), COPIED_RESET_MS);
    return () => window.clearTimeout(timer);
  }, [copied]);

  async function handleCopy() {
    const url = new URL(window.location.href);
    url.hash = anchor;
    if (await copyText(url.href)) setCopied(true);
  }

  return (
    <button
      aria-label={label}
      className="inline-flex size-8 shrink-0 items-center justify-center rounded-lg text-kumo-subtle focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-kumo-brand"
      onClick={handleCopy}
      title={copied ? t("copied") : label}
      type="button"
    >
      <span aria-hidden className="h-lh flex items-center">
        {copied ? <CheckIcon size={16} /> : <CopyIcon size={16} />}
      </span>
      <span aria-live="polite" className="sr-only">
        {copied ? t("copied") : ""}
      </span>
    </button>
  );
}

function ProseSection({ section }: { section: ChangelogProseSection }) {
  return (
    <li className="relative scroll-mt-24" id={section.anchor}>
      <span
        aria-hidden
        className="absolute -start-6 top-2 size-2.5 -translate-x-1/2 rounded-full bg-kumo-line rtl:translate-x-1/2"
      />
      <h2 className="text-lg font-semibold text-kumo-default">
        {section.title}
      </h2>
      <p className="mt-2 text-base text-kumo-default">
        {renderInlineMarkdown(section.content)}
      </p>
    </li>
  );
}

function ReleaseSection({
  release,
  locale,
}: {
  release: ClientRelease;
  locale: string;
}) {
  const anchor = changelogEntryAnchor(release);
  return (
    <li className="relative scroll-mt-24" id={anchor}>
      <span
        aria-hidden
        className="absolute -start-6 top-2 size-2.5 -translate-x-1/2 rounded-full bg-kumo-brand rtl:translate-x-1/2"
      />
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="flex min-w-0 flex-col gap-1">
          <h2 className="text-lg font-semibold text-kumo-default">
            {release.url ? (
              <a
                className="text-kumo-link underline underline-offset-2"
                href={release.url}
                rel="noreferrer"
                target="_blank"
              >
                {release.title}
              </a>
            ) : (
              release.title
            )}
          </h2>
          <time
            className="text-base text-kumo-subtle tabular-nums"
            dateTime={release.date}
          >
            {formatReleaseDate(release.date, locale)}
          </time>
        </div>
        <CopyAnchorButton release={release} />
      </div>
      <div className="mt-4 flex flex-col gap-5">
        {release.sections.map((section) =>
          section.kind === "breaking" ? (
            <BreakingSection
              anchor={anchor}
              key={section.id}
              section={section}
            />
          ) : (
            <CollapsibleSection
              anchor={anchor}
              key={section.id}
              section={section}
            />
          ),
        )}
      </div>
    </li>
  );
}

export function ChangelogTimeline({
  data,
  locale,
}: {
  data: ClientChangelogDocument;
  locale: string;
}) {
  const t = useTranslations("changelog");

  useEffect(() => {
    function revealHash() {
      const id = decodeURIComponent(window.location.hash.slice(1));
      if (!id) return;
      const target = document.getElementById(id);
      if (!target) return;
      let node: HTMLElement | null = target;
      while (node) {
        if (node instanceof HTMLDetailsElement && !node.open) {
          node.open = true;
        }
        node = node.parentElement;
      }
      target.scrollIntoView({ block: "start" });
    }
    revealHash();
    window.addEventListener("hashchange", revealHash);
    window.addEventListener("popstate", revealHash);
    return () => {
      window.removeEventListener("hashchange", revealHash);
      window.removeEventListener("popstate", revealHash);
    };
  }, []);

  if (data.items.length === 0) {
    return <p className="text-base text-kumo-subtle">{t("empty")}</p>;
  }

  return (
    <div className="w-full">
      <ol className="ms-3 mt-6 flex flex-col gap-10 border-s border-kumo-line ps-6">
        {data.items.map((item) =>
          item.type === "release" ? (
            <ReleaseSection
              key={item.release.id}
              locale={locale}
              release={item.release}
            />
          ) : (
            <ProseSection key={item.section.id} section={item.section} />
          ),
        )}
      </ol>
    </div>
  );
}
