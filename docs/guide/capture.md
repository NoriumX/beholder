# Capturing traffic

## Start and stop

Use the **Capture** button in the command bar. The status dot turns green and pulses while capturing, and the bar shows the proxy port, request count, and failure count.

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
| **Device** | Where the request came from. Appears only when the list has requests from several devices |
| **Endpoint** | `host/path` — collapses to path only when you filter to a single domain |
| **St** | Status code, colored by class; a spinner dot while in flight |
| **Time** | Total milliseconds; amber or red when over your slow threshold |
| **Size** | Response or request body size |

Rows with errors get a red left bar. New requests flash briefly.

## Following live traffic

Toggle **follow** to keep the list pinned to the newest request. Scrolling up pauses following automatically; a floating pill shows how many new requests arrived and jumps you back.

## Filtering

- **Search box** — matches host, path, or URL; enable **Search in bodies** to also search request and response bodies
- **Devices** — with requests from several devices, choose one to see only its requests, or **All devices**. This choice is not saved between sessions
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

The WebSockets view lists connections with a live frame timeline (sent and received directions marked). Frames are virtualized, so thousands of frames stay smooth. With several devices, each connection starts with the name of its device.

::: info WebSocket close events
Android does not expose a close callback through the proxy layer, so connections may keep showing as open after they end.
:::

## If Beholder exits unexpectedly

While a capture runs, Beholder keeps a small guardian process alongside it. If Beholder is closed abnormally (a crash or a forced quit), the guardian restores the device proxy within about a second, so the app on the device keeps its network access. A normal stop or quit tells the guardian to exit without changing the device.
