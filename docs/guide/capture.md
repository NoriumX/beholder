# Capturing traffic

## Start and stop

Use the **Capture** button in the command bar. The status dot turns green and pulses while capturing, and the bar shows the proxy port, request count, and failure count.

Behind the scenes, starting a capture:

1. Runs `adb root` on the target emulator. On a phone it uses `adb root` or `su` when available, and skips the system certificate otherwise
2. Installs the Beholder CA as a system certificate — through a tmpfs mount bound over the Conscrypt apex on Android 14+, with correct SELinux contexts and zygote propagation
3. Starts a local MITM proxy on a random port
4. Saves the current global proxy and sets it to `10.0.2.2:<port>`

Stopping the capture restores the saved proxy. Phones use a different transport, described in [Physical devices](./physical-devices.md).

## The request list

| Column | Meaning |
| --- | --- |
| **Method** | Color-coded HTTP method |
| **Endpoint** | Host, path and query string. Filtering to one domain hides the host. |
| **St** | Status code, colored by class; a spinner dot while in flight |
| **Time** | Total milliseconds; amber or red when over your slow threshold |
| **Size** | Response or request body size |

Rows with errors get a red left bar. New requests flash briefly.

## Following live traffic

Toggle **follow** to keep the list pinned to the newest request. Scrolling up pauses following automatically; a floating pill shows how many new requests arrived and jumps you back.

## Filtering

- **Search box** — matches host, path, or URL; enable **Search in bodies** to also search request and response bodies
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

The WebSockets view lists connections with a live frame timeline (sent and received directions marked). Frames are virtualized, so thousands of frames stay smooth.

::: info WebSocket close events
Android does not expose a close callback through the proxy layer, so connections may keep showing as open after they end.
:::

## If Beholder exits unexpectedly

While a capture runs, Beholder keeps a small guardian process alongside it. If Beholder is closed abnormally (a crash or a forced quit), the guardian restores the device proxy within about a second, so the app on the device keeps its network access. A normal stop or quit tells the guardian to exit without changing the device.
