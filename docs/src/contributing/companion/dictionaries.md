# Companion dictionaries

The `cadmus.api.public.v1.Dictionaries` service backs the Dictionaries page in
Companion. It is registered on the Companion listener only and needs the PIN;
the loopback listener does not route it (see [API](../api.md)).

| RPC                 | Purpose                                                                  |
| ------------------- | ------------------------------------------------------------------------ |
| `GetOverview`       | Installed dictionaries, install queue and source states, without network |
| `ListAvailable`     | The stored catalogues, without network                                   |
| `Refresh`           | Check every source in parallel                                           |
| `GetInstallOptions` | Download choices and sizes for one catalogue entry                       |
| `Install`           | Queue an install, update or repeated download                            |
| `Cancel`            | Cancel a queued or running install, or dismiss a failed one              |
| `Delete`            | Delete an installed or Manually added dictionary                         |

`DictionariesRpc` is built when the listener starts. It takes the library
database, the dictionary index pool, the dictionaries folder and the hub. Later
handlers never touch `AppContext`; they read the databases and files directly
and send `Event::ReindexDictionaries` and `Event::ReloadDictionaries` to the
hub when files change. The task manager runs indexing, so indexing continues
after Companion stops. The messages are defined in
[`dictionaries.proto`](https://github.com/OGKevin/cadmus/blob/master/proto/cadmus/api/public/v1/dictionaries.proto).

```mermaid
sequenceDiagram
    participant Page as Companion page
    participant Svc as Dictionaries RPC
    participant Queue as Session install queue
    participant Source as Dictionary source
    participant Disk as Dictionaries folder
    participant Hub as Hub
    Page->>Svc: Install(id, etymologies)
    Svc->>Svc: check the id against the stored catalogue
    Svc->>Queue: add to FIFO queue
    Svc-->>Page: overview with a queued install
    Queue->>Queue: start the first queued install
    Queue->>Source: HEAD probe, then download archive
    Source-->>Queue: bytes, progress callbacks
    Queue->>Disk: unpack to staging, replace, record install
    Queue->>Hub: ReindexDictionaries, ReloadDictionaries
    Page->>Svc: GetOverview while installing or indexing
    Svc-->>Page: phase, downloaded bytes, installed list
```

## Queue lifetime

The queue and its one running install belong to the Companion session. The
listener's `DictionariesSession` owns the worker `Job`; request handlers share a
weak reference, so an in-flight request cannot keep the queue alive after the
listener stops.

Stopping Companion, suspending, a USB share or an OTA hand-off drops the
session. That sets the running install's cancel flag and cancels the worker
job. A download or unpack stops at its next checkpoint and the staging folder
is removed; an older installed version keeps working. A replace that has
already begun is the exception: the cancel flag has committed, so the staged
files are published and the install record written even though the session is
going away. Closing a browser tab does not affect the queue.

`Install` validates the id against the stored catalogue, then adds it to the
FIFO queue. One install runs at a time. A second request for an id that is
running or queued does nothing; a failed install stays listed until `Cancel`
dismisses it or a new `Install` for the same id replaces it. Phases are
`queued`, `downloading`, `unpacking` and `failed`, with downloaded and total
bytes while downloading. An update is an `Install` with the etymology choice
from the request; a source without etymologies ignores the flag.

`Cancel` removes a queued install, sets the cancel flag of a running one, and
dismisses a failed one. It does nothing when no such install is listed or the
replace step began. Neither cancelling nor dropping the session interrupts
indexing.

`Refresh` checks every source. Two calls that overlap share the one check in
flight. Each source keeps its last known catalogue when a check fails, and the
overview reports the failure and the time of the last successful check.

## Adding a Dictionary source

Each source is one file in `crates/core/src/dictionary/source/`. It holds:

- a `SourceInfo` with the facts that need no request: the stable ID, folder
  under `dictionaries/`, website, licence, whether etymologies are offered, and
  how a key maps to languages
- a type that implements the `DictionarySource` trait: checking the catalogue
  and describing the archive to download

`SourceId` lists the sources and picks the right one: `info()` returns the
facts, `open()` the implementation. Installing, unpacking and bookkeeping in
`crates/core/src/dictionary/` work the same for every source.

1. Add the file with the `SourceInfo` and the `DictionarySource`
   implementation. The check must be cheap when nothing changed.
2. Add a `SourceId` variant, list it in `ALL`, and return the new source from
   `info()` and `open_at()`. Add it to the `Source` enum; the compiler lists
   what is missing.
3. The shared unpacker keeps only `.index`, `.dict` and `.dict.dz` files from
   a ZIP archive and renames them to the source's file stem.
4. Add the enum value to `dictionaries.proto` and regenerate the API types and
   OpenAPI document. Map it in `proto_source` in
   `crates/core/src/api/dictionaries.rs` and add its name to the page.
5. Add loopback tests for an unchanged check, a changed catalogue, a failed
   download, the archive layout and an install through the queue.
