import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, fn, userEvent, within } from "storybook/test";
import { replaceText, settle } from "@/lib/story-test";
import { TokenPrompt } from "./index";

const meta: Meta<typeof TokenPrompt> = {
  title: "Companion/Connection/PinPrompt",
  component: TokenPrompt,
  tags: ["visual"],
  parameters: { layout: "centered" },
  args: { onToken: fn() },
};

export default meta;
type Story = StoryObj<typeof TokenPrompt>;

const prompt = "Enter the 6-digit code shown on your e-reader.";

export const Default: Story = {
  args: { onToken: fn() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const input = await canvas.findByRole("textbox", { name: prompt });
    const continueButton = canvas.getByRole("button", { name: "Continue" });
    expect(input).toHaveFocus();
    expect(continueButton).toBeDisabled();

    await userEvent.type(input, "12a34");
    expect(input).toHaveValue("1234");
    expect(continueButton).toBeDisabled();

    await userEvent.type(input, "56");
    expect(input).toHaveValue("123456");
    expect(continueButton).toBeEnabled();
    expect(args.onToken).not.toHaveBeenCalled();

    await userEvent.keyboard("{Enter}");
    expect(args.onToken).toHaveBeenCalledOnce();
    expect(args.onToken).toHaveBeenCalledWith("123456");

    await replaceText(input, "1234567");
    expect(input).toHaveValue("123456");
    expect(args.onToken).toHaveBeenCalledOnce();

    await settle();
  },
};

export const Invalid: Story = {
  args: { invalid: true, onToken: fn() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    expect(
      canvas.getByText("That code was not accepted. Try again."),
    ).toBeVisible();
    expect(canvas.queryByText(prompt)).toBeNull();
    const input = await canvas.findByRole("textbox", { name: prompt });
    const continueButton = canvas.getByRole("button", { name: "Continue" });
    expect(input).toHaveFocus();
    expect(continueButton).toBeDisabled();

    await userEvent.type(input, "654321");
    expect(continueButton).toBeEnabled();
    await userEvent.keyboard("{Enter}");
    expect(args.onToken).toHaveBeenCalledOnce();
    expect(args.onToken).toHaveBeenCalledWith("654321");

    await settle();
  },
};
