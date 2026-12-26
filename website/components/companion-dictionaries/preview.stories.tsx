import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import {
  expect,
  fireEvent,
  screen,
  userEvent,
  waitFor,
  within,
} from "storybook/test";
import type { LookUpResponse } from "@/lib/companion-dictionary-lookup";
import {
  type Args,
  lookupEnglishInstalled,
  overviewWith,
  lookupResponseFor,
  lookupSpyApi,
  pageMeta,
  lookupDefinition,
  wordNode,
  focusDefinition,
  moveToWord,
  lookupCallSignals,
} from "./story-fixtures";

const meta: Meta<Args> = {
  ...pageMeta,
  title: "Companion/Dictionaries/Preview",
};

export default meta;
type Story = StoryObj<Args>;

export const HoverPreview: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    const courseWord = wordNode(definition, "course");
    await userEvent.hover(courseWord);
    const dialog = await screen.findByRole("dialog", {
      name: "Preview course",
    });
    await within(dialog).findByRole("heading", { name: "course" });
    await within(dialog).findByText(/English.*\+1 more dictionary/);
    fireEvent.mouseOut(courseWord, { relatedTarget: dialog });
    fireEvent.mouseOver(dialog, { relatedTarget: courseWord });
    await new Promise<void>((resolve) => window.setTimeout(resolve, 220));
    await expect(
      screen.getByRole("dialog", { name: "Preview course" }),
    ).toBeVisible();
  },
};

export const PreviewSimilar: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    await userEvent.hover(wordNode(definition, "runs"));
    const dialog = await screen.findByRole("dialog", {
      name: "Preview runs",
    });
    await within(dialog).findByText("No entry for “runs”");
    await expect(within(dialog).getByText("Similar:")).toBeVisible();
    await expect(
      within(dialog).getByRole("button", { name: "run" }),
    ).toBeVisible();
  },
};

export const OpenFromPreview: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    await userEvent.hover(wordNode(definition, "course"));
    const dialog = await screen.findByRole("dialog", {
      name: "Preview course",
    });
    await within(dialog).findByRole("heading", { name: "course" });
    await userEvent.click(dialog);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "course" })).toHaveLength(
        2,
      ),
    );
    const calls = lookupCallSignals(args.api.lookUp);
    expect(calls.filter((call) => call[1] === "course")).toHaveLength(1);
  },
};

export const PassingOver: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    await userEvent.hover(wordNode(definition, "course"));
    await userEvent.hover(wordNode(definition, "water"));
    const runsWord = wordNode(definition, "runs");
    await userEvent.hover(runsWord);
    fireEvent.mouseOut(runsWord, {
      relatedTarget: canvas.getByRole("heading", {
        name: "Dictionaries",
        level: 1,
      }),
    });
    await new Promise<void>((resolve) => window.setTimeout(resolve, 400));
    expect(screen.queryByRole("dialog")).toBeNull();
    const calls = lookupCallSignals(args.api.lookUp);
    expect(calls.filter((call) => call[1] !== "running")).toHaveLength(0);
  },
};

export const PreviewSelection: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    const start = wordNode(definition, "moving");
    const end = wordNode(definition, "course");
    const range = document.createRange();
    range.setStart(start, 0);
    range.setEnd(end, end.childNodes.length);
    const selection = window.getSelection();
    selection?.removeAllRanges();
    selection?.addRange(range);
    expect(selection?.toString().trim()).not.toBe("");
    await userEvent.hover(wordNode(definition, "course"));
    await new Promise<void>((resolve) => window.setTimeout(resolve, 400));
    expect(screen.queryByRole("dialog")).toBeNull();
    selection?.removeAllRanges();
  },
};

export const PreviewKeyboard: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = await focusDefinition(canvasElement);
    await moveToWord(definition, "course");
    await userEvent.keyboard("{Enter}");
    const dialog = await screen.findByRole("dialog", {
      name: "Preview course",
    });
    await expect(dialog).toBeVisible();
  },
};

export const KeyboardEntry: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = await focusDefinition(canvasElement);
    await moveToWord(definition, "course");
    await userEvent.keyboard("{Enter}");
    await screen.findByRole("dialog", { name: "Preview course" });
    await userEvent.keyboard("{Enter}");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "course" })).toHaveLength(
        2,
      ),
    );
  },
};

export const TouchPreview: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    const water = wordNode(definition, "water");
    fireEvent.pointerDown(water, { pointerType: "touch" });
    fireEvent.click(water);
    const dialog = await screen.findByRole("dialog", {
      name: "Preview water",
    });
    await within(dialog).findByRole("heading", { name: "water" });
    await expect(
      within(dialog).getByRole("button", { name: "Close preview" }),
    ).toBeVisible();
    await expect(within(dialog).getByText("Open entry")).toBeVisible();
  },
};

export const AbortedPreview: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi({
      lookUp: (_token, word, _dictionary, signal) => {
        if (word.trim().toLowerCase() !== "course") {
          return Promise.resolve(lookupResponseFor(word));
        }
        return new Promise<LookUpResponse>((_resolve, reject) => {
          const error = Object.assign(
            new Error("Companion request was aborted"),
            {
              name: "AbortError",
            },
          );
          if (signal?.aborted) {
            reject(error);
            return;
          }
          signal?.addEventListener("abort", () => reject(error));
        });
      },
    }),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    const courseWord = wordNode(definition, "course");
    await userEvent.hover(courseWord);
    const dialog = await screen.findByRole("dialog", {
      name: "Preview course",
    });
    const calls = lookupCallSignals(args.api.lookUp);
    const courseCall = calls.find((call) => call[1] === "course");
    const signal = courseCall?.[3] as AbortSignal | undefined;
    expect(signal).toBeDefined();
    await expect(dialog).toHaveTextContent("Looking up…");
    fireEvent.mouseOut(courseWord, {
      relatedTarget: canvas.getByRole("heading", {
        name: "Dictionaries",
        level: 1,
      }),
    });
    await waitFor(() => expect(signal?.aborted).toBe(true));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  },
};

export const PreviewProblemNotCached: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi({
      lookUp: async (_token, word) => {
        const response = lookupResponseFor(word);
        if (word.trim() !== "course") return response;
        return {
          ...response,
          dictionaries: response.dictionaries.map((match) =>
            match.dictionary === "reader-fr"
              ? { ...match, problem: "indexing" as const }
              : match,
          ),
        };
      },
    }),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    const courseWord = wordNode(definition, "course");
    await userEvent.hover(courseWord);
    const first = await screen.findByRole("dialog", {
      name: "Preview course",
    });
    await within(first).findByRole("heading", { name: "course" });
    fireEvent.mouseOut(courseWord, {
      relatedTarget: canvas.getByRole("heading", {
        name: "Dictionaries",
        level: 1,
      }),
    });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await userEvent.hover(wordNode(definition, "water"));
    await userEvent.hover(courseWord);
    await screen.findByRole("dialog", { name: "Preview course" });
    await waitFor(() => {
      const calls = lookupCallSignals(args.api.lookUp);
      expect(calls.filter((call) => call[1] === "course")).toHaveLength(2);
    });
  },
};

function previewDuringInstallFixture() {
  let overviewCalls = 0;
  let courseCalls = 0;
  let resolveHeld: ((response: LookUpResponse) => void) | null = null;
  const initial = overviewWith([
    { ...lookupEnglishInstalled, indexing: { indexed: 1, total: 2 } },
  ]);
  const updated = overviewWith([lookupEnglishInstalled]);
  const api = lookupSpyApi({
    getOverview: async () => {
      overviewCalls += 1;
      return overviewCalls === 1 ? initial : updated;
    },
    refresh: async () => initial,
    lookUp: async (_token, word) => {
      if (word.trim() !== "course") return lookupResponseFor(word);
      courseCalls += 1;
      if (courseCalls === 1) {
        const deferred = Promise.withResolvers<LookUpResponse>();
        resolveHeld = deferred.resolve;
        return deferred.promise;
      }
      return lookupResponseFor(word);
    },
  });
  return {
    api,
    courseCalls: () => courseCalls,
    resolveCourse: () => resolveHeld,
    reset: () => {
      overviewCalls = 0;
      courseCalls = 0;
      resolveHeld = null;
      api.getOverview.mockClear();
      api.refresh.mockClear();
      api.lookUp.mockClear();
      api.suggest.mockClear();
    },
  };
}

const previewDuringInstall = previewDuringInstallFixture();

export const PreviewDuringInstall: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: previewDuringInstall.api,
  },
  beforeEach: previewDuringInstall.reset,
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        1,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    const courseWord = wordNode(definition, "course");
    await userEvent.hover(courseWord);
    const dialog = await screen.findByRole("dialog", {
      name: "Preview course",
    });
    await waitFor(() => expect(previewDuringInstall.courseCalls()).toBe(1));
    await waitFor(
      () => {
        const calls = lookupCallSignals(args.api.lookUp);
        expect(calls.filter((call) => call[1] === "running")).toHaveLength(2);
      },
      { timeout: 4000 },
    );
    const resolve = previewDuringInstall.resolveCourse();
    if (!resolve) throw new Error("preview response was not held");
    resolve(lookupResponseFor("course"));
    await within(dialog).findByRole("heading", { name: "course" });
    await within(dialog).findByText(/The path or direction/);
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    const currentDefinition = lookupDefinition(canvasElement);
    await userEvent.hover(wordNode(currentDefinition, "water"));
    await userEvent.hover(wordNode(currentDefinition, "course"));
    await waitFor(() => expect(previewDuringInstall.courseCalls()).toBe(2), {
      timeout: 3000,
    });
  },
};

export const PhoneTouchPreview: Story = {
  ...TouchPreview,
  args: { ...TouchPreview.args, frame: "phone" },
};

export const PreviewScrollCloses: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    await userEvent.hover(wordNode(definition, "course"));
    await screen.findByRole("dialog", { name: "Preview course" });
    await new Promise<void>((resolve) => window.setTimeout(resolve, 50));
    window.dispatchEvent(new Event("scroll"));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  },
};
