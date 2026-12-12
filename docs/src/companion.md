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

![A log open in the viewer, with level colours and target pills](./screenshots/companion-logs-viewer.png)

Tap **Show entry** under a line to see its full JSON record.

![An expanded log entry showing its JSON fields](./screenshots/companion-logs-entry.png)

### How to download logs

Tick one or more logs in the list and tap **Download**. Cadmus packs them into
one `.zip` file, which your device saves. The file is not encrypted, so share it
only with people you trust.

![Downloading selected logs, with progress and a Cancel button](./screenshots/companion-logs-download.png)
