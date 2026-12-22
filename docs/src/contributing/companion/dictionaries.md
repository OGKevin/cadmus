# Companion dictionaries

The `cadmus.api.public.v1.Dictionaries` service backs the Dictionaries page in
Companion. It is registered on the Companion listener only and needs the PIN;
the loopback listener does not route it (see [API](../api.md)). The RPCs and
messages are defined in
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

## Adding a Dictionary source

Each source is one file in `crates/core/src/dictionary/source/`, holding a
<a href="/api/cadmus_core/dictionary/source/struct.SourceInfo.html">`SourceInfo`</a>
and an implementation of
<a href="/api/cadmus_core/dictionary/source/trait.DictionarySource.html">`DictionarySource`</a>,
selected by
<a href="/api/cadmus_core/dictionary/source/enum.SourceId.html">`SourceId`</a>.
Installing, unpacking and bookkeeping in `crates/core/src/dictionary/` work the
same for every source.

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
