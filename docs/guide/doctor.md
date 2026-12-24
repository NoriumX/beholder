# Doctor

The Doctor diagnoses a running emulator or a connected phone and repairs common problems in one click. Open it from the **Doctor** button on any running AVD.

## Checks

| Check | What it verifies |
| --- | --- |
| Boot completed | `sys.boot_completed` is set |
| Root access | Emulators: adbd runs as root, or the image is a debuggable build that will root on capture. Phones: adbd or `su` is available, otherwise a warning |
| Radio on | Airplane mode is off |
| Internet (raw IP) | The emulator can reach `8.8.8.8` |
| DNS resolution | The emulator can resolve `google.com` |
| Host reachable | Emulators: the emulator can reach your Mac at `10.0.2.2`, the Beholder proxy endpoint |
| Tunnel to your Mac | Phones: the `adb reverse` rule is present while capturing |
| HTTP proxy | The global proxy state, including the \#1 cause of "no internet" |
| Private DNS | Encrypted DNS modes that hide traffic from inspection |
| Beholder CA | The CA is present with the expected content. During emulator capture, Doctor warns if Android reports partial connectivity and its latest HTTPS probe rejected the trust anchor |
| Device clock | The device time is within 60 seconds of your Mac; otherwise HTTPS certificates are rejected |

## The dead-proxy check

The most common cause of an emulator with "no internet" is a global proxy pointing at a port where nothing listens anymore — a leftover from a previous Beholder, Charles, or Proxyman session. The Doctor detects this by probing the port from your Mac and offers a one-click fix.

## Fixes

- **Fix** — per check (clear proxy, disable airplane mode, clear private DNS, sync the device clock)
- **Fix all issues** — applies every available fix and re-runs the checks
- **Reboot** — last resort, reboots the emulator

On emulators, Beholder also syncs the clock automatically when a capture starts and the difference exceeds 60 seconds. Phones are never changed automatically; use the **Fix** button.
