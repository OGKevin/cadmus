# Settings

Cadmus reads settings from `Settings/Settings-*.toml`.
Settings can be changed via **Main Menu → Settings**, which opens the built-in settings editor.

**Legend:**

- ✏️ Editable in the settings editor
- 🔑 Required for feature to work
- 🧪 Only available in test builds
- 📱 Kobo

## Example Full Config

<details>
<summary>Expand Me</summary>

```toml
{{ #include ../../../contrib/Settings-sample.toml}}
```

</details>

## General Settings

### `keyboard-layout`

✏️

Keyboard layout to use for text input.

- Possible values: `"English"`, `"Russian"`.

```toml
keyboard-layout = "English"
```

### `sleep-cover`

✏️

Handle the magnetic sleep cover event.

```toml
sleep-cover = true
```

### `auto-share`

✏️

Automatically enter shared mode when connected to a computer, skipping the
"Share storage via USB?" prompt.

> [!TIP]
> Turn this on if you update Cadmus via USB often — you won't have to
> confirm the sharing dialog each time you plug in.

```toml
auto-share = false
```

### `auto-time`

✏️

Automatically synchronize the device time via NTP when WiFi connects. This will also set the correct timezone. Uses
the configured `ntp-server` and ipapi.co.

```toml
auto-time = false
```

### `ntp-server`

✏️

Hostname or IP of the NTP server used for automatic and manual time sync. Port
123 is fixed. If the saved value is not a valid hostname or IP address, Cadmus
uses `time.cloudflare.com` instead. Clearing the field in the settings editor
also restores `time.cloudflare.com`.

```toml
ntp-server = "time.cloudflare.com"
```

### `auto-frontlight`

✏️

Automatically adjust the frontlight warmth and brightness based on the sun's position at the device's location.

- During the day warmth is at its minimum.
- Around sunrise and sunset warmth ramps gradually between zero and full.
- After sunset brightness is reduced to `auto-frontlight-night-brightness` and warmth stays at its maximum until
  sunrise.

Coordinates are auto-detected during each time sync (via ipapi.co) and stored in `auto-frontlight-last-coordinates`. Set
`auto-frontlight-manual-coordinates` to override the detected location.

```toml
auto-frontlight = false
```

### `auto-frontlight-night-brightness`

✏️

Frontlight brightness level (0.0–100.0) applied when the sun is below the horizon.

This setting is optional. When not set, a default of `1.0` is used.

```toml
auto-frontlight-night-brightness = 10.0
```

### `auto-frontlight-manual-coordinates`

✏️

GPS coordinates `[latitude, longitude]` to use for sun-position calculations instead of the auto-detected location.
Takes priority over `auto-frontlight-last-coordinates`.

This setting is optional.

```toml
auto-frontlight-manual-coordinates = [51.5074, -0.1278]
```

### `auto-frontlight-last-coordinates`

GPS coordinates `[latitude, longitude]` last detected during a time sync. Written automatically — do not edit this by
hand; set `auto-frontlight-manual-coordinates` to override the location instead.

This setting is optional and managed automatically.

```toml
# auto-frontlight-last-coordinates = [48.8566, 2.3522]
```

### `wifi`

Radio button in the top menu.

WiFi operating mode:

- `off` — radio stays powered down; on-demand features cannot enable it
- `always-on` — radio stays enabled (legacy `wifi = true`)
- `auto` — enable when a feature needs the network, then power down after idle

Legacy boolean values still load: `true` becomes `always-on`, `false` becomes `off`.

```toml
wifi = "off"
```

### `wifi-idle-timeout`

✏️

Number of minutes after the last Auto-mode WiFi use before the radio is powered down.

- Zero means disable as soon as the last WiFi lease is released.
- Only applies when `wifi = "auto"`.
- Minimum non-zero value is `0.5` (30 seconds). The idle poller checks every
  30 seconds, so shorter positive timeouts are raised to `0.5` when settings
  are loaded or edited.

```toml
wifi-idle-timeout = 5.0
```

### `autosleep-mode`

✏️ 📱

Soft-suspend target written to the kernel autosleep interface. See
[Soft Suspend](../soft-suspend.md). The settings editor shows Soft Suspend only
when the device supports it; on unsupported hosts this key has no effect.

- Possible values: `"off"` (default), `"freeze"`, `"mem"`.
- Unsupported values for your device fall back to `"off"`.

```toml
autosleep-mode = "off"
```

### `indicate-autosleep-led`

✏️ 📱

When soft suspend is armed, keep the status LED on while the device is awake.
Hidden in the settings editor when soft suspend is unsupported.

- Default: `false`.

```toml
indicate-autosleep-led = false
```

### `autosleep-grace`

✏️ 📱

Seconds to keep the soft-suspend wake lock after the last Cadmus lease drops.
See [Soft Suspend](../soft-suspend.md). Hidden in the settings editor when soft
suspend is unsupported.

- Default: `5.0`.
- Zero unlocks immediately.

```toml
autosleep-grace = 5.0
```

### `auto-suspend`

✏️

Number of minutes of inactivity after which the device will automatically go to sleep.

- Zero means never.

```toml
auto-suspend = 30.0
```

### `auto-power-off`

✏️

Delay in days after which a suspended device will power off.

- Zero means never.

```toml
auto-power-off = 3.0
```

### `button-scheme`

✏️

Defines how the back and forward buttons are mapped to page forward and page backward actions.

- Possible values: `"natural"`, `"inverted"`.

```toml
button-scheme = "natural"
```

### `locale`

✏️

The preferred language for the user interface, using BCP 47 format (e.g., `"en-US"`, `"de-DE"`).

This setting is optional. When not set, `en-GB` is used.

```toml
locale = "en-GB"
```

### `startup-mode`

✏️

What to show when Cadmus starts.

- `"home"` — open the home screen (default).
- `"last-file"` — re-open the last book you were reading. If there is no
  unfinished book in the selected library, the home screen is shown instead.

```toml
startup-mode = "home"
```

## Reader

Settings that control the reading experience. How Cadmus loads
[reflowable](../reader/reflowable.md) and [paged](../reader/paged.md) books is
described in the [Reader](../reader/index.md) section.

### `reader.finished`

✏️

What to do when you finish reading a book.

Possible values:

- `"notify"` (show a notification)
- `"close"` (close the book and go back)
- `"go-to-next"` (open the next book in the library).

```toml
[reader]
finished = "close"
```

### `reader.south-east-corner`

Action when you tap the south-east corner of the screen.

Possible values:

- `"go-to-page"`
- `"next-page"`

```toml
[reader]
south-east-corner = "go-to-page"
```

### `reader.bottom-right-gesture`

Action for the bottom-right corner gesture.

Possible values:

- `"toggle-dithered"`
- `"toggle-inverted"`

```toml
[reader]
bottom-right-gesture = "toggle-dithered"
```

### `reader.south-strip`

Action when you tap the south strip.

Possible values:

- `"toggle-bars"`
- `"next-page"`

```toml
[reader]
south-strip = "toggle-bars"
```

### `reader.west-strip`

Action when you tap the west strip.

Possible values:

- `"previous-page"`
- `"next-page"`
- `"none"`

```toml
[reader]
west-strip = "previous-page"
```

### `reader.east-strip`

Action when you tap the east strip.

Possible values:

- `"previous-page"`
- `"next-page"`
- `"none"`

```toml
[reader]
east-strip = "next-page"
```

### `reader.strip-width`

Width ratio of the side and bottom strip touch regions, relative to
`min(W, H) / 2`.

```toml
[reader]
strip-width = 0.6
```

### `reader.corner-width`

Width ratio of the corner touch regions, relative to `min(W, H) / 2`.

```toml
[reader]
corner-width = 0.4
```

### `reader.font-path`

The directory Cadmus scans for additional reading fonts. Bundled Cadmus fonts
are always available regardless of this setting. See [Fonts](../fonts.md) for
details on installing custom fonts.

```toml
[reader]
font-path = "/mnt/onboard/fonts"
```

### `reader.font-family`

✏️

The default reading font family name. New installs default to `Libron`.
Existing configurations using `Libertinus Serif` continue to work because
Libertinus remains bundled.

```toml
[reader]
font-family = "Libron"
```

### `reader.font-size`

The default font size in points, plus the minimum and maximum sizes available
while reading.

```toml
[reader]
font-size = 11.0
min-font-size = 5.5
max-font-size = 16.5
```

See [Fonts](../fonts.md) for more info.

### `reader.text-align`

Default text alignment for reflowable books.

Possible values:

- `"left"`
- `"right"`
- `"center"`
- `"justify"`

```toml
[reader]
text-align = "left"
```

### `reader.margin-width`

Default page margin width in millimeters, plus the minimum and maximum values
available while reading.

```toml
[reader]
margin-width = 8
min-margin-width = 0
max-margin-width = 10
```

### `reader.line-height`

Default line height for reflowable books, in ems.

```toml
[reader]
line-height = 1.2
```

### `reader.continuous-fit-to-width`

Scroll mode used for fit-to-width zoom when a document is first opened.

```toml
[reader]
continuous-fit-to-width = true
```

### `reader.ignore-document-css`

When `true`, Cadmus ignores stylesheets embedded in reflowable documents and
uses Cadmus viewer styles only.

```toml
[reader]
ignore-document-css = false
```

### `reader.dithered-kinds`

✏️

File extensions rendered with dithering by default when opened for the first
time.

```toml
[reader]
dithered-kinds = ["cbz", "png", "jpg", "jpeg", "webp"]
```

### `reader.paragraph-breaker`

Controls how Cadmus breaks paragraphs in reflowable text.

#### `hyphen-penalty`

Penalty for hyphenated lines. The maximum value is `10000`.

#### `stretch-tolerance`

How much inter-word spacing may stretch or shrink when justifying lines.

```toml
[reader.paragraph-breaker]
hyphen-penalty = 50
stretch-tolerance = 1.26
```

### `reader.refresh-rate`

✏️

How often Cadmus fully refreshes the screen while you turn pages. `regular`
applies when colors are not inverted; `inverted` applies when they are. Use
`0` to never force a full refresh on that schedule.

Optional `by-kind` entries override the global pair for specific file
extensions.

```toml
[reader.refresh-rate]
regular = 8
inverted = 2

# [reader.refresh-rate.by-kind]
# cbz = { regular = 1, inverted = 1 }
```

## Libraries

✏️

Document library configuration. Each library has a name, path, and mode.

```toml
[[libraries]]
name = "On Board"
path = "/mnt/onboard"
mode = "database"
```

### `libraries.name`

✏️

Display name for the library.

### `libraries.path`

✏️

Directory path containing documents.

### `libraries.mode`

✏️

Library indexing mode.

- Possible values: `"database"`, `"filesystem"`.

### `libraries.finished`

✏️

Override the `reader.finished` setting for this specific library.
When set, this takes precedence over the global reader setting.

Possible values:

- `"notify"`
- `"close"`
- `"go-to-next"`.
- Leave unset to inherit the global `reader.finished` setting.

```toml
[[libraries]]
name = "KePub"
path = "/mnt/onboard/.kobo/kepub"
finished = "go-to-next"
```

## Intermissions

✏️

Defines the images displayed when entering an intermission state.

```toml
[intermissions]
suspend = "logo:"
power-off = "logo:"
share = "logo:"
fill-color = { gray = 255 }
```

### `intermissions.suspend`

✏️

Image displayed when the device enters sleep mode.

Setting this to `"calendar:"` also enables the calendar refresh: every 5
minutes, the device wakes, shows the calendar, and then goes back to sleep
automatically.

- Possible values: `"logo:"` (built-in logo), `"cover:"` (current book cover), `"calendar:"` (built-in calendar), or a
  path to a custom image file.

### `intermissions.power-off`

✏️

Image displayed when the device powers off.

- Possible values: `"logo:"` (built-in logo), `"cover:"` (current book cover), or a path to a custom image file.

### `intermissions.share`

✏️

Image displayed when entering USB sharing mode.

- Possible values: `"logo:"` (built-in logo), `"cover:"` (current book cover), or a path to a custom image file.

### `intermissions.fill-color`

✏️

Background color for unused screen area when the suspend, power-off, or share
screen uses the built-in logo, the current book cover, or a custom image. This
does not affect blank, inverted-blank, or calendar intermission screens.

- Default: `{ gray = 255 }` (white)
- In **Settings → Intermissions → Fill Color**, choose **White** or **Black**
- Advanced: any valid color value accepted elsewhere in settings, for example
  `{ rgb = [128, 64, 32] }` (no color picker in the UI)

## Import

These settings control how Cadmus imports documents from your device.
They are available in the **Settings → Import** menu.

Import scanning happens automatically on startup using incremental file checking — files are only re-scanned if their
modification time or size has changed since the last import.

To trigger a full re-scan of all files regardless of cached values, use the **Force Full Import** action button in the
Import settings category.

### `import.sync-metadata`

✏️

Re-extract metadata (title, author, etc.) whenever a document changes.

```toml
[import]
sync-metadata = true
```

### `import.metadata-kinds`

✏️

File extensions of documents whose metadata is extracted during import.

```toml
[import]
metadata-kinds = ["epub", "pdf", "djvu", "cbz", "cbr"]
```

### `import.allowed-kinds`

✏️

File extensions of documents considered during the import process.

```toml
[import]
allowed-kinds = ["djvu", "xps", "fb2", "txt", "pdf", "oxps", "cbz", "epub"]
```

## OTA

The OTA feature downloads builds from GitHub.

Authentication for main branch and PR builds uses **GitHub device auth flow**.
When you select a build that requires authentication,
Cadmus will display a short code and a URL. Visit
`github.com/login/device` on any device, enter the code, and Cadmus will
automatically continue the download once you authorize.

The token is saved to disk after the first authorization so you will not be
prompted again on subsequent downloads.

For step-by-step instructions with screenshots, see the
[OTA updates](../installation/ota.md) guide.

## Telemetry

Cadmus writes JSON logs to disk. When the build enables the `tracing` feature, it
can also export logs to an OpenTelemetry endpoint.

These settings are available in the **Settings → Telemetry** menu.

> [!IMPORTANT]
> Changes to these settings only take effect after
> restarting Cadmus. The application initializes telemetry on startup.

### `logging`

```toml
[logging]
enabled = true
level = "info"
max-files = 3
directory = "logs"
# otlp-endpoint = "https://otel.example.com:4318"
```

### `logging.enabled`

✏️

Enable or disable structured JSON logging.

```toml
[logging]
enabled = true
```

### `logging.level`

✏️

Minimum log level to record for Cadmus crates. Dependency logs are dropped
unless [`logging.enable-third-party-log`](#loggingenable-third-party-log) is
enabled.

- Possible values: `"trace"`, `"debug"`, `"info"`, `"warn"`, `"error"`.
- A full filter directive (for example `"warn,cadmus::view=trace"`) is also
  accepted. Its targeted directives are applied after the Cadmus defaults, so
  they win. Its plain level (`warn` in the example) applies to the Cadmus
  crates you do not name, or `info` if it has none. It never turns dependency
  logs back on.

```toml
[logging]
level = "info"
```

### `logging.max-files`

Number of log files to keep. Only the most recent N files are kept — older ones
are deleted automatically when Cadmus starts.

- Default: `3`
- Set to `0` to keep all log files.

```toml
[logging]
max-files = 3
```

### `logging.otlp-endpoint`

✏️ (only when the `tracing` feature is enabled)

Optional OTLP endpoint for exporting logs to an OpenTelemetry collector.

```toml
[logging]
otlp-endpoint = "https://otel.example.com:4318"
```

Environment override:

- `OTEL_EXPORTER_OTLP_ENDPOINT` takes precedence over `logging.otlp-endpoint`.

### `logging.pyroscope-endpoint`

✏️ (only when the `profiling` feature is enabled)

Optional Pyroscope server URL for continuous profiling. When set, Cadmus starts
both a heap profiling agent (via jemalloc) and a CPU profiling agent (via
pprof) that push profiles to this endpoint.

```toml
[logging]
pyroscope-endpoint = "http://localhost:4040"
```

Environment override:

- `PYROSCOPE_SERVER_URL` takes precedence over `logging.pyroscope-endpoint`.

### `logging.enable-kern-log`

🧪 📱 ✏️

Captures kernel logs via `logread -F` and forwards them to structured logging
with the target `cadmus_core::logging:kern`.

```toml
[logging]
enable-kern-log = false
```

### `logging.enable-dbus-log`

🧪 📱 ✏️

Captures D-Bus signals via the built-in zbus-based DbusMonitorTask and forwards
them to structured logging.

```toml
[logging]
enable-dbus-log = false
```

### `logging.enable-third-party-log`

✏️

Records log output from dependencies (for example `xml5ever` or `reqwest`), not
only from Cadmus crates. With the default of `false`, `logging.level` applies to
Cadmus crates only, which keeps log files small. Enable it when debugging a
problem that involves a dependency.

- Default: `false`

```toml
[logging]
enable-third-party-log = false
```

## Settings Retention

Cadmus stores each version's settings in a separate file in the `Settings/` directory (for example,
`Settings-v1.2.3.toml`).
This ensures backward and forward compatibility when you upgrade.

### `settings-retention`

Number of recent version settings files to keep. Only the most recent N version files are kept. When a new version is
saved, older versions beyond this limit are deleted automatically.

- Default: `3`
- Set to `0` to keep all version files

```toml
settings-retention = 3
```

### `db-backup-retention`

Number of database backups to keep. When a new backup is created and the total
would exceed this limit, the oldest backups are deleted automatically.

- Default: `2`
- Set to `0` to disable backups entirely.

See [Database Backup](../database-backup.md) for more details.

```toml
db-backup-retention = 2
```
