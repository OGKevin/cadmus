# Companion dictionaries

The `cadmus.api.public.v1.Dictionaries` service backs the Dictionaries page in
Companion. It is registered on the Companion listener only and needs the PIN;
the loopback listener does not route it (see [API](../api.md)). The RPCs and
messages are defined in
[`dictionaries.proto`](https://github.com/OGKevin/cadmus/blob/master/proto/cadmus/api/public/v1/dictionaries.proto).

The reader.dict catalogue, prices, updates and purchases are described in
[reader.dict](reader-dict.md).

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

## Catalogue checks and updates

Each source defines its own update rule through
<a href="/api/cadmus_core/dictionary/source/trait.DictionarySource.html#tymethod.check_installed">`DictionarySource::check_installed`</a>.

### Daily check

The check time moves only when every part of a check succeeded, so a partly
failed check stays due and runs again on the next page open instead of a day
later.

## Uploads

The `cadmus.api.public.v1.DictionaryUploads` service adds a dictionary from
files in the browser. It is registered on the Companion listener only and needs
the PIN. The RPCs and messages are defined in
[`dictionary_uploads.proto`](https://github.com/OGKevin/cadmus/blob/master/proto/cadmus/api/public/v1/dictionary_uploads.proto).

```mermaid
sequenceDiagram
    participant Page as Companion page
    participant Svc as DictionaryUploads RPC
    participant Disk as Staging folder
    participant MainLoop as Main loop
    participant Hub as Hub
    Page->>Svc: Start(name, language, files)
    Svc->>Disk: create hidden .upload folder
    Svc-->>Page: upload id, max_part_bytes
    loop every part
        Page->>Svc: SendPart(id, file, offset, data)
        Svc->>Disk: append bytes
        Svc-->>Page: ok
    end
    Page->>Svc: Finish(id)
    Svc->>Disk: check signatures, parse index, read first and last entry
    Svc->>Disk: rename validated folder to manual/<slug>/
    Svc->>MainLoop: store language in settings.dictionary.languages
    Svc->>Hub: ReindexDictionaries, ReloadDictionaries
    Svc-->>Page: dictionary id, or refusal
```

Client file names are never used as paths. Files are staged in a hidden folder
and publishing is one rename, so a crash never leaves a half dictionary.

## Looking words up

The `cadmus.api.public.v1.DictionaryLookup` service backs the Look up tab in
Companion. It is registered on the Companion listener only and needs the PIN;
the loopback listener does not route it (see [API](../api.md)). The RPCs and
messages are defined in
[`dictionary_lookup.proto`](https://github.com/OGKevin/cadmus/blob/master/proto/cadmus/api/public/v1/dictionary_lookup.proto).

Only the indexing task searches the `dictionaries/` folder. The e-reader and
Companion share one set of open dictionaries in a
<a href="/api/cadmus_core/dictionary/loaded/struct.SharedDictionaries.html">`SharedDictionaries`</a>
handle and one
<a href="/api/cadmus_core/dictionary/loaded/struct.LoadedDictionaries.html#method.look_up">`LoadedDictionaries::look_up`</a>.
Replacing the set is one step, so a running lookup keeps the set it started
with.

### Rendering rules

Dictionary bodies are untrusted. The Companion page parses a body with
`DOMParser`, which runs no script and loads nothing, then rebuilds it as React
elements from a fixed element list without copying attributes. No HTML, event
handler, remote image or `javascript:` link gets through. The element list and
special cases are documented on the tree builder in
`website/components/companion-dictionaries/lookup/tree.ts`.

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
   implementation. The check must be cheap when nothing changed, and
   <a href="/api/cadmus_core/dictionary/source/trait.DictionarySource.html#tymethod.check_installed">`check_installed`</a>
   must state how updates are found for that source.
2. Add a `SourceId` variant, list it in
   <a href="/api/cadmus_core/dictionary/source/enum.SourceId.html#associatedconstant.ALL">`ALL`</a>,
   and return the new source from
   <a href="/api/cadmus_core/dictionary/source/enum.SourceId.html#method.open_at">`open_at()`</a>.
   Add it to the
   <a href="/api/cadmus_core/dictionary/source/enum.Source.html">`Source`</a>
   enum; the compiler lists what is missing.
3. The shared unpacker keeps only `.index`, `.dict` and `.dict.dz` files from
   a ZIP archive and renames them to the source's file stem.
4. Add the enum value to `dictionaries.proto` and regenerate the API types and
   OpenAPI document. Map it in
   <a href="/api/cadmus_core/api/dictionaries/fn.proto_source.html">`proto_source`</a>
   in `crates/core/src/api/dictionaries.rs` and add its name to the page.
5. Add loopback tests for an unchanged check, a changed catalogue, a failed
   download, the archive layout, an install through the queue and the source's
   update rule.
