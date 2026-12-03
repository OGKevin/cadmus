<!-- i18n:skip-start -->

# Connection watch

Every Companion page needs to know whether the device can be reached. The
Connection watch is a server stream on the `cadmus.api.public.v1.Status` service,
served on the Companion listener only. The loopback listener answers 404 for
the whole service (see [API](../api.md)).

| RPC         | PIN        | Purpose                                              |
| ----------- | ---------- | ---------------------------------------------------- |
| `GetStatus` | not needed | Returns the `DeviceStatus` once                      |
| `Watch`     | not needed | Server stream that is the Connection watch           |
| `CheckPin`  | needed     | Tells the page whether its stored PIN is still valid |

The messages are defined in
[`status.proto`](https://github.com/ogkevin/cadmus/blob/master/proto/cadmus/api/public/v1/status.proto)
and generated into the
<a href="/api/cadmus_api_proto/cadmus/api/public/v1/index.html">`cadmus_api_proto::cadmus::api::public::v1`</a>
module.

## Message order

`Watch` sends the `DeviceStatus` first, then a Keep-alive every 5 seconds. On a
clean stop it sends a Goodbye carrying a `GoodbyeReason` (stopped, sleep, PIN
lockout, USB share, OTA hand-off) as the last message, then ends the stream.

```mermaid
sequenceDiagram
    participant P as Companion page
    participant D as Companion listener

    P->>D: Watch
    D-->>P: status
    loop every 5 s
        D-->>P: keep_alive
    end
    P->>D: CheckPin (stored PIN)
    D-->>P: ok, or 401 unauthenticated
    D-->>P: goodbye (reason)
    D--xP: stream ends
    Note over P: disconnected overlay
    loop every 2 s
        P->>D: Watch
    end
```

## Stream cap

At most 4 `Watch` streams run at once; a fifth answers `resource_exhausted`.
This bounds the tasks a browser tab or a hostile client can hold open.

## Shutdown order

Companion publishes the stop reason to every open `Watch` stream, which writes its
Goodbye and ends. Companion waits up to 500 ms for those streams to finish, then
fires the cancel token that drops the connections. The Goodbye is best effort: a
stream that cannot write in time is dropped, and the page falls back to the
end-of-stream or 15-second rule. Sleep, PIN lockout, USB share, an OTA hand-off
and a plain stop each send their own reason.

<!-- i18n:skip-end -->
