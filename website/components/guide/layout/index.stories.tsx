import type { Decorator, Meta, StoryObj } from "@storybook/nextjs-vite";
import type { TOCItemType } from "fumadocs-core/toc";
import { DocsBody, DocsPage, DocsTitle } from "fumadocs-ui/layouts/docs/page";
import { RootProvider } from "fumadocs-ui/provider/next";
import { type ReactNode, useEffect } from "react";
import { expect, userEvent, waitFor, within } from "storybook/test";
import enMessages from "../../../messages/en.json";
import { GuideSearchDialog } from "../search/dialog";
import { fumadocsTranslations } from "@/lib/fumadocs-labels";
import { guideSearchHotKey } from "@/lib/guide-search-hotkey";
import { GuideShell, type GuideShellProps } from "./shell";
import type { GuideSectionView } from "./types";
import "./guide.css";

const SIDEBAR_STORAGE_KEY = "cadmus-docs-sidebar";
const phoneViewport = {
  viewport: { value: "mobile1", isRotated: false },
};

const sections: GuideSectionView[] = [
  {
    id: "userGuide",
    label: "User guide",
    items: [
      {
        type: "folder",
        label: "Installation",
        index: {
          type: "page",
          label: "Installation",
          sourcePath: "installation/index.md",
          slug: ["installation"],
          url: "/en/guide/installation/",
        },
        items: [
          {
            type: "page",
            label: "OTA updates",
            sourcePath: "installation/ota.md",
            slug: ["installation", "ota"],
            url: "/en/guide/installation/ota/",
          },
          {
            type: "folder",
            label: "Migrating from Plato",
            index: {
              type: "page",
              label: "Migrating from Plato",
              sourcePath: "installation/migration.md",
              slug: ["installation", "migration"],
              url: "/en/guide/installation/migration/",
            },
            items: [
              {
                type: "page",
                label: "Using KFMon",
                sourcePath: "installation/kfmon.md",
                slug: ["installation", "kfmon"],
                url: "/en/guide/installation/kfmon/",
              },
            ],
          },
        ],
      },
      {
        type: "page",
        label: "Settings",
        sourcePath: "settings/index.md",
        slug: ["settings"],
        url: "/en/guide/settings/",
      },
      {
        type: "page",
        label: "Library",
        sourcePath: "library/index.md",
        slug: ["library"],
        url: "/en/guide/library/",
      },
      {
        type: "page",
        label: "Dictionaries",
        sourcePath: "dictionaries/index.md",
        slug: ["dictionaries"],
        url: "/en/guide/dictionaries/",
      },
    ],
  },
  {
    id: "contributorGuide",
    label: "Contributor guide",
    items: [
      {
        type: "page",
        label: "Development environment",
        sourcePath: "contributing/devenv-setup.md",
        slug: ["contributing", "devenv-setup"],
        url: "/en/guide/contributing/devenv-setup/",
      },
      {
        type: "page",
        label: "Logs",
        sourcePath: "contributing/companion/logs.md",
        slug: ["contributing", "companion", "logs"],
        url: "/en/guide/contributing/companion/logs/",
      },
      {
        type: "page",
        label: "Website",
        sourcePath: "contributing/website.md",
        slug: ["contributing", "website"],
        url: "/en/guide/contributing/website/",
      },
      {
        type: "page",
        label: "Translations",
        sourcePath: "contributing/translations.md",
        slug: ["contributing", "translations"],
        url: "/en/guide/contributing/translations/",
      },
    ],
  },
  {
    id: "architectureDecisions",
    label: "Architecture decisions",
    items: [
      {
        type: "page",
        label: "0001: Async device I/O with serial event handling",
        sourcePath: "contributing/adr/0001-async-device-io.md",
        slug: ["contributing", "adr", "0001-async-device-io"],
        url: "/en/guide/contributing/adr/0001-async-device-io/",
      },
    ],
  },
  {
    id: "investigations",
    label: "Investigations",
    items: [
      {
        type: "page",
        label: "Soft suspend via autosleep and wake_lock",
        sourcePath: "investigations/autosleep-wake-lock.md",
        slug: ["investigations", "autosleep-wake-lock"],
        url: "/en/guide/investigations/autosleep-wake-lock/",
      },
      {
        type: "page",
        label: "DHCP IP address changes on WiFi toggle",
        sourcePath: "investigations/dhcp-ip-changes.md",
        slug: ["investigations", "dhcp-ip-changes"],
        url: "/en/guide/investigations/dhcp-ip-changes/",
      },
    ],
  },
] satisfies GuideSectionView[];

const overview: GuideShellProps["overview"] = {
  type: "page",
  label: "Overview",
  sourcePath: "index.md",
  slug: [],
  url: "/en/guide/",
};

const guideToc: TOCItemType[] = [
  { title: "Requirements", url: "#requirements", depth: 2 },
  { title: "Install", url: "#install", depth: 2 },
  { title: "Update", url: "#update", depth: 2 },
];

const guideChildren = (
  <DocsPage
    toc={guideToc}
    breadcrumb={{ enabled: false }}
    footer={{ enabled: false }}
  >
    <DocsTitle>Installation</DocsTitle>
    <DocsBody>
      <h2 id="requirements">Requirements</h2>
      <p>
        Cadmus runs on Kobo e-readers with a supported firmware version and
        enough free storage for the application and its libraries.
      </p>
      <p>
        Before installing, confirm that the device can reach the local network
        and that a USB cable is available for the first setup.
      </p>
      <p>
        The installer copies the application, its shared libraries and a default
        configuration into one folder on the device.
      </p>
      <p>
        Nothing in the existing library changes until Cadmus is opened for the
        first time.
      </p>
      <p>
        Note the firmware version shown in the device settings; it helps when
        reporting a problem.
      </p>
      <h2 id="install">Install</h2>
      <p>
        Connect the device over USB and copy the release archive to the mounted
        storage.
      </p>
      <p>
        Extract the archive so that the cadmus folder sits at the root of the
        user partition.
      </p>
      <p>
        Eject the device safely, then launch Cadmus from the library or through
        the device menu.
      </p>
      <p>
        On first launch, Cadmus scans the library and prepares its database in
        the background.
      </p>
      <p>
        Once the scan finishes, open a book to confirm that reading and page
        turns work as expected.
      </p>
      <h2 id="update">Update</h2>
      <p>
        Updates replace the application files while keeping settings, reading
        progress and dictionaries in place.
      </p>
      <p>
        Download the latest release for the device model and copy it to the
        storage in the same way as the first install.
      </p>
      <p>
        Close Cadmus before replacing files so that no open document holds the
        old libraries.
      </p>
      <p>
        Launch Cadmus again and check the version in the settings to confirm the
        update.
      </p>
      <p>
        If the device fails to start Cadmus after an update, restore the
        previous archive and report the problem with the logs.
      </p>
    </DocsBody>
  </DocsPage>
);

const translations = fumadocsTranslations(
  enMessages.guide as Parameters<typeof fumadocsTranslations>[0],
  enMessages.guideSearch as Parameters<typeof fumadocsTranslations>[1],
);

function WithoutNavigation({ children }: { children: ReactNode }) {
  useEffect(() => {
    function onClick(event: MouseEvent) {
      if (
        event.target instanceof Element &&
        event.target.closest('a[href^="/"]')
      ) {
        event.preventDefault();
      }
    }
    document.addEventListener("click", onClick, true);
    return () => document.removeEventListener("click", onClick, true);
  }, []);
  return <>{children}</>;
}

const withStaticLinks: Decorator = (Story) => (
  <WithoutNavigation>
    <Story />
  </WithoutNavigation>
);

const meta: Meta<GuideShellProps> = {
  title: "Site/Guide frame",
  component: GuideShell,
  decorators: [
    (Story) => (
      <RootProvider
        search={{ SearchDialog: GuideSearchDialog, hotKey: guideSearchHotKey }}
        i18n={{ translations }}
        theme={{ hotKey: false, attribute: ["class", "data-mode"] }}
      >
        <Story />
      </RootProvider>
    ),
    withStaticLinks,
  ],
  parameters: {
    layout: "fullscreen",
    pageChrome: true,
    siteHeader: false,
    nextjs: {
      appDirectory: true,
      navigation: { pathname: "/en/guide/installation/" },
    },
  },
  args: {
    sections,
    overview,
    currentUrl: "/en/guide/installation/",
    children: guideChildren,
  },
  argTypes: {
    sections: { control: false },
    overview: { control: false },
    children: { control: false },
  },
  beforeEach: () => {
    window.localStorage.removeItem(SIDEBAR_STORAGE_KEY);
  },
};

export default meta;
type Story = StoryObj<GuideShellProps>;

function topbarIn(canvasElement: HTMLElement) {
  return canvasElement.querySelector<HTMLElement>("header.docs-topbar")!;
}

function sidebarIn(canvasElement: HTMLElement) {
  return canvasElement.querySelector<HTMLElement>('[data-sidebar="sidebar"]')!;
}

function paintedIn(canvasElement: HTMLElement) {
  return canvasElement.querySelector<HTMLElement>(
    '[data-sidebar="content-container"]',
  )!;
}

function expectWithin(expected: number, actual: number) {
  expect(Math.abs(expected - actual)).toBeLessThanOrEqual(1);
}

function storedSidebar() {
  const raw = window.localStorage.getItem(SIDEBAR_STORAGE_KEY);
  return raw ? (JSON.parse(raw) as { open?: boolean; width?: number }) : null;
}

async function collapseSidebar(canvasElement: HTMLElement) {
  const topbar = topbarIn(canvasElement);
  const sidebar = sidebarIn(canvasElement);
  const box = paintedIn(canvasElement);
  await waitFor(() => {
    expect(sidebar).toHaveAttribute("data-state", "expanded");
    expect(box.getBoundingClientRect().width).toBeGreaterThan(200);
  });
  await userEvent.click(
    within(topbar).getByRole("button", {
      name: enMessages.guide.collapseNavigation,
    }),
  );
  await waitFor(() => {
    expect(sidebar).toHaveAttribute("data-state", "collapsed");
    expectWithin(57, box.getBoundingClientRect().width);
  });
  return { topbar, sidebar, box };
}

export const Desktop: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const topbar = topbarIn(canvasElement);
    const sidebar = sidebarIn(canvasElement);
    const box = paintedIn(canvasElement);
    await waitFor(() => {
      expect(sidebar).toHaveAttribute("data-state", "expanded");
      expect(box.getBoundingClientRect().width).toBeGreaterThan(200);
    });
    const topbarRect = topbar.getBoundingClientRect();
    expectWithin(56, topbarRect.height);
    expectWithin(0, topbarRect.left);
    expectWithin(document.documentElement.clientWidth, topbarRect.width);
    expectWithin(topbarRect.bottom, box.getBoundingClientRect().top);
    expect(
      within(topbar).getByRole("button", { name: "Docs, switch area" }),
    ).toBeVisible();
    expect(canvasElement.querySelector('a[href="#nd-page"]')?.textContent).toBe(
      "Skip to content",
    );
    const current = sidebar.querySelector<HTMLAnchorElement>(
      'a[aria-current="page"]',
    );
    expect(current).not.toBeNull();
    expect(current).toHaveAttribute("href", "/en/guide/installation/");
    expect(sidebar.querySelectorAll('a[aria-current="page"]')).toHaveLength(1);
    const installationLinks = within(sidebar).getAllByRole("link", {
      name: "Installation",
    });
    expect(installationLinks).toHaveLength(1);
    expect(installationLinks[0]).toBe(current);
    expect(
      within(sidebar).queryByRole("link", { name: "Using KFMon" }),
    ).toBeNull();
    for (const label of [
      "User guide",
      "Contributor guide",
      "Architecture decisions",
      "Investigations",
    ]) {
      expect(
        within(sidebar).getByRole("button", { name: new RegExp(label) }),
      ).toBeVisible();
    }
    expect(canvas.getAllByText("On this page").length).toBeGreaterThan(0);
  },
};

export const LastPageInSection: Story = {
  args: {
    currentUrl: "/en/guide/contributing/translations/",
    children: (
      <DocsPage breadcrumb={{ enabled: false }}>
        <DocsTitle>Translations</DocsTitle>
        <DocsBody>
          <p>Help translate Cadmus.</p>
        </DocsBody>
      </DocsPage>
    ),
  },
  parameters: {
    nextjs: {
      appDirectory: true,
      navigation: { pathname: "/en/guide/contributing/translations/" },
    },
  },
  play: async ({ canvasElement }) => {
    const page = canvasElement.querySelector<HTMLElement>("#nd-page")!;
    const footer = within(page);
    expect(
      await footer.findByRole("link", { name: /Website/ }),
    ).toHaveAttribute("href", "/en/guide/contributing/website/");
    expect(
      footer.queryByRole("link", { name: /0001: Async device I\/O/ }),
    ).toBeNull();
    expect(
      page.querySelector(
        'a[href="/en/guide/contributing/adr/0001-async-device-io/"]',
      ),
    ).toBeNull();
  },
};

export const Collapsed: Story = {
  play: async ({ canvasElement }) => {
    const topbar = topbarIn(canvasElement);
    const sidebar = sidebarIn(canvasElement);
    const box = paintedIn(canvasElement);
    const main = canvasElement.querySelector<HTMLElement>(
      "main[data-layout-main]",
    )!;
    await waitFor(() => {
      expect(sidebar).toHaveAttribute("data-state", "expanded");
      expect(box.getBoundingClientRect().width).toBeGreaterThan(200);
    });
    const toggle = within(topbar).getByRole("button", {
      name: enMessages.guide.collapseNavigation,
    });
    const before = toggle.getBoundingClientRect();
    const mainBefore = main.getBoundingClientRect().width;
    await userEvent.click(toggle);
    await waitFor(() => {
      expect(sidebar).toHaveAttribute("data-state", "collapsed");
      expectWithin(57, box.getBoundingClientRect().width);
    });
    const expand = within(topbar).getByRole("button", {
      name: enMessages.guide.expandNavigation,
    });
    expect(expand).toBeVisible();
    const after = expand.getBoundingClientRect();
    expectWithin(before.left, after.left);
    expectWithin(before.top, after.top);
    await waitFor(() => {
      expect(main.getBoundingClientRect().width).toBeGreaterThan(
        mainBefore + 100,
      );
    });
    await waitFor(() => {
      const stored = storedSidebar();
      expect(stored?.open).toBe(false);
      expect(typeof stored?.width).toBe("number");
    });
  },
};

export const RestoresCollapsed: Story = {
  beforeEach: () => {
    window.localStorage.setItem(
      SIDEBAR_STORAGE_KEY,
      JSON.stringify({ open: false, width: 268 }),
    );
  },
  play: async ({ canvasElement }) => {
    const topbar = topbarIn(canvasElement);
    const sidebar = sidebarIn(canvasElement);
    const box = paintedIn(canvasElement);
    await waitFor(() => {
      expect(sidebar).toHaveAttribute("data-state", "collapsed");
      expectWithin(57, box.getBoundingClientRect().width);
    });
    expect(
      within(topbar).getByRole("button", {
        name: enMessages.guide.expandNavigation,
      }),
    ).toBeVisible();
    expect(storedSidebar()?.open).toBe(false);
  },
};

export const RailPeek: Story = {
  play: async ({ canvasElement }) => {
    const { topbar, sidebar, box } = await collapseSidebar(canvasElement);
    const article = canvasElement.querySelector<HTMLElement>("#nd-page")!;
    const articleLeft = article.getBoundingClientRect().left;
    const peekZone = canvasElement.querySelector<HTMLElement>(
      '[data-sidebar="peek-zone"]',
    )!;
    await userEvent.hover(peekZone);
    await waitFor(() => {
      expect(sidebar).toHaveAttribute("data-state", "peeking");
      expect(box.getBoundingClientRect().width).toBeGreaterThan(200);
    });
    expectWithin(
      topbar.getBoundingClientRect().bottom,
      box.getBoundingClientRect().top,
    );
    expectWithin(articleLeft, article.getBoundingClientRect().left);
    const expand = within(topbar).getByRole("button", {
      name: enMessages.guide.expandNavigation,
    });
    const rect = expand.getBoundingClientRect();
    const hit = document.elementFromPoint(
      rect.left + rect.width / 2,
      rect.top + rect.height / 2,
    );
    expect(hit).not.toBeNull();
    expect(expand.contains(hit)).toBe(true);
  },
};

export const RailSectionClick: Story = {
  play: async ({ canvasElement }) => {
    const { sidebar } = await collapseSidebar(canvasElement);
    const contributor = within(sidebar).getByRole("button", {
      name: /Contributor guide/,
    });
    await userEvent.click(contributor);
    await waitFor(() => {
      expect(sidebar).toHaveAttribute("data-state", "peeking");
      expect(contributor).toHaveAttribute("aria-expanded", "true");
      expect(
        within(sidebar).getByRole("link", { name: "Development environment" }),
      ).toBeVisible();
    });
  },
};

export const RailSectionTap: Story = {
  play: async ({ canvasElement }) => {
    const { sidebar } = await collapseSidebar(canvasElement);
    const contributor = within(sidebar).getByRole("button", {
      name: /Contributor guide/,
    });
    contributor.click();
    await waitFor(() => {
      expect(sidebar).toHaveAttribute("data-state", "expanded");
      expect(
        within(sidebar).getByRole("link", { name: "Development environment" }),
      ).toBeVisible();
    });
  },
};

export const Keyboard: Story = {
  play: async ({ canvasElement }) => {
    const topbar = topbarIn(canvasElement);
    const sidebar = sidebarIn(canvasElement);
    const box = paintedIn(canvasElement);
    await waitFor(() =>
      expect(sidebar).toHaveAttribute("data-state", "expanded"),
    );
    const contributor = within(sidebar).getByRole("button", {
      name: /Contributor guide/,
    });
    await userEvent.keyboard("{Shift}");
    contributor.focus();
    expect(contributor).toHaveFocus();
    expect(contributor).toHaveAttribute("aria-expanded", "false");
    expect(
      within(sidebar).queryByRole("link", { name: "Development environment" }),
    ).toBeNull();
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(contributor).toHaveAttribute("aria-expanded", "true");
      expect(
        within(sidebar).getByRole("link", { name: "Development environment" }),
      ).toBeVisible();
    });
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(contributor).toHaveAttribute("aria-expanded", "false");
      expect(
        within(sidebar).queryByRole("link", {
          name: "Development environment",
        }),
      ).toBeNull();
    });
    await userEvent.keyboard("{Control>}b{/Control}");
    await waitFor(() => {
      expect(sidebar).toHaveAttribute("data-state", "collapsed");
      expectWithin(57, box.getBoundingClientRect().width);
    });
    await userEvent.keyboard("{Control>}b{/Control}");
    await waitFor(() => {
      expect(sidebar).toHaveAttribute("data-state", "expanded");
      expect(box.getBoundingClientRect().width).toBeGreaterThan(200);
    });
    await userEvent.click(
      within(topbar).getByRole("button", {
        name: enMessages.guideSearch.trigger,
      }),
    );
    const input = await within(document.body).findByRole("textbox", {
      name: enMessages.guideSearch.input,
    });
    await userEvent.type(input, "b");
    await userEvent.keyboard("{Control>}b{/Control}");
    await waitFor(() => {
      expect(sidebar).toHaveAttribute("data-state", "expanded");
      expect(box.getBoundingClientRect().width).toBeGreaterThan(200);
    });
    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(within(document.body).queryByRole("dialog")).toBeNull(),
    );
  },
};

export const Resize: Story = {
  play: async ({ canvasElement }) => {
    const sidebar = sidebarIn(canvasElement);
    const box = paintedIn(canvasElement);
    await waitFor(() => {
      expect(sidebar).toHaveAttribute("data-state", "expanded");
      expect(box.getBoundingClientRect().width).toBeGreaterThan(200);
    });
    const handle = within(sidebar).getByRole("button", {
      name: enMessages.guide.resizeNavigation,
    });
    const before = box.getBoundingClientRect().width;
    await userEvent.keyboard("{Shift}");
    handle.focus();
    expect(handle).toHaveFocus();
    await userEvent.keyboard("{ArrowRight}");
    await waitFor(() => {
      const width = box.getBoundingClientRect().width;
      const stored = storedSidebar();
      expect(width).toBeGreaterThan(before + 5);
      expect(Math.abs((stored?.width ?? 0) - width)).toBeLessThanOrEqual(1);
    });
  },
};

export const SwitcherOpen: Story = {
  play: async ({ canvasElement }) => {
    const topbar = topbarIn(canvasElement);
    await userEvent.click(
      within(topbar).getByRole("button", { name: "Docs, switch area" }),
    );
    await waitFor(() => {
      expect(within(document.body).getByRole("menu")).toBeVisible();
    });
    await waitFor(() => {
      expect(
        within(document.body).getByRole("menuitem", { name: "Docs" }),
      ).toHaveAttribute("aria-current", "page");
      expect(
        within(document.body).getByRole("menuitem", { name: "API explorer" }),
      ).not.toHaveAttribute("aria-current");
      expect(
        within(document.body).getByRole("menuitem", { name: "Rust API" }),
      ).toBeVisible();
      expect(
        within(document.body).queryByRole("menuitem", { name: "Settings" }),
      ).toBeNull();
    });
  },
};

export const SearchShortcutOnly: Story = {
  play: async ({ canvasElement }) => {
    for (const keys of [
      "a",
      "j",
      "k",
      "{Shift>}{/Shift}",
      "{Control>}{/Control}",
      "{ArrowDown}",
      "{Tab}",
    ]) {
      await userEvent.keyboard(keys);
      await waitFor(() => {
        expect(within(document.body).queryByRole("dialog")).toBeNull();
      });
    }

    await userEvent.keyboard("{Control>}k{/Control}");
    await waitFor(() => {
      expect(within(document.body).getAllByRole("dialog")).toHaveLength(1);
    });
    const dialog = within(document.body).getByRole("dialog");
    const input = await within(dialog).findByRole("textbox", {
      name: "Search documentation",
    });
    await userEvent.type(input, "book");
    await waitFor(() => expect(input).toHaveValue("book"));
    expect(within(document.body).getAllByRole("dialog")).toHaveLength(1);

    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(within(document.body).queryByRole("dialog")).toBeNull();
    });

    const trigger = within(topbarIn(canvasElement)).getByRole("button", {
      name: enMessages.guideSearch.trigger,
    });
    expect(trigger).toBeVisible();
    await userEvent.click(trigger);
    await waitFor(() =>
      expect(within(document.body).getAllByRole("dialog")).toHaveLength(1),
    );
    await userEvent.keyboard("{Control>}k{/Control}");
    await waitFor(() =>
      expect(within(document.body).getAllByRole("dialog")).toHaveLength(1),
    );
    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(within(document.body).queryByRole("dialog")).toBeNull(),
    );

    await userEvent.keyboard("{Meta>}k{/Meta}");
    await waitFor(() => {
      expect(within(document.body).getAllByRole("dialog")).toHaveLength(1);
    });
  },
};

export const Phone: Story = {
  globals: phoneViewport,
  play: async ({ canvasElement }) => {
    const topbar = topbarIn(canvasElement);
    await waitFor(() => {
      const sidebar = sidebarIn(canvasElement);
      expect(sidebar).toHaveAttribute("data-mobile", "true");
      expect(sidebar).toHaveAttribute("data-state", "collapsed");
    });
    expect(
      within(topbar).getByRole("button", {
        name: enMessages.guide.openNavigation,
      }),
    ).toBeVisible();
    const controls = Array.from(
      topbar.querySelectorAll<HTMLElement>("button, a"),
    ).filter((element) => {
      const style = getComputedStyle(element);
      const rect = element.getBoundingClientRect();
      return (
        style.display !== "none" &&
        style.visibility !== "hidden" &&
        rect.width > 0 &&
        rect.height > 0
      );
    });
    expect(controls.length).toBeGreaterThan(0);
    const barRect = topbar.getBoundingClientRect();
    expectWithin(document.documentElement.clientWidth, barRect.width);
    for (const control of controls) {
      const rect = control.getBoundingClientRect();
      expect(rect.left).toBeGreaterThanOrEqual(barRect.left - 1);
      expect(rect.right).toBeLessThanOrEqual(barRect.right + 1);
      expect(rect.top).toBeGreaterThanOrEqual(barRect.top - 1);
      expect(rect.bottom).toBeLessThanOrEqual(barRect.bottom + 1);
    }
    const nameOf = (element: HTMLElement) =>
      element.getAttribute("aria-label") ||
      element.textContent?.trim() ||
      element.tagName;
    const overlaps: string[] = [];
    for (let index = 0; index < controls.length; index += 1) {
      for (
        let otherIndex = index + 1;
        otherIndex < controls.length;
        otherIndex += 1
      ) {
        const a = controls[index].getBoundingClientRect();
        const b = controls[otherIndex].getBoundingClientRect();
        const overlap = !(
          a.right <= b.left ||
          b.right <= a.left ||
          a.bottom <= b.top ||
          b.bottom <= a.top
        );
        if (overlap) {
          overlaps.push(
            `${nameOf(controls[index])} / ${nameOf(controls[otherIndex])}`,
          );
        }
      }
    }
    expect(overlaps).toEqual([]);
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(
      window.innerWidth + 1,
    );
  },
};

export const PhoneMenuOpen: Story = {
  globals: phoneViewport,
  play: async ({ canvasElement }) => {
    const topbar = topbarIn(canvasElement);
    await waitFor(() => {
      const sidebar = sidebarIn(canvasElement);
      expect(sidebar).toHaveAttribute("data-mobile", "true");
      expect(sidebar).toHaveAttribute("data-state", "collapsed");
    });
    await userEvent.click(
      within(topbar).getByRole("button", {
        name: enMessages.guide.openNavigation,
      }),
    );
    await waitFor(() => {
      const sidebar = sidebarIn(canvasElement);
      expect(sidebar).toHaveAttribute("data-state", "expanded");
      const rect = sidebar.getBoundingClientRect();
      expect(rect.left).toBeGreaterThanOrEqual(-1);
      expect(rect.right).toBeLessThanOrEqual(window.innerWidth + 1);
      expect(rect.top).toBeGreaterThanOrEqual(-1);
      expect(rect.bottom).toBeLessThanOrEqual(window.innerHeight + 1);
    });
  },
};
