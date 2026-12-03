<!-- i18n:skip-start -->

# 0002: PIN-free Connection watch on the Companion listener

| Status   | Date       |
| -------- | ---------- |
| accepted | 2026-12-03 |

A Companion page used to learn that the device was gone only when a request
failed, and it could not tell a stopped device from a sleeping one or a locked
PIN. We decided:

1. `cadmus.api.public.v1.Status` is served on the Companion listener only. The
   loopback listener answers `404` for it.
2. `Status/Watch` is a server stream that needs no PIN. It sends one `status`
   message first, a keep-alive every 5 seconds, and a `goodbye` with a
   `GoodbyeReason` as its last message on a clean stop. A stream that ends
   without a Goodbye means the device is unreachable.
3. `Status/CheckPin` is the only Status RPC that needs the PIN. A wrong PIN
   counts as a strike and answers `unauthenticated`; that code always means the
   PIN.
4. At most four Watch streams are open at once. A fifth is answered
   `resource_exhausted`.
5. Sign-in errors from the Companion OTA API are `failed_precondition`, so a
   rejected GitHub sign-in never looks like a PIN failure.

## Why a stream and not polling

Polling `GetStatus` cannot distinguish a stop from a sleep, and it cannot say
why the device left. The Goodbye carries the reason (`STOPPED`, `SLEEP`,
`PIN_LOCKOUT`, `USB_SHARE`, `OTA_HAND_OFF`), so the page shows the right
overlay without guessing. The keep-alive keeps the stream under the 90 second
idle timeout of the listener.

## Consequences

- The main loop answers every Watch through `ask`, so a stopping device sends
  its Goodbye from the same place that stops the listener. The listener drains
  the stream for a short time before it cancels the stream.
- A Watch stream holds a SoftSuspend lease for as long as it stays open.
- The Companion listener needs no change for a Companion page that does not
  watch. It still serves `GetStatus` for the old callers.
- Stream end without a Goodbye is treated as a disconnect, not as a stop, so a
  crash and a network loss look the same to the page.

## Considered options

- **Poll `GetStatus` every few seconds.** Rejected: no reason, and a missed
  poll looks like a disconnect.
- **Serve Status on the loopback listener too.** Rejected: the loopback
  listener is for the device's own UI and has no need of it, and a second route
  doubles what has to stay in sync.
- **Reuse the Logs stream for reachability.** Rejected: Logs needs the PIN, and
  a PIN-free page must learn the state before it has one.

<!-- i18n:skip-end -->
