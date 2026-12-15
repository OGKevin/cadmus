<!-- i18n:skip-start -->

# Suspend orchestrator

Runs every explicit suspend. The phase machine and function roles are in the
<a href="/api/cadmus_core/device/suspend/index.html">`device::suspend`</a> API
docs; this page covers the kernel behaviour behind them.

To put the device to sleep, call
<a href="/api/cadmus_core/device/suspend/orchestrator/fn.start_cycle.html">`start_cycle`</a>.
`Event::Suspend` does not start a suspend: it means "enter kernel sleep now" and
belongs to a cycle that is already prepared.

## Kernel behaviour

- **Autosleep reports no errors.** When the kernel refuses to autosleep, the only
  symptom is that nothing happens until the wait times out. After three timeouts
  the cycle falls back to Classic, whose write does return an error.
- **`state=mem` is rejected while autosleep is armed**, so that fallback has to
  disarm autosleep first.
- **Autosleep waits for active wakeup sources; `state=mem` does not.** The kernel
  checks them for a direct write only after a `wakeup_count` handshake, which
  Cadmus does not do. A connected USB cable is such a source.
- **A `state=mem` write cannot be cancelled.** It blocks until the device wakes,
  so anything that must prevent sleep has to be checked before it.
- **Wakes are detected by comparing `CLOCK_BOOTTIME` with `CLOCK_MONOTONIC`.**
  Only the first advances during sleep, and neither jumps on an NTP step.

## Reading wake logs

Each deep-idle wake logs `Primary deep-idle wake` and then `Wake classified`. An
RTC that fires with no alarm due logs `RTC fired early`; see
[Time and RTC](../time.md#alarm-limits) for why.

- A missing `wake_irq` means "not reported", not "no hardware wake". The kernel
  clears it on the next suspend.
- `wake_irq_name` can name a parent controller such as the PMIC, which does not
  say which child woke the device. Compare the per-IRQ counters first.
- `unmanaged_alarm_candidate` means the hardware alarm and the Cadmus schedule
  disagree. The kernel does not record who wrote the alarm.
- IRQ deltas show activity between two samples. That can include activity before
  sleep or after the wake, so they do not prove what caused it.

<!-- i18n:skip-end -->
