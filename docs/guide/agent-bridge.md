# Agent bridge

Beholder ships a local MCP server named `beholder-mcp`. Use a client that can start a process over stdio on the same machine and under the same OS account as Beholder. Use the server that shipped with your desktop build. A newer server can list tools that an older desktop cannot execute.

## Connect a client

1. Open Beholder and go to **Settings → Agent Bridge**. Check that the bridge is active.
2. Copy the command from **Client setup** into your MCP client. The command points to the bundled executable. It takes no arguments. The executable reads the current port and token from `~/.beholder/agent.json` on each request. Keep that file private.
3. Reload the client and call `beholder_capabilities`. Check `desktop_connected`, `permissions`, `blocked`, `lab_configured`, `capture` and `mapping`. Listing tools alone only proves the executable is working.
4. Call `beholder_devices` to get an online serial and see which devices Lab is using. Pass the exact serial to `beholder_apps` to find a package. Use `beholder_focus` to check the capture target.

The bridge gives local clients access to potentially sensitive captured traffic, logs, app and device information, screenshots, Lab data and database snapshots. Only connect trusted clients. Turn the bridge off to disable this access. The permissions below apply to all clients connected to this bridge.

## Allow controls

Open **Settings → Agent Bridge**. Under **Module permissions**, expand a row to inspect its tools. Select a tool name to read its full description. The first row shows what every agent can access while the bridge is on.

Controls start locked. Use **Allowed** or **Locked** to filter permission switches. Searching for one tool narrows the list, but a switch always affects the entire module and every connected agent. Enabling **Database changes** or **Lab runs** asks for confirmation because these actions can change app data. Switch off the bridge to pause all access while retaining your choices.

Beholder saves these choices in `config.toml`. You can also edit the existing `[agent]` section directly. This example allows creating and launching emulators and controlling logcat.

```toml
[agent]
enabled = true
controls = ["emulators", "console"]
lab_runs = false
```

Beholder checks permissions on every control call. Remove a module to block subsequent calls. Operations already running can continue. Unknown names and wildcards grant nothing. Only `lab_runs = true` allows starting or stopping tests. MCP clients cannot change these permissions through the bridge.

| Module in `controls` | Additional tools and scope |
| --- | --- |
| `emulators` | `beholder_emulator_create`, `beholder_emulator_duplicate`, `beholder_emulator_launch`. Duplication copies the stopped emulator's data. |
| `capture` | `beholder_capture_start` may install the capture CA and configure a proxy. `beholder_capture_stop` checks the active serial. |
| `console` | `beholder_console_start` and `beholder_console_stop` control logcat on one device. |
| `routes` | `beholder_route_set` toggles an existing key. Disable a conflicting route before enabling another for the same host and prefix. `beholder_routes_reload` reads the configured route files again. |
| `mocks` | `beholder_mock_set` adds or replaces a mock, `beholder_mock_enable` turns one on or off and `beholder_mock_remove` removes one or all. Mocks are saved and survive a restart. A mock makes Beholder answer matching requests itself, so the app sees data that the real service did not send. See [Mocks](./routes.md#mocks). |
| `hosts` | `beholder_host_set` toggles an existing host rule in the local configuration. |
| `apks` | `beholder_apk_install` installs a regular APK file listed in the downloads folder. It can update an installed app. |
| `doctor` | `beholder_doctor` runs host or device diagnostics. Repairs stay manual. |
| `lab_edit` | `beholder_lab_create_test`, `beholder_lab_create_matrix`, `beholder_lab_set_rows`, `beholder_lab_create_suite`, `beholder_lab_save_suite`. Supply the complete list when replacing rows or suite scenarios. |
| `database` | `beholder_db_preview` and `beholder_db_apply` can change live rows on the selected device. An authorized agent can perform both steps. |

## Run a suite on several devices

Use `beholder_emulators` with `provisioning=true` to discover installed image packages, profiles and available launch slots. Pass an image's `pkg` as `image` when creating an emulator. Wait for the serial to appear online in `beholder_devices` after launch.

Set [the Lab folder](/config/#test-lab), inspect it with `beholder_lab`, then check `beholder_lab_ready` for each device and environment. With `lab_runs = true`, call `beholder_lab_run` with a shared environment and one assignment per serial.

```json
{
  "environment": "environments/qa.toml",
  "assignments": [
    { "serial": "emulator-5554", "suite": "suites/smoke.toml" },
    { "serial": "emulator-5556", "suite": "suites/smoke.toml" }
  ]
}
```

Each assignment takes exactly one of `suite`, `scenarios`, `test` or `matrix`. Only `matrix` accepts a `rows` filter. Repeating a suite distributes whole entries in turn across devices. Use explicit `scenarios` arrays for custom partitions. Environment guards stay in force. Check the environment first since its setup may clear app data.

Poll `beholder_lab_progress` while tests run. Read `beholder_lab` for full evidence. Use `beholder_lab_stop` with `{"serial":"emulator-5554"}` for one device or `{"all":true}` for every run. An empty object, blank serial or ambiguous input is rejected.

## Change a row without restarting the app

1. Call `beholder_db_pull` with `serial` and `pkg` to list databases. Include `db` to pull one. `beholder_db_snapshots` lists registered copies.
2. Use `beholder_db_schema` and `beholder_db_query` with the same target to inspect the data. The query tool accepts SELECT statements only.
3. With the `database` permission, call `beholder_db_preview` with the target and one INSERT, UPDATE or DELETE statement. For example, use `UPDATE orders SET status = 'sent' WHERE id = 7`. Preview rolls back the local transaction and returns the change count, up to 50 operation labels and a `review_id`.
4. Check the result. Call `beholder_db_apply` with the same `serial`, `pkg`, `db` and `review_id`. The review expires after five minutes. A fresh preview for this target replaces the previous one. Local edits, another pull or a changed target can invalidate the review.
5. Pull again to verify. Beholder applies the reviewed changes in a transaction on the device. Conflicting rows or schema changes abort it. The database file stays in place and the app stays open. An app that caches values may need to reload its view. The device needs SQLite and access to the app database.

## Inspect without starting a recording

Use `beholder_capture_health`, `beholder_requests`, `beholder_request`, `beholder_console`, `beholder_metrics`, `beholder_snapshots` and `beholder_snapshot` for current and saved data. `beholder_locate` searches the client's working directory with ripgrep. `beholder_to_curl` generates a command. `beholder_routes`, `beholder_mocks`, `beholder_hosts` and `beholder_apks` list existing resources.

`beholder_screenmaps`, `beholder_screenmap` and `beholder_screen_requests` read available map data. Only the user can start Screen map recording in the app. `beholder_uitree` requests a single tree and optionally a screenshot on demand.
