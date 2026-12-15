<!-- i18n:skip-start -->

# Soft suspend

Opt-in naps between Cadmus events, using the kernel's autosleep. This is not
Auto Suspend, which is an [explicit suspend](orchestrator.md). User-facing
behaviour is in [Soft Suspend](../../../soft-suspend.md).

The kernel sleeps whenever nothing holds a wake lock. All
[Inhibitor](inhibitor.md) leases share one lock named `cadmus`, so
`/sys/power/wake_lock` shows that something holds it, but not what. Lease names
exist only inside Cadmus and its logs.

The autosleep grace delays the unlock after the last lease is released, so the
device does not nap in the short gap between two leases.

Devices without the needed sysfs nodes, and the emulator, use a no-op backend,
and the settings editor hides the Soft suspend rows.

- Implementation: `crates/core/src/device/linux/soft_suspend/`
- Kernel interface:
  [sysfs-power ABI](https://www.kernel.org/doc/Documentation/ABI/testing/sysfs-power)
- Background:
  [#361](../../../investigations/kobo/issue-361-autosleep-wake-lock.md)

<!-- i18n:skip-end -->
