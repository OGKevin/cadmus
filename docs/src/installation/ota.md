# OTA updates

Once Cadmus is installed, you can update it wirelessly without connecting to a
computer. The OTA (Over-The-Air) feature downloads updates directly from GitHub.

## What you need

- A WiFi connection
- At least **20% battery** — Cadmus refuses to start an update below this level
  (the same floor Kobo firmware uses before installing an update package)

## During an update

While Cadmus downloads and installs an update, the **status LED pulses** when
one is available. Sleep, power-off, and reboot are blocked until the update
finishes, fails, or you cancel the download. See
[Soft Suspend](../soft-suspend.md#status-led-indicator) for how this relates to
the steady LED used for soft suspend.

## Authentication

Main branch and PR builds require a GitHub account. Stable releases are public
and need no authentication.

The first time you request a main branch or PR build, Cadmus will show a screen
with a URL and a short code:

1. Go to the URL shown on screen
2. Enter the code shown on your device
3. Sign in to GitHub and approve the request

Cadmus detects the approval automatically: the Main branch Build starts
downloading, and PR Build opens the list of Pull requests. The token is saved to
disk so you won't need to sign in again.

<div class="screenshots">

![Choose where the update comes from](./screenshots/ota-pick.png)

![Enter this code on GitHub to sign in](./screenshots/device-auth.png)

</div>

## How to update

Open **Main Menu → Check for Updates**. You'll see options for where to get the
update from:

| Source             | Description                                    |
| ------------------ | ---------------------------------------------- |
| **Stable Release** | Latest official release from GitHub            |
| **Main Branch**    | Latest development build (most recent changes) |
| **PR Build**       | Test a specific pull request                   |

> [!NOTE]
> The _Stable Release_ option is not shown in test builds.

### From Companion

With Companion on, open **OTA update** instead. It lists the recent Pull
requests with their Build status and hands the Build you pick to the e-reader,
which then downloads and installs it as described below. See
[Companion → OTA update](../companion.md#ota-update).

## Updating from the main branch

Select **Main Branch** to get the most recent development build. This includes
changes that have been merged but not yet released officially.

If you haven't authenticated before, Cadmus will guide you through the GitHub
sign-in process. See [Authentication](#authentication) for details.

The update downloads from GitHub, installs automatically, and reboots the device
to finish.

Before that reboot, Cadmus removes the files it previously installed so the new
package can replace them cleanly. Your custom fonts, icons, and other
user-added files will be preserved.

## Testing a pull request

Select **PR Build** to try out a specific change before it's released. The
device opens a list of all open Pull requests, most recently updated first, each
with its Build status. If you haven't authenticated before, Cadmus will guide
you through the GitHub sign-in process first and open the list after you approve
it. See [Authentication](#authentication) for details.

<div class="screenshots">

![Tap a Pull request with a ready Build](./screenshots/ota-pull-requests.png)

![Check the details, then tap Install](./screenshots/ota-pull-request-confirm.png)

</div>

Rows whose Build is not ready are greyed out and do nothing when tapped. Tap a
row with a ready Build to open a confirmation box, then tap **Install**. A Pull
request from an outside contributor shows a warning in the box.

While a Build is running, its status updates by itself. The list doesn't check
the other rows on its own, so tap **Refresh** to load new Pull requests and to
check again on a Build that was **Waiting to build**.

## Normal vs test builds

OTA works for both types of builds. The type you're currently using determines
what gets installed:

- **Normal builds** install `KoboRoot.tgz` into `/mnt/onboard/.adds/cadmus`
- **Test builds** install `KoboRoot-test.tgz` into `/mnt/onboard/.adds/cadmus-tst`

See the [available packages](./index.md#available-packages) table for all
options.

## First-time setup

OTA only works for updating an existing installation. To install Cadmus for the
first time, follow the [installation guide](./index.md) or the
[test builds guide](./test-builds.md) to copy a KoboRoot file via USB.
