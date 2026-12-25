"use client";

import { LinkProvider } from "@cloudflare/kumo";
import {
  Sidebar,
  useSidebar as useKumoSidebar,
} from "@cloudflare/kumo/components/sidebar";
import { HouseIcon, type Icon } from "@phosphor-icons/react";
import { useTranslations } from "next-intl";
import {
  createContext,
  forwardRef,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  type ComponentPropsWithoutRef,
  type ReactNode,
  type RefObject,
} from "react";
import * as PageTree from "fumadocs-core/page-tree";
import Link from "fumadocs-core/link";
import type { DocsSlots } from "fumadocs-ui/layouts/docs";

const STORAGE_KEY = "cadmus-docs-sidebar";
const DEFAULT_WIDTH = 268;
const MIN_WIDTH = 220;
const MAX_WIDTH = 420;
const MOBILE_BREAKPOINT = 768;

export type DocsNavSection = {
  id: string;
  label: string;
  icon: Icon;
  nodes: PageTree.Node[];
  /** Open before the reader touches it. The section with the current page always starts open. */
  defaultOpen?: boolean;
};

export type DocsSidebarConfig = {
  area: "docs" | "api";
  sections: readonly DocsNavSection[];
  overview?: { label: string; url: string };
  currentUrl: string;
};

type StoredSidebarState = { open: boolean; width: number };

const DocsSidebarConfigContext = createContext<DocsSidebarConfig | null>(null);

export function DocsSidebarConfigProvider({
  value,
  children,
}: {
  value: DocsSidebarConfig;
  children: ReactNode;
}) {
  return (
    <DocsSidebarConfigContext.Provider value={value}>
      {children}
    </DocsSidebarConfigContext.Provider>
  );
}

export function useDocsSidebarConfig(): DocsSidebarConfig {
  const value = useContext(DocsSidebarConfigContext);
  if (!value) {
    throw new Error("Docs sidebar requires DocsSidebarConfigProvider");
  }
  return value;
}

function readStoredSidebarState(): StoredSidebarState | null {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return null;
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== "object" || parsed === null) return null;
    const { open, width } = parsed as Record<string, unknown>;
    if (typeof open !== "boolean" || typeof width !== "number") return null;
    if (!Number.isFinite(width)) return null;
    return { open, width };
  } catch {
    return null;
  }
}

function writeStoredSidebarState(state: StoredSidebarState): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(state));
  } catch {
    return;
  }
}

function isMobileViewport(): boolean {
  return window.matchMedia(`(max-width: ${MOBILE_BREAKPOINT - 1}px)`).matches;
}

type DocsLinkProps = ComponentPropsWithoutRef<"a"> & { to?: string };

const DocsLink = forwardRef<HTMLAnchorElement, DocsLinkProps>(function DocsLink(
  { href, to, ...props },
  ref,
) {
  const target = href ?? to ?? "";
  if (target.startsWith("/")) {
    return <Link ref={ref} href={target} {...props} />;
  }
  return <a ref={ref} href={target} {...props} />;
});

function SidebarStateSync({
  restoringRef,
  children,
}: {
  restoringRef: RefObject<boolean>;
  children: ReactNode;
}) {
  const { isMobile, toggleSidebar, setOpen, setWidth } = useKumoSidebar();
  const appliedRef = useRef(false);

  useEffect(() => {
    if (appliedRef.current) return;
    appliedRef.current = true;
    const stored = readStoredSidebarState();
    if (!stored) return;
    restoringRef.current = true;
    setOpen(stored.open);
    setWidth(stored.width);
    restoringRef.current = false;
  }, [restoringRef, setOpen, setWidth]);

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (isMobile) return;
      if (!(event.ctrlKey || event.metaKey)) return;
      if (event.shiftKey || event.altKey) return;
      if (event.key.toLowerCase() !== "b") return;
      const target = event.target;
      if (target instanceof HTMLElement) {
        if (target.isContentEditable) return;
        if (
          target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT"
        ) {
          return;
        }
      }
      event.preventDefault();
      toggleSidebar();
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [isMobile, toggleSidebar]);

  return <>{children}</>;
}

function DocsSidebarProvider({ children }: { children?: ReactNode }) {
  const openRef = useRef(true);
  const widthRef = useRef(DEFAULT_WIDTH);
  const restoringRef = useRef(false);

  const handleOpenChange = useCallback((open: boolean) => {
    openRef.current = open;
    if (restoringRef.current || isMobileViewport()) return;
    writeStoredSidebarState({ open, width: widthRef.current });
  }, []);

  const handleWidthChange = useCallback((width: number) => {
    widthRef.current = width;
    if (restoringRef.current || isMobileViewport()) return;
    writeStoredSidebarState({ open: openRef.current, width });
  }, []);

  return (
    <LinkProvider component={DocsLink}>
      <Sidebar.Provider
        contained
        collapsible="icon"
        peekable
        resizable
        defaultOpen
        defaultWidth={DEFAULT_WIDTH}
        minWidth={MIN_WIDTH}
        maxWidth={MAX_WIDTH}
        mobileBreakpoint={MOBILE_BREAKPOINT}
        onOpenChange={handleOpenChange}
        onWidthChange={handleWidthChange}
        className="min-h-dvh"
      >
        <SidebarStateSync restoringRef={restoringRef}>
          {children}
        </SidebarStateSync>
      </Sidebar.Provider>
    </LinkProvider>
  );
}

function useDocsSidebarAdapter() {
  const { open, openMobile, isMobile, setOpenMobile } = useKumoSidebar();
  return {
    collapsed: !isMobile && !open,
    open: openMobile,
    setOpen: setOpenMobile,
  };
}

function normalizeUrl(url: string): string {
  return url.length > 1 && url.endsWith("/") ? url.slice(0, -1) : url;
}

function sameUrl(left: string, right: string): boolean {
  return normalizeUrl(left) === normalizeUrl(right);
}

export function containsUrl(
  nodes: readonly PageTree.Node[],
  url: string,
): boolean {
  return nodes.some((node) => {
    if (node.type === "page") return sameUrl(node.url, url);
    if (node.type === "folder") {
      return (
        (node.index !== undefined && sameUrl(node.index.url, url)) ||
        containsUrl(node.children, url)
      );
    }
    return false;
  });
}

function NavNodes({
  nodes,
  current,
}: {
  nodes: readonly PageTree.Node[];
  current: string;
}) {
  const { isMobile, setOpenMobile } = useKumoSidebar();

  return (
    <>
      {nodes.map((node, index) => {
        if (node.type === "separator") return null;
        if (node.type === "page") {
          const active = sameUrl(node.url, current);
          return (
            <Sidebar.MenuSubButton
              key={node.$id ?? node.url}
              href={node.url}
              active={active}
              aria-current={active ? "page" : undefined}
              title={typeof node.name === "string" ? node.name : undefined}
              onClick={() => {
                if (isMobile) setOpenMobile(false);
              }}
            >
              {node.icon}
              {node.name}
            </Sidebar.MenuSubButton>
          );
        }
        return (
          <NavFolder key={node.$id ?? index} node={node} current={current} />
        );
      })}
    </>
  );
}

function NavFolder({
  node,
  current,
}: {
  node: PageTree.Folder;
  current: string;
}) {
  const { isMobile, setOpenMobile } = useKumoSidebar();
  const [override, setOverride] = useState<boolean | undefined>(undefined);
  const [seenCurrent, setSeenCurrent] = useState(current);
  const index = node.index;
  const active = index ? sameUrl(index.url, current) : false;
  const open = override ?? (active || containsUrl(node.children, current));

  if (!sameUrl(seenCurrent, current)) {
    setSeenCurrent(current);
    if (
      override !== undefined &&
      (active || containsUrl(node.children, current))
    ) {
      setOverride(undefined);
    }
  }

  function toggle() {
    setOverride(!open);
  }

  return (
    <Sidebar.MenuSubItem>
      <Sidebar.Collapsible open={open}>
        <Sidebar.CollapsibleTrigger
          render={
            <Sidebar.MenuSubButton
              href={index?.url}
              active={index ? active : undefined}
              aria-current={active ? "page" : undefined}
              title={typeof node.name === "string" ? node.name : undefined}
              onClick={(event) => {
                if (index) {
                  if (sameUrl(index.url, current)) {
                    event.preventDefault();
                    toggle();
                  } else if (isMobile) {
                    setOpenMobile(false);
                  }
                  return;
                }
                toggle();
              }}
            >
              {node.name}
              <Sidebar.MenuChevron />
            </Sidebar.MenuSubButton>
          }
        />
        <Sidebar.CollapsibleContent>
          <Sidebar.MenuSub>
            <NavNodes nodes={node.children} current={current} />
          </Sidebar.MenuSub>
        </Sidebar.CollapsibleContent>
      </Sidebar.Collapsible>
    </Sidebar.MenuSubItem>
  );
}

function DocsNavigation() {
  const { sections, overview, currentUrl } = useDocsSidebarConfig();
  const { state, setOpen, setOpenMobile, isMobile } = useKumoSidebar();
  const railCollapsed = !isMobile && state === "collapsed";
  const [overrides, setOverrides] = useState<Record<string, boolean>>({});
  const [seenUrl, setSeenUrl] = useState(currentUrl);

  if (!sameUrl(seenUrl, currentUrl)) {
    setSeenUrl(currentUrl);
    const active = sections.find((section) =>
      containsUrl(section.nodes, currentUrl),
    );
    if (active && active.id in overrides) {
      const next = { ...overrides };
      delete next[active.id];
      setOverrides(next);
    }
  }

  const overviewActive = overview ? sameUrl(overview.url, currentUrl) : false;

  return (
    <Sidebar.Group>
      <Sidebar.Menu>
        {overview ? (
          <Sidebar.MenuButton
            key="overview"
            icon={HouseIcon}
            href={overview.url}
            active={overviewActive}
            aria-current={overviewActive ? "page" : undefined}
            onClick={() => {
              if (isMobile) setOpenMobile(false);
            }}
          >
            {overview.label}
          </Sidebar.MenuButton>
        ) : null}
        {sections.map((section) => {
          const containsCurrent = containsUrl(section.nodes, currentUrl);
          const sectionOpen =
            overrides[section.id] ??
            (section.defaultOpen === true || containsCurrent);
          return (
            <Sidebar.MenuItem key={section.id}>
              <Sidebar.Collapsible open={sectionOpen}>
                <Sidebar.CollapsibleTrigger
                  render={
                    <Sidebar.MenuButton
                      icon={section.icon}
                      tooltip={section.label}
                      active={railCollapsed && containsCurrent}
                      onClick={() => {
                        if (railCollapsed) {
                          setOpen(true);
                          setOverrides((previous) => ({
                            ...previous,
                            [section.id]: true,
                          }));
                        } else {
                          setOverrides((previous) => ({
                            ...previous,
                            [section.id]: !sectionOpen,
                          }));
                        }
                      }}
                    >
                      {section.label}
                      <Sidebar.MenuChevron />
                    </Sidebar.MenuButton>
                  }
                />
                <Sidebar.CollapsibleContent>
                  <Sidebar.MenuSub>
                    <NavNodes nodes={section.nodes} current={currentUrl} />
                  </Sidebar.MenuSub>
                </Sidebar.CollapsibleContent>
              </Sidebar.Collapsible>
            </Sidebar.MenuItem>
          );
        })}
      </Sidebar.Menu>
    </Sidebar.Group>
  );
}

function DocsSidebarRoot() {
  const { currentUrl, sections } = useDocsSidebarConfig();
  const t = useTranslations("guide");
  const { isMobile } = useKumoSidebar();
  const contentRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const viewport = contentRef.current?.querySelector<HTMLElement>(
      '[data-sidebar="viewport"]',
    );
    if (!viewport) return;
    const target = viewport.querySelector<HTMLElement>('[aria-current="page"]');
    if (!target) return;
    const viewportRect = viewport.getBoundingClientRect();
    const targetRect = target.getBoundingClientRect();
    const scale =
      viewport.offsetHeight > 0 && viewportRect.height > 0
        ? viewportRect.height / viewport.offsetHeight
        : 1;
    const targetTop =
      (targetRect.top - viewportRect.top) / scale + viewport.scrollTop;
    const targetBottom = targetTop + target.offsetHeight;
    if (targetTop < viewport.scrollTop) {
      viewport.scrollTop = targetTop;
    } else if (targetBottom > viewport.scrollTop + viewport.clientHeight) {
      viewport.scrollTop = targetBottom - viewport.clientHeight;
    }
  }, [currentUrl, isMobile, sections]);

  const sidebar = (
    <Sidebar
      aria-label={t("navigation")}
      className={isMobile ? "fixed!" : undefined}
    >
      <Sidebar.Content ref={contentRef}>
        <DocsNavigation />
      </Sidebar.Content>
      {isMobile ? null : (
        <Sidebar.ResizeHandle aria-label={t("resizeNavigation")} />
      )}
    </Sidebar>
  );

  if (isMobile) return sidebar;

  return (
    <div className="sticky top-14 z-20 h-[calc(var(--fd-docs-height)-3.5rem)] max-md:hidden [grid-area:sidebar]">
      {sidebar}
    </div>
  );
}

export const docsSidebarSlots: DocsSlots["sidebar"] = {
  provider: DocsSidebarProvider,
  root: DocsSidebarRoot,
  trigger: Sidebar.Trigger,
  useSidebar: useDocsSidebarAdapter,
};
