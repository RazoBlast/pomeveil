# Pomeveil for iPhone

An experimental companion to the existing Linux app. Aria is the microphone tab. The IPA keeps the original bundle identifier so the same signing setup can update the previous build. The phone layout uses UIKit for navigation, settings, camera pairing, document pickers and the share sheet. The dashboard runs in a bundled WKWebView. No remote pages have access to the native bridge. Settings and navigation use UIGlassEffect when available and system material on older versions. The cards use the desktop scene, Gaussian blur, copy and lens shaders through WebGL 2.

## Pairing

1. Sign and install **Pomeveil.ipa** using your own Apple account and iLoader. Use the same trusted Wi-Fi network as the laptop.
2. On Linux, select **Connect → Start Sharing**. In the phone app tap **Scan code**. Compare the entire SHA-256 fingerprint against the value under the desktop QR. Cancel if it differs. Check the six digits and approve on Linux.
3. Use **Notes** to edit a local note. **Send note** sends its text to the desktop’s **Notes & Clipboard → From Safari** inbox. Send text back with **Clipboard → Send to Safari**. Append explicitly to keep it on the phone. Use the iOS share sheet to send a note to another app. The app does not read your Apple Notes database.
4. **Share** supports explicit paste and copy, HTTP(S) links, and the native Files picker. Copy a link or tab group in Safari, then paste and send from the Safari segment. There is no passive tab or clipboard monitoring. Save incoming files before expiry. The desktop limits sharing to 15 minutes, 40 links, 64 KiB text and 20 files totaling 256 MiB per direction. Disconnect on the phone clears its session. Stop Sharing on the laptop clears the desktop inbox.
5. For voice, use **Settings → Aria → Microphone → Pair iPhone** on Linux. Open **Aria → Pair microphone** on the phone. This separate 55-minute session uses the bundled public root and the existing six-digit check. No system-wide certificate installation is required. Tap **Start microphone** and keep the app visible. Leaving the foreground stops audio. A nearby voice can trigger commands.

## Linux build

Use Python 3, Clang, ld64.lld, llvm-nm, llvm-objdump and rsvg-convert. Run from the Pomeveil project. Supply the Wi-Fi address whose existing public root.cer is in the Pomeveil mic-tls data directory.

```sh
python3 ios/build.py 192.168.0.104
clang -Wall -Werror ios/test.c -o target/aria/test-ios
target/aria/test-ios
```

The build reads the public mic certificate, the desktop artwork and shaders, and a snapshot of the appearance preferences. No account credentials, private key, desktop notes, wallpaper or clipboard are packaged. The phone stores appearance changes independently. Rebuild for a new laptop address or certificate. On the phone, **Restore desktop look** reapplies the build snapshot.

This Linux cross-build uses declarations and temporary linker stubs, with public system frameworks supplied by iOS. It does not include Apple's SDK or an Apple provisioning profile. Import the IPA in iLoader for signing. Host checks can exercise the audio and QR code logic and the WebKit content (run test_dashboard.js in the generated local Dashboard.html with a simulated bridge). They cannot validate binary compatibility, Apple's material effects, microphone quality, local network permissions or file transfers on iOS. Test those on the actual phone.
