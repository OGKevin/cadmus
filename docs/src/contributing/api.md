
# API

Cadmus serves two cleartext [Connect](https://connectrpc.com/) listeners.

| Listener           | Bind                            | Starts          |
| ------------------ | ------------------------------- | --------------- |
| Public (Companion) | `[::]:80`, emulator `0.0.0.0:0` | Companion       |
| Private (loopback) | `127.0.0.1:8474`                | Process startup |

See the [proto folder](https://github.com/OGKevin/cadmus/tree/master/proto) for
the services they serve.

Status, Settings and FileOps are Companion-only until an on-device caller needs them;
the loopback listener has no PIN, and answers only requests whose `Host` is its
own loopback address and that carry no `Origin`. A request for a service a
listener does not register is an unknown route.

Debug builds skip the bearer check, so any token works against the emulator.

Good to know:

- The PIN is the six-digit code shown on the device. It lives in memory only
  and survives suspend. Three wrong PINs in a row stop Companion; a correct
  PIN resets the count, and a request without a PIN does not count.
- Starting a USB share stops both listeners, so no API file read is open while
  the host owns the storage. The loopback listener comes back on the next
  launch.
- Kobo confines file RPCs to `/mnt/onboard`, every other build to the install
  directory.
- The public listener takes its Wi-Fi lease and binds in a background job,
  because on Kobo the lease only completes after the main loop brings the radio
  up.
- Handlers never touch `AppContext`: they queue a command for the main loop and
  wait for the reply, holding a soft-suspend lease so the device does not sleep
  in between.
- `Status/GetStatus` and `Status/Watch` need no PIN. `Watch` is the Connection
  watch: one `status`, a keep-alive every 5 s, and a `goodbye` with its reason
  on a clean stop; at most four stay open. See
  [ADR 0002](adr/0002-companion-connection-watch.md).
- While Companion runs it holds a `Kind::Sleep` inhibitor lease when the battery
  allows one, so autosleep and Auto Suspend wait until it stops. A low or
  unreadable battery starts Companion without the lease, so Auto Suspend may
  fire while it runs.
- Set `RUST_LOG=cadmus_core::api::serve=trace` to log every RPC with its
  listener, method, status, and duration.

## Service contracts

| Service      | Page                                                |
| ------------ | --------------------------------------------------- |
| Logs         | [Companion logs](companion/logs.md)                 |
| Ota          | [Companion OTA](companion/ota.md)                   |
| Dictionaries | [Companion dictionaries](companion/dictionaries.md) |
| ReaderDict   | [reader.dict](companion/reader-dict.md)             |

## Exploring the API

Browse the API in the [API explorer](https://cadmus.ogkevin.nl/en/api-explorer/),
or fetch `GET /openapi.json` from either listener. The document is generated at
build time from [`proto/`](https://github.com/OGKevin/cadmus/blob/master/proto/)
with the [gnostic](https://github.com/google/gnostic) annotations. It needs no
PIN; a method needs the PIN unless its proto sets
`option (openapi.v3.operation) = { security: [{}] };`.

The explorer sends requests only when a device running Companion serves it, for
example at `http://cadmus.local/en/api-explorer/`, and fills the bearer field
with the saved PIN. The hosted site documents the operations without sending
requests.

Clients can use Connect over HTTP/1.1 (JSON or binary), gRPC-Web, or cleartext
gRPC over HTTP/2 with prior knowledge.

## See also

- <a href="/api/cadmus_core/api/index.html">`cadmus_core::api`</a>
- <a href="/api/cadmus_api_proto/cadmus/api/shared/v1/index.html">`cadmus.api.shared.v1`</a>
- [mDNS](mdns.md)
- [WiFi Leases](wifi.md)
