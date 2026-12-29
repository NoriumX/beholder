# Metrics

Metrics measures the capture session: how fast the network answers, what the app costs the phone and how long each screen takes to load. Start a device capture and open **Metrics**. The numbers refresh every two seconds and need no change in the app.

## Read the page

- **Everything**, **Speed**, **App**, **Network** and **Screens** choose which cards you see.
- Move the pointer over any chart. Every chart marks the same moment and its card shows the value at that time.
- The strip at the top shows the screens you visited. Select one to measure only that visit. In the **Screens** table, select a name to measure all its visits.
- With several devices captured, choose one in the top bar to see its app and screens. **All** adds up their network.

The slowest endpoints and the findings open the request behind them while it is still in the request list.

## Where the numbers come from

| Reading | Source |
|---|---|
| Network | Every captured request. Long-lived connections such as WebSockets and event streams stay out of the response times |
| Memory | `Pss` of the main process, the share of memory that belongs to it. Phones allow it only for debug builds. For other builds the card shows resident memory, which includes pages shared with other apps, and says so |
| CPU | Time each thread ran, as a percentage of one core. An app that uses two cores in full reads 200% |
| Late frames | Android's own count in `dumpsys gfxinfo` of frames that missed their deadline. A moment or screen with fewer than 30 frames shows no percentage |
| App start | The time Android logs when the first screen draws. It is cold when Android created the process for it |
| Crashes, not responding, JS errors | The device log, from the moment the capture starts |
| Screens | The screen views your app sends to its analytics, with the same rule as the [screen map](./screen-map.md#how-screens-are-detected). Mapping does not have to be on |

App readings come from `adb` every 2.5 seconds. A slow emulator can take longer to answer, so a short spike may fall between two readings. Beholder reads the app you chose for the capture. Without one it reads the installed app in front, and keeps reading it while you visit the home screen. Devices running a Lab test are not read, so the readings do not affect the test.

Set `sample_device = false` under [`[metrics]`](../config/index.md#metrics) to stop reading the app.

**Loaded in** runs from the screen opening until its requests are quiet for 0.7 seconds. It leaves out analytics and polling. It measures the network work of the screen, not when the last pixel was drawn.

## Worth fixing

Each finding names the endpoint, the evidence and a way to fix it. The size is what the app downloaded without need.

| Finding | Appears when |
|---|---|
| Requested several times at once | Identical GET requests were in flight together, three times or more |
| Polled | The same request repeats at a steady rhythm |
| Downloads again | The same URL returned the same body again. The title says when its cache headers allowed keeping it |
| Called once per item | Eight or more calls to one endpoint start together, each for a different item |
| Sent without compression | Text answers have no `Content-Encoding`. Its size is an estimate, marked with `~` |
| Fails | An endpoint failed three times or more |

## Compare two sessions

Select **Save snapshot**, change something, capture again and open **Compare sessions**. It shows what changed in traffic, response time and domains. When both sessions read the same app it also compares memory, CPU, late frames and the cold start.

## Limits

Beholder measures the latest 20,000 requests of a session. Totals such as downloaded bytes in a snapshot cover all of it. **Clear Requests** in the command palette starts the measurements again.

Function-level profiling is out of scope. Use the Android Studio or React Native profiler once you know which screen to look at.

## From a coding agent

`beholder_metrics` returns the same report. See the [agent bridge](./agent-bridge.md#measure-the-app).
