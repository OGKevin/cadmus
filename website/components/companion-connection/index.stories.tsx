import type { Decorator, Meta, StoryObj } from "@storybook/nextjs-vite";
import type { GoodbyeReason } from "@/lib/companion";
import { expect, fn, userEvent, within } from "storybook/test";
import { settle } from "@/lib/story-test";
import { DisconnectedOverlay, PinCheckFailedOverlay } from "./index";

const withBox: Decorator = (Story) => (
  <div className="relative h-64 w-[480px] overflow-hidden rounded-xl border border-kumo-line">
    <Story />
  </div>
);

type OverlayArgs = {
  reason: GoodbyeReason | null;
  onRetry?: () => void;
};

function OverlayStory({ reason, onRetry }: OverlayArgs) {
  return onRetry ? (
    <PinCheckFailedOverlay onRetry={onRetry} />
  ) : (
    <DisconnectedOverlay reason={reason} />
  );
}

const meta: Meta<typeof OverlayStory> = {
  title: "Companion/Connection/Overlay",
  component: OverlayStory,
  parameters: { layout: "centered" },
  decorators: [withBox],
  tags: ["visual"],
  args: { reason: null },
};

export default meta;
type Story = StoryObj<typeof OverlayStory>;

async function expectMessage(canvasElement: HTMLElement, message: string) {
  const canvas = within(canvasElement);
  await expect(canvas.getByText(message)).toBeVisible();
}

export const Lost: Story = {
  play: async ({ canvasElement }) => {
    await expectMessage(
      canvasElement,
      "The device cannot be reached. Reconnecting…",
    );
  },
};
export const Stopped: Story = {
  args: { reason: "stopped" },
  play: async ({ canvasElement }) => {
    await expectMessage(
      canvasElement,
      "Companion stopped on the device. Start it again to continue.",
    );
  },
};
export const Sleep: Story = {
  args: { reason: "sleep" },
  play: async ({ canvasElement }) => {
    await expectMessage(
      canvasElement,
      "The device is asleep. Wake it to continue.",
    );
  },
};
export const PinLockout: Story = {
  args: { reason: "pinLockout" },
  play: async ({ canvasElement }) => {
    await expectMessage(
      canvasElement,
      "The PIN is locked after too many wrong tries. Open Companion again on the device and use the new PIN.",
    );
  },
};
export const UsbShare: Story = {
  args: { reason: "usbShare" },
  play: async ({ canvasElement }) => {
    await expectMessage(
      canvasElement,
      "The device is shared over USB. Disconnect USB to continue.",
    );
  },
};
export const OtaHandOff: Story = {
  args: { reason: "otaHandOff" },
  play: async ({ canvasElement }) => {
    await expectMessage(
      canvasElement,
      "Companion stopped on the device to install the update. Follow the progress on the device.",
    );
  },
};
export const Unspecified: Story = {
  args: { reason: "unspecified" },
  play: async ({ canvasElement }) => {
    await expectMessage(
      canvasElement,
      "The device cannot be reached. Reconnecting…",
    );
  },
};

export const PinCheckFailed: Story = {
  args: { onRetry: fn() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      canvas.getByText("The PIN could not be checked with the device."),
    ).toBeVisible();
    const retry = canvas.getByRole("button", { name: "Try again" });
    await userEvent.click(retry);
    await expect(args.onRetry).toHaveBeenCalledOnce();
    await settle();
  },
};
