[Overview](index.md)

# User Guide

- [Installation](installation/index.md)
  - [Test builds](installation/test-builds.md)
  - [OTA updates](installation/ota.md)
  - [Manually install PR builds](installation/manual-pr-install.md)
  - [Migrating from Plato](installation/migration.md)
    - [Using with KFMon](installation/kfmon.md)
  - [Uninstalling Cadmus](installation/uninstall.md)
- [Settings](settings/index.md)
- [Fonts](fonts.md)
- [User Interface](ui/index.md)
  - [File Chooser](ui/filechooser.md)
  - [Keyboard](ui/keyboard.md)
  - [Dictionary](ui/dictionary.md)
  - [Settings](ui/settings/index.md)
    - [Dictionaries](ui/settings/dictionaries.md)
- [Library](library/index.md)
  - [Importing](library/importing.md)
- [Reader](reader/index.md)
  - [Reflowable books](reader/reflowable.md)
  - [Paged books](reader/paged.md)
- [WiFi](wifi.md)
- [Automatic Time Syncing](time-sync.md)
- [Automatic Frontlight](auto-frontlight.md)
- [Soft Suspend](soft-suspend.md)
- [Database Backup](database-backup.md)
- [Troubleshooting](troubleshooting/index.md)
- [CHANGELOG](CHANGELOG.md)

---

# Contributor Guide

- [Development Environment](contributing/devenv-setup.md)
- [Third-party libraries](contributing/thirdparty/index.md)
  - [Patch tiers](contributing/thirdparty/patches.md)
  - [MuPDF](contributing/thirdparty/mupdf.md)
  - [HarfBuzz](contributing/thirdparty/harfbuzz.md)
  - [Gumbo](contributing/thirdparty/gumbo.md)
  - [DjVuLibre](contributing/thirdparty/djvulibre.md)
  - [SQLite](contributing/thirdparty/sqlite.md)
- [SSH](contributing/ssh.md)
- [Benchmarks](contributing/benchmarks.md)
- [Code Style and Linting](contributing/code-style.md)
- [Event System](contributing/event-system.md)
- [Input Pipeline](contributing/input.md)
- [WiFi Leases](contributing/wifi.md)
- [mDNS](contributing/mdns.md)
- [Device](contributing/device/index.md)
  - [Time and RTC](contributing/device/time.md)
  - [Suspend](contributing/device/suspend/index.md)
    - [Suspend orchestrator](contributing/device/suspend/orchestrator.md)
    - [Soft suspend](contributing/device/suspend/soft-suspend.md)
    - [Inhibitor](contributing/device/suspend/inhibitor.md)
    - [Kobo suspend](contributing/device/suspend/kobo/suspend.md)
- [Telemetry](contributing/telemetry/index.md)
  - [Logging](contributing/telemetry/logging.md)
  - [Tracing](contributing/telemetry/tracing.md)
  - [Profiling](contributing/telemetry/profiling.md)
- [Website](contributing/website/index.md)
  - [User guide](contributing/website/user-guide.md)
- [Translations](contributing/translations/index.md)
  - [For developers](contributing/translations/developers.md)
- [SQLite & SQLx](contributing/sqlite-sqlx.md)
  - [Library Database](contributing/library-database.md)
  - [Runtime Migrations](contributing/runtime-migrations.md)

# Architecture Decisions

- [Index](contributing/adr/index.md)
- [0001: Async device I/O with serial event handling](contributing/adr/0001-async-device-io-serial-event-handling.md)

---

# Investigations

- [Intro](investigations/index.md)
  - [DHCP IP Address Changes on WiFi Toggle](investigations/kobo/issue-51-dhcp-investigation.md)
  - [Reading IP and ESSID via dhcpcd-dbus](investigations/kobo/issue-261-dhcpcd-dbus-network-info.md)
  - [Soft suspend via autosleep and wake_lock](investigations/kobo/issue-361-autosleep-wake-lock.md)
  - [kx122 interrupt latch after deep sleep](investigations/kobo/issue-440-kx122-interrupt-latch.md)
