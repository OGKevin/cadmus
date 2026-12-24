"use client";

import {
  ArrowsClockwiseIcon,
  CubeIcon,
  FlaskIcon,
  FolderIcon,
  GearIcon,
  ListBulletsIcon,
  PulseIcon,
  type Icon,
} from "@phosphor-icons/react";
import { useEffect, useMemo, useState } from "react";
import type * as PageTree from "fumadocs-core/page-tree";
import type { AuthField } from "fumadocs-openapi/playground";
import { createOpenAPIPage } from "fumadocs-openapi/ui";
import { useTranslations } from "next-intl";
import {
  DocsFrame,
  type DocsNavSection,
} from "@/components/guide/layout/frame";
import { isServedByDevice } from "@/lib/companion";
import {
  PREFILL_KEY,
  shouldReplaceSessionToken,
  TOKEN_KEY,
} from "@/lib/companion-token";
import {
  groupOperations,
  useFragment,
  type ApiGroup,
  type HttpMethod,
  type OpenAPISpec,
} from "./navigation";
import { ApiMarkdown } from "./markdown";

const SPEC_URL = `${process.env.NEXT_PUBLIC_BASE_PATH ?? ""}${
  process.env.NEXT_PUBLIC_OPENAPI_URL ?? "/openapi.json"
}`;

/**
 * Fills the bearer field with the companion token saved in localStorage.
 *
 * The playground keeps what the field held in `sessionStorage` for the tab and
 * prefers it over `defaultValue`, so an empty value left from before pairing
 * would hide the token. A blank tab value is replaced with the token; a token
 * the user typed in this tab is kept.
 */
function prefillCompanionToken(fields: AuthField[]): AuthField[] {
  const token = window.localStorage.getItem(TOKEN_KEY)?.trim() ?? "";
  if (!token) return fields;
  const lastPrefill = window.sessionStorage.getItem(PREFILL_KEY);

  return fields.map((field) => {
    if (field.schemeId !== "bearerAuth") return field;
    const stored = window.sessionStorage.getItem(field.storageKey);
    const current: unknown = stored ? JSON.parse(stored) : "";
    if (shouldReplaceSessionToken(current, lastPrefill)) {
      window.sessionStorage.setItem(field.storageKey, JSON.stringify(token));
      window.sessionStorage.setItem(PREFILL_KEY, token);
    }
    return { ...field, defaultValue: token };
  });
}

const createApiPage = (options?: Parameters<typeof createOpenAPIPage>[0]) =>
  createOpenAPIPage({
    ...options,
    components: { ...options?.components, Markdown: ApiMarkdown },
    content: {
      ...options?.content,
      renderPageLayout: ({ operations, webhooks }) => (
        <div className="@container prose mt-8 max-w-none">
          {operations?.map((item) => item.children)}
          {webhooks?.map((item) => item.children)}
        </div>
      ),
    },
  });

/** Documents every operation without the playground; the site served by a device adds it. */
const DocumentedPage = createApiPage({ playground: { enabled: false } });

const PlaygroundPage = createApiPage({
  playground: {
    transformAuthInputs: prefillCompanionToken,
  },
});

function MethodLabel({
  method,
  compact = false,
}: {
  method: HttpMethod;
  compact?: boolean;
}) {
  return (
    <span
      className={`${compact ? "w-9" : "w-14"} shrink-0 font-mono text-[11px] font-semibold uppercase text-fd-muted-foreground`}
    >
      {method}
    </span>
  );
}

function groupIcon(label: string): Icon {
  switch (label) {
    case "Settings":
      return GearIcon;
    case "Logs":
      return ListBulletsIcon;
    case "Status":
      return PulseIcon;
    case "Ota":
      return ArrowsClockwiseIcon;
    case "Files":
      return FolderIcon;
    case "Placeholder":
      return FlaskIcon;
    default:
      return CubeIcon;
  }
}

function buildSections(groups: ApiGroup[]): DocsNavSection[] {
  return groups.map((group) => ({
    id: group.name,
    label: group.label,
    icon: groupIcon(group.label),
    defaultOpen: true,
    nodes: group.operations.map(
      (operation): PageTree.Item => ({
        $id: operation.id,
        type: "page",
        name: operation.title,
        url: `#${operation.id}`,
        icon: <MethodLabel method={operation.method} compact />,
      }),
    ),
  }));
}

function TagDescription({
  group,
  compact = false,
}: {
  group: ApiGroup;
  compact?: boolean;
}) {
  return (
    <div className="flex flex-col gap-2">
      <h2
        className={compact ? "text-lg font-semibold" : "text-2xl font-semibold"}
      >
        {group.label}
      </h2>
      <p className="font-mono text-xs text-fd-muted-foreground">{group.name}</p>
      {group.description ? (
        <div className="prose prose-no-margin max-w-none text-fd-muted-foreground">
          <ApiMarkdown md={group.description} />
        </div>
      ) : null}
    </div>
  );
}

function Overview({ spec, groups }: { spec: OpenAPISpec; groups: ApiGroup[] }) {
  const t = useTranslations("apiExplorer");

  return (
    <div className="flex flex-col gap-10">
      <header className="flex flex-col gap-3">
        <h1 className="text-[1.75em] font-semibold">{spec.info?.title}</h1>
        {spec.info?.version ? (
          <p className="text-sm text-fd-muted-foreground">
            {t("version", { version: spec.info.version })}
          </p>
        ) : null}
        {spec.info?.description ? (
          <div className="prose prose-no-margin max-w-none">
            <ApiMarkdown md={spec.info.description} />
          </div>
        ) : null}
        <p className="text-sm text-fd-muted-foreground">{t("description")}</p>
        <p className="text-sm text-fd-muted-foreground">{t("tokenHint")}</p>
      </header>
      {groups.map((group) => (
        <section key={group.name} className="flex flex-col gap-6">
          <TagDescription group={group} />
          <ul className="divide-y divide-fd-border overflow-hidden rounded-lg border border-fd-border bg-fd-card">
            {group.operations.map((operation) => (
              <li key={operation.id}>
                <a
                  href={`#${operation.id}`}
                  className="flex flex-col gap-1 px-4 py-3 hover:bg-fd-accent"
                >
                  <span className="flex items-center gap-3">
                    <MethodLabel method={operation.method} />
                    <span className="font-mono text-sm">{operation.path}</span>
                  </span>
                  <span className="text-base font-medium">
                    {operation.title}
                  </span>
                  {operation.description ? (
                    <div className="prose prose-no-margin max-w-none text-sm text-fd-muted-foreground">
                      <ApiMarkdown md={operation.description} />
                    </div>
                  ) : null}
                </a>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}

function findOperation(groups: ApiGroup[], id: string) {
  for (const group of groups) {
    const operation = group.operations.find((item) => item.id === id);
    if (operation) return { group, operation };
  }
  return undefined;
}

/**
 * Points requests at the device that served the page when the document names
 * no server, so code samples show its address instead of `example.com`.
 */
function withSameOriginServer(spec: OpenAPISpec): OpenAPISpec {
  if (spec.servers?.length) return spec;
  return { ...spec, servers: [{ url: "/" }] };
}

export type ApiExplorerApi = {
  loadSpec(signal: AbortSignal): Promise<OpenAPISpec>;
  isServedByDevice(signal: AbortSignal): Promise<boolean>;
};

export const liveExplorerApi: ApiExplorerApi = {
  async loadSpec(signal) {
    const response = await fetch(SPEC_URL, { signal });
    if (!response.ok) {
      throw new Error(`GET ${SPEC_URL} returned ${response.status}`);
    }
    return (await response.json()) as OpenAPISpec;
  },
  isServedByDevice,
};

export function ApiExplorer({
  api = liveExplorerApi,
}: {
  api?: ApiExplorerApi;
}) {
  const t = useTranslations("apiExplorer");
  const [spec, setSpec] = useState<OpenAPISpec | null>(null);
  const [failed, setFailed] = useState(false);
  const [playground, setPlayground] = useState(false);
  const groups = useMemo(() => (spec ? groupOperations(spec) : []), [spec]);
  const sections = useMemo(() => buildSections(groups), [groups]);
  const fragment = useFragment();
  const currentUrl = `#${fragment}`;
  const selected = findOperation(groups, fragment);

  useEffect(() => {
    const controller = new AbortController();

    api
      .loadSpec(controller.signal)
      .then((document) => setSpec(withSameOriginServer(document)))
      .catch(() => {
        if (!controller.signal.aborted) {
          setFailed(true);
        }
      });

    api.isServedByDevice(controller.signal).then((served) => {
      if (served && !controller.signal.aborted) setPlayground(true);
    });

    return () => controller.abort();
  }, [api]);

  useEffect(() => {
    window.scrollTo(0, 0);
  }, [fragment]);

  return (
    <DocsFrame
      area="api"
      sections={sections}
      overview={{ label: t("overview"), url: "#" }}
      currentUrl={currentUrl}
    >
      <div className="mx-auto flex w-full min-w-0 max-w-[900px] flex-col gap-4 px-4 py-6 [grid-area:main] md:px-6 md:pt-8 xl:px-8 xl:pt-14">
        {!spec ? (
          <p className="text-fd-muted-foreground">
            {failed ? t("loadError") : t("loading")}
          </p>
        ) : selected ? (
          <>
            <TagDescription group={selected.group} compact />
            {playground ? (
              <PlaygroundPage
                payload={{ bundled: spec }}
                operations={[
                  {
                    path: selected.operation.path,
                    method: selected.operation.method,
                  },
                ]}
                showTitle
                showDescription
              />
            ) : (
              <DocumentedPage
                payload={{ bundled: spec }}
                operations={[
                  {
                    path: selected.operation.path,
                    method: selected.operation.method,
                  },
                ]}
                showTitle
                showDescription
              />
            )}
          </>
        ) : (
          <Overview spec={spec} groups={groups} />
        )}
      </div>
    </DocsFrame>
  );
}
