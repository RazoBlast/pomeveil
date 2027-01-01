# Pomeveil

Use your iPhone from a Linux desktop. Check the battery, see incoming calls, control playback, share a file through Safari, or browse a calendar offline. Pomeveil runs locally in Rust and GTK 4. You can start without a Mac, an iPhone app or an Apple account.

[Install](#install) · [Quick Actions](#quick-actions) · [Headless commands](#headless-commands) · [Battery alerts](#battery-notifications) · [Troubleshooting](#troubleshooting) · [Development](#development)

![Settings in dark mode with a purple accent and battery controls](docs/settings.png)

## Install

For a fresh checkout, use Git, stable Rust, GTK 4.20 or later, pkg-config, a C/C++ toolchain, CMake and SVG support. On Arch the build packages include `base-devel`, `gtk4`, `pkgconf`, `cmake` and `librsvg`. The installer also needs Python with venv and pip, curl and an internet connection.

```sh
git clone --branch Development https://github.com/razoblast/pomeveil.git
cd pomeveil
sh install.sh
~/.local/bin/pomeveil
```

The installer builds a release, prepares the calendar worker, downloads the product images and creates a user-level desktop entry. Keep the checkout in place for the optional tools. Commands below assume `~/.local/bin` is on your PATH. To try just the core app, run `cargo run --locked` from the checkout.

1. **Connect a phone.** Use Linux Bluetooth settings to pair your iPhone, or connect a USB data cable. Open **My Devices → Live Connections**. Bluetooth uses BlueZ and system D-Bus. USB uses libimobiledevice and usbmuxd.
2. **Try a link.** In **Safari**, enter a web address and choose **Show QR Code**. Scan it with the iPhone camera. The toolbar’s **Connect** button starts the separate setup for two-way Wi-Fi sharing.
3. **Make it yours.** Use the sun and moon buttons for light and dark modes. In **Settings → Appearance**, choose Blue, Graphite, Purple, Pink or Orange. The accent follows both modes. You can also toggle battery percentages, the splash screen and reduced motion.

### Find a feature

| Shortcut | Page | What you can do |
| --- | --- | --- |
| Ctrl+1 | Overview | Check connections and open [Quick Actions](#quick-actions) |
| Ctrl+2 | My Devices | [Inspect devices and edit local profiles](#devices), reconnect battery readings or [mirror your screen](#screen-mirroring) |
| Ctrl+3 | File Sharing | [Send and receive files over Wi-Fi](#sharing-with-safari) |
| Ctrl+4 | Notes & Clipboard | [Save a note](#notes-and-storage), compose a temporary clip or use [history](#clipboard-history) |
| Ctrl+5 | Now Playing | [Control iPhone playback](#now-playing), enable album art and use Linux media keys through MPRIS |
| Ctrl+6 | Safari | [Make a QR code or exchange links and tab groups](#sharing-with-safari) |
| Ctrl+7 | AirPods | View connected AirPods, available battery readings and saved profiles |
| Ctrl+8 | Settings | Set [alerts](#battery-notifications), [Dynamic Island](#dynamic-island), [notifications and calls](#iphone-notifications-and-incoming-calls), [proximity lock](#proximity-lock) and [Aria](#aria) |
| Ctrl+9 | iCloud | [Sync Calendar and Contacts](#calendar-and-contacts), search local items and [open Drive in Dolphin or Nautilus](#icloud-drive) |

Press **Ctrl+K** to search the expanded sidebar, then **Enter** to open the first result. Use the arrows beside the page title to go back or forward. Narrow windows show icons with shortcut hints.

## Quick Actions

Click the lightning bolt, press **Ctrl+Shift+P** or right-click the tray icon. The first four actions are also on Overview. Use the command names with `pomeveil --action` in a desktop shortcut. For example, `pomeveil --action history` opens the history panel in the existing window or launches Pomeveil.

| Action | Command name | Effect |
| --- | --- | --- |
| Choose Files… | `choose` | Open the picker and stage files for review. Click Send Files separately. |
| Clip Draft | `draft` | Return to the temporary text draft without clearing it. |
| Clip History | `history` | Open history. **Ctrl+Shift+H** does the same. |
| Open Link | `link` | Focus the Safari address field. |
| Now Playing | `music` | Show the current player without starting playback. |
| Refresh Devices | `refresh` | Open My Devices and rescan. **Ctrl+R** also works. |
| Connect to Safari… | `connect` | Open the connection dialog. You choose when to start sharing. |

**Tray and exit.** Use `pomeveil --background` to start in the tray or `pomeveil --daemon` to detach from the terminal. Both need a graphical session. With a StatusNotifier tray, Close keeps services running. On Hyprland the middle window control hides the window. Run `pomeveil` again to bring it back. **Ctrl+Q** or **Quit Pomeveil** exits. Without a tray watcher, closing the window exits.

## Clipboard history

Go to **Notes & Clipboard → Clip History** and turn on the switch. History starts off each time you launch Pomeveil. It remembers up to 20 distinct plain-text clips of up to 64 KiB each in memory. Copying the same text moves it to the top. Search matches the entire clip. Expand a row to read the text before copying it.

- Use **Copy again** to restore text to the system clipboard. **+** inserts it at the cursor in your draft. **×** forgets one clip.
- **Clear All**, switching history off or quitting removes the history. Your draft and the system clipboard are separate. Closing to the tray keeps history active.
- Pomeveil listens for new clipboard changes reported by GTK. Wayland can restrict changes received while another app has focus. History cannot recover text copied before you enabled it.
- A clip stays local until you explicitly send it. Pomeveil skips its Drive password and recognized sensitive clipboard formats. Other apps can copy passwords as ordinary text. Turn history off before copying secrets.

[View the orange clipboard panel](docs/history.png) · [View the pink Safari panel](docs/safari.png)

## Battery notifications

Open **Settings → Battery notifications**. The default low warning is 20%. Choose a low threshold from 10% to 50% and a charge target from 60% to 100%. Warnings at 10% and 5% remain active when alerts are on. You can switch charging start and stop messages off separately.

A first low reading can trigger a warning. Small fluctuations around the threshold do not repeat it. A charge target alert requires a reading below the target followed by one at or above it. This setting only changes notifications. The phone controls charging.

Alerts use Dynamic Island or a standalone top-right banner when the island is off. Both require a Wayland compositor with layer shell. Calls take priority. In the tray, either battery alerts or an active island keeps device scans running. Each connection is tracked separately, so a phone connected over both USB and Bluetooth can appear twice. Bluetooth may report a level without charging status. An unavailable reading never counts as zero.

## Headless commands

These commands run before graphical startup. They need the installed runtime libraries and the chosen device backend. They work from a TTY without a display, tray, session bus or running Pomeveil window. The headless monitor performs device discovery and prints readings. Clipboard, desktop banners and interactive sharing require the GUI.

```sh
pomeveil --help
pomeveil --headless status
pomeveil --headless battery --source bluetooth --json
pomeveil --headless watch --source usb --interval 5 --count 12
pomeveil --headless alerts --low 25 --target 80 --json
```

| Command | Output |
| --- | --- |
| `status` | One scan with names, models, available OS versions and battery readings. This is the default and is also available as `pomeveil --status`. |
| `battery` | One scan with names, percentages and charging states. |
| `watch` | Initial readings, then a snapshot for each source whose results changed, including disconnects and errors. |
| `alerts` | Battery events, discovery errors and recovery. Reads the saved thresholds at launch. Explicitly requesting this stream works even when desktop alerts are off. Use `--low` (10–50) and `--target` (60–100) to override thresholds for this process only. |

Use `--source all`, `--source usb` or `--source bluetooth`. The default is both. For continuous commands, `--interval` sets the delay between scans in seconds (2–3600, default 8). `--count` limits scans, including silent ones. Press **Ctrl+C** to stop.

With `--json`, each emitted line contains `scan` and a `sources` array. Each source has a label and either `devices`, `alerts` or `error`. An empty device list means discovery succeeded. A missing reading is `null`. Device names can be personal, so review logs before sharing. The following example formats readings for a status bar with jq.

```sh
pomeveil --headless battery --source bluetooth --json |
  jq -r '.sources[].devices[]? | select(.battery != null) | "\(.name)  \(.battery)%"'
```

Exit codes are **0** for success, **1** for a failed source on the final scan or an output failure, and **2** for invalid headless arguments. Human-readable errors go to standard error. JSON keeps source failures alongside successful readings.

## Devices

Open **My Devices → Live Connections**. Pomeveil checks USB and Bluetooth at startup when the window opens, then every eight seconds while visible. **Refresh** starts a check immediately. Scans run off the UI thread, with at most one active scan per source.

The **Jailbreak Compatibility** panel displays model and iOS details for manual review. It does not determine eligibility or modify the device.

- **USB** — Connect an iPhone with a data cable. Pomeveil reads Linux USB descriptors and requests basic metadata in simple mode. For iOS 7 and later, Pomeveil checks the exact USB identifier against the local pairing list. If it matches, Pomeveil uses the libimobiledevice handshake to validate the session and request only battery data. If trust is missing, the session fails or no battery fields are returned, Pomeveil uses simple mode. iOS can restrict readings. Pomeveil never runs the pair or unpair command. A generic iPhone row means only partial information was available. Unknown model identifiers appear as reported.
- **Bluetooth iPhones** — Pomeveil recognizes connected Apple phones by vendor and phone class or icon, even when renamed. When the vendor ID is missing, Pomeveil also recognizes phones offering the Apple Notification Center Service (ANCS). This check reads service identifiers without subscribing to notifications. An iPhone name or alias is a fallback when metadata is incomplete. These signals identify likely devices for display only. Paired but disconnected phones stay off the live list. If BlueZ omits the battery percentage, Pomeveil requests the standard Bluetooth LE Battery Level from the same connected, bonded iPhone. A failed read leaves the percentage unavailable. If the iPhone connects over Bluetooth Classic only, use **My Devices → Live Connections → Reconnect battery** with the phone’s Bluetooth settings open. This requests the Low Energy link for up to 60 seconds, briefly advertising the laptop name and ANCS request. It does not replace the bond or change Bluetooth settings. If the percentage stays unavailable, turn Bluetooth off and back on in iPhone Settings while the request is active and reconnect the laptop. This briefly disconnects other accessories. Keep the existing pairing. If proximity locking is armed, turn it off first to avoid triggering the 30-second timer. Exact model and iOS readings still use USB. USB and Bluetooth are shown separately.
- **AirPods** — Connect them in your system Bluetooth settings. Pomeveil checks connected BlueZ devices whose Bluetooth name or alias contains “AirPods”. This is a name match, not hardware authentication. It shows a single device percentage only when BlueZ publishes one. Separate earbud and case batteries, automatic switching and noise control are not implemented.
- **Local Profiles** — The supplied inventory seeds editable profiles. **Add Device** saves a label on this computer. Profiles are never matched to hardware by name. Overview prioritizes up to three live connections and otherwise shows profiles. Deleting a profile leaves system pairing alone.

Use **Settings → Battery percentage** to switch between a number inside the battery and an outlined gauge. A bolt indicates confirmed charging. Unavailable readings stay labeled. The startup animation follows **Show splash screen on startup** and **Reduce motion**.

## Dynamic Island

Go to **Settings → Dynamic Island**. On Hyprland the island opens at the top centre of the active display, 8 logical pixels below the reserved area. It hides at idle. Use **Preview** to test it without an iPhone. Click one of eight positions, drag the diagram, or choose **Drag to position** and move the island itself. Releasing saves the snapped position. Offsets are in logical pixels, positive right and down. Left and right use vertical layouts. Corners, top and bottom use horizontal layouts.

Choose the active monitor, the display at desktop origin (Primary), or a connector. A disconnected selection falls back to the active display. **Respect Waybar** follows the compositor’s reserved margins. Expansion is constrained to the available area. Fullscreen can hide everything, show all activity, or allow calls and battery alerts at 10% or less. Switching the island off restores the standard notification banners.

**Separate notifications** keeps ordinary iPhone alerts in a separate banner while calls still take priority in the island. **Island glass** paints the island in your accent colours; off, it is black. The app draws all of its own blur, so it looks the same on every compositor. Adjust the main window in **Settings → Liquid Glass**. **Animations** controls expansion, collapse and the moving bars during playback. System reduced motion takes precedence.

Click a music pill to expand or collapse it. Only controls offered by the iPhone are available. The island also displays calls, notifications, device changes, charging and battery alerts, and Safari transfer progress measured at the desktop. Calendar alerts use the selected local calendar account or the only saved account at startup. Timed events are checked every two minutes within ten minutes of their start. No additional account credentials are needed. Before screen sharing, turn off notification forwarding, battery notifications and the island if you want to hide activity.

**Volume & brightness** displays changes to the default output and laptop backlight for 1.5 seconds. The meter follows the island orientation and fullscreen policy. Click to dismiss it. Audio uses `pactl subscribe` and `wpctl get-volume` with PipeWire’s PulseAudio compatibility service. Brightness uses the first readable backlight under `/sys/class/backlight`. External monitors controlled over DDC are outside this setting.

## iCloud Drive

Open **iCloud → iCloud Drive → Sign in**. In the separate Alacritty terminal, choose Drive and complete [rclone authentication](https://rclone.org/iclouddrive/) with your Apple Account password and two-factor authentication. The app-specific password used for Calendar and Contacts cannot authenticate Drive. Close the terminal when it finishes. The desktop keyring holds a key for the encrypted rclone configuration in `$XDG_DATA_HOME/pomeveil/drive/rclone.conf`. This configuration contains sensitive account information and persists across restarts. Use **Sign in** again when Apple requires renewed authentication.

**Connect** starts a [WebDAV server](https://rclone.org/commands/rclone_serve_webdav/) bound to 127.0.0.1 on a temporary port. Changes, including deletions, affect iCloud. Turn on **Read only** before connecting if you only need to browse. Choose **Dolphin** or **Nautilus**. Use the username `pomeveil` and the temporary **Local password** shown in Pomeveil. Never give the file manager your Apple password. Avoid saving the temporary password. Pomeveil marks this copy as sensitive. Other clipboard managers may still retain it.

Wait for transfers to finish before **Disconnect** or quitting Pomeveil. Both stop the server and invalidate the temporary password. Hiding Pomeveil in the tray leaves the server running. Open the share from Pomeveil each session because its address changes. Dolphin uses KDE KIO WebDAV and Nautilus needs the GVfs DAV backend (gvfs-dnssd on this machine). No FUSE mount is required.

## Screen Mirroring

On the same trusted Wi-Fi network, choose **My Devices → Screen Mirroring → Start receiver**. On the iPhone, open **Control Center → Screen Mirroring → Pomeveil** and enter the four-digit PIN. The temporary receiver identity and key are renewed each time you start the receiver. [UxPlay](https://github.com/FDH2/UxPlay) receives video in an XWayland window and audio via PulseAudio or PipeWire. Pomeveil uses OpenH264 and GStreamer’s ximagesink with aspect-ratio preservation. It shows the connection stage without saving receiver logs. Protected video may stay black. Discovery uses UxPlay’s built-in mDNS responder. Networks that block multicast or isolate clients may prevent discovery. **Stop receiver** ends the session and advertisement. A new start generates a new code. The receiver stays active in the tray until stopped or Pomeveil quits.

For a fresh x86-64 Linux checkout run `./setup-desktop.sh` in the project. This verifies and installs rclone and builds UxPlay with CMake and Ninja in the checkout. It needs curl, bsdtar, C/C++ tooling, OpenSSL, libplist, and GStreamer development files, OpenH264, ximagesink, PulseAudio plugins, stdbuf and XWayland. If the libav AAC decoder is missing on Arch, setup extracts gst-libav locally using the package database checksum. Drive sign-in needs Alacritty, openssl, secret-tool and an unlocked Secret Service keyring. Keep the checkout in its build location for `.desktop-tools` and the Hyprlock configuration.

## Proximity lock

**Settings → Proximity lock** is off by default. Enable with exactly one connected bonded iPhone on Hyprland. After observing it connected, Pomeveil requests [Hyprlock](https://wiki.hypr.land/hypr-ecosystem/user/hyprlock/) after 30 seconds of continuous, confirmed Bluetooth disconnection. A reconnect or missing Bluetooth data resets the countdown. This tracks connection status, so it cannot guarantee a physical distance. A powered-off adapter, unavailable BlueZ, or missing bond will not trigger a lock. Keep using your usual manual or idle lock.

Hyprlock uses the Wayland session lock protocol and PAM on your existing session. Reconnecting the phone never unlocks the screen. Authenticate with your Linux password. Before testing, ensure you can log in to a spare TTY as your user. Run `~/.local/bin/pomeveil --disable-proximity` there to disable future triggers. If your own Hyprlock is already active and its prompt is unusable, use its [documented TTY recovery signal](https://manpages.debian.org/unstable/hyprlock/hyprlock.1.en.html#SIGNALS) from that same account. Do not kill the locker.

## Aria

**Aria Glance** opens from Quick Actions or `pomeveil --action glance`. Enable Aria, highlight a short passage and invoke Glance. It reads the Wayland primary selection via `wl-paste` only on invocation. Check the preview or paste with Ctrl+V. Choose Explain, Summarize, Rewrite or Translate. Change the language field before translating. The local model sees up to 1,400 bytes of text. Only Copy result writes to the clipboard. Esc cancels and closes Glance. The optional Hyprland Lua snippet in `glance.lua` binds Super+A and floats the window near the pointer.

**Adaptive Performance** is enabled by default on Hyprland. Every three seconds while Aria is enabled, Pomeveil checks mapped window classes for Minecraft, Gamescope and Steam games. It releases the expressive voice worker once idle and uses CPU inference for new requests. After three clear checks it restores your settings, including Keep voice ready. Unrecognized game classes may need a new detection rule.

**Settings → Aria** is off by default. Enable it for a separate round waveform button beside Dynamic Island. Click the button to speak. The monochrome assistant panel opens at the top right of the selected display while music and other activity remain on the island. Silero listens for roughly 550 ms of silence after speech. Recording is capped at twenty seconds. Click the assistant card to cancel. You can also type a question in Settings. **Fullscreen glow** opens a larger view, dismissed by click or Escape. **Speak answers** controls the English Kokoro voice. The voice engine loads during the request and streams sentence audio to the default PipeWire output. Answers may be spoken aloud, including calendar details.

**Settings → Aria → Microphone** controls “Hey Aria”, voice commands and Live. Automatic uses the computer’s default input until a paired iPhone starts streaming. It switches back on stop or after about one second without packets. Choose iPhone only to pause instead. Computer uses the system default even when a phone is available. Refresh inputs lists individual PipeWire devices through `pactl`. Aria leaves the system default unchanged.

1. Join the same trusted Wi-Fi network on both devices. Choose **Pair iPhone** and scan the QR code in Safari. Check the address and SHA-256 fingerprint. Stop if a certificate warning cannot be verified.
2. Compare the six digits, then select **Approve microphone** on the computer. Tap **Start microphone** in Safari and grant microphone permission. Wait for the input meter before saying “Hey Aria” or tapping the waveform.
3. Keep Safari visible and the phone unlocked. **Stop microphone** or hiding the page stops capture. Start again from that page while paired. **End pairing** revokes the invitation and closes the listener. Sessions expire after 55 minutes. Reloading the phone page requires a new pairing.

The phone requests echo cancellation and noise suppression. While streaming, Safari sends 40 ms frames of mono, 16 kHz signed PCM over local HTTPS, even between commands. The bridge discards frames with no active listener. Normal one-shot recognition can use temporary audio files. Pairing grants no access to file sharing or the clipboard. Use the phone’s Stop button to stop transmission even if you pause Live.

Safari may require a trusted HTTPS certificate for microphone access. Pomeveil uses a temporary self-signed certificate by default. For persistent local pairing, it can load server.pem and key.pem from `$XDG_DATA_HOME/pomeveil/mic-tls/<Wi-Fi IPv4>/` (normally under `~/.local/share`). If this directory tree exists and the IP changes, pairing stops until a matching certificate is provided. Only the public root.cer belongs on the phone. Verify its SHA-256 fingerprint before trusting it. For a certificate already trusted by your phone, set `POMEVEIL_MIC_CERT` and `POMEVEIL_MIC_KEY` to the local PEM chain and private key paths before launching Pomeveil. The certificate must cover the Wi-Fi IP shown with the QR code. Keep the private key on the computer.

**Settings → Aria → Expressive voice** uses local Qwen3-TTS on an NVIDIA GPU. VoiceDesign 1.7B lets you describe a voice, accent and pace. CustomVoice 1.7B provides four named speakers for a consistent voice. Both support Adaptive delivery or a selected expression. Use Preview voice to hear changes. A designed voice may vary between phrases.

**4-bit VoiceDesign** is enabled by default for VoiceDesign. Interior transformer projections are packed into INT4 weights with BF16 activations. The text vocabulary stays in host RAM and the speech codec keeps its original precision. Chat uses fewer GPU layers so that speech and chat can run together. This targets 2–3 GiB on the tested laptop. It is not a hard GPU allocation limit. The original checkpoint stays on disk and disabling this option restores BF16.

**Keep voice ready** is off by default. Live can start loading models while you speak if a partial transcript suggests a longer question. Only the final transcript triggers an answer or action. Live drops idle models after 30 seconds and releases them on close. The conversation remains available while the panel is open. The first reply after unloading takes longer. Enable Keep voice ready to retain the voice model between conversations. Adaptive Performance can still release it during games.

Aria can replay 29 built-in VoiceDesign phrases locally without loading either GPU model. The cache excludes conversations and microphone recordings. **CPU voice for short Live answers** is optional. It uses a Kokoro voice fitted to synthetic VoiceDesign samples for short facts such as the time. Use **Preview CPU voice** to compare them. Changing the voice description, expression or precision invalidates the match. To regenerate both from the project root with the local VoiceDesign and Kokoro runtimes installed, close Live and run

```sh
.aria/expressive/bin/python -IB src/aria/voice_bank.py
.aria/expressive/bin/python -IB src/aria/fit_voice.py
```

For longer replies Aria starts speaking at the first suitable sentence or clause boundary and queues the remaining text on the same playback stream. Very short replies wait for the final text. Generating the first sound and buffering audio still take time. Turn off Expressive voice for Kokoro 1.0 on the CPU. Install VoiceDesign with `python3 setup-expressive.py` using uv and curl. Add `--with-presets` to install CustomVoice as well (about 3.6 GiB of additional weights).

**Aria Live** opens from Quick Actions or `pomeveil --action live`. On Hyprland the optional `live.lua` snippet binds Super+G to toggle the top-right waveform card. Tap the waveform to pause or resume the microphone or interrupt a reply. Approve or cancel actions directly on the card. For longer requests, click Next to read the remaining text before approving. Type questions and select reply text in Settings → Aria. Click × to close Live. Enable Aria Live in Settings to start with the mic on and route the waveform and Hey Aria to Live in island mode. Fullscreen and older installations retain the original turn-by-turn voice flow.

For a fresh build, install the existing 0.8B and fast speech dependencies first. Run `python3 setup-live.py --audio --chat --desktop` from the project directory to build the C++ workers and install English OCR locally on Arch x86-64. Then run `cargo build --locked`. The workers rely on the existing Qwen and Sherpa runtimes. Live uses the installed 4B model with window titles and approximate text positions during sharing. General chat follows the selected model. Fast voice chat optionally uses 0.8B outside sharing. Run `python3 setup-live.py --vision` to install the local Qwen3.5 vision adapter with the existing 0.8B model.

Speak over a reply to interrupt it with PipeWire echo cancellation. If echo cancellation is unavailable, tap the waveform to interrupt. Manual sessions close after a minute of inactivity. Wake sessions close after eight idle seconds. Say “stop listening” to end the session. Aria keeps up to three exchanges in memory. A separately enabled Hey Aria listener resumes after Live closes.

Try “Laptop battery”, “CPU usage” or “RAM usage” for local readings. “Weather in Paris” asks before sending the city to wttr.in.

**Firefox navigation** recognizes domains in both voice modes. Say “Open google.com” or “Go to docs dot rust dash lang dot org”. Aria shows the HTTPS address for approval before opening a new Firefox tab. Browser chains also work in Live by voice or text. Try “Open Firefox, then go to YouTube, okay then play Judelow”, “Search YouTube for Rust tutorials”, or “Go to github.com”. Review and approve the destination. Playback opens the first matching video in Firefox. If the system yt-dlp metadata lookup fails, Aria opens search results. Firefox may require a click to start playback. No browser credentials or screen sharing are needed.

**Settings → Aria → Screen access** is off by default. Enable it and select a window or monitor. Live can read that source while open, including when opened by Hey Aria. Selections expire when Pomeveil exits. Check **Permanently allow this monitor** to remember a specific monitor across launches. The entire monitor includes visible apps and notifications across workspace changes. This mode is view only. Choose a single window for reviewed clicks and typing. Turn off Screen access or say “stop sharing” to revoke access. Closing Live ends capture for that session.  Aria reads its visible text locally with grim and Tesseract. Everything visible in that window can be read, including private content. Ask “Describe this image” or “What do you see?” to analyze a fresh frame locally. The CPU vision model can take several seconds and may miss fine details. OCR and vision can both be wrong. Try “Read this window”, “Highlight Settings”, “Click Show details”, “Scroll down” or “Type hello”. Check the target before approving each action. Text insertion requires a focused editable field with AT-SPI support. For individual app launches in Live or one-shot mode, choose **Permanently allow** on the waveform card. Revoke these grants under **Settings → Aria → Allowed app launches**. Web destinations and searches still require approval. When a review card cannot be shown, Aria declines the action. Keep the same text field and caret focused while approving typing. If the microphone disconnects, ask again to review a pending action. Searches send your query to DuckDuckGo through your browser. Stop sharing clears window context and conversation memory.

Try “What’s my phone battery?”, “What's playing?”, “Pause the music”, “Next track” or “What’s on my calendar tomorrow?”. The assistant can use the island’s device and media state and the synced local calendar for today or tomorrow. Desktop playback uses `playerctl` with MPRIS. Aria prefers a playing desktop app, then a paused player, and falls back to iPhone controls. Say “Pause Spotify”, “Resume”, “Next song”, “Previous track”, “Pause YouTube”, “Rewind ten seconds”, “Skip forward 30 seconds” or “Pause on my iPhone”. YouTube targets the Firefox media session. Seeking requires player support. Use “Stop talking” to interrupt Aria. Other questions go to a local Qwen3 model that has no shell or device access. Model answers can be wrong.

**Settings → Aria → Hey Aria · CPU** enables the local 3.3M Zipformer wake detector on one CPU thread. It uses the microphone while Pomeveil is idle, including in the tray. Wake audio goes directly to the detector. It pauses during requests and when the desktop session is locked, inactive or unavailable. Say “Hey Aria”, wait for Listening, then speak. The listener accepts AR-ee-uh, AIR-uh, EYE-ruh, AY-ruh and AH-ee-ruh. Similar sounds can trigger it and anyone nearby can issue commands. Turn it off for manual activation only.

Aria starts loading NVIDIA Parakeet TDT 0.6B V3 INT8 on three CPU threads as capture begins. Silero identifies the speech segment and Parakeet decodes the recording directly. The silence window and decoding time are separate. “Open Firefox” and other supported commands use local handlers without a Qwen call. Whisper remains available as a fallback. To upgrade an older installation rerun setup with your existing Qwen size and restart Pomeveil.

| Say or type | Result |
| --- | --- |
| Open Firefox | Launch a visible installed app by its menu name. Ambiguous names are rejected. |
| Look up lunar eclipses | Search DuckDuckGo in your default browser. |
| Write down: Buy milk tomorrow. | Open the transcript in an editable window. |
| Draft a short thank-you email | Generate an editable draft locally. |

Use **Copy draft** before closing the draft window to keep your edits. Drafts are unsaved and never sent automatically. Aria does not run shell commands or execute generated text.

**Settings → Aria → GPU compute** is off by default. Enable it for Vulkan inference on all three Qwen models. Wake detection, speech recognition and Kokoro stay on the CPU. For a new GPU installation use `python3 setup-aria.py --vulkan 0.6B 1.7B 4B` with glslc, the Vulkan loader and a working Vulkan driver. If offload fails, Aria reports it. Turn the switch off to use the separate CPU runtime.

The optional runtime defaults to CPU inference on x86-64 Linux. From the checkout, run `python3 setup-aria.py 0.6B 1.7B 4B` or supply only the desired sizes. Setup needs Python 3.12+, curl, CMake, Ninja and C/C++ compilers. It verifies SHA-256 hashes and installs the tools and models into `.aria` in this checkout. Keep that directory with your build or set `POMEVEIL_ARIA_DIR` to its absolute location. Voice requires PipeWire’s pw-record and pw-play plus FFmpeg. If upgrading from the original file-based voice helper, rerun setup for your chosen size to rebuild the streaming helper. Speech and text generation run offline. An explicit web search opens your browser and sends the query to DuckDuckGo. Recordings, transcriptions and prompts use a private temporary directory for each request, removed after processing. Turning the switch off cancels active work. The installed weights stay on disk.

The local engines are [llama.cpp](https://github.com/ggml-org/llama.cpp), [Distil-Whisper Large v3.5](https://huggingface.co/distil-whisper/distil-large-v3.5) and [Kokoro](https://k2-fsa.github.io/sherpa/onnx/tts/pretrained_models/kokoro.html) through sherpa-onnx. All three Qwen3 choices use Q4_K_M weights from [Unsloth 0.6B](https://huggingface.co/unsloth/Qwen3-0.6B-GGUF), [Unsloth 1.7B](https://huggingface.co/unsloth/Qwen3-1.7B-GGUF) and [Qwen 4B](https://huggingface.co/Qwen/Qwen3-4B-GGUF).

## Now Playing

Open **Now Playing** with Ctrl+5. Pomeveil subscribes to [Apple Media Service](https://developer.apple.com/library/archive/documentation/CoreBluetooth/Reference/AppleMediaService_Reference/Specification/Specification.html) when the page is visible or either Dynamic Island or MPRIS is enabled. Connect one bonded iPhone over Bluetooth and start playback. When Apple Media Service is unavailable or supplies no title, Pomeveil can use the phone’s active [Bluetooth Classic player](https://github.com/bluez/bluez/blob/master/doc/org.bluez.MediaPlayer.rst) through BlueZ. The app shows the player, track, artist, album and time when supplied. Long text truncated by the phone ends in an ellipsis. Apple Media Service advertises supported commands. On Bluetooth Classic, Pomeveil requests previous, play, pause and next through the active player, which may reject unsupported commands. The phone keeps its audio output. Pomeveil keeps media details in memory.

**Settings → Now Playing → Linux media controls (MPRIS)** exposes the iPhone as `org.mpris.MediaPlayer2.pomeveil` to apps on your session bus while connected. Check playback with `playerctl -p pomeveil status`. Previous, next, play, pause and play/pause follow the phone’s advertised capabilities. Absolute volume, seeking and rate changes are unavailable.

**Look up album covers** is opt-in. It sends the artist and song title to Apple’s [iTunes Search API](https://developer.apple.com/library/archive/documentation/AudioVideo/Conceptual/iTuneSearchAPI/UnderstandingSearchResults.html) using the Indian storefront. Pomeveil prefers a matching album, fetches the image over HTTPS and publishes the image URL to MPRIS clients. Other apps may cache that URL or image. Pomeveil samples colors locally from the cover for the Now Playing glow, timeline, Island background and playback indicators. Monochrome covers retain the theme colors. If the track is missing or the lookup fails, the music icon remains.

## iPhone notifications and incoming calls

**Settings → iPhone notifications** is enabled by default. With one bonded iPhone connected over Bluetooth LE, allow notification sharing on the phone and look for **Listening for new iPhone notifications and calls**. The listener retries after the phone reconnects. Pomeveil skips pre-existing alerts and keeps previews in memory only. Turn off sharing in Pomeveil before sharing your desktop if you need privacy.

Banners use Wayland layer shell directly on Hyprland. No desktop notification daemon, Mac, or iPhone app is needed. New alerts appear for eight seconds by default. **×** hides a banner locally. Incoming calls take priority and show the actions iOS offers. Initials come from the supplied title. Call audio remains on the phone or its selected audio device.

To test, close the main window and trigger a fresh Reminder on the iPhone. Check the island, or the upper-right banner when the island is off. For calls, let a second phone ring the paired iPhone and end the call at the source. The call banner should disappear. The isolated renderer test `cargo test --locked wayland_preview -- --ignored` displays two labeled previews without Bluetooth.

The implementation follows [Apple’s ANCS specification](https://developer.apple.com/library/archive/documentation/CoreBluetooth/Reference/AppleNotificationCenterServiceSpecification/Specification/Specification.html), the [BlueZ GATT API](https://bluez.readthedocs.io/en/latest/gatt-api/) and the [Wayland layer shell protocol](https://wayland.app/protocols/wlr-layer-shell-unstable-v1).

## Calendar and Contacts

Open **iCloud** with Ctrl+9. Use your Apple Account email and an [app-specific password](https://support.apple.com/en-us/102654). Apple requires two-factor authentication. Pomeveil will never ask you to provide your app-specific password in chat, by email, or to another person. Enter it only in the iCloud sign-in form. Click **Connect & Sync** to start a two-way sync with existing iCloud calendars and address books. Create new collections on an Apple device or iCloud.com.

Each email address starts with a separate local copy. **Sync Now** runs both services. The optional **Every 15 minutes** switch works in the tray after a successful sync. Errors pause automatic sync. One collection can finish even if another fails. Disconnect stops future syncs and clears the account fields. Quitting also ends the session. Reconnect after restarting Pomeveil. No password is written to the sync config on disk.

**Open Folder** shows a directory per collection under `$XDG_DATA_HOME/pomeveil/icloud/<account hash>/calendar` or `contacts`. Local files and sync metadata stay on disk after disconnect. These are private user files, stored without additional encryption. The month grid shows occurrences in local time, including recurring and multi-day events. Select a date for the daily agenda, use the arrows to change months, and select **Today** to return. Search returns one result per calendar file. Clear the search to restore the month grid. After reopening Pomeveil, **View saved calendar** reads the local copy without contacting iCloud. If more than one account is saved, enter its email first. Use a vdir-compatible editor to create or edit local `.ics` and `.vcf` files inside the corresponding collection.

**Edits and deletions propagate in both directions.** Keep backups outside the sync folders. Never use the local folders as a temporary export or remove files to free space while syncing. If an item changes on both sides, Pomeveil reports the affected filename and leaves both versions for manual review. Save copies outside the sync folders, reconcile the contents while preserving the UID, and retry. A deletion on one side combined with edits on the other can restore the edited entry. Pomeveil does not force deletion of an emptied collection.

The Rust interface runs a private [vdirsyncer worker](https://vdirsyncer.pimutils.org/en/stable/tutorials/icloud.html) in the project’s `.sync-env` directory. The install script provisions it. For a development checkout run `python3 -m venv .sync-env` and `.sync-env/bin/python -m pip install -r sync-requirements.txt` before using iCloud. Keep that directory at its build-time location. To run the two-way integration test locally, create `python3 -m venv target/sync-test`, install `target/sync-test/bin/pip install radicale==3.9.3`, and run `.sync-env/bin/python -B tests/dav.py`. It starts a disposable loopback DAV server with test records. Run `.sync-env/bin/python -B tests/month.py` to check calendar rendering data without accessing iCloud.

## Sharing with Safari

For one link, use **Safari → Show QR Code** and scan it with the iPhone camera. This opens the phone’s default browser and works without a sharing session.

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

## Troubleshooting

| Symptom | First check |
| --- | --- |
| The phone shows up twice | Check the connection labels. USB and Bluetooth are separate readings. |
| Music works but battery or notifications are missing | Bluetooth Classic can carry track details without a Low Energy link. Check **Share System Notifications** on the phone and **Reconnect battery** in [Devices](#devices). |
| A song is playing without artwork | Enable artwork lookup in Settings. Some tracks have no matching result. |
| The island is missing | Try **Settings → Dynamic Island → Preview**. Check the display selection, fullscreen policy and Hyprland session. |
| History misses copies in other apps | Check the session switch. Wayland can limit what a background window receives. Use Paste in the draft for a manual copy. |
| The phone cannot reach the sharing page | Check the Wi-Fi network and the selected IPv4 address. A used or expired QR code requires a new session. |
| A desktop action is unknown after an upgrade | Save drafts and finish active sessions. Quit the older tray instance with Ctrl+Q and launch the updated binary. |

## Development

Use stable Rust, GTK 4.20 or newer, pkg-config and SVG support. Arch build dependencies include base-devel, cmake, gtk4, pkgconf and librsvg. USB uses libimobiledevice, usbmuxd and coreutils. Bluetooth requires BlueZ and the system D-Bus. No bluetoothctl executable is needed.

Run the normal checks from the project root.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
```

The tests in [tests/headless.rs](tests/headless.rs) run the binary with no display and a deliberately unavailable Bluetooth bus. Additional tests marked as ignored need their documented environment. Run them individually. Some interact with live hardware, play audio or show overlays.

The [GTK action map](https://docs.gtk.org/gtk4/actions.html) connects desktop shortcuts to the same handlers as the toolbar. History uses [GDK clipboard changes](https://docs.gtk.org/gdk4/class.Clipboard.html). Device alerts and the terminal use the same battery rules and [BlueZ readings](https://bluez.readthedocs.io/en/latest/battery-api/).

Run `sh fetch-products.sh` before a manual build to cache the product photos in `.apple-art`. The installer does this automatically. The fixed list in [assets/apple-products.txt](assets/apple-products.txt) uses Apple’s [iPhone](https://www.apple.com/iphone/compare/), [Mac](https://www.apple.com/mac/compare/) and [AirPods](https://www.apple.com/airpods/compare/) comparison pages and the [iPhone identification guide](https://support.apple.com/en-us/108044). Downloads use curl and SHA-256 checks. Apple supplies the photos. They are excluded from Git. The build embeds available photos, and Pomeveil displays them in monochrome. Product illustrations require no runtime downloads. Without matching artwork, Pomeveil uses its local illustrations. The font stack requests SF Pro Display, Inter Display, then the system sans-serif. No Apple fonts are distributed.

## Landing page

The [website](docs/index.html) uses HTML, Bootstrap 5.3.3, CSS and JavaScript. All assets are in `docs/`. Preview it from the checkout with `python3 -m http.server 8000 --bind 127.0.0.1 --directory docs` and open [localhost](http://127.0.0.1:8000/).

After pushing the branch containing `docs/index.html`, select **Settings → Pages → Deploy from a branch**, choose that branch and **/docs**, then save. See [GitHub’s publishing guide](https://docs.github.com/en/pages/getting-started-with-github-pages/configuring-a-publishing-source-for-your-github-pages-site).

The installation guide links to [razoblast/pomeveil](https://github.com/razoblast/pomeveil) and clones the `Development` branch. No build or Node.js installation is needed for the site.
