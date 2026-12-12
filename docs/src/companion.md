# Companion

Companion lets you manage Cadmus from a browser.

Open the top menu and tap **Companion**. Cadmus opens the Companion view. It
shows a QR Code, the web address of the Companion page, and a 6-digit code.
Scan the QR Code on a device that can scan it to open the page.

The device has to join the same Wi-Fi network as the Kobo.

Several wrong codes in a row close the Companion view and turn Companion off.
Open Companion again to get a new code.

When the Kobo goes to sleep, the Companion view stays open. After it wakes,
Companion comes back with the same code. If it cannot reconnect, the view
closes.

## Logs

Open the **Logs** page from the Companion page to read the Cadmus logs on your
e-reader from the browser.

![The Logs page listing the Current run and older runs](./screenshots/companion-logs-list.png)

The page lists the logs with the Current run first, then older runs newest
first, and then the Launcher logs. The run that is going now is marked as the
Current run. Open a log to read it.

Reading a long log can take a while. A spinner shows how far the page has
scanned and the controls stay locked until it is done. Tap **Stop** to end the
scan and keep the lines found so far.

![A log open in the viewer, with level colours and target pills](./screenshots/companion-logs-viewer.png)

Use the level and target filters and the search box to show only the lines you
need. Press Enter in the search box to search. Picking a Log target also shows
its sub-targets, so picking `cadmus_core::device` keeps
`cadmus_core::device::rtc` too. A line longer than 64 KiB is shortened, so one
long entry cannot fill the page.

Tap **Show entry** under a line to see its full JSON record.

![An expanded log entry showing its JSON fields](./screenshots/companion-logs-entry.png)

To save logs, go back to the list, tick one or more logs, and tap **Download**.
Cadmus packs them into one `.zip` file, which your device saves. The file is not
encrypted, so share it only with people you trust.

![Downloading selected logs, with progress and a Cancel button](./screenshots/companion-logs-download.png)

Making the file takes time for a large log. The page shows how much of it is
ready and offers **Cancel**. Leaving the page cancels a download that is in
progress, and so does stopping Companion.
