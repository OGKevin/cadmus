import { KumoPortalProvider } from "@cloudflare/kumo";
import type { Decorator, Meta, StoryObj } from "@storybook/nextjs-vite";
import type { ReactNode } from "react";
import { useEffect, useRef, useState } from "react";
import type { ComponentProps } from "react";
import { createPortal } from "react-dom";
import { expect, fn, screen, spyOn, userEvent, waitFor } from "storybook/test";
import type {
  SendPartInput,
  StartUploadInput,
  UploadFinish,
  UploadStart,
} from "@/lib/companion-dictionary-uploads";
import { inDialog } from "@/lib/story-test";
import { DictionaryUploadDialog, type CompanionUploadApi } from "./index";

type Frame = "phone" | "desktop";

type FixtureFile = {
  name: string;
  sizeBytes?: number;
};

type Args = Omit<
  ComponentProps<typeof DictionaryUploadDialog>,
  "open" | "onOpenChange" | "initialFiles" | "api"
> & {
  frame: Frame;
  api: CompanionUploadApi;
  initialFiles?: FixtureFile[];
};

function pending(signal?: AbortSignal): Promise<void> {
  const { promise, reject } = Promise.withResolvers<void>();
  signal?.addEventListener(
    "abort",
    () => reject(new DOMException("Aborted", "AbortError")),
    { once: true },
  );
  return promise;
}

function uploadingApi(): CompanionUploadApi {
  let parts = 0;
  return uploadApi({
    start: async () => {
      parts = 0;
      return { refusal: null, upload: "u1", maxPartBytes: 4 };
    },
    sendPart: (_token, _input, signal) => {
      parts += 1;
      return parts > 1 ? pending(signal) : Promise.resolve();
    },
  });
}

let releaseStart: ((start: UploadStart) => void) | null = null;

function lateStartApi(): CompanionUploadApi {
  return spyUploadApi({
    start: () => {
      const gate = Promise.withResolvers<UploadStart>();
      releaseStart = gate.resolve;
      return gate.promise;
    },
  });
}

let releaseCancel: (() => void) | null = null;

function slowCancelApi(): CompanionUploadApi {
  return spyUploadApi({
    sendPart: (_token, _input, signal) => pending(signal),
    cancel: () => {
      const gate = Promise.withResolvers<void>();
      releaseCancel = () => gate.resolve();
      return gate.promise;
    },
  });
}

let releaseFinish: (() => void) | null = null;

function checkingApi(): CompanionUploadApi {
  return uploadApi({
    sendPart: async () => undefined,
    finish: (_token, _upload, signal) => {
      const gate = Promise.withResolvers<UploadFinish>();
      releaseFinish = () =>
        gate.resolve({ refusal: null, dictionary: "manual-spanish" });
      signal?.addEventListener(
        "abort",
        () => gate.reject(new DOMException("Aborted", "AbortError")),
        { once: true },
      );
      return gate.promise;
    },
  });
}

let stalledCancelSignal: AbortSignal | null = null;

function stalledCancelApi(): CompanionUploadApi {
  return spyUploadApi({
    sendPart: (_token, _input, signal) => pending(signal),
    cancel: (_token, _upload, signal) => {
      stalledCancelSignal = signal ?? null;
      return pending(signal);
    },
  });
}

let releaseLostCancel: (() => void) | null = null;

function lostPartApi(): CompanionUploadApi {
  return spyUploadApi({
    sendPart: async () => {
      throw new TypeError("Failed to fetch");
    },
    cancel: () => {
      const gate = Promise.withResolvers<void>();
      releaseLostCancel = () => gate.resolve();
      return gate.promise;
    },
  });
}

function uploadApi(
  overrides: Partial<CompanionUploadApi> = {},
): CompanionUploadApi {
  return {
    start: async (): Promise<UploadStart> => ({
      refusal: null,
      upload: "u1",
      maxPartBytes: 4,
    }),
    sendPart: async (): Promise<void> => undefined,
    finish: async (): Promise<UploadFinish> => ({
      refusal: null,
      dictionary: "manual-spanish",
    }),
    cancel: async (): Promise<void> => undefined,
    ...overrides,
  };
}

function spyUploadApi(
  overrides: Partial<CompanionUploadApi> = {},
): CompanionUploadApi {
  const api = uploadApi(overrides);
  return {
    start: fn((token: string, input: StartUploadInput, signal?: AbortSignal) =>
      api.start(token, input, signal),
    ),
    sendPart: fn((token: string, input: SendPartInput, signal?: AbortSignal) =>
      api.sendPart(token, input, signal),
    ),
    finish: fn((token: string, upload: string, signal?: AbortSignal) =>
      api.finish(token, upload, signal),
    ),
    cancel: fn((token: string, upload: string, signal?: AbortSignal) =>
      api.cancel(token, upload, signal),
    ),
  };
}

function fixtureFile(file: FixtureFile): File {
  return new File([new Uint8Array(file.sizeBytes ?? 8).fill(65)], file.name, {
    type: "application/octet-stream",
  });
}

function StoryFrame({
  frame,
  children,
}: {
  frame: Frame;
  children: ReactNode;
}) {
  const [container, setContainer] = useState<HTMLDivElement | null>(null);
  if (frame === "desktop") {
    return (
      <div className="mx-auto max-w-[1280px] overflow-hidden rounded-xl border border-kumo-line">
        <div className="flex items-center gap-2 border-b border-kumo-line bg-kumo-tint px-4 py-2">
          <span className="size-3 rounded-full bg-kumo-fill" />
          <span className="size-3 rounded-full bg-kumo-fill" />
          <span className="size-3 rounded-full bg-kumo-fill" />
          <span className="ml-3 flex-1 rounded-md bg-kumo-base px-3 py-1 text-xs text-kumo-subtle">
            http://cadmus.local/en/companion/#dictionaries
          </span>
        </div>
        <div className="relative h-[840px] overflow-hidden [transform:translateZ(0)]">
          <div ref={setContainer} className="h-full">
            {container ? (
              <KumoPortalProvider container={container}>
                {children}
              </KumoPortalProvider>
            ) : null}
          </div>
        </div>
      </div>
    );
  }
  return (
    <div className="mx-auto w-[420px] rounded-[2.5rem] border-8 border-kumo-fill p-2">
      <div className="relative h-[800px] overflow-hidden rounded-[2rem] [transform:translateZ(0)]">
        <div ref={setContainer} className="h-full">
          {container ? (
            <KumoPortalProvider container={container}>
              {children}
            </KumoPortalProvider>
          ) : null}
        </div>
      </div>
    </div>
  );
}

const withFrame: Decorator = (Story, context) => (
  <StoryFrame frame={context.args.frame === "phone" ? "phone" : "desktop"}>
    <Story />
  </StoryFrame>
);

function UploadHarness({ frame, initialFiles, ...props }: Args) {
  const [open, setOpen] = useState(true);
  return (
    <div data-frame={frame}>
      <DictionaryUploadDialog
        {...props}
        initialFiles={initialFiles?.map(fixtureFile)}
        onOpenChange={setOpen}
        open={open}
      />
    </div>
  );
}

function StoryControls({
  controls,
}: {
  controls: Array<{ label: string; run: () => void }>;
}) {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    if (
      typeof element.showPopover === "function" &&
      !element.matches(":popover-open")
    ) {
      element.showPopover();
    }
    const stop = (event: Event) => event.stopPropagation();
    element.addEventListener("pointerdown", stop);
    element.addEventListener("mousedown", stop);
    return () => {
      element.removeEventListener("pointerdown", stop);
      element.removeEventListener("mousedown", stop);
      if (element.matches(":popover-open")) element.hidePopover();
    };
  }, []);

  if (typeof document === "undefined") return null;

  return createPortal(
    <div
      className="inset-auto right-4 bottom-4 m-0 flex max-w-[calc(100vw-2rem)] flex-wrap gap-3 rounded-lg border border-kumo-line bg-kumo-base p-3 text-xs text-kumo-subtle shadow"
      onClick={(event) => event.stopPropagation()}
      onPointerDown={(event) => event.stopPropagation()}
      popover="manual"
      ref={ref}
    >
      {controls.map((control) => (
        <button
          className="underline"
          key={control.label}
          onClick={() => {
            control.run();
            document.dispatchEvent(new Event("visibilitychange"));
          }}
          type="button"
        >
          {control.label}
        </button>
      ))}
    </div>,
    document.body,
  );
}

function withCompletionControl({ ...args }: Args) {
  return (
    <>
      <UploadHarness key={args.frame} {...args} />
      <StoryControls
        controls={[
          {
            label: "(story) simulate completion",
            run: () => releaseFinish?.(),
          },
        ]}
      />
    </>
  );
}

const meta: Meta<Args> = {
  title: "Companion/Dictionaries/Upload",
  component: UploadHarness,
  decorators: [withFrame],
  render: (args) => <UploadHarness key={args.frame} {...args} />,
  args: {
    frame: "desktop",
    token: "123456",
    api: uploadApi(),
    onUploaded: fn(),
  },
  argTypes: {
    frame: { control: "inline-radio", options: ["phone", "desktop"] },
    api: { control: false },
    token: { control: false },
    onUploaded: { control: false },
    onTokenRejected: { control: false },
    initialFiles: { control: false },
    initialName: { control: false },
    initialLanguage: { control: false },
  },
};

export default meta;
type Story = StoryObj<Args>;

const zipFile = { name: "spanish.zip", sizeBytes: 8 };
const dictionaryFile = { name: "spanish.dict.dz", sizeBytes: 8 };
const indexFile = { name: "spanish.index", sizeBytes: 2 };

export const Empty: Story = {
  play: async () => {
    const dialog = await inDialog();
    await dialog.findByRole("heading", { name: "Add your own dictionary" });
    await expect(
      dialog.getByLabelText("Choose dictionary files"),
    ).toHaveAttribute("accept", ".zip,.dict,.dict.dz,.dz,.index");
    await expect(dialog.getByRole("button", { name: "Upload" })).toBeDisabled();
    await expect(
      dialog.getByText("Supported types: .zip, .dict, .dict.dz and .index."),
    ).toBeVisible();
  },
};

export const FilesChosen: Story = {
  args: {
    initialFiles: [dictionaryFile, indexFile],
  },
  play: async () => {
    const dialog = await inDialog();
    await dialog.findByText("spanish.dict.dz");
    await dialog.findByText("spanish.index");
    await expect(dialog.getByLabelText("Name")).toHaveValue("Spanish");
    await expect(dialog.getByRole("button", { name: "Upload" })).toBeEnabled();
    await expect(dialog.getByText("Language")).toBeVisible();
  },
};

export const RefusedType: Story = {
  play: async () => {
    const dialog = await inDialog();
    const input = dialog.getByLabelText(
      "Choose dictionary files",
    ) as HTMLInputElement;
    await userEvent.upload(input, new File(["no"], "X.TXT"), {
      applyAccept: false,
    });
    await dialog.findByText(
      "Unsupported file type: X.TXT. Choose a .zip file, or a .dict or .dict.dz file with its .index file.",
    );
    await expect(dialog.getByText("X.TXT")).toBeVisible();
    await expect(dialog.getByRole("button", { name: "Upload" })).toBeDisabled();
  },
};

export const MissingIndex: Story = {
  play: async () => {
    const dialog = await inDialog();
    const input = dialog.getByLabelText(
      "Choose dictionary files",
    ) as HTMLInputElement;
    await userEvent.upload(input, fixtureFile(dictionaryFile));
    await dialog.findByText(
      "Missing .index file: a .dict or .dict.dz file needs its matching .index file.",
    );
    await expect(dialog.getByText("spanish.dict.dz")).toBeVisible();
    await expect(dialog.getByLabelText("Name")).toHaveValue("Spanish");
    await expect(dialog.getByRole("button", { name: "Upload" })).toBeDisabled();
  },
};

export const NameRequired: Story = {
  args: {
    initialFiles: [zipFile],
    initialName: "",
  },
  play: async () => {
    const dialog = await inDialog();
    await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
    await dialog.findByText("Enter a name for this dictionary.");
    await expect(dialog.getByText("spanish.zip")).toBeVisible();
  },
};

export const NameTaken: Story = {
  args: {
    initialFiles: [dictionaryFile, indexFile],
    initialName: "Spanish",
    api: spyUploadApi({
      start: async () => ({
        refusal: "nameTaken",
        upload: "",
        maxPartBytes: 0,
      }),
    }),
  },
  play: async ({ args }) => {
    const dialog = await inDialog();
    await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
    await dialog.findByText(
      "Another dictionary added by hand has this name. Choose another name.",
    );
    await expect(dialog.getByText("spanish.dict.dz")).toBeVisible();
    await expect(dialog.getByText("spanish.index")).toBeVisible();
    await expect(dialog.getByRole("button", { name: "Upload" })).toBeEnabled();
    await expect(args.api.start).toHaveBeenCalledWith(
      "123456",
      {
        name: "Spanish",
        language: "",
        files: [
          { name: "spanish.dict.dz", sizeBytes: 8 },
          { name: "spanish.index", sizeBytes: 2 },
        ],
      },
      expect.any(AbortSignal),
    );
  },
};

export const Uploading: Story = {
  args: {
    initialFiles: [zipFile],
    api: uploadingApi(),
  },
  play: async () => {
    const dialog = await inDialog();
    await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
    await dialog.findByText("4 B of 8 B (50%)");
    await expect(
      dialog.getByRole("button", { name: "Cancel upload" }),
    ).toBeVisible();
    await expect(dialog.queryByLabelText("Name")).not.toBeInTheDocument();
  },
};

export const Checking: Story = {
  args: {
    initialFiles: [zipFile],
    api: checkingApi(),
  },
  render: withCompletionControl,
  beforeEach: () => {
    releaseFinish = null;
  },
  play: async () => {
    const dialog = await inDialog();
    await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
    await dialog.findByText("Checking the files on the e-reader.");
    await expect(
      dialog.queryByRole("button", { name: "Cancel upload" }),
    ).not.toBeInTheDocument();
    await expect(
      screen.getByRole("button", {
        name: "(story) simulate completion",
        hidden: true,
      }),
    ).toBeVisible();
  },
};

export const CheckingCompletes: Story = {
  args: {
    initialFiles: [zipFile],
    api: checkingApi(),
    onUploaded: fn(),
  },
  render: withCompletionControl,
  beforeEach: () => {
    releaseFinish = null;
  },
  play: async ({ args }) => {
    const dialog = await inDialog();
    await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
    await dialog.findByText("Checking the files on the e-reader.");
    await userEvent.click(
      screen.getByRole("button", {
        name: "(story) simulate completion",
        hidden: true,
      }),
    );
    await dialog.findByText("Dictionary added");
    await expect(args.onUploaded).toHaveBeenCalledOnce();
  },
};

export const Done: Story = {
  args: {
    initialFiles: [zipFile],
    api: spyUploadApi(),
    onUploaded: fn(),
  },
  play: async ({ args }) => {
    const dialog = await inDialog();
    await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
    await dialog.findByText("Dictionary added");
    await dialog.findByText(
      "Spanish is now on the e-reader and marked Added manually.",
    );
    await expect(args.api.finish).toHaveBeenCalledWith(
      "123456",
      "u1",
      expect.any(AbortSignal),
    );
    await expect(args.onUploaded).toHaveBeenCalledOnce();
  },
};

export const Cancel: Story = {
  args: {
    initialFiles: [zipFile],
    api: spyUploadApi({
      sendPart: (_token, _input, signal) => pending(signal),
    }),
  },
  play: async ({ args }) => {
    const dialog = await inDialog();
    await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
    await userEvent.click(
      await dialog.findByRole("button", { name: "Cancel upload" }),
    );
    await expect(args.api.cancel).toHaveBeenCalledWith(
      "123456",
      "u1",
      expect.any(AbortSignal),
    );
    await waitFor(() =>
      expect(dialog.getByRole("button", { name: "Upload" })).toBeEnabled(),
    );
    await expect(dialog.getByText("spanish.zip")).toBeVisible();
  },
};

export const CancelDuringStart: Story = {
  args: {
    initialFiles: [zipFile],
    api: lateStartApi(),
  },
  play: async ({ args }) => {
    releaseStart = null;
    const dialog = await inDialog();
    await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
    await waitFor(() => expect(releaseStart).not.toBeNull());
    await userEvent.click(
      await dialog.findByRole("button", { name: "Cancel upload" }),
    );
    releaseStart!({ refusal: null, upload: "u1", maxPartBytes: 4 });
    await waitFor(() =>
      expect(args.api.cancel).toHaveBeenCalledWith(
        "123456",
        "u1",
        expect.any(AbortSignal),
      ),
    );
  },
};

export const RestartWaitsForCancel: Story = {
  args: {
    initialFiles: [zipFile],
    api: slowCancelApi(),
  },
  play: async ({ args }) => {
    releaseCancel = null;
    const dialog = await inDialog();
    await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
    await userEvent.click(
      await dialog.findByRole("button", { name: "Cancel upload" }),
    );
    await waitFor(() => expect(releaseCancel).not.toBeNull());
    await userEvent.click(
      await dialog.findByRole("button", { name: "Upload" }),
    );
    await expect(args.api.start).toHaveBeenCalledTimes(1);
    releaseCancel!();
    await waitFor(() => expect(args.api.start).toHaveBeenCalledTimes(2));
  },
};

export const StalledCancelDoesNotBlockRestart: Story = {
  args: {
    initialFiles: [zipFile],
    api: stalledCancelApi(),
  },
  beforeEach: () => {
    stalledCancelSignal = null;
  },
  play: async ({ args }) => {
    const controllers: AbortController[] = [];
    const timeout = spyOn(AbortSignal, "timeout").mockImplementation(() => {
      const controller = new AbortController();
      controllers.push(controller);
      return controller.signal;
    });
    try {
      const dialog = await inDialog();
      await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
      await userEvent.click(
        await dialog.findByRole("button", { name: "Cancel upload" }),
      );
      await waitFor(() => expect(args.api.cancel).toHaveBeenCalledTimes(1));
      const cancelController = controllers.find(
        (controller) => controller.signal === stalledCancelSignal,
      );
      expect(cancelController).toBeDefined();
      await userEvent.click(
        await dialog.findByRole("button", { name: "Upload" }),
      );
      await expect(args.api.start).toHaveBeenCalledTimes(1);
      cancelController!.abort();
      await waitFor(() => expect(args.api.start).toHaveBeenCalledTimes(2));
    } finally {
      timeout.mockRestore();
    }
  },
};

export const CancelFailureDoesNotBlockRestart: Story = {
  args: {
    initialFiles: [zipFile],
    api: spyUploadApi({
      sendPart: (_token, _input, signal) => pending(signal),
      cancel: async () => {
        throw new Error("cancel failed");
      },
    }),
  },
  play: async ({ args }) => {
    const dialog = await inDialog();
    await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
    await userEvent.click(
      await dialog.findByRole("button", { name: "Cancel upload" }),
    );
    await waitFor(() =>
      expect(args.api.cancel).toHaveBeenCalledWith(
        "123456",
        "u1",
        expect.any(AbortSignal),
      ),
    );
    await userEvent.click(
      await dialog.findByRole("button", { name: "Upload" }),
    );
    await waitFor(() => expect(args.api.start).toHaveBeenCalledTimes(2));
  },
};

export const RetryAfterLostPartWaitsForCancel: Story = {
  args: {
    initialFiles: [zipFile],
    api: lostPartApi(),
  },
  beforeEach: () => {
    releaseLostCancel = null;
  },
  play: async ({ args }) => {
    const dialog = await inDialog();
    await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
    await dialog.findByText(
      "Connection lost. Check the e-reader and start the upload again.",
    );
    await waitFor(() => expect(releaseLostCancel).not.toBeNull());
    await expect(args.api.cancel).toHaveBeenCalledWith(
      "123456",
      "u1",
      expect.any(AbortSignal),
    );
    await userEvent.click(
      await dialog.findByRole("button", { name: "Upload" }),
    );
    await expect(args.api.start).toHaveBeenCalledTimes(1);
    releaseLostCancel!();
    await waitFor(() => expect(args.api.start).toHaveBeenCalledTimes(2));
  },
};

export const AnotherUploadRunning: Story = {
  args: {
    initialFiles: [zipFile],
    api: spyUploadApi({
      start: async () => {
        throw Object.assign(
          new Error("failed_precondition: another upload is running"),
          { status: 400, code: "failed_precondition" },
        );
      },
    }),
  },
  play: async () => {
    const dialog = await inDialog();
    await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
    await dialog.findByText(
      "Another upload is running. Try again when it is finished.",
    );
    await expect(
      dialog.queryByText(/failed_precondition/),
    ).not.toBeInTheDocument();
  },
};

export const ConnectionLost: Story = {
  args: {
    initialFiles: [zipFile],
    api: spyUploadApi({
      start: async () => {
        throw new TypeError("Failed to fetch");
      },
    }),
  },
  play: async () => {
    const dialog = await inDialog();
    await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
    await dialog.findByText(
      "Connection lost. Check the e-reader and start the upload again.",
    );
    await expect(dialog.getByText("spanish.zip")).toBeVisible();
    await expect(dialog.getByRole("button", { name: "Upload" })).toBeEnabled();
  },
};

export const ConnectionLostWhileChecking: Story = {
  args: {
    initialFiles: [zipFile],
    api: spyUploadApi({
      finish: async () => {
        throw new TypeError("Failed to fetch");
      },
    }),
    onUploaded: fn(),
  },
  play: async ({ args }) => {
    const dialog = await inDialog();
    await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
    await dialog.findByText(
      "Connection lost while the e-reader was checking the files. The dictionary may have been added: look in the Installed tab before you upload it again.",
    );
    await expect(
      dialog.queryByText(
        "Connection lost. Check the e-reader and start the upload again.",
      ),
    ).not.toBeInTheDocument();
    await expect(args.onUploaded).toHaveBeenCalledOnce();
    await expect(args.api.cancel).not.toHaveBeenCalled();
    await expect(dialog.getByRole("button", { name: "Upload" })).toBeEnabled();
    await expect(dialog.getByText("spanish.zip")).toBeVisible();
  },
};

export const Damaged: Story = {
  args: {
    initialFiles: [zipFile],
    api: spyUploadApi({
      finish: async () => ({ refusal: "unreadable", dictionary: "" }),
    }),
  },
  play: async () => {
    const dialog = await inDialog();
    await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
    await dialog.findByText(
      "The dictionary cannot be read. Check that the files are complete and match.",
    );
    await expect(dialog.getByText("spanish.zip")).toBeVisible();
    await expect(dialog.getByRole("button", { name: "Upload" })).toBeEnabled();
  },
};

export const NoSpace: Story = {
  args: {
    initialFiles: [zipFile],
    api: spyUploadApi({
      start: async () => ({
        refusal: "insufficientSpace",
        upload: "",
        maxPartBytes: 0,
      }),
    }),
  },
  play: async () => {
    const dialog = await inDialog();
    await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
    await dialog.findByText("There is not enough space on the e-reader.");
    await expect(dialog.getByText("spanish.zip")).toBeVisible();
    await expect(dialog.getByRole("button", { name: "Upload" })).toBeEnabled();
  },
};
