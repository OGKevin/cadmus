# reader.dict

Cadmus offers dictionaries from **reader.dict** through two sources. Both use
the client in `crates/core/src/dictionary/source/reader_dict.rs`. Their API,
limits and rules are at <https://www.reader-dict.com/developers>; that page is
the reference for this client and for the mock.

The shared dictionary service, queue, uploads, lookup and rendering are
described in [Companion dictionaries](dictionaries.md).

## Sources

Both sources read the same catalogue and split it in two:

- **reader.dict monolingual** offers Monolingual dictionaries: entries whose
  word language and definition language are the same.
- **reader.dict paid** offers Bilingual dictionaries for a word language and a
  definition language, and Universal dictionaries for every word language with
  one definition language.

Both sources offer etymologies.

## Prices

Only reader.dict paid loads prices. Prices are listed from the database
without a network request.

<details>
<summary>Price table</summary>

```sql
{{#include ../../../../crates/core/migrations/021_reader_dict_prices.sql}}
```

</details>

## Catalogue checks and updates

Cadmus stores the `Last-Modified` date of a file as its validator, not the
`ETag`, because the web server of reader.dict does not always send an `ETag`.
The date in the catalogue is not a file version: it is the date of the
Wiktionary data, and a file can be rebuilt while that date stays the same.

The `HEAD` requests of a source run one after another because reader.dict
allows 30 requests in 60 seconds per token, shared by license checks, downloads
and update checks.

## Purchases and Restore

The `cadmus.api.public.v1.ReaderDict` service backs buying and Restore from the
Dictionaries page. It is registered on the Companion listener only and needs
the PIN. The RPCs and messages are defined in
[`reader_dict.proto`](https://github.com/OGKevin/cadmus/blob/master/proto/cadmus/api/public/v1/reader_dict.proto).

```mermaid
sequenceDiagram
    participant Page as Companion page
    participant Svc as ReaderDict RPC
    participant License as reader.dict license
    participant Site as reader.dict
    Page->>Svc: StartPurchase(id, locale)
    Svc->>License: start_purchase
    License->>License: check the id against the stored catalogue
    License->>License: take the lock, test encryption
    alt a request for this dictionary is stored
        License-->>Svc: stored pending request
    else no stored request
        License->>Site: POST /api/v1/license/purchases
        Site-->>License: token, code, url
        License->>License: save the token and request in one transaction
    end
    License-->>Svc: done
    Svc-->>Page: Purchases with code, url, expires
    Page->>Page: open the payment page in another tab
    loop while a Purchase or Restore is pending
        License->>Site: GET /api/v1/license
        alt 401 with a JSON error
            Site-->>License: rejected
            License->>License: mark the license rejected and flag active and unknown items
        else other answer
            Site-->>License: dictionaries and their status
            License->>License: store items, drop ended requests
        end
    end
```

The page sees a code only after the token, if any, and the pending request are
saved in one transaction. If power is lost between the request and the save, no
code was shown, so nothing can have been paid; the token is lost and the next
attempt gets another.

reader.dict sends no expiry time and no expired status, so Cadmus sets the end
of a code itself, see
<a href="/api/cadmus_core/dictionary/source/reader_dict/license/constant.CODE_LIFETIME.html">`CODE_LIFETIME`</a>.

Only a `401` answer whose JSON body has an `error` string marks the license as
rejected. A `401` or `403` on a file request is not enough by itself, and a web
page is never a rejection. After a rejection the purchased dictionaries stay in
the list as **Needs restoring**, so the user still sees what to restore and the
order numbers. The page also points to reader.dict support, because reader.dict
does not say why it rejected the license.

## One license per address

A license is stored per base address. A license saved for one address is never
sent to another, so a test build switched to the mock does not send a real
token to it and uses the real license again when the mock address is gone.

<details>
<summary>License tables</summary>

```sql
{{#include ../../../../crates/core/migrations/022_reader_dict_license.sql}}
```

</details>

To try buying and restoring without payments, use the [reader.dict
mock](../devenv-setup.md#readerdict-mock).
