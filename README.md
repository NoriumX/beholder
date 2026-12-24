# Beholder

[![Documentation](https://img.shields.io/badge/docs-vitepress-000000)](https://JavierGaMa.github.io/beholder/)

Non-invasive network traffic inspector for React Native apps on Android emulators.

**Watch your app's traffic — hands off your app's code.** No interceptors, no manifest changes, no Flipper.

![Beholder hero screenshot](docs/public/screenshot.png)

## What it does

- **HTTPS and WebSocket inspection** — bodies, headers, timing, JSON tree with click-to-copy paths, inline image previews
- **Zero changes to your app** — certificate and proxy are applied when a capture starts and reverted when it stops ([how it works](https://JavierGaMa.github.io/beholder/guide/capture))
- **Mocks** — press Mock on any request to give your app an empty list, an error, no connection or your own JSON, while everything else keeps using the real server ([mocks](https://JavierGaMa.github.io/beholder/guide/mocks))
- **Local routes** — connect a local stack or a route file from the app and send selected path prefixes to your machine without touching the app ([local routes](https://JavierGaMa.github.io/beholder/guide/routes))
- **Screen map** — screens, transitions and the endpoints each screen calls, built from your screen view analytics and optionally your React Native source ([screen map](https://JavierGaMa.github.io/beholder/guide/screen-map))
- **Metrics** — downloaded/uploaded wire bytes per session and per domain, p50/p95 latency, slowest requests, media and download breakdowns, saved snapshots to compare runs
- **SQL console** — pull any app database from the emulator and query it read-only with schema-aware autocomplete
- **Agent bridge + MCP** — a local API and an MCP server so coding agents can inspect traffic, metrics, and query databases without leaving the terminal. Device controls, Lab actions and database edits require explicit permissions
- **Emulator management** — create capture-ready emulators and repair broken ones with the built-in [Doctor](https://JavierGaMa.github.io/beholder/guide/doctor)
- **Exports and theming** — HAR, Postman, and Bruno collections; Ghostty-style [`config.toml`](https://JavierGaMa.github.io/beholder/config/) with live reload

## Install

**Homebrew** (recommended):

```bash
brew install --cask JavierGaMa/tap/beholder
```

Updates arrive via `brew upgrade --cask beholder` — or the in-app updater.

**Direct download**: get the latest DMG from [the public tap](https://github.com/JavierGaMa/homebrew-tap#macos) — macOS blocks the first launch of the unsigned download (right-click > Open).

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
