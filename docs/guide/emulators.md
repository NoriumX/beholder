# Emulator management

The Emulators view manages everything Beholder needs on the device side.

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
