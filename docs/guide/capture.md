# Capturing traffic

## Choose a device

Each connected device has a tab at the top of the window. The view below shows the chosen device, and a blue dot marks the ones being captured. Press the arrow keys to move between tabs.

| Views | Tabs |
| --- | --- |
| Requests, WebSockets, Metrics | One per device, plus **All** when there are several |
| APKs, Databases, Console, UI tree | One per device |
| The rest | None, because they cover every device. The bar shows how many are capturing |

Use **+** to open a stopped emulator, create one or set up the chosen phone. A connected phone without a tab appears there with the reason, for example a USB debugging prompt you have not accepted.

## Start and stop

Select **Capture** next to the tabs. It turns into the elapsed time with a stop button. The pulse icon on the right shows the health of that capture, its ports and **Restart capture**.

While a Lab test uses a device, its tab names the test and the bar shows **Testing**. Stop it from Lab.

Behind the scenes, starting a capture:

1. Runs `adb root` on the target emulator. On a phone it uses `adb root` or `su` when available, and skips the system certificate otherwise
2. Installs the Beholder CA as a system certificate — through a tmpfs mount bound over the Conscrypt apex on Android 14+, with correct SELinux contexts and zygote propagation
3. Starts a local MITM proxy on a random port
4. Saves the current global proxy and sets it to `10.0.2.2:<port>`

You can capture several devices at the same time. Each one starts and stops on its own, and its requests carry its name.

Stopping a capture restores the saved proxy of that device. Phones use a different transport, described in [Physical devices](./physical-devices.md).

## The request list

| Column | Meaning |
| --- | --- |
| **Method** | Color-coded HTTP method |
| **Device** | Where the request came from. Appears only under **All** |
| **Endpoint** | `host/path` — collapses to path only when you filter to a single domain |
| **St** | Status code, colored by class; a spinner dot while in flight |
| **Time** | Total milliseconds; amber or red when over your slow threshold |
| **Size** | Response or request body size |

Rows with errors get a red left bar. New requests flash briefly.

## Following live traffic

Toggle **follow** to keep the list pinned to the newest request. Scrolling up pauses following automatically; a floating pill shows how many new requests arrived and jumps you back.

## Filtering

- **Search box** — matches host, path, or URL; enable **Search in bodies** to also search request and response bodies
- **Devices** — choose a tab to see only the requests of that device, or **All**
- **Quick filter** — All, Errors (4xx/5xx/errors) or Slow (over your threshold)
- **Filters panel** — status, method, local routes, and a domain list: click a domain to show only it, again to hide it, once more to reset
- **Active filters** — every applied filter appears below the search box; click one to remove it, or **Clear all**
- Filters persist between sessions

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `↑` / `↓` | Move selection through requests |
| `⌘F` / `Ctrl+F` | Focus the filter box |
| `Esc` | Close the detail pane |

## Right-click actions

Right-click any request for: Copy URL, Copy as cURL, Copy response body, Copy request body.

## The detail pane

Click a request to open it. Tabs:

- **Headers** — collapsible request/response sections; click a name to copy the key, a value to copy the value, or use the per-row menu for `name: value`
- **Cookies** — parsed from `cookie` and `set-cookie` headers
- **Body** — JSON bodies render as a collapsible tree; click any key to copy its JSON path (`user.addresses[0].city`). The **Copy** menu in the header copies the request as cURL, its URL, or either body
- **Timing** — TTFB, download, and total with slow highlighting

## WebSockets

The WebSockets view lists connections with a live frame timeline (sent and received directions marked). Frames are virtualized, so thousands of frames stay smooth. Under **All**, each connection starts with the name of its device.

::: info WebSocket close events
Android does not expose a close callback through the proxy layer, so connections may keep showing as open after they end.
:::

## If Beholder exits unexpectedly

While a capture runs, Beholder keeps a small guardian process alongside it. If Beholder is closed abnormally (a crash or a forced quit), the guardian restores the device proxy within about a second, so the app on the device keeps its network access. A normal stop or quit tells the guardian to exit without changing the device.
