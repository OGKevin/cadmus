import type { Meta, StoryObj } from "@storybook/nextjs-vite";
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
  title: "Components/CompanionOta/Status",
  component: StatusRow,
  parameters: { layout: "centered" },
  args: { status: status({ state: "ready", runId: 1, finished: ago(50) }) },
};

export default meta;
type Story = StoryObj<typeof StatusRow>;

export const Ready: Story = {
  args: { status: status({ state: "ready", runId: 1, finished: ago(50) }) },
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
};

export const Failed: Story = {
  args: { status: status({ state: "failed", finished: ago(300) }) },
};

export const Skipped: Story = {
  args: { status: status({ state: "none", reason: "skipped" }) },
};

export const Expired: Story = {
  args: { status: status({ state: "none", reason: "expired" }) },
};

export const Waiting: Story = {
  args: { status: status({ state: "none", reason: "waiting" }) },
};

export const Unspecified: Story = {
  args: { status: status({ state: "unspecified", reason: "unspecified" }) },
};
