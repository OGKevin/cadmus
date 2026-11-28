<!-- i18n:skip-start -->

# OTA

The Companion OTA page lists the Builds the device can install and hands one
exact Build to the device. It calls the `cadmus.api.public.v1.Ota` service on
the Companion listener (see [API](../api.md)).

```mermaid
flowchart LR
    page[Companion OTA page] -->|PIN| svc[cadmus.api.public.v1.Ota]
    svc --> overview[GetOverview]
    svc --> list[ListPullRequests, GetBuildStatus, GetPullRequest]
    svc --> sign[StartSignIn, GetSignIn]
    svc --> install[Install]
    overview --> gh[GitHub: releases, runs, jobs]
    list --> gh
    sign --> gh
    install --> ota[OtaView downloads that run]
```

`Install` never downloads anything itself. It checks the target and answers,
and only once that answer has been written does the device close Companion and
open its own update screen on the confirmed Build. The Companion page then
shows "Continue on your device" instead of a dead page.

```mermaid
sequenceDiagram
    participant C as Companion
    participant D as Device
    participant G as GitHub
    C->>D: GetOverview
    D->>G: releases/latest
    D-->>C: installed version, Stable release, sign-in state
    C->>D: StartSignIn
    D->>G: login/device/code
    D-->>C: code and expiry
    loop until approved on GitHub
        C->>D: GetSignIn
        D->>G: login/oauth/access_token
        D-->>C: pending, then signed in
    end
    C->>D: ListPullRequests(1)
    D->>G: pulls
    D-->>C: Pull requests, Build status not yet known
    loop every listed Pull request, all at once
        C->>D: GetBuildStatus(number, commit)
        D->>G: runs, jobs, artifacts
        D-->>C: Build status
    end
    C->>D: Install(run id, commit)
    Note over D: artifact, space, battery, no update running
    D-->>C: Install OK
    Note over D: response body dropped
    D->>D: close Companion, open the update screen
    D->>G: download that run's artifact
    Note over D: install, then reboot
```

A target carries a workflow run id and a commit instead of a Pull request
number, so a newer run pushed to the same Pull request is never installed
instead of the one that was confirmed. Artifacts are kept for 7 days, and the
page shows such a Build as expired until someone pushes to it again.

`ListPullRequests` makes a single GitHub call so the list shows at once; the
page then asks `GetBuildStatus` for every entry in parallel and fills each
status in as it arrives. Completed Build statuses are cached for the life of
the Companion session, so the page's automatic refresh only re-queries Pull
requests whose Kobo job is still running.
A pending sign-in belongs to that session too: stopping Companion abandons it.

The RPCs and their messages are defined in
[`ota.proto`](https://github.com/ogkevin/cadmus/blob/master/proto/cadmus/api/public/v1/ota.proto)
and generated into the
<a href="/api/cadmus_api_proto/cadmus/api/public/v1/index.html">`cadmus_api_proto::cadmus::api::public::v1`</a>
module.

<!-- i18n:skip-end -->
