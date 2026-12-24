# Emulator management

The Emulators view manages everything Beholder needs on the device side.

## Compare screens in Live devices {#compare-screens-in-canvas}

Choose **Live devices** next to **Lab** in the App group or in the Lab header. Select **Open Lab** to return to your work. Attach up to four running Android emulators before starting a test in Lab. Start capture for each emulator if you need its network evidence. Select a screen to inspect its latest Lab result and up to 20 observed requests. An exchange on the same device may come from another action. Open the request and check its identifier before attributing it to a step.

Live video prioritizes the selected screen and keeps at most two streams open. Other visible screens use snapshots. Pan a screen out of view to pause its images while Lab and request observations continue. Bring it back to resume.

- In **Freeform**, drag a screen to move it, drag the background to pan and use the wheel to zoom. **Fit to view** recenters the board. **Restore layout** also resets positions.
- Use **Focus screen** for one device, then press Escape to return. **Grid** and **List** offer fixed layouts.
- **Snapshots** is the default. **Live video** uses Android screen recording and a local decoder. The inspector counts draws and decoded frames superseded before drawing. Frames lost upstream and time spent waiting for the display are outside these counts. A stalled stream falls back to snapshots. Retry each screen independently.
- **Detach** stops viewing that emulator. Lab and capture continue independently. A disconnected device keeps its last snapshot, marked offline. Reconnect to start a fresh observation window.
- **Stop Lab run** in the inspector stops the selected run and its remaining tests after confirmation. The other emulators continue. A new connection, run or job invalidates a pending confirmation.

Live devices is view-only by default. Screens remain in memory while attached. Switching away suspends the viewer, and returning resumes observation. On static screens Android may produce a single frame. The viewer falls back to snapshots when the video stalls.

### Experimental manual taps

To try individual taps on a disposable emulator, set `canvas_taps = true` under `[lab]` in `config.toml`. Set it back to `false` to disable the experiment. Beholder checks this setting again before dispatch. Live video can lag behind the device.

For a dedicated test app, select the device, open **Manual tap** and enter the foreground package and a stable target ID. **Preview target** reads the label through Argent. Review the label and serial before choosing **Send one tap**. This sends real input. It does not verify the business outcome. The preview expires after ten seconds. Selection changes, a disconnected device, focus loss and **Cancel** discard pending approval. An input already dispatched cannot be undone.

Lab runs and mapping take precedence. The viewer requires a recent frame, the same emulator connection and one unchanged clickable target. Use a stable screen because it can still move between the last check and input. Inspect uncertain outcomes before trying again.

## Your AVDs

Each AVD shows its device profile, API level, image tag, and two badges:

- **rootable** / **no root** — whether the image allows `adb root`. Google APIs and AOSP images are rootable; Google Play images are not and cannot be inspected by Beholder.
- **running** — currently online, with a **Doctor** button

## Creating a Beholder-ready emulator

Choose **New emulator**. Pick a device profile and a system image. Beholder lists installed images first, filtered to the CPU architecture of this computer and tags that support root access, including Google APIs and AOSP. Select **Browse downloads** to see other versions. A missing image is downloaded once for the batch. Installation accepts Android SDK licenses.

- For one emulator in **Emulators**, enter a unique name. **Create & launch** waits for Android, installs the CA and starts capture.
- For two to four emulators, enter a prefix. Check the generated names before creating the batch. Existing names are skipped. Up to two devices are created and started concurrently. Beholder checks capacity once at batch start. Hosts with fewer than six available CPU threads start one device at a time. On macOS two starts also require at least 16 GiB of RAM and normal memory pressure. On Linux they require 8 GiB of available memory. Each has separate app data. The remaining devices wait for an open slot.
- From **Lab**, open a suite and choose **Add emulators**. Launch an existing device or create new ones. Watch each boot and review the selected devices under **Devices**. Lab and batch launches leave capture under your control. A suite can start capture when its environment requires it.

If a device fails, the others continue. The status panel keeps the error for each failed device. If creation succeeded but boot failed, launch the existing AVD again. See [graphics on launch](../config/#android-emulator-graphics) to override the renderer.

## Duplicating an emulator

**Duplicate** on a stopped AVD copies it with everything it saved (installed apps, signed-in sessions, app data) as `<name>_2`, then `<name>_3`, and so on. On macOS the copy shares the disk blocks of the original until either one writes, so it is instant and takes no extra space at first. Quick-boot snapshots, locks and per-launch files stay behind, so the copy cold boots. A running AVD cannot be duplicated: stop it first so the copy gets what it last saved.

To reuse signed-in app data across several devices, sign in once, stop the emulator, duplicate it and launch the copies. A Lab environment whose `avd` names the original also accepts its copies, so a run on a copy keeps that device instead of booting the original.

## Selecting targets from the command bar

The emulator dropdown in the command bar lists running emulators first (with a green dot), then stopped AVDs. Selecting a stopped AVD launches it and opens onboarding. **Create emulator** at the bottom jumps to the wizard.
