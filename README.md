# Beholder

[Download](https://apps.noriumx.org/#beholder) · [Documentation](https://apps.noriumx.org/beholder/docs/)

Non-invasive network traffic inspector for React Native apps on Android emulators.

**Watch your app's traffic — hands off your app's code.** No interceptors, no manifest changes, no Flipper.

![Beholder showing the screen map of an app](https://apps.noriumx.org/beholder-screen-map.png)

## What it does

- **HTTPS and WebSocket inspection** — bodies, headers, timing, JSON tree with click-to-copy paths, inline image previews
- **Zero changes to your app** — certificate and proxy are applied when a capture starts and reverted when it stops ([how it works](https://apps.noriumx.org/beholder/docs/guide/capture/))
- **Mocks** — press Mock on any request to give your app an empty list, an error, no connection or your own JSON, while everything else keeps using the real server ([mocks](https://apps.noriumx.org/beholder/docs/guide/mocks/))
- **Local routes** — connect a local stack or a route file from the app and send selected path prefixes to your machine without touching the app ([local routes](https://apps.noriumx.org/beholder/docs/guide/routes/))
- **Screen map** — screens, transitions and the endpoints each screen calls, built from your screen view analytics and optionally your React Native source ([screen map](https://apps.noriumx.org/beholder/docs/guide/screen-map/))
- **Metrics** — response times, memory, CPU by thread, late frames, app start, crashes and the cost of each screen on one timeline, with the calls worth fixing and saved snapshots to compare runs ([metrics](https://apps.noriumx.org/beholder/docs/guide/metrics/))
- **SQL console** — pull any app database from the emulator and query it read-only with schema-aware autocomplete
- **Agent bridge + MCP** — a local API and an MCP server so coding agents can inspect traffic, metrics, and query databases without leaving the terminal. Device controls, Lab actions and database edits require explicit permissions
- **Emulator management** — create capture-ready emulators and repair broken ones with the built-in [Doctor](https://apps.noriumx.org/beholder/docs/guide/doctor/)
- **Exports and theming** — HAR, Postman, and Bruno collections; Ghostty-style [`config.toml`](https://apps.noriumx.org/beholder/docs/config/) with live reload

## Install

**Homebrew** (recommended):

```bash
brew install --cask NoriumX/tap/beholder
```

Updates arrive via `brew upgrade --cask beholder` — or the in-app updater.

**Direct download**: get the latest DMG from [apps.noriumx.org](https://apps.noriumx.org/#beholder) — macOS blocks the first launch of the unsigned download (right-click > Open).

**Build from source**: see [CONTRIBUTING.md](CONTRIBUTING.md).

## Quick start

1. Pick your emulator in the tabs at the top, or open one with **+**
2. Press **Capture**
3. Open your React Native app on the emulator — traffic appears in real time

## Coding agents

Beholder ships a local stdio server, `beholder-mcp`. Call `beholder_capabilities` to check permissions and `beholder_devices` to choose a target. Agents can inspect traffic, logs, metrics, Lab runs and database snapshots. Grant individual controls under `[agent]` in `config.toml`. Screen map recording stays manual.

See the [agent bridge guide](docs/guide/agent-bridge.md) for setup, parallel runs and reviewed changes to live database rows.

## Requirements

- macOS (Apple Silicon and Intel builds available)
- Android Studio with platform-tools and a **Google APIs** emulator image (Google Play images refuse `adb root`)

## License

[MIT](LICENSE) © The Beholder Authors
