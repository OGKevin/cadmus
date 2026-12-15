<!-- i18n:skip-start -->

# Suspend

Cadmus sleeps in two ways:

- **Explicit suspend** ([orchestrator](orchestrator.md)): the sleep screen goes
  up, hardware is torn down, and the system sleeps. Started by Auto Suspend, the
  power button, and the sleep cover.
- **Soft suspend** ([soft suspend](soft-suspend.md)): the kernel naps between
  events while the page stays on screen.

Auto Suspend starts an explicit suspend even when Soft suspend is on. Soft
suspend then only changes how that suspend reaches kernel sleep.

```mermaid
flowchart LR
  trigger["Auto Suspend, power button, sleep cover"] --> prepare["Sleep screen and teardown"]
  prepare --> enter["Enter kernel sleep"]
  enter -->|"Soft suspend off"| classic["Classic: write state=mem"]
  enter -->|"Soft suspend on"| deep["DeepIdle: kernel autosleep"]
  enter -->|"Kernel sleep inhibited"| parked["Parked: sleep screen, LED on, awake"]
  parked -->|"last lease released"| enter
```

To keep the device awake for a piece of work, take an
[Inhibitor](inhibitor.md) lease. Hardware quirks are in
[Kobo suspend](kobo/suspend.md). The emulator only shows the sleep screen.

The phases, functions, and deferral rules are documented in the
<a href="/api/cadmus_core/device/suspend/index.html">`device::suspend`</a> API
docs. User-facing behaviour is in [Soft Suspend](../../../soft-suspend.md).

<!-- i18n:skip-end -->
