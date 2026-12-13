# Pomeveil

Pomeveil is a native Rust and GTK4 desktop app for Linux. Device discovery runs locally without a Mac or an Apple account.

## Using Pomeveil

Launch **Pomeveil** from the application menu or run `~/.local/bin/pomeveil`. On Hyprland the middle window control hides the app. Launch it again to bring it back. Ctrl+1 through Ctrl+9 navigate the top bar.

Open **My Devices → Live Connections**. Pomeveil checks USB and Bluetooth separately when the window opens and every eight seconds while mapped. **Refresh** starts an immediate check. Slow checks run off the GTK thread and never overlap on the same connection type. Device polling pauses while the window is hidden. Notification forwarding runs separately.

Run `pomeveil --status` to check both sources once without a display. It prints connected device names and available readings, never saves a device inventory, and returns a nonzero exit code if either source reports an error. No connected hardware is a valid result.

- **USB** — Connect an iPhone with a data cable. Pomeveil reads Linux USB descriptors and requests basic metadata in simple mode. For iOS 7 and later, Pomeveil checks the exact USB identifier against the local pairing list. If it matches, Pomeveil uses the libimobiledevice handshake to validate the session and request only battery data. If trust is missing, the session fails or no battery fields are returned, Pomeveil uses simple mode. iOS can restrict readings. Pomeveil never runs the pair or unpair command. A generic iPhone row means only partial information was available. Unknown model identifiers appear as reported.
- **Bluetooth iPhones** — Pomeveil recognizes connected Apple phones by vendor and phone class or icon, even when renamed. When the vendor ID is missing, Pomeveil also recognizes phones offering the Apple Notification Center Service (ANCS). This check reads service identifiers without subscribing to notifications. An iPhone name or alias is a fallback when metadata is incomplete. These signals identify likely devices for display only. Paired but disconnected phones stay off the live list. If BlueZ omits the battery percentage, Pomeveil requests the standard Bluetooth LE Battery Level from the same connected, bonded iPhone. A failed read leaves the percentage unavailable. Exact model and iOS readings still use USB. USB and Bluetooth are shown separately.
- **AirPods** — Connect them in your system Bluetooth settings. Pomeveil checks connected BlueZ devices whose Bluetooth name or alias contains “AirPods”. This is a name match, not hardware authentication. It shows a single device percentage only when BlueZ publishes one. Separate earbud and case batteries, automatic switching and noise control are not implemented.
- **Local Profiles** — The supplied inventory seeds editable profiles. **Add Device** saves a label on this computer. Profiles are never matched to hardware by name. Overview prioritizes up to three live connections and otherwise shows profiles. Deleting a profile leaves system pairing alone.

Use **Settings → Battery percentage** to switch between a number inside the battery and an outlined gauge. A bolt indicates confirmed charging. Unavailable readings stay labeled. The startup animation follows **Show splash screen on startup** and **Reduce motion**.

## Now Playing

Open **Now Playing** with Ctrl+5. Pomeveil subscribes to [Apple Media Service](https://developer.apple.com/library/archive/documentation/CoreBluetooth/Reference/AppleMediaService_Reference/Specification/Specification.html) only while the page is visible. Connect one bonded iPhone over Bluetooth LE and start playback. The app shows the player, track, artist, album and time when supplied. Long text truncated by the phone ends in an ellipsis. Previous, play or pause, and next are available when the player advertises those commands. The phone keeps its audio output. Media details stay in memory.

## iPhone notifications and incoming calls

Run `pomeveil --daemon` to start detached, or `pomeveil --background` to stay attached to a terminal. With a StatusNotifier tray such as Waybar, closing the window leaves Pomeveil running. Click its tray icon or run `pomeveil` to reopen it. Use **Quit Pomeveil** or Ctrl+Q to exit. Without a tray watcher, Pomeveil opens a window and Close exits.

**Settings → iPhone notifications** is enabled by default. With one bonded iPhone connected over Bluetooth LE, allow notification sharing on the phone and look for **Listening for new iPhone notifications and calls**. The listener retries after the phone reconnects. Pomeveil skips pre-existing alerts and keeps previews in memory only. Turn off sharing in Pomeveil before sharing your desktop if you need privacy.

The upper-right banners use Wayland layer shell directly on Hyprland. No desktop notification daemon, Mac, or iPhone app is needed. New alerts appear for eight seconds. **×** hides a banner locally. Incoming calls take priority and show the actions iOS offers. Initials come from the supplied title. Call audio remains on the phone or its selected audio device.

To test, close the main window and trigger a fresh Reminder on the iPhone. Check the banner in the top right. For calls, let a second phone ring the paired iPhone and end the call at the source. The call banner should disappear. The isolated renderer test `cargo test --locked wayland_preview -- --ignored` displays two labeled previews without Bluetooth.

The implementation follows [Apple’s ANCS specification](https://developer.apple.com/library/archive/documentation/CoreBluetooth/Reference/AppleNotificationCenterServiceSpecification/Specification/Specification.html), the [BlueZ GATT API](https://bluez.readthedocs.io/en/latest/gatt-api/) and the [Wayland layer shell protocol](https://wayland.app/protocols/wlr-layer-shell-unstable-v1).

## Calendar and Contacts

Open **iCloud** with Ctrl+9. Use your Apple Account email and an [app-specific password](https://support.apple.com/en-us/102654). Apple requires two-factor authentication. Pomeveil will never ask you to provide your app-specific password in chat, by email, or to another person. Enter it only in the iCloud sign-in form. Click **Connect & Sync** to start a two-way sync with existing iCloud calendars and address books. Create new collections on an Apple device or iCloud.com.

Each email address starts with a separate local copy. **Sync Now** runs both services. The optional **Every 15 minutes** switch works in the tray after a successful sync. Errors pause automatic sync. One collection can finish even if another fails. Disconnect stops future syncs and clears the account fields. Quitting also ends the session. Reconnect after restarting Pomeveil. No password is written to the sync config on disk.

**Open Folder** shows a directory per collection under `$XDG_DATA_HOME/pomeveil/icloud/<account hash>/calendar` or `contacts`. Local files and sync metadata stay on disk after disconnect. These are private user files, stored without additional encryption. The month grid shows occurrences in local time, including recurring and multi-day events. Select a date for the daily agenda, use the arrows to change months, and select **Today** to return. Search returns one result per calendar file. Clear the search to restore the month grid. After reopening Pomeveil, **View saved calendar** reads the local copy without contacting iCloud. If more than one account is saved, enter its email first. Use a vdir-compatible editor to create or edit local `.ics` and `.vcf` files inside the corresponding collection.

**Edits and deletions propagate in both directions.** Keep backups outside the sync folders. Never use the local folders as a temporary export or remove files to free space while syncing. If an item changes on both sides, Pomeveil reports the affected filename and leaves both versions for manual review. Save copies outside the sync folders, reconcile the contents while preserving the UID, and retry. A deletion on one side combined with edits on the other can restore the edited entry. Pomeveil does not force deletion of an emptied collection.

The Rust interface runs a private [vdirsyncer worker](https://vdirsyncer.pimutils.org/en/stable/tutorials/icloud.html) in the project’s `.sync-env` directory. The install script provisions it. For a development checkout run `python3 -m venv .sync-env` and `.sync-env/bin/python -m pip install -r sync-requirements.txt` before using iCloud. Keep that directory at its build-time location. To run the two-way integration test locally, create `python3 -m venv target/sync-test`, install `target/sync-test/bin/pip install radicale==3.9.3`, and run `.sync-env/bin/python -B tests/dav.py`. It starts a disposable loopback DAV server with test records. Run `.sync-env/bin/python -B tests/month.py` to check calendar rendering data without accessing iCloud.

## Sharing with Safari

For one link, use **Safari → Link QR** and scan it with the iPhone camera. This opens the phone’s default browser and works without a sharing session.

For two-way sharing, join the same trusted Wi-Fi network on both devices. Pomeveil needs a private IPv4 address reachable from the phone. No Mac, Apple account, USB connection or iOS app is required.

1. Choose **Connect**, select your laptop’s network address, then **Start Sharing**. Open the QR code in Safari. Keep the code private.
2. Pomeveil uses a new self-signed HTTPS certificate for each session. If Safari shows a warning, compare the exact address and SHA-256 certificate fingerprint with Pomeveil. Stop if either differs or you cannot verify them.
3. Compare the six digits on both screens. Click **Approve Connection** on Linux only if they match. Keep the Safari page available during transfers.

- **Safari** — Use **Send to Safari**, then tap the link on the phone to open a tab. To send tabs back, copy one URL or use **Copy Links** on a Safari tab group. Paste into the phone page and tap **Send Tabs**. Pomeveil keeps the latest 40 distinct HTTP or HTTPS links in each direction. Click **Open** in Pomeveil to open one in your Linux browser.
- **Notes & Clipboard → Clipboard** — Paste or type plain text and send it. Use **Copy** on the receiving device. Each side holds the latest message up to 64 KiB. Tabs and clipboard contents are shared manually.
- **File Sharing** — Drop or choose files, click **Send Files**, then tap a download in Safari. Pomeveil shares a temporary copy. Sending again replaces the downloads. **Clear** removes the selection and revokes the current links. On the phone, select files and tap **Send Files**, then use **Save As…** in Pomeveil with a new filename. The limit is 20 files and 256 MiB per outgoing Linux batch or per session from the phone.

Close the Connect dialog with × or Escape to keep sharing in the background while Pomeveil is open.

**Save received files before ending the session.** Sharing expires 15 minutes after it starts. **Sharing on → Stop Sharing** or quitting Pomeveil closes the listener and clears the session inbox and temporary transfers. Saved copies remain. If you lose the paired tab, stop and start a new session. Each QR invite works once.

## Notes and storage

Open **Notes & Clipboard** with Ctrl+4. **Local Note** stores one plain-text note when you press **Save Note**. **Clipboard** is a separate temporary draft. **From Safari** shows received text until the session ends. The iCloud link opens Apple Notes in your browser.

Data is stored in `$XDG_DATA_HOME/pomeveil` (normally `~/.local/share/pomeveil`). If a profile file or note is unreadable, Pomeveil disables edits for the affected data. Repair or restore the file and reopen the app.

## Development

Use stable Rust, GTK 4.20 or newer, pkg-config and SVG support. Arch build dependencies include base-devel, cmake, gtk4, pkgconf and librsvg. USB uses libimobiledevice, usbmuxd and coreutils. Bluetooth requires BlueZ and the system D-Bus. No bluetoothctl executable is needed.

Run `cargo test --locked`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo run --locked`. Run `sh install.sh` for a release build and user-level desktop entry. No root access is required to build or run Pomeveil.

**Settings → Appearance → Reduce transparency** switches back to solid surfaces. The compositor supplies any blur behind translucent windows.

Run `sh fetch-products.sh` before a manual build to cache the product photos in `.apple-art`. The installer does this automatically. The fixed list in [assets/apple-products.txt](assets/apple-products.txt) uses Apple’s [iPhone](https://www.apple.com/iphone/compare/), [Mac](https://www.apple.com/mac/compare/) and [AirPods](https://www.apple.com/airpods/compare/) comparison pages and the [iPhone identification guide](https://support.apple.com/en-us/108044). Downloads use curl and SHA-256 checks. Apple supplies the photos. They are excluded from Git. The build embeds available photos, and Pomeveil displays them in monochrome. No network requests for artwork are made at runtime. Without matching artwork, Pomeveil uses its local illustrations. The font stack requests SF Pro Display, Inter Display, then the system sans-serif. No Apple fonts are distributed.
