# Companion

Companion lets you manage Cadmus from a browser on another device.

Open the top menu and tap **Companion**. Cadmus opens the Companion view. It
shows a QR Code, the web address of the Companion page, and a 6-digit code.
Scan the QR Code with your device to open the page.

The Companion view shows the web address twice: once by name and once by
number. If the name does not work on your network, type the number address into
your device's browser instead.

The browser has to join the same Wi-Fi network as the e-reader.

Companion needs Wi-Fi set to Auto or Always On. With Wi-Fi Off, Cadmus shows a
notification and does not open the Companion view.

The browser then asks for the 6-digit code shown on the e-reader. Cadmus makes a
new code each time Companion opens. The browser remembers it until the code is
no longer accepted.

Companion is on only while the Companion view is open. Tap **Stop Companion**
when you are finished. This closes the view and turns Companion off.

Several wrong codes in a row close the Companion view and turn Companion off.
Open Companion again to get a new code.

Quitting Cadmus turns Companion off too. Connecting the e-reader to a computer over
USB does the same and closes the view. Open Companion again afterwards to get a
new code.

While Companion is on and the battery is at 20% or more, the e-reader does not go
to sleep by itself. On a lower battery, Companion still runs, but the e-reader may
go to sleep by itself. The Companion view says which. Pressing the power
button, closing the cover, or choosing **Suspend** from the menu still puts it
to sleep. The Companion view stays open while the e-reader sleeps, and after it
wakes, Companion comes back with the same code. If it cannot reconnect, the
view closes.

## Logs

Open the **Logs** page from the Companion page to read the Cadmus logs on your
e-reader from the browser.

![The Logs page listing the Current run and older runs](screenshots/companion-logs-list.png)

The page lists the logs with the Current run first, then older runs newest
first, and then the Launcher logs. The run that is going now is marked as the
Current run. Open a log to read it.

Reading a long log can take a while. A spinner shows how far the page has
scanned and the controls stay locked until it is done. Tap **Stop** to end the
scan and keep the lines found so far.

![A log open in the viewer, with level colours and target pills](screenshots/companion-logs-viewer.png)

Use the level and target filters and the search box to show only the lines you
need. Press Enter in the search box to search. Picking a Log target also shows
its sub-targets, so picking `cadmus_core::device` keeps
`cadmus_core::device::rtc` too. A line longer than 64 KiB is shortened, so one
long entry cannot fill the page.

Tap **Show entry** under a line to see its full JSON record.

![An expanded log entry showing its JSON fields](screenshots/companion-logs-entry.png)

To save logs, go back to the list, tick one or more logs, and tap **Download**.
Cadmus packs them into one `.zip` file, which your device saves. The file is not
encrypted, so share it only with people you trust.

![Downloading selected logs, with progress and a Cancel button](screenshots/companion-logs-download.png)

Making the file takes time for a large log. The page shows how much of it is
ready and offers **Cancel**. Leaving the page cancels a download that is in
progress, and so does stopping Companion.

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
