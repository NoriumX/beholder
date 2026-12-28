# Capturing traffic

## Choose a device

Each connected device has a tab at the top of the window. The view below shows the chosen device, and a blue dot marks the ones being captured. Press the arrow keys to move between tabs.

| Views | Tabs |
| --- | --- |
| Requests, WebSockets, Metrics | One per device, plus **All** when there are several |
| APKs, Databases, Console, UI tree | One per device |
| The rest | None, because they cover every device. The bar shows how many are capturing |

Use **+** to open a stopped emulator, create one or set up the chosen phone. When nothing is being captured, the emulator you open is chosen and its capture starts once it boots. When another device is being captured, the new one only gets a tab, and you decide whether to capture it too. A connected phone without a tab appears there with the reason, for example a USB debugging prompt you have not accepted.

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
| **Endpoint** | Host, path and query string. Filtering to one domain hides the host. |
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

Click a request to see its full URL. Drag to select any part of the text, or use the copy button beside the URL to copy it exactly as captured.

- **Request** shows decoded query parameters, the request body and request headers. Repeated and empty parameters stay in order.
- **Response** shows the response body and headers.
- **Cookies** lists values from the `cookie` and `set-cookie` headers.
- **Timing** shows TTFB, download time and total duration.

Collapse a section to reach the next one. In a field row, use the copy button for the value or the menu for the name or the full pair.

Use **Tree** for JSON, **Form** for URL-encoded fields or **Raw** for the captured text. Hover over a JSON row to copy its path, such as `user.addresses[0].city`. The copy button next to the body copies the original captured text in any view. A truncation warning means only the beginning was captured. The size shows the total body size.

## WebSockets

The WebSockets view lists connections with a live frame timeline (sent and received directions marked). Frames are virtualized, so thousands of frames stay smooth. Under **All**, each connection starts with the name of its device.

> [!NOTE]
> **WebSocket close events.** Android does not expose a close callback through the proxy layer, so connections may keep showing as open after they end.

## If Beholder exits unexpectedly

While a capture runs, Beholder keeps a small guardian process alongside it. If Beholder is closed abnormally (a crash or a forced quit), the guardian restores the device proxy within about a second, so the app on the device keeps its network access. A normal stop or quit tells the guardian to exit without changing the device.
