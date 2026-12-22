<!-- i18n:skip-start -->

# Display stops updating after suspend on external power (MTK)

Research into a Kobo Libra Colour that kept showing the sleep screen after a
wake while Cadmus itself kept running. Investigated on 2026-12-15.

## Summary

On MediaTek (MTK) Kobos, a Classic suspend while the device draws external
power (USB from a charger or a computer) can leave the display pipeline broken
after the next resume. About one second after resume, the kernel fails to power
off the `mm` power domain, which holds the display engines (MDP, HWTCON). From
then on every panel update times out, so the screen keeps whatever it last
showed, usually the sleep screen. Cadmus keeps running and handles input; it
cannot see the failure because the update ioctl only queues the work.

The failure is intermittent: two of the three Classic suspends on external
power that started with a working display broke it, and one suspend/resume
that started broken cleared it. It was never seen after a suspend on battery.

KOReader has refused suspend and standby on MTK Kobos on external power since
July 2024, because it hangs the kernel there
([koreader@d59c837](https://github.com/koreader/koreader/commit/d59c837714e8648d4be58d736c13e9c242d28af5),
from [koreader#12221](https://github.com/koreader/koreader/pull/12221)). Cadmus
does the same: on MTK Kobos it keeps the sleep screen up on external power
without entering kernel sleep, and sleeps once the cable is removed.

## Device

- Kobo Libra Colour (`N428`), device tree `mediatek,mt8110` +
  `mediatek,mt8512`, firmware `4.46.23852`, kernel `4.9.77`.
- Framebuffer `hwtcon`, 1264×1680.
- Cadmus `v0.12.0-163-g6e27e19f5`, soft suspend armed with mode `mem`.

## What fails

After the resume, the kernel log shows:

```text
mtk-scpsys 10006000.syscon: bus protect failed mm
mtk-scpsys 10006000.syscon: Failed to power off domain mm
```

followed by command-queue timeouts in the MDP engine, repeating for every
update:

```text
Thread 9 ... => Wait And Clear Event:CMDQ_EVENT_MDP_RDMA0_SOF
Thread 9 ... => Wait And Clear Event:CMDQ_EVENT_MDP_RDMA0_FRAME_DONE
[HWTCON ERR]trigger pipeline fail[-110] @hwtcon_core_trigger_pipeline,1961
```

Cadmus still removed the sleep screen from its view stack after the wake. Its
own log shows the normal end of the suspend cycle and later input handling,
including opening a document, but none of it reached the panel.

In the first occurrence the device then suspended again while still on
external power with the domain already broken. That suspend took 1003 ms in
`noirq suspend` (about 1 ms normally), and the kernel's clock check listed the
`mm` clocks as still enabled during sleep.

## Occurrences

| Classic suspend (UTC)  | Woken by             | Result after resume                          |
| ---------------------- | -------------------- | -------------------------------------------- |
| 15:02, external power  | battery full (PMIC)  | `bus protect failed mm`, display broken      |
| 17:57, external power  | power button         | still broken (domain was already broken)     |
| 19:02, external power  | power button         | `bus protect failed mm`, display broken      |
| 19:18, external power  | battery full (PMIC)  | display working again, no errors             |
| 19:22, external power  | cable removed        | display working, no errors                   |

The 19:02 run was a deliberate reproduction: a fresh boot, cable connected,
suspend triggered, and the device woken with the power button after 45 s. The
display broke on the first try.

An older session with about 35 suspend/resume cycles through soft suspend and
no cable events had no `bus protect failed` lines.

## Why the device suspended on external power

Soft suspend's deep idle relies on `/sys/power/autosleep`. Autosleep waits
while any wakeup source is active, and the USB controller (`11211000.usb`)
keeps one active while a cable is connected. With a cable, every deep-idle
attempt timed out without the kernel sleeping (`deep idle wait timed out
without detecting suspend`, no Cadmus holders, no kernel wake locks).

Since [#1203](https://github.com/OGKevin/cadmus/pull/1203), three timed-out
deep-idle attempts fall back to Classic suspend. Classic suspend writes `mem`
to `/sys/power/state` directly. The kernel only checks active wakeup sources
for a direct write when user space first completed the `wakeup_count`
handshake (read `/sys/power/wakeup_count`, write it back). Cadmus does not, so
the write suspends past the USB wakeup source. Both failures went through
this fallback (`deep idle retry cap reached; falling back to classic suspend`).

Before #1203, deep idle retried without limit, so a device with soft suspend
armed never slept on external power. With soft suspend off, which is the
default, Cadmus always used Classic suspend directly. Plato did the same:
[`scripts/suspend.sh`](https://github.com/baskerville/plato/blob/65064545bb6bab438fad0943afd1309666b48afa/scripts/suspend.sh)
suspended unconditionally, and Plato added Libra Colour and Clara Colour support
with that script in
[plato@6506454](https://github.com/baskerville/plato/commit/65064545bb6bab438fad0943afd1309666b48afa).
Those devices could always suspend on external power.

## Cables wake the device

Both connecting and removing a cable wake an MTK Kobo from kernel sleep. The
PMIC also wakes it when the battery reaches full while charging. In the log:

- 19:22:15 — woke after a 211 s suspend, with
  `Reset Coulomb Counter at POWER_SUPPLY_STATUS_FULL` right after resume.
- 19:29:11 — woke after a 399 s suspend; `Device(Unplug(Host))` followed at
  once.
- 19:29:49 — woke from soft suspend; `Device(Plug(Host))` followed 3 s later.

All three show the same `wake up by R12_EINT_EVENT_B, r13 = 0x6060200` as a
power-button wake, so the register does not tell the sources apart.

## Telling whether a cable is connected

The battery's `status` file does not say whether a cable is connected. In
`bd71827-power.c` from
[Kobo's kernel source for the Libra Colour](https://github.com/kobolabs/Kobo-Reader/tree/master/hw/mt8113-libraC_vision7):

| File                  | Source                         | Updated                                                      |
| --------------------- | ------------------------------ | ------------------------------------------------------------ |
| `bd71827_bat/status`  | cached state of the charger    | every 10 s, 1 s after a cable change, 500 ms after a resume  |
| `bd71827_ac/online`   | cached cable and charger type  | 1 s after connecting, 500 ms after removing, plus detection  |

- `online` is `0` without a cable, `1` for a charger and `2` for a computer.
- `status` reads `Discharging` with a cable connected when charging is off.
- The driver sets `online` before it announces a cable change, and refuses to
  suspend while that update is pending. A suspend right after an unplug
  cancels the pending `status` update, so `status` still reads `Charging` after
  the next wake.

Cadmus therefore reads `online` on these models.

## Prior art

- KOReader refuses both suspend and standby on MTK Kobos while charging
  (`frontend/device/kobo/device.lua`, `Kobo:suspend` and `Kobo:standby`): "On
  MTK, any suspend/standby attempt while plugged-in will hang the kernel".
  Added in [koreader#12221](https://github.com/koreader/koreader/pull/12221);
  [koreader#16213](https://github.com/koreader/koreader/pull/16213) refined the
  retry accounting. KOReader's `isCharging` stays true when the battery is full.
- [koreader#13759](https://github.com/koreader/koreader/issues/13759) reports a
  milder symptom on MTK Kobos: after standby, a refresh is reported as done but
  the panel does not change, and the next update works.
- No public report of `bus protect failed mm` or `trigger pipeline fail` on a
  Kobo was found.

## Manual reproduction

Use a build from before Cadmus kept MTK Kobos awake on external power, such as
the one listed under [Device](#device). Later builds keep the sleep screen up
without entering kernel sleep, so these steps no longer trigger the failure.

1. Connect a cable (`/sys/class/power_supply/bd71827_ac/online` reads `1` or
   `2`).
2. Suspend with the power button and leave the device alone for at least two
   minutes, so soft suspend falls back to Classic suspend. With soft suspend
   off, Classic suspend runs at once.
3. Wake it with the power button.
4. If the screen does not update, check `dmesg` for `bus protect failed mm`
   about one second after `PM: suspend exit`, followed by
   `CMDQ_EVENT_MDP_RDMA0` timeouts.

A reboot clears the state. A later suspend/resume sometimes clears it too.

## Diagnostics to capture before rebooting

```sh
dmesg | grep -E 'bus protect|trigger pipeline|CMDQ_EVENT_MDP|noirq suspend|wake up by|usb (un)?plugged'
cat /sys/kernel/debug/pm_genpd/pm_genpd_summary
grep -E 'mm_|smi|mdp|disp' /sys/kernel/debug/clk/clk_summary
cat /sys/kernel/debug/wakeup_sources
cat /sys/class/power_supply/bd71827_ac/online
```

## Upstream references

- [KOReader Kobo device support](https://github.com/koreader/koreader/blob/master/frontend/device/kobo/device.lua)
- [Linux `wakeup_count` and autosleep ABI](https://www.kernel.org/doc/Documentation/ABI/testing/sysfs-power)

<!-- i18n:skip-end -->
