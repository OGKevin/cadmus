import type { DirectoryListing, SettingsDocument } from "@/lib/companion";

export const settingsFixture: SettingsDocument = {
  general: {
    locale: "en",
    autoShare: false,
    autoTime: true,
    ntpServer: "pool.ntp.org",
    autoFrontlight: true,
    autoFrontlightNightBrightness: 20,
    autoFrontlightManualCoordinates: { latitude: 52.3676, longitude: 4.9041 },
    wifiIdleTimeout: 5,
    buttonScheme: "BUTTON_SCHEME_NATURAL",
    keyboardLayout: "English",
    settingsRetention: 3,
    dbBackupRetention: 3,
    startupMode: "STARTUP_MODE_HOME",
  },
  power: {
    autoSuspend: 30,
    autoPowerOff: 3,
    sleepCover: true,
    autosleepMode: "AUTOSLEEP_MODE_FREEZE",
    indicateAutosleepLed: false,
    autosleepGrace: 5,
  },
  reader: {
    fontFamily: "Libertinus Serif",
    finished: "FINISHED_ACTION_NOTIFY",
    ditheredKinds: ["EXTENSION_PNG"],
    refreshRateRegular: 50,
    refreshRateInverted: 10,
    refreshRateOverrides: [
      { extension: "EXTENSION_PDF", regular: 40, inverted: 20 },
    ],
  },
  intermissions: {
    suspend: { kind: "builtin", builtin: "BUILTIN_IMAGE_LOGO" },
    powerOff: { kind: "builtin", builtin: "BUILTIN_IMAGE_COVER" },
    share: { kind: "path", path: "/mnt/onboard/.adds/cadmus/share.png" },
    fillColor: "#ffffff",
  },
  telemetry: {
    loggingEnabled: true,
    logLevel: "LOG_LEVEL_INFO",
    enableThirdPartyLog: false,
    enableKernLog: false,
    enableDbusLog: false,
  },
  import: {
    syncMetadata: true,
    metadataKinds: ["EXTENSION_EPUB"],
    allowedKinds: ["EXTENSION_EPUB", "EXTENSION_PDF"],
  },
  libraries: [
    {
      name: "Books",
      path: "/mnt/onboard/books",
      finished: "LIBRARY_FINISHED_ACTION_INHERIT",
    },
  ],
  selectedLibrary: 0,
  available: {
    fontFamilies: ["Libertinus Serif", "Fira Sans"],
    keyboardLayouts: ["English", "French"],
    locales: ["en", "fr"],
    autosleepModes: ["AUTOSLEEP_MODE_OFF", "AUTOSLEEP_MODE_FREEZE"],
  },
};

const root = "/mnt/onboard";

export async function mockListDirectory(
  path: string,
): Promise<DirectoryListing> {
  const current = path || root;
  const entries =
    current === root
      ? [
          { name: "books", path: `${root}/books`, directory: true },
          { name: "share.png", path: `${root}/share.png`, directory: false },
        ]
      : [];
  return { path: current, parent: current === root ? null : root, entries };
}
