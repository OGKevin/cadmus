"use client";

import { useTranslations } from "next-intl";
import { AutoSaveInput } from "@/components/auto-save-input";
import { ChoiceSelect, type ChoiceOption } from "@/components/choice-select";
import { SettingRow } from "@/components/companion-setting";
import { ExtensionChecks } from "@/components/companion-setting/checks";
import { CoordinatesField } from "@/components/companion-setting/coordinates";
import { NumberField } from "@/components/companion-setting/number";
import { ToggleRow } from "@/components/companion-setting/toggle";
import type {
  AutosleepMode,
  ButtonScheme,
  LogLevel,
  StartupMode,
} from "@/lib/companion";
import type { SectionProps } from "./types";

export function GeneralPage({ settings, busy, onPatch }: SectionProps) {
  const t = useTranslations("companion");
  const { general, available } = settings;
  const startupModes: ChoiceOption<StartupMode>[] = [
    { id: "STARTUP_MODE_HOME", label: t("options.startupMode.home") },
    { id: "STARTUP_MODE_LAST_FILE", label: t("options.startupMode.lastFile") },
  ];
  const buttonSchemes: ChoiceOption<ButtonScheme>[] = [
    { id: "BUTTON_SCHEME_NATURAL", label: t("options.buttonScheme.natural") },
    { id: "BUTTON_SCHEME_INVERTED", label: t("options.buttonScheme.inverted") },
  ];

  return (
    <div className="flex flex-col gap-4">
      <SettingRow label={t("labels.language")}>
        <ChoiceSelect
          label={t("labels.language")}
          value={general.locale}
          options={available.locales.map((id) => ({ id, label: id }))}
          disabled={busy("general.locale")}
          placeholder={t("choose")}
          onUpdate={(locale) =>
            onPatch("general.locale", { general: { locale } })
          }
        />
      </SettingRow>
      <ToggleRow
        label={t("labels.autoTime")}
        checked={general.autoTime}
        disabled={busy("general.autoTime")}
        onUpdate={(autoTime) =>
          onPatch("general.autoTime", { general: { autoTime } })
        }
      />
      <SettingRow label={t("labels.ntpServer")}>
        <AutoSaveInput
          label={t("labels.ntpServer")}
          mode="hostname"
          disabled={busy("general.ntpServer")}
          savedLabel={t("saved")}
          value={general.ntpServer}
          onUpdate={(ntpServer) =>
            onPatch("general.ntpServer", { general: { ntpServer } })
          }
        />
      </SettingRow>
      <ToggleRow
        label={t("labels.autoShare")}
        checked={general.autoShare}
        disabled={busy("general.autoShare")}
        onUpdate={(autoShare) =>
          onPatch("general.autoShare", { general: { autoShare } })
        }
      />
      <ToggleRow
        label={t("labels.autoFrontlight")}
        checked={general.autoFrontlight}
        disabled={busy("general.autoFrontlight")}
        onUpdate={(autoFrontlight) =>
          onPatch("general.autoFrontlight", { general: { autoFrontlight } })
        }
      />
      <SettingRow label={t("labels.nightBrightness")}>
        <NumberField
          label={t("labels.nightBrightness")}
          mode="integer"
          value={general.autoFrontlightNightBrightness}
          disabled={busy("general.autoFrontlightNightBrightness")}
          onUpdate={(autoFrontlightNightBrightness) =>
            onPatch("general.autoFrontlightNightBrightness", {
              general: { autoFrontlightNightBrightness },
            })
          }
        />
      </SettingRow>
      <SettingRow label={t("labels.manualCoordinates")}>
        <CoordinatesField
          label={t("labels.manualCoordinates")}
          value={general.autoFrontlightManualCoordinates}
          disabled={busy("general.autoFrontlightManualCoordinates")}
          onUpdate={(coordinates) =>
            onPatch(
              "general.autoFrontlightManualCoordinates",
              coordinates
                ? { general: { autoFrontlightManualCoordinates: coordinates } }
                : { general: { clearAutoFrontlightManualCoordinates: true } },
            )
          }
        />
      </SettingRow>
      <SettingRow label={t("labels.keyboardLayout")}>
        <ChoiceSelect
          label={t("labels.keyboardLayout")}
          value={general.keyboardLayout}
          options={available.keyboardLayouts.map((id) => ({ id, label: id }))}
          disabled={busy("general.keyboardLayout")}
          placeholder={t("choose")}
          onUpdate={(keyboardLayout) =>
            onPatch("general.keyboardLayout", { general: { keyboardLayout } })
          }
        />
      </SettingRow>
      <SettingRow label={t("labels.startupMode")}>
        <ChoiceSelect
          label={t("labels.startupMode")}
          value={general.startupMode}
          options={startupModes}
          disabled={busy("general.startupMode")}
          placeholder={t("choose")}
          onUpdate={(startupMode) =>
            onPatch("general.startupMode", { general: { startupMode } })
          }
        />
      </SettingRow>
      <SettingRow label={t("labels.settingsRetention")}>
        <NumberField
          label={t("labels.settingsRetention")}
          mode="integer"
          value={general.settingsRetention}
          disabled={busy("general.settingsRetention")}
          onUpdate={(settingsRetention) =>
            onPatch("general.settingsRetention", {
              general: { settingsRetention },
            })
          }
        />
      </SettingRow>
      <SettingRow label={t("labels.dbBackupRetention")}>
        <NumberField
          label={t("labels.dbBackupRetention")}
          mode="integer"
          value={general.dbBackupRetention}
          disabled={busy("general.dbBackupRetention")}
          onUpdate={(dbBackupRetention) =>
            onPatch("general.dbBackupRetention", {
              general: { dbBackupRetention },
            })
          }
        />
      </SettingRow>
      <SettingRow label={t("labels.buttonScheme")}>
        <ChoiceSelect
          label={t("labels.buttonScheme")}
          value={general.buttonScheme}
          options={buttonSchemes}
          disabled={busy("general.buttonScheme")}
          placeholder={t("choose")}
          onUpdate={(buttonScheme) =>
            onPatch("general.buttonScheme", { general: { buttonScheme } })
          }
        />
      </SettingRow>
      <SettingRow label={t("labels.wifiIdleTimeout")}>
        <NumberField
          label={t("labels.wifiIdleTimeout")}
          mode="integer"
          value={general.wifiIdleTimeout}
          disabled={busy("general.wifiIdleTimeout")}
          onUpdate={(wifiIdleTimeout) =>
            onPatch("general.wifiIdleTimeout", { general: { wifiIdleTimeout } })
          }
        />
      </SettingRow>
    </div>
  );
}

export function PowerPage({ settings, busy, onPatch }: SectionProps) {
  const t = useTranslations("companion");
  const { power, available } = settings;
  const autosleepModes: ChoiceOption<AutosleepMode>[] = [
    { id: "AUTOSLEEP_MODE_OFF", label: t("options.autosleep.off") },
    { id: "AUTOSLEEP_MODE_FREEZE", label: t("options.autosleep.freeze") },
    { id: "AUTOSLEEP_MODE_MEM", label: t("options.autosleep.mem") },
  ];

  return (
    <div className="flex flex-col gap-4">
      <SettingRow label={t("labels.autoSuspend")}>
        <NumberField
          label={t("labels.autoSuspend")}
          mode="number"
          value={power.autoSuspend}
          disabled={busy("power.autoSuspend")}
          onUpdate={(autoSuspend) =>
            onPatch("power.autoSuspend", { power: { autoSuspend } })
          }
        />
      </SettingRow>
      <SettingRow label={t("labels.autoPowerOff")}>
        <NumberField
          label={t("labels.autoPowerOff")}
          mode="number"
          value={power.autoPowerOff}
          disabled={busy("power.autoPowerOff")}
          onUpdate={(autoPowerOff) =>
            onPatch("power.autoPowerOff", { power: { autoPowerOff } })
          }
        />
      </SettingRow>
      <ToggleRow
        label={t("labels.sleepCover")}
        checked={power.sleepCover}
        disabled={busy("power.sleepCover")}
        onUpdate={(sleepCover) =>
          onPatch("power.sleepCover", { power: { sleepCover } })
        }
      />
      {power.autosleepMode !== undefined && (
        <SettingRow label={t("labels.autosleepMode")}>
          <ChoiceSelect
            label={t("labels.autosleepMode")}
            value={power.autosleepMode}
            options={autosleepModes.filter((mode) =>
              available.autosleepModes.includes(mode.id),
            )}
            disabled={busy("power.autosleepMode")}
            placeholder={t("choose")}
            onUpdate={(autosleepMode) =>
              onPatch("power.autosleepMode", { power: { autosleepMode } })
            }
          />
        </SettingRow>
      )}
      {power.indicateAutosleepLed !== undefined && (
        <ToggleRow
          label={t("labels.indicateAutosleepLed")}
          checked={power.indicateAutosleepLed}
          disabled={busy("power.indicateAutosleepLed")}
          onUpdate={(indicateAutosleepLed) =>
            onPatch("power.indicateAutosleepLed", {
              power: { indicateAutosleepLed },
            })
          }
        />
      )}
      {power.autosleepGrace !== undefined && (
        <SettingRow label={t("labels.autosleepGrace")}>
          <NumberField
            label={t("labels.autosleepGrace")}
            mode="number"
            value={power.autosleepGrace}
            disabled={busy("power.autosleepGrace")}
            onUpdate={(autosleepGrace) =>
              onPatch("power.autosleepGrace", { power: { autosleepGrace } })
            }
          />
        </SettingRow>
      )}
    </div>
  );
}

export function TelemetryPage({ settings, busy, onPatch }: SectionProps) {
  const t = useTranslations("companion");
  const { telemetry } = settings;
  const logLevels: ChoiceOption<LogLevel>[] = [
    { id: "LOG_LEVEL_TRACE", label: t("options.logLevel.trace") },
    { id: "LOG_LEVEL_DEBUG", label: t("options.logLevel.debug") },
    { id: "LOG_LEVEL_INFO", label: t("options.logLevel.info") },
    { id: "LOG_LEVEL_WARN", label: t("options.logLevel.warn") },
    { id: "LOG_LEVEL_ERROR", label: t("options.logLevel.error") },
  ];

  return (
    <div className="flex flex-col gap-4">
      <ToggleRow
        label={t("labels.loggingEnabled")}
        checked={telemetry.loggingEnabled}
        disabled={busy("telemetry.loggingEnabled")}
        onUpdate={(loggingEnabled) =>
          onPatch("telemetry.loggingEnabled", { telemetry: { loggingEnabled } })
        }
      />
      <SettingRow label={t("labels.logLevel")}>
        <ChoiceSelect
          label={t("labels.logLevel")}
          value={telemetry.logLevel}
          options={logLevels}
          disabled={busy("telemetry.logLevel")}
          placeholder={t("choose")}
          onUpdate={(logLevel) =>
            onPatch("telemetry.logLevel", { telemetry: { logLevel } })
          }
        />
      </SettingRow>
      <ToggleRow
        label={t("labels.thirdPartyLog")}
        checked={telemetry.enableThirdPartyLog}
        disabled={busy("telemetry.enableThirdPartyLog")}
        onUpdate={(enableThirdPartyLog) =>
          onPatch("telemetry.enableThirdPartyLog", {
            telemetry: { enableThirdPartyLog },
          })
        }
      />
      {telemetry.otlpEndpoint !== undefined && (
        <SettingRow label={t("labels.otlpEndpoint")}>
          <AutoSaveInput
            label={t("labels.otlpEndpoint")}
            mode="text"
            disabled={busy("telemetry.otlpEndpoint")}
            savedLabel={t("saved")}
            value={telemetry.otlpEndpoint}
            onUpdate={(otlpEndpoint) =>
              onPatch("telemetry.otlpEndpoint", { telemetry: { otlpEndpoint } })
            }
          />
        </SettingRow>
      )}
      {telemetry.pyroscopeEndpoint !== undefined && (
        <SettingRow label={t("labels.pyroscopeEndpoint")}>
          <AutoSaveInput
            label={t("labels.pyroscopeEndpoint")}
            mode="text"
            disabled={busy("telemetry.pyroscopeEndpoint")}
            savedLabel={t("saved")}
            value={telemetry.pyroscopeEndpoint}
            onUpdate={(pyroscopeEndpoint) =>
              onPatch("telemetry.pyroscopeEndpoint", {
                telemetry: { pyroscopeEndpoint },
              })
            }
          />
        </SettingRow>
      )}
      {telemetry.enableKernLog !== undefined && (
        <ToggleRow
          label={t("labels.kernLog")}
          checked={telemetry.enableKernLog}
          disabled={busy("telemetry.enableKernLog")}
          onUpdate={(enableKernLog) =>
            onPatch("telemetry.enableKernLog", { telemetry: { enableKernLog } })
          }
        />
      )}
      {telemetry.enableDbusLog !== undefined && (
        <ToggleRow
          label={t("labels.dbusLog")}
          checked={telemetry.enableDbusLog}
          disabled={busy("telemetry.enableDbusLog")}
          onUpdate={(enableDbusLog) =>
            onPatch("telemetry.enableDbusLog", { telemetry: { enableDbusLog } })
          }
        />
      )}
    </div>
  );
}

export function ImportPage({ settings, busy, onPatch }: SectionProps) {
  const t = useTranslations("companion");
  const { import: importSettings } = settings;

  return (
    <div className="flex flex-col gap-4">
      <ToggleRow
        label={t("labels.syncMetadata")}
        checked={importSettings.syncMetadata}
        disabled={busy("import.syncMetadata")}
        onUpdate={(syncMetadata) =>
          onPatch("import.syncMetadata", { import: { syncMetadata } })
        }
      />
      <ExtensionChecks
        label={t("labels.metadataFileTypes")}
        selected={importSettings.metadataKinds}
        disabled={busy("import.metadataKinds")}
        onUpdate={(metadataKinds) =>
          onPatch("import.metadataKinds", { import: { metadataKinds } })
        }
      />
      <ExtensionChecks
        label={t("labels.indexedFileTypes")}
        selected={importSettings.allowedKinds}
        disabled={busy("import.allowedKinds")}
        onUpdate={(allowedKinds) =>
          onPatch("import.allowedKinds", { import: { allowedKinds } })
        }
      />
    </div>
  );
}
