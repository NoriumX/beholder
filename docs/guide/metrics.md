# Metrics

Start a capture, use the app and open **Metrics**. Readings refresh every two seconds. Choose one device for app and screen data. **All** combines network traffic across devices.

## Read a capture

| View | What to look for |
|---|---|
| Overview | Failed requests, response times, traffic and the slowest screens. Select a row for evidence in the inspector. |
| Performance | Memory, CPU, late frames, startup and stability. Select CPU to see thread usage. |
| Network | Slow endpoints, response times, failures, time spent waiting and downloading, hosts and file types. |
| Assets & Cache | Inspect the heaviest GET resources, image dimensions, repeated bytes and HTTP cache policies. |
| Issues | Errors first, then warnings and opportunities to reduce traffic. Select a finding for the evidence and a suggested next step. |
| Compare | Differences between two saved captures or a saved capture and the current session. |

**95% within** is the time by which 95% of timed requests finished. **Median** is the midpoint. The endpoint range spans the 50th to the 99th percentile, with a dot at the 95th. **Open slowest request** and **Open request** are available while the request remains in the request list.

Choose a signal above the timeline and move the pointer across it to read a moment. **Peak interval** is the largest plotted value. Each interval combines nearby readings, so it can differ from a single sample. **Requests over time** shows request density by time and duration.

Select a screen segment to inspect one visit. **Screen map** opens a temporary graph of this session. Select a node for load time, traffic, failures and available app readings. **View in Metrics** filters Network to all visits to that screen. The shaded part of the timeline is outside the selection. Select **Whole session** to remove the filter.

The filter applies to network and app readings. Screen rankings, audits of repeated traffic and memory growth use the whole session. Open **Compare** to return to session scope.

## Where the numbers come from

| Reading | Source |
|---|---|
| Network | Every captured request. Long-lived connections such as WebSockets and event streams stay out of the response times |
| Memory | `Pss` of the main process, the share of memory that belongs to it. Phones allow it only for debug builds. Other builds report resident memory, which includes shared pages |
| CPU | Time each thread ran, as a percentage of one core. An app that uses two cores in full reads 200% |
| Late frames | Android's own count in `dumpsys gfxinfo` of frames that missed their deadline. A moment or screen with fewer than 30 frames shows no percentage |
| App start | The time Android logs when the first screen draws. It is cold when Android created the process for it |
| Crashes, not responding, JS errors | The device log, from the moment the capture starts |
| Screens | The screen views your app sends to its analytics, with the same rule as the [screen map](./screen-map.md#how-screens-are-detected). Mapping does not have to be on |

App readings come from `adb` every 2.5 seconds. A slow emulator can take longer to answer, so a short spike may fall between two readings. Beholder reads the app you chose for the capture. Without one it reads the installed app in front, and keeps reading it while you visit the home screen. Devices running a Lab test are not read, so the readings do not affect the test.

Without a device clock sample, Metrics shifts an analytics batch back when its last event leads the arrival time by up to ten seconds. This keeps the spacing between events and prevents a small clock difference from hiding the final screen.

Set `sample_device = false` under [`[metrics]`](../config/index.md#metrics) to stop reading the app.

**Load time** runs from the screen opening until its requests are quiet for 0.7 seconds. It leaves out analytics and polling. It measures the network work of the screen, not when the last pixel was drawn.

## Assets & Cache

The list groups completed GET responses by device and full URL. It hides the query and folds identifiers in the displayed path. **Open request** selects the largest transfer still represented by the row. Previews use the image bytes retained on this machine. A partial capture may still have enough header data to show dimensions. The large image warning starts at 500 KiB per response. Verify the dimensions needed by the view before resizing.

**GETs with max-age** counts 200 responses with a positive max-age and without no-store or no-cache. **No policy** counts resources without a cache directive, expiration or validator. A 304 is a revalidation. A local memory or disk hit never reaches the proxy, so these counts cannot measure the local hit rate.

**Repeated downloads** sums later complete, identical, non-overlapping 200 responses for the same URL and device, excluding no-store. It measures potential savings. A response can still require validation or vary by caller. The Issues audit applies additional volume thresholds.

## Issues

Select a failed request to inspect the original attempt. **Recovered** means the next matching GET on that device started within five seconds after the failed request finished and returned a 2xx response. **View retry** opens that response. This is inferred from traffic. A later manual request can look like a retry.

Beholder flags crashes, unresponsive periods, JavaScript errors and failed requests. It also flags a 95th percentile above your slow request threshold and memory growth above 3 MB per minute. Reproduce a warning before drawing conclusions about its cause.

The traffic audit checks the following patterns.

| Finding | Appears when |
|---|---|
| Requested several times at once | Identical GET requests were in flight together, three times or more |
| Polled | The same request repeats at a steady rhythm |
| Downloads again | The same URL returned the same body again. The title says when its cache headers allowed keeping it |
| Called once per item | Eight or more calls to one endpoint start together, each for a different item |
| Sent without compression | Text answers have no `Content-Encoding`. Its size is an estimate, marked with `~` |
| Fails | An endpoint failed three times or more |

## Compare two sessions

Select **Save session**, choose **Set baseline** in Compare, then capture the same flow again. The saved summary includes version and build for an identified clean installation. The saved summary contains resource totals without image data. Older sessions may lack these totals.

Overview checks the selected compatible baseline or the most recent compatible saved session. Automatic comparisons skip partial captures and the same recording. They require the same app, or overlapping hosts when neither session has app identity. A warning is a prompt to compare the same steps and conditions.

Any increase in failed requests is flagged. Other warnings require at least 20% growth and a minimum difference. The minimums are 50 ms for p95, 25 ms for median and first byte, 100 ms for startup, 100 KiB for download, upload or image traffic, 20 KiB for repeated bytes, one large image or resource missing a policy, 5 MiB for peak memory, five percentage points for CPU and two for late frames.

Open **Compare** to inspect the measurements. **Change** subtracts **Before** from **After**. CPU and late frame differences use percentage points (pp). When both sessions read the same app it also compares memory, CPU, late frames and the cold start.

## Limits

Beholder measures the latest 20,000 requests of a session. Totals such as downloaded bytes in a saved session cover all of it. **Clear Requests** in the command palette starts the measurements again.

Function-level profiling is out of scope. Use the Android Studio or React Native profiler once you know which screen to look at.

## From a coding agent

Use `beholder_insights` for a prioritized overview, `beholder_assets` for image and cache evidence, `beholder_session_map` for the current graph and `beholder_compare` for saved comparisons. `beholder_metrics` returns the full report. See the [agent bridge](./agent-bridge.md#measure-the-app) for filters and session permissions.
