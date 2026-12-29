# Screen map

The screen map records how you moved through your app: which screens it showed, which element you tapped to get from one to the next, and which elements you have not tapped yet. It is stored per app and grows capture by capture, so you can map an app a little at a time. It needs no change in the app beyond the screen view analytics it already sends.

Start a device capture, open **Screen map** (Cmd/Ctrl+9) and select **Start mapping**. Mapping starts off on every capture, including Lab runs. Browsing saved maps keeps it off. Only one device is mapped at a time: the one selected in the top bar when it is capturing, whose name is shown next to the button.

Mapping continues while you switch views. Use **Stop mapping** in the view or the top bar to finish without interrupting network capture. Stopping or restarting capture ends mapping. While mapping is off, the recorder skips signal parsing, screenshots, touch monitoring and hierarchy reads.

## Import an external crawl

Choose **Import crawl.json** in Screen map and select an existing apksim report. Keep the local `screens` and `sweep` folders alongside the file for image evidence. The report opens in a read-only workspace for the current session. Beholder does not start apksim, execute reproduction commands or merge an imported walk into a recorded Android session.

Select a screen to inspect its actions and findings. Multiple actions that stay on the same screen appear separately. The crawl summary distinguishes planned conditions from recorded checks and shows reported skips. A missing result needs review even when there are zero findings. Missing images and unresolved transitions can limit coverage.

**Partial evidence** flags warnings, missing check counts and unavailable image files. The image count covers unique references across screens and findings. An explicitly interrupted report can open with just its screens. In that case navigation remains unknown. A report without an interruption marker still needs an edges list.

### Android compatibility

Use the Android emulator for interactive Lab tests. The local compatibility check used apksim 0.99.0 with Argent 0.39.0 on a synthetic app. In both loopback and emulator serial modes, the first text check passed, the tap failed and the final check was skipped. The ADB bridge closed reverse forwarding. Timing a partial read cannot establish end-to-end Lab performance.

To qualify a different runtime version, run the same three-step Argent test on an isolated fixture. Verify that the target received a single input and that the expected screen, receipt and SQLite change agree. Keep the result separate from Android. Never retry an uncertain action through another controller.

## What it records

- **Screens** come from a *signal*: the analytics request that reports screen views
- **Taps** are read from the device with `adb`. Each tap is resolved to the element under the finger, using the element's `testID` when it has one
- **Transitions** link two screens. When you tapped something right before the new screen appeared, the transition keeps that element as the one that led there

A *session* runs from the moment you start mapping until you stop it. Every session adds to the map of its app: counts sum across sessions, and the view lists each session with the screens and taps it added. Taps on elements with no `testID` fall back to the content description, then to the visible text.

## How screens are detected

By default the signal is Amplitude's `POST api2.amplitude.com/2/httpapi`: every item of `events` whose `event_type` is `screen_viewed` names a screen in `event_properties.title`, at the epoch milliseconds in `time`. Any other analytics endpoint with a JSON body works by changing the [`[screenmap]`](../config/index.md#screen-map) keys.

- A visit is a change of screen name; a transition is each pair of consecutive different screens
- A tap belongs to the screen of the last signal before it
- Restarting the app does not create a transition
- When a snapshot matches multiple known screens equally well, shared controls cannot identify the stage. Wait for a screen signal or capture a distinguishing control.

The signal rule and `app` used for screenshots are read when Beholder starts: restart it after editing `[screenmap]`.

## Apps dashboard

The view opens on a dashboard: one card per mapped app with screenshot thumbnails, its screens, transitions, elements tapped and sessions, and a **Recording now** mark on the app being captured. Below it, **Recent sessions** lists when each capture ran, its app and device, and what it added. A card opens the map of that app, and the map has a way back.

## Lab checks

Open a saved app and choose **Lab checks**. The canvas compares the latest result for each case in the configured Lab with visited screens in this app. Select a node to see the matching IDs and cases. Choose **without checks** to find gaps, then use the search arrows to move through them.

- **Value checked** means a passing case verified the value of a unique test ID with an equality assertion.
- **Visibility only** means a passing case waited for a unique ID to appear.
- **No checks** means neither matched. Unvisited and unnamed screens stay outside these counts.

Failed, blocked, active and outdated cases do not contribute. **Shared IDs** appear on multiple visited screens. **Unmapped** IDs are absent from named visits. Neither group earns credit. The comparison uses the latest result per case, without a history or build comparison. Enabling this view leaves recording and device state unchanged.

### Transition coverage

**Lab checks** also marks each recorded direction as **Checked** or **Needs test**. Select the source screen to see the control and passing cases. Choose **route gaps** to focus on source screens with missing checks. **Draft test for this transition** opens the existing test editor for review. Creating a draft leaves the device untouched.

A checked transition requires two consecutive screen signals in one eligible [Lab segment](./lab-catalog.md), exactly one passing tap on a unique source test ID and a passing visibility or value check on a unique destination ID. The check may precede the destination signal when the UI renders first. It must follow the tap and precede the next interaction and any subsequent screen. If the map recorded specific controls for this direction, the tap must match one of them. A batch of multiple screens, missing session ID, restart, skipped action or combined report cannot establish the transition. Declared links without recorded visits stay outside the count. A driver tap can verify a transition without increasing the map's physical touch count.

Select a destination to see which cases verified the highlighted path **From launch**. Each contributing case must have covered the entire ordered path in one run. Individual transitions can pass in different cases while the path still needs a test. **Incomplete paths** lists destinations at least two transitions from launch whose highlighted path lacks a single passing case. When Lab checks are on, the draft editor fills missing taps only when a single verified control is available for that direction. Choose a control for unresolved steps or explicitly mark a transition as automatic. Older reports with screen names alone retain their ID checks. Rerun with capture enabled to collect navigation evidence.

New Android snapshots keep unqualified test IDs from non-clickable views under **Read-only IDs**. The map stores only these identifiers for checks, without their text or bounds. In **Create test from map**, select a read-only ID to fill **Wait until visible**. Enter **Expected text** to verify its value. These IDs do not count toward tap coverage or identify a screen by themselves. If a later snapshot shows the same ID on a clickable control on that screen, the map keeps one interactive entry.

Older maps load without these IDs. Revisit the screen while mapping to collect them. Older readers that reject unknown fields may reject a map containing `readOnlyIds`.

## The map

The header shows plain counts and a **Recording taps** indicator while a capture is live. The filter dims screens you do not need: **All**, **Not visited** or **New this session**.

Search by screen, navigator or element. Press Enter to jump to the next match or Shift+Enter to go back. Use **Fit map** for an overview and **Actual size** to reset the zoom. If there is no screenshot, the map draws the recorded element positions and tap counts. Dashed outlines mark untouched elements.

Arrows follow the direction of travel and carry the tapped element as a label. Dots flow along transitions seen on a device; dashed arrows are transitions that exist in the source but were not seen.

Selecting a screen opens its detail panel:

- The screenshot, with tapped elements outlined
- **Tapped here**: each element, where it led and how many times
- **Not tapped yet**: clickable elements with a `testID` seen on the screen that nobody tapped
- **Taps with no element**: taps that landed where no element could be named, marked on the screenshot. Add a `testID` to the control under each mark
- **Steps to reach** the screen, with **Copy**
- **Open N requests made here**, which filters the Requests view to the calls made while that screen was current

## Create a test in Lab

1. Select a visited destination. The numbered screens trace the shortest recorded path from the inferred entry screen. Choose **Create test from map**.
2. Review each screen in the list. Pick an outline on the screenshot or enter a stable `testID` in **Wait until visible**. Choose an element that identifies this screen. **Expected text** adds an optional exact match on that element.
3. Review **Tap to continue**. Use a stable testID or choose **Text** and type a label if the IDs depend on list order. Use **Add step** to follow a recorded destination or add a check on the current screen. **Remove last step** shortens the path.
4. Review the Android package and test name. Choose a Lab folder if prompted. **Create in Lab** saves an Argent v2 file under `.argent/e2e/` without overwriting an existing test. Saving does not run it.
5. In Lab, check the plan, device and environment before choosing **Run test**. After a run, inspect the steps and their requests. Search tests by folder, name, package, variant or recognized testID. **Failed** includes tests with failing variants. Use **Rerun N failed** to repeat just those variants.

When a test declares `executionPrerequisite`, Lab shows its required starting state alongside any variant prerequisites. If the test needs the open screen, choose **Without environment** in **Run in**. Lab warns when the selected environment would clear app data. After a run, expand **Test plan** to compare the planned checks with the recorded steps.

To test a language picker without leaving the screen, start with the title's testID. Choose **Add step** and **Tap, then check**. On the first step, select **Text** and enter the country label. On the second, check the title's testID again and enter its translated text. Choose **Check another element** to verify the translated button without tapping again.

When a button changes its label at each stage, enter its testID and current label. Choose **Add step** and **Tap and check new text**. The next step reuses the same testID and requires the expected label. Repeat for each stage. The path shows each label under the testID so you can review the sequence. Leave the final step as a check to stop before an action such as placing an order.

The map can combine observations from different sessions. It does not reconstruct typing, scrolling or other setup. Edit the test in Lab with **Open test** if those steps are required. Each check waits for a visible ID and then for the UI to settle. Recorded text and accessibility descriptions are never substituted for IDs. Keep private data out of names, labels and expected text.

## Current session

Open **Current session** to inspect the sequence of screen events captured by [Metrics](./metrics.md). This temporary graph shows network activity and available performance readings without requiring screenshots or modifying a saved map. On a saved map, the selected screen also shows current readings when the captured app and screen match. Choose **View in Metrics** to inspect requests for its visits.

## Screenshots

When a signal arrives while mapping is active, Beholder takes a screenshot of that device with `adb exec-out screencap -p`. It keeps only the latest one per app and screen, shrunk to 360 px wide, in the `screenmap/screens` folder of its app data. Analytics send screen views in batches, so a screenshot can show the next screen when you move fast; visiting the screen again replaces it.

## Declared screens

Set `project` to your React Native project folder to add the screens that were not visited. Beholder only reads it:

- Screens come from `<X.Screen name=...>` declarations, with string literals and `const` or `enum` members resolved through imports and `tsconfig.json` paths. The navigator is the name of the declaring file
- Transitions come from `navigate(...)`, `push(...)` and `replace(...)` calls that target a declared screen. A call belongs to the screen whose component file contains it, or else to the only screen component in the nearest folder above it. Calls in folders shared by several screens are skipped
- Names that cannot be resolved are skipped

## Export and reset

**Export for agent** writes a `<name>.screenmap.json` file for the selected app, plus a `<name>.screens` folder with one `<hex of the screen name>.png` per screen. Exporting over an existing file merges both and keeps the highest counts, so exporting the same session twice changes nothing.

The file holds screen names, navigator names, element ids, session rows, steps and counts. It never holds request bodies, headers, hosts or query strings. Element ids come from your app's `testID`s, content descriptions or visible text, so review the file before sharing it.

The screenshots show whatever was on screen, real data included: keep that folder out of version control.

**Reset map** deletes the stored map and screenshots of the selected app, after a confirmation.

## Requirements and limits

- Taps need active mapping on a device that `adb` can read. Set `taps = false` in `[screenmap]` to turn the tap recorder off
- Reading the screen with `uiautomator dump` takes about two seconds, so a tap made right after a screen change can be missed or resolved against the previous screen
- Swipes are not recorded, only taps
- Android allows one UI automation client at a time. While Argent keeps its helper on the device, Beholder reads the screen through that helper instead of `uiautomator dump`, so taps made by hand or by Argent are still recorded. Any other tool that holds the UI automation service makes the dump fail, and the map view shows the error
- Taps on elements with no `testID` fall back to the content description or the text, which can change with the language or the data. Elements nobody tapped are kept only when they have a `testID`
- A tap is never resolved to an element that covers more than half the screen. It is kept as a tap with no element, up to the 20 most recent per screen, and names no transition
- A snapshot taken within 10 seconds after a tap belongs to the screen that tap opened, when its screen view arrives in that time
- A snapshot takes a few seconds. A tap that lands before the snapshot of the previous touch is ready counts only when the next snapshot still shows the same element under it; otherwise it is kept as a tap with no element
- Screen map reads touch events from the emulator. Gestures injected by a driver or by `adb shell input tap` can bypass `getevent`. A screen signal can still establish a transition without a known tap.
- Android can omit unchanged coordinates. If capture starts between taps in the same spot, the map may miss the first taps until it has seen both axes. Tap a different point inside the same control to refresh both coordinates. Use Lab's assertions to verify the result
- A new app session id in the analytics events means the app restarted: the screen before it gets no transition to the screen after it
- When the content changes and no screen view arrives, Beholder compares the `testID` elements with the ones known for the current screen. If most are new and they match a saved screen, it enters that screen and names the tap that opened it. If they match nothing, it treats them as a dialog or sheet: its elements and taps are not added to the screen below
- Analytics names that are states of a screen, not screens, create false screens and transitions. List them in `ignore` under `[screenmap]`
- The map is built for portrait orientation
- Signal bodies larger than the capture limit of 256 KB, or sent compressed, are skipped
- Request attribution was removed: the map no longer lists the calls each screen makes. Version 1 map files are not read, so export again to get a version 2 file

If the recorder cannot reach the device, the capture keeps running and the view shows the raw `adb` error.

Taps made before the first screen view of a capture go to the saved screen whose `testID` elements match what is on screen. If none matches and no screen view arrives during the capture, taps are grouped under one provisional screen named `(no screen view)`, with no transitions, and after several taps the view shows a notice. This happens when the build sends no analytics or sends them somewhere else: point `signal_host`, `signal_path` and `type_value` in `[screenmap]` at the request that reports screen views. Without a screen view Beholder learns the app from the first tap on an element with a `testID`; taps before that are counted in the notice and not mapped. Set `app` in `[screenmap]` to map them from the start.

## Agents

The agent bridge serves the map of an app, with the steps from launch to each screen whose path is known, the absolute folder of its screenshots, and the absolute path of each screen's screenshot in `shot` (null when none was taken):

- `GET /screenmap` returns the live app, or the most recently mapped one when mapping is off
- `GET /screenmap?app=<name>` returns that app. An app with no map is a 404 that names the mapped apps
- `GET /screenmap/apps` returns `{ "apps": [...], "sessions": [...] }`: the mapped apps, newest first, and the most recent sessions

Over MCP, `beholder_screenmap` takes an optional `app` and returns the same map, and `beholder_screenmaps` lists the mapped apps and sessions. Taps made by another tool, such as Argent, are recorded like any other.

`beholder_uitree` (`GET /uitree`) reads the current UI tree of the selected target, or of `serial`. It returns one line per node that has an id, text, a content description or is clickable or scrollable, with its normalized tap point `@(x,y)`, indented by nesting. `screenshot=true` also saves a PNG of the screen and returns its path.
