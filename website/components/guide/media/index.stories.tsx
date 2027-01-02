import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import {
  expect,
  fireEvent,
  fn,
  userEvent,
  waitFor,
  within,
} from "storybook/test";
import { inDialog, settle } from "@/lib/story-test";
import { MermaidDiagram } from "../mermaid.tsx";
import { DOC_MEDIA_ATTRIBUTE, DOC_MEDIA_IMAGE } from "./markers.ts";
import { DocZoomImage } from "./doc-image.tsx";

const IMAGE_SRC =
  "data:image/svg+xml,%3Csvg%20xmlns='http://www.w3.org/2000/svg'%20width='320'%20height='200'%3E%3Crect%20width='320'%20height='200'%20fill='%233b82f6'/%3E%3Ctext%20x='16'%20y='36'%20fill='white'%3EExample%3C/text%3E%3C/svg%3E";
const ICON_SRC =
  "data:image/svg+xml,%3Csvg%20xmlns='http://www.w3.org/2000/svg'%20width='16'%20height='16'%3E%3Ccircle%20cx='8'%20cy='8'%20r='6'%20fill='currentColor'/%3E%3C/svg%3E";
const DIAGRAM = 'flowchart LR\n  A["Start"] --> B["Finish"]';
const DIAGRAM_ID =
  "3f48f178a4a34a954eeb1326c06e10b0d38970d6413e4bfe81fdfc27c5ee93ba";
const IMAGE_NAME = "View image: Example screenshot";

const meta: Meta<typeof DocZoomImage> = {
  title: "Generic/GuideMedia",
  component: DocZoomImage,
  parameters: {
    layout: "centered",
    nextjs: {
      appDirectory: true,
      navigation: { pathname: "/en/guide/" },
    },
  },
  args: {
    src: IMAGE_SRC,
    alt: "Example screenshot",
  },
};

export default meta;
type Story = StoryObj<typeof DocZoomImage>;

async function imageContent(name: string) {
  const dialog = await inDialog();
  const image = dialog.getByRole("img", { name });
  await waitFor(() => expect(image.style.transform).toContain("translate("));
  return image;
}

/**
 * The pan offset in pixels. Firefox writes `translate(0px, 0px)` without its
 * zero second value.
 */
function panOffset(image: HTMLElement) {
  const match = /translate\(([-\d.]+)px(?:, ([-\d.]+)px)?\)/.exec(
    image.style.transform,
  );
  if (!match) throw new Error(`no pan in "${image.style.transform}"`);
  return { x: Number(match[1]), y: Number(match[2] ?? 0) };
}

export const Image: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const trigger = await canvas.findByRole("button", { name: IMAGE_NAME });
    await expect(trigger.parentElement).toHaveAttribute(
      DOC_MEDIA_ATTRIBUTE,
      DOC_MEDIA_IMAGE,
    );
    await expect(canvas.getAllByRole("button")).toHaveLength(1);

    await userEvent.click(trigger);
    const dialog = await inDialog();
    await waitFor(() =>
      expect(dialog.getByText("Example screenshot")).toBeVisible(),
    );
    await waitFor(() =>
      expect(dialog.getByRole("button", { name: "Close" })).toBeVisible(),
    );

    await userEvent.click(dialog.getByRole("button", { name: "Close" }));
    await waitFor(() =>
      expect(document.querySelector('[role="dialog"]')).toBeNull(),
    );
    await waitFor(() => expect(trigger).toHaveFocus());
  },
};

/**
 * Pointer capture is stubbed because Firefox throws for the simulated pointer,
 * which the browser does not know.
 */
export const ImageZoomAndPan: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: IMAGE_NAME }),
    );
    const dialog = await inDialog();
    await settle();
    const image = await imageContent("Example screenshot");
    const initialWidth = Number.parseFloat(image.style.width);

    await userEvent.click(dialog.getByRole("button", { name: "Zoom in" }));
    await waitFor(() =>
      expect(Number.parseFloat(image.style.width)).toBeGreaterThan(
        initialWidth,
      ),
    );
    await userEvent.click(dialog.getByRole("button", { name: "Zoom out" }));
    await waitFor(() =>
      expect(Number.parseFloat(image.style.width)).toBeCloseTo(initialWidth, 0),
    );

    await fireEvent.wheel(image.parentElement ?? image, {
      deltaY: -160,
      clientX: 240,
      clientY: 160,
    });
    await waitFor(() =>
      expect(Number.parseFloat(image.style.width)).toBeGreaterThan(
        initialWidth,
      ),
    );

    await userEvent.click(dialog.getByRole("button", { name: "Reset zoom" }));
    await waitFor(() => expect(panOffset(image)).toEqual({ x: 0, y: 0 }));

    const viewport = image.parentElement ?? image;
    viewport.setPointerCapture = fn();
    await userEvent.pointer([
      {
        keys: "[MouseLeft>]",
        target: viewport,
        coords: { clientX: 120, clientY: 120 },
      },
      { target: viewport, coords: { clientX: 180, clientY: 150 } },
      { keys: "[/MouseLeft]", target: viewport },
    ]);
    await waitFor(() => {
      const pan = panOffset(image);
      expect(pan.x).toBeCloseTo(60, 0);
      expect(pan.y).toBeCloseTo(30, 0);
    });

    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(document.querySelector('[role="dialog"]')).toBeNull(),
    );
  },
};

export const ImageKeyboard: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const trigger = await canvas.findByRole("button", { name: IMAGE_NAME });
    trigger.focus();
    await userEvent.keyboard("{Enter}");
    let dialog = await inDialog();
    let image = await imageContent("Example screenshot");
    const initialWidth = Number.parseFloat(image.style.width);
    await waitFor(() =>
      expect(dialog.getByRole("button", { name: "Close" })).toBeVisible(),
    );

    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(document.querySelector('[role="dialog"]')).toBeNull(),
    );
    await waitFor(() => expect(trigger).toHaveFocus());

    trigger.focus();
    await userEvent.keyboard(" ");
    dialog = await inDialog();
    image = await imageContent("Example screenshot");

    await userEvent.keyboard("+");
    await waitFor(() =>
      expect(Number.parseFloat(image.style.width)).toBeGreaterThan(
        initialWidth,
      ),
    );
    await userEvent.keyboard("-");
    await waitFor(() =>
      expect(Number.parseFloat(image.style.width)).toBeCloseTo(initialWidth, 0),
    );
    await userEvent.keyboard("0");
    await waitFor(() => expect(panOffset(image)).toEqual({ x: 0, y: 0 }));

    await userEvent.keyboard("{ArrowLeft}");
    await waitFor(() => expect(panOffset(image)).toEqual({ x: -48, y: 0 }));
    await userEvent.keyboard("{ArrowRight}");
    await waitFor(() => expect(panOffset(image)).toEqual({ x: 0, y: 0 }));
    await userEvent.keyboard("{ArrowUp}");
    await waitFor(() => expect(panOffset(image)).toEqual({ x: 0, y: -48 }));
    await userEvent.keyboard("{ArrowDown}");
    await waitFor(() => expect(panOffset(image)).toEqual({ x: 0, y: 0 }));
    const beforeModified = {
      width: Number.parseFloat(image.style.width),
      transform: image.style.transform,
    };
    const modifiedKeys: KeyboardEventInit[] = [
      { key: "+", ctrlKey: true },
      { key: "-", metaKey: true },
      { key: "0", ctrlKey: true },
      { key: "ArrowLeft", altKey: true },
      { key: "ArrowRight", altKey: true },
    ];
    for (const init of modifiedKeys) {
      const event = new KeyboardEvent("keydown", {
        ...init,
        bubbles: true,
        cancelable: true,
      });
      window.dispatchEvent(event);
      await expect(event.defaultPrevented).toBe(false);
    }
    await expect(Number.parseFloat(image.style.width)).toBeCloseTo(
      beforeModified.width,
      0,
    );
    await expect(image.style.transform).toBe(beforeModified.transform);

    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(document.querySelector('[role="dialog"]')).toBeNull(),
    );
    await waitFor(() => expect(trigger).toHaveFocus());
  },
};

export const Diagram: Story = {
  args: { src: undefined, alt: undefined },
  render: () => (
    <MermaidDiagram data-chart={DIAGRAM} data-diagram-id={DIAGRAM_ID} />
  ),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const trigger = await canvas.findByRole(
      "button",
      { name: /View diagram: Start, Finish/ },
      { timeout: 15_000 },
    );
    await waitFor(() => expect(trigger.querySelector("svg")).not.toBeNull(), {
      timeout: 15_000,
    });
    await expect(trigger.closest('[data-doc-media="diagram"]')).not.toBeNull();
    await expect(canvas.getAllByRole("button")).toHaveLength(1);

    await userEvent.click(trigger);
    const dialog = await inDialog();
    await waitFor(() => expect(dialog.getByText("Diagram")).toBeVisible());
    await waitFor(() =>
      expect(dialog.getByRole("button", { name: "Close" })).toBeVisible(),
    );

    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(document.querySelector('[role="dialog"]')).toBeNull(),
    );
    await waitFor(() => expect(trigger).toHaveFocus());
  },
};

export const LinkedImage: Story = {
  render: () => (
    <a href="#linked" onClick={(event) => event.preventDefault()}>
      <DocZoomImage src={IMAGE_SRC} alt="Linked screenshot" />
    </a>
  ),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const link = await canvas.findByRole("link", { name: "Linked screenshot" });
    await expect(canvas.queryByRole("button")).toBeNull();
    await expect(link.querySelector("img")).not.toHaveAttribute("role");
    await expect(link.querySelector("span")).toHaveAttribute(
      DOC_MEDIA_ATTRIBUTE,
      DOC_MEDIA_IMAGE,
    );

    await userEvent.click(link);
    await expect(document.querySelector('[role="dialog"]')).toBeNull();
  },
};

export const InlineIcon: Story = {
  render: () => (
    <p>
      Refresh <DocZoomImage src={ICON_SRC} alt="" width={16} height={16} /> now
    </p>
  ),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.queryByRole("button")).toBeNull();
    await expect(canvasElement.querySelector("img")).toHaveAttribute("alt", "");
    await expect(
      canvasElement.querySelector(`[${DOC_MEDIA_ATTRIBUTE}]`),
    ).toBeNull();
  },
};
