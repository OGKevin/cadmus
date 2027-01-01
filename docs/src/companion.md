# Companion

Companion lets you manage Cadmus from a browser.

Open the top menu and tap **Companion**. Cadmus opens the Companion view. It
shows a QR Code, the web address of the Companion page, and a 6-digit code.
Scan the QR Code on a device that can scan it to open the page.

The device has to join the same Wi-Fi network as the Kobo.

Several wrong codes in a row close the Companion view and turn Companion off.
Open Companion again to get a new code.

When Companion starts or resumes with the battery at 20% or more, the e-reader
does not go to sleep by itself. This is a decision made at start or resume, not
a threshold that is checked continuously: a device that starts below 20% keeps
no sleep lease even if the battery later rises, and one that started at 20% or
more keeps its lease if the battery later falls. On a lower battery, Companion
still runs, but the e-reader may go to sleep by itself. The Companion view says
which. Pressing the power button, closing the cover, or choosing **Suspend** from
the menu still puts it to sleep. The Companion view stays open while the e-reader
sleeps, and after it wakes, Companion comes back with the same code. If it
cannot reconnect, the view closes.

## Logs

Open the **Logs** page from the Companion page to read the Cadmus logs on your
e-reader from the browser.

![The Logs page listing the Current run and older runs](screenshots/companion-logs-list.png)

The page lists the logs with the Current run first, then older runs newest
first, and then the Launcher logs. The run that is going now is marked as the
Current run. Open a log to read it.

![A log open in the viewer, with two filters and two Log fields as columns](screenshots/companion-logs-viewer.png)

Tap a line to see its details.

![A line with its details open, showing its Log fields](screenshots/companion-logs-entry.png)

### Searching and filtering

Type in the search box and press Enter to find text in the messages and Log
fields. A Log field is an extra named value on a line, such as the `path` of a
file.

To filter instead, type a name, `=` and a value. **Tab** completes the name.
Use `!=` to hide the matching lines.

| Type               | To see                                           |
| ------------------ | ------------------------------------------------ |
| `wifi`             | lines with `wifi` in the message or a Log field  |
| `level=error`      | errors only                                      |
| `target=cadmus`    | lines from `cadmus` and everything below it      |
| `target!=xml5ever` | all lines except those from `xml5ever` and below |
| `value=0`          | lines whose Log field `value` is exactly `0`     |
| `path=`            | a list of known values to pick from              |

Two values of the same name show lines with either one. Filters on different
names must all match.

### How to download logs

Tick one or more logs in the list and tap **Download**. Cadmus packs them into
one `.zip` file, which your device saves. The file is not encrypted, so share it
only with people you trust.

![Downloading selected logs, with progress and a Cancel button](screenshots/companion-logs-download.png)

## Dictionaries

Open **Dictionaries** in Companion to install, update and delete the
dictionaries on your e-reader. Use the **Look up** tab there to look words up
from the browser. See [Dictionaries](companion/dictionaries.md) for how it works.

## OTA update

Open **OTA update** in Companion to install an update on the e-reader.

The page shows the version installed on the e-reader, the Stable release, the Main
branch, and the 10 most recently updated open Pull requests. Each shows where
its Build stands:

| Status               | Meaning                                                    |
| -------------------- | ---------------------------------------------------------- |
| **Ready**            | The Build is finished and can be installed                 |
| **Building**         | The Build is running, with the steps done out of the total |
| **Waiting to build** | The Kobo build has not started yet                         |
| **Failed**           | The Build failed; open the Pull request to see why         |
| **No Build**         | Nothing builds this commit, for example a docs-only change |
| **Expired**          | The Build is more than 7 days old                          |

Tap **Load more** for older Pull requests, or look one up by its number. A
Pull request that was closed without merging can still be installed while its
Build is ready. Once a Pull request is merged, install the Main branch Build
instead: it contains the merged change.

The Stable release installs without signing in. The Main branch and Pull
requests need a GitHub sign-in. The page shows a code and opens GitHub; sign in
and approve the request. The e-reader waits for the approval, so you can leave the
page while you are on GitHub and come back to it.

![The OTA update page listing Builds](screenshots/companion-ota-list.png)

Tap **Install** next to the Build you want, then confirm. A Pull request from
someone else's fork gets a warning, because its Build runs code that fork's
author wrote.

![The confirmation box naming the Build](screenshots/companion-ota-confirm.png)

Installing hands the Build to the e-reader. Companion closes, the Kobo's own update
screen takes over and downloads that Build, and the e-reader reboots when it is
done. Follow the progress on the e-reader; the Companion page shows **Continue on
your device**. The rest works as described in
[OTA updates](installation/ota.md).

Builds stay on GitHub for 7 days. An older Pull request shows **Expired** until
someone pushes to it again.
