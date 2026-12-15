import type { Decorator, Meta, StoryObj } from "@storybook/nextjs-vite";
import { DisconnectedOverlay } from "./index";

const withBox: Decorator = (Story) => (
  <div className="relative h-64 w-[480px] overflow-hidden rounded-xl border border-kumo-line">
    <Story />
  </div>
);

const meta: Meta<typeof DisconnectedOverlay> = {
  title: "Components/CompanionConnection",
  component: DisconnectedOverlay,
  parameters: { layout: "centered" },
  decorators: [withBox],
  args: { reason: null },
};

export default meta;
type Story = StoryObj<typeof DisconnectedOverlay>;

export const Lost: Story = {};
export const Stopped: Story = { args: { reason: "stopped" } };
export const Sleep: Story = { args: { reason: "sleep" } };
export const PinLockout: Story = { args: { reason: "pinLockout" } };
export const UsbShare: Story = { args: { reason: "usbShare" } };
export const OtaHandOff: Story = { args: { reason: "otaHandOff" } };
export const Unspecified: Story = { args: { reason: "unspecified" } };
