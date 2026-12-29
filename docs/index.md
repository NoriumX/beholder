# Beholder docs

Beholder shows what a React Native app sends over the network, from an Android emulator or phone, without changes to its code. New here? Start with [Getting started](./guide/getting-started.md).

## Start

- [Getting started](./guide/getting-started.md): install Beholder and capture your first requests.
- [Capturing traffic](./guide/capture.md): what happens when you press Capture, and how to filter what you see.
- [Troubleshooting](./troubleshooting.md): empty lists, certificates, proxies and emulators that do not cooperate.

## Traffic

- [Metrics](./guide/metrics.md): response times, memory, CPU, frames and what each screen costs.
- [Mocks](./guide/mocks.md): answer a request with an error, an empty list or your own JSON.
- [Local routes](./guide/routes.md): send some paths to a stack on your machine.
- [Databases](./guide/databases.md): query the app's databases.
- [Exports](./guide/exports.md): HAR, Postman and Bruno.

## Devices

- [Emulator management](./guide/emulators.md): create, open and duplicate emulators ready to capture.
- [Physical devices](./guide/physical-devices.md): capture from an Android phone.
- [Doctor](./guide/doctor.md): find and repair what is missing.

## Testing

- [Screen map](./guide/screen-map.md): the screens of your app, how you reach them and what they request.
- [Lab](./guide/lab.md): run repeatable tests and see their requests.
- [Action catalog](./guide/lab-catalog.md): describe scenarios and check their results.
- [Release verification](./guide/lab-verification.md) covers paired drafts, CI reports and mobile checks.
- [Lab validation](./guide/lab-validation.md): what has been tried so far, with its evidence.
- [Lab roadmap](./guide/lab-roadmap.md): what is done and what is next.

## Reference

- [Configuration](./config/index.md): every option in `config.toml`.
- [Agent bridge](./guide/agent-bridge.md): the local API and the MCP server for coding agents.
- [Development](./development.md): build Beholder and work on it.
