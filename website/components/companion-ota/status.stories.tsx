import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, within } from "storybook/test";
import type { OtaBuildStatus } from "@/lib/companion";
import { BuildProgress, StatusBadge, StatusDot } from "./status";

const now = Date.now();
const ago = (minutes: number) => new Date(now - minutes * 60_000).toISOString();

function status(overrides: Partial<OtaBuildStatus>): OtaBuildStatus {
  return {
    state: "none",
    runId: 0,
    stepsDone: 0,
    stepsTotal: 0,
    started: "",
    finished: "",
    reason: "skipped",
    ...overrides,
  };
}

function StatusRow({ status }: { status: OtaBuildStatus }) {
  return (
    <div className="flex w-80 flex-col gap-3 rounded-xl border border-kumo-line p-4">
      <div className="flex flex-wrap items-center gap-2">
        <StatusDot status={status} />
        <StatusBadge status={status} />
      </div>
      <BuildProgress status={status} />
    </div>
  );
}

const meta: Meta<typeof StatusRow> = {
  title: "Companion/OTA/BuildStatus",
  component: StatusRow,
  parameters: { layout: "centered" },
  args: { status: status({ state: "ready", runId: 1, finished: ago(50) }) },
};

export default meta;
type Story = StoryObj<typeof StatusRow>;

export const Ready: Story = {
  args: { status: status({ state: "ready", runId: 1, finished: ago(50) }) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText("Ready")).toBeVisible();
    await expect(canvas.getByText(/^Built .* ago\.$/)).toBeVisible();
    await expect(canvas.queryByRole("progressbar")).not.toBeInTheDocument();
  },
};

export const Building: Story = {
  args: {
    status: status({
      state: "building",
      runId: 2,
      stepsDone: 11,
      stepsTotal: 18,
      started: ago(9),
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText("Building")).toBeVisible();
    const progress = canvas.getByRole("progressbar");
    await expect(progress).toHaveAttribute("aria-valuemin", "0");
    await expect(progress).toHaveAttribute("aria-valuemax", "18");
    await expect(progress).toHaveAttribute("aria-valuenow", "11");
    await expect(
      canvas.getByText(/Kobo build: step 11 of 18 · started .* ago/),
    ).toBeVisible();
    await expect(canvasElement.querySelector(".animate-pulse")).not.toBeNull();
  },
};

export const Failed: Story = {
  args: { status: status({ state: "failed", finished: ago(300) }) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText("Build failed")).toBeVisible();
    await expect(
      canvas.getByText(/^The Kobo build failed .* ago\.$/),
    ).toBeVisible();
  },
};

export const Skipped: Story = {
  args: { status: status({ state: "none", reason: "skipped" }) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText("No build")).toBeVisible();
    await expect(
      canvas.getByText(
        "No Kobo build for this change (for example docs only).",
      ),
    ).toBeVisible();
  },
};

export const Expired: Story = {
  args: { status: status({ state: "none", reason: "expired" }) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText("Build expired")).toBeVisible();
    await expect(
      canvas.getByText(
        "The Build is older than GitHub keeps it. Push again to rebuild.",
      ),
    ).toBeVisible();
  },
};

export const Waiting: Story = {
  args: { status: status({ state: "none", reason: "waiting" }) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText("Waiting to build")).toBeVisible();
    await expect(
      canvas.getByText("Checks have not started yet."),
    ).toBeVisible();
  },
};

export const Unspecified: Story = {
  args: { status: status({ state: "unspecified", reason: "unspecified" }) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      canvas.getByText("Checking build", { selector: "span" }),
    ).toBeVisible();
    await expect(canvas.getByLabelText("Checking build")).toBeVisible();
    await expect(canvas.queryByRole("progressbar")).not.toBeInTheDocument();
    await expect(canvas.queryByText(/Kobo build:/)).not.toBeInTheDocument();
    await expect(canvasElement.querySelector(".animate-pulse")).not.toBeNull();
  },
};
