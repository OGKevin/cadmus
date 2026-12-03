import type { Category } from "@/lib/companion";

export const categoriesFixture: Category[] = [
  {
    id: "reading",
    label: "Reading",
    settings: [
      {
        id: "page-turn",
        protoId: { kind: "SETTING_IDENTITY_KIND_PAGE_TURN" },
        label: "Show page turns",
        kind: "toggle",
        toggle: true,
      },
      {
        id: "theme",
        protoId: { kind: "SETTING_IDENTITY_KIND_THEME" },
        label: "Theme",
        kind: "choice",
        choice: {
          selected: "light",
          options: [
            { id: "light", label: "Light" },
            { id: "dark", label: "Dark" },
          ],
        },
      },
      {
        id: "device-name",
        protoId: { kind: "SETTING_IDENTITY_KIND_DEVICE_NAME" },
        label: "Device name",
        kind: "text",
        mode: "text",
        text: "Cadmus",
      },
    ],
  },
  {
    id: "display",
    label: "Display",
    settings: [
      {
        id: "frontlight",
        protoId: { kind: "SETTING_IDENTITY_KIND_FRONTLIGHT" },
        label: "Frontlight",
        kind: "toggle",
        toggle: false,
      },
    ],
  },
];
