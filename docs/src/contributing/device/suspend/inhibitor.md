<!-- i18n:skip-start -->

# Inhibitor

Named leases that keep Cadmus, and on Linux the kernel, from interrupting work.
Acquire one with
<a href="/api/cadmus_core/device/inhibitor/struct.Inhibitor.html#method.acquire">`Inhibitor::acquire`</a>
and hold the guard while the work runs.

## Choosing a kind

Pick the weakest
<a href="/api/cadmus_core/device/inhibitor/enum.Kind.html">`Kind`</a> that
protects the work:

| Kind          | Use it when                                                                                            |
| ------------- | ------------------------------------------------------------------------------------------------------ |
| `SoftSuspend` | Background work must not be frozen by a nap                                                            |
| `Sleep`       | The device must also not suspend by itself, but the user still may suspend it                          |
| `Full`        | Interrupting the work would do damage, such as an OTA install: suspend and user exits are refused too  |
| `KernelSleep` | Kernel sleep itself is unsafe: the user still gets the sleep screen, but the system stays awake        |

`Sleep` and `Full` can fail on a low battery, so handle the error. What each
kind blocks is listed in the
<a href="/api/cadmus_core/device/inhibitor/index.html">`device::inhibitor`</a>
API docs.

## Rebooting while holding Full

`Full` also refuses user reboots, and dropping it starts any suspend that was
deferred meanwhile. A holder that wants to reboot must therefore, in order:

1. Send
   <a href="/api/cadmus_core/view/enum.Event.html#variant.ClearDeferredSuspend">`Event::ClearDeferredSuspend`</a>.
2. Drop its guard.
3. Send the reboot event.

## Status LED

There is one hardware LED, shared through
<a href="/api/cadmus_core/device/leds/struct.StatusLed.html">`StatusLed`</a>.
What users see is in
[Soft Suspend § Status LED](../../../soft-suspend.md#status-led-indicator).

<!-- i18n:skip-end -->
