# Configuration

Beholder uses a single `config.toml` — Ghostty-style. Edit it in any editor, save, and the app applies changes **live**. No restarts.

```
~/Library/Application Support/dev.beholder.app/config.toml
```

Open it from **Settings → config.toml → Reveal**.

## Reference

```toml
# Beholder UI configuration
# Edit and save - changes apply live.

theme = "system"           # system | dark | light
accent = "blue"             # neutral | blue | purple | pink | orange | green
tint = "none"               # none | blue | purple | pink | green | orange
ui-font-size = 13           # px, general UI text
mono-font-size = 12         # px, requests and payloads
row-height = 34             # px, request list rows
mono-font-family = ""       # e.g. "JetBrains Mono"

[colors]                    # optional overrides, empty = mode value
# bg = "#000000"
# surface = "#0d0d0d"
# surface-2 = "#1d1d1b"
# line = "#3b3b37"
# text = "#ffffff"
# muted = "#a3a29b"
# accent = "#c6fd00"
# ok = "#89d185"
# warn = "#ffcc00"
# danger = "#f44747"
```

## Local routes

```toml
[routes]
files = []                  # absolute paths of route files
```

The **Routes** view can edit this list for you with **Connect services**, **Choose file…** and **Remove**. See [Local routes](../guide/routes.md) for the connect flow and the route file format.

## Shared environment

```toml
[share]
link = "http://192.168.0.217:11900/<64 lowercase hex characters>"
country = "mx"
enabled = true
device_key = "<64 lowercase hex characters>"
```

| Key | Meaning |
| --- | --- |
| `link` | Share link of the environment you joined, on the local network or `https://<name>.trycloudflare.com/<token>`. Empty or missing means not joined |
| `device_key` | Random key that identifies this device to a share. Created on first use. Never shown, never logged; keep it private and do not copy it between machines |
| `country` | Country of the environment to use, `mx` or `br`. Missing means the first one the environment lists |
| `enabled` | `true` (default) sends requests to the services of the environment; `false` keeps the environment joined but sends nothing to it |

Only one environment can be joined. **From a teammate** in **Connect services**, the switch and **Leave** in the **Routes** view write this section, and edits made by hand apply live. The link is the credential of the environment: Beholder never logs it or shows more than a masked form, so keep `config.toml` private while you are joined. An invalid link is reported in the Routes view and ignored. See [Join a shared environment](../guide/routes.md#join-a-shared-environment).

## Ignoring and blocking hosts

Some traffic cannot or should not be intercepted: sign-in pages opened in a browser tab, SDKs that pin their certificate, or services you do not want to depend on Beholder during a test run. Two settings under `[proxy]` control this, and both apply live to new connections while a capture is running, so you do not need to stop the capture or the emulator.

```toml
[proxy]
tls_bypass_hosts = ["www.google.com", "connectivitycheck.gstatic.com", "play.googleapis.com"]

[[proxy.rules]]
host = "*.b2clogin.com"
action = "skip"
enabled = true

[[proxy.rules]]
host = "telemetry.example.com"
action = "block"
enabled = true
```

- `tls_bypass_hosts`: always-on list of hosts that are relayed untouched. The app sees the real certificate and works as if Beholder were not there; the traffic is not recorded. These hosts are not counted.
- `[[proxy.rules]]`: one block per host rule, empty by default. `host` is an exact host or a wildcard, `action` is `"skip"` or `"block"`, and `enabled` defaults to `true`. Any other `action` is a configuration error.
- `skip`: behaves like `tls_bypass_hosts`: the connection is relayed untouched and not recorded.
- `block`: the connection is refused with `403` and never leaves your machine.
- A blocked host wins over a skipped one. A disabled rule has no effect, and the host is captured as usual.

Hosts are exact names or `*.example.com` wildcards, compared case-insensitively. A wildcard matches subdomains only, not `example.com` itself. A connection that is already open keeps the rule it started with; the app picks up a new rule on its next connection.

While a capture runs, Beholder counts how many connections each rule skipped or blocked since the capture started. It also reports hosts that look like they reject the Beholder certificate: at least two intercepted tunnels, no decrypted request, and the last tunnel at least 2 seconds old. Hosts that already have an enabled rule are not reported. This is a heuristic, so treat the list as a hint.

## Screen map

```toml
[screenmap]
app = ""                    # name of the saved map, empty = focused app
# project = "/path/to/app"  # React Native project read for declared screens
taps = true                 # record taps and UI snapshots over adb, false = off
ignore = []                 # screen view names to skip, for example ["CartEmpty"]
signal_host = "api2.amplitude.com"
signal_path = "/2/httpapi"
events = "events"           # dotted path to the array of events
type_field = "event_type"
type_value = "screen_viewed"
name_field = "event_properties.title"
time_field = "time"         # epoch milliseconds
session_field = "session_id" # app session id; a new value means the app restarted
```

Select **Start mapping** for each capture. These options only configure the recorder when you start it. See [Screen map](../guide/screen-map.md).

- `app`: the name the map is saved under. Empty uses the app that is focused during the capture
- `taps`: while a capture runs, Beholder reads touches and UI snapshots over `adb` to record which element you tapped. Set it to `false` to stop the recorder
- `ignore`: screen view names that are not screens, such as a cart state reported with the same event. They create no screen and no transition. Names already in a saved map stay until you reset it

## Metrics

```toml
[metrics]
sample_device = true
```

`sample_device` reads the memory, CPU, frames and errors of the captured app over `adb` for the [Metrics](../guide/metrics.md) view. Set it to `false` to stop those reads. It applies live, and network metrics keep working.

## Android Emulator graphics

```toml
[emulator]
gpu = "host"
```

Leave `gpu` unset to keep each AVD's settings. Set it to `"auto"` for automatic selection, `"host"` for the computer's graphics drivers, or `"software"` for the emulator's software renderer. The choice applies to the next launch from Beholder, including temporary Lab runs. It does not change a running emulator or rewrite its profile. If graphics are incorrect or an emulator fails to start, switch back to automatic selection.

This controls drawing. CPU virtualization uses the system hypervisor. Check availability with `emulator -accel-check`. See [Android Emulator hardware acceleration](https://developer.android.com/studio/run/emulator-acceleration).

## Agent bridge

```toml
[agent]
enabled = true
controls = []
lab_runs = false
```

The [agent bridge guide](../guide/agent-bridge.md) lists the available controls and how to connect an MCP client. By default, clients can inspect data. Each module needs an explicit grant for controls. Setting `lab_runs = true` allows running and stopping tests independently of Lab editing.

## Test lab

```toml
[lab]
dir = "~/path/to/lab"       # folder with your Argent e2e tests, their data, environments and suites
```

Use **Lab → Library → Catalog overview → Customize** to choose panels. Beholder writes the hidden ones to `hidden_panels` in `[lab]`. For example, `hidden_panels = ["setup", "tools"]` keeps saved scenarios and agent review visible. The supported names are `scenarios`, `setup`, `agent` and `tools`. **Reset** shows all four. This preference only changes Start.

The section is optional. The lab is a folder you keep outside Beholder, usually a private repository, so app data stays out of Beholder. Agents read it with `beholder_lab`. They can also start and stop runs, with `beholder_lab_run` and `beholder_lab_stop`, once you set `lab_runs = true` under `[agent]`; it is off by default, and an agent can never let through a request that the environment blocks.


- `catalog/*.toml` defines [reusable actions and scenarios](../guide/lab-catalog.md) for an Android app
- `.argent/e2e/**/*.yaml`: Argent e2e tests
- `matrices/*.toml`: the variants of a test. Each names a `test`, an `app`, an optional `prerequisite`, and `[[rows]]`, one variant per run, with a `name` and the `vars` passed as `argent e2e run <test> --var NAME=value`. The `test` can also be a suite folder (see `suites/*.toml` below): each variant runs the whole folder in order with its `vars`, and its report joins the reports of the folder's tests. The Lab shows the variants of a test on its page as Variants: a table of what each one changes, and a form for the one you pick. A value a variant does not set uses the test's default
- A value in `vars` is fixed (`client = "C-1024"`) or live: a rule that Beholder resolves right before the run, after the environment has prepared and signed in the app. `{ live = "client with debt", db = "app.db", sql = "select id from clients where debt > 0 limit 1" }` pulls a fresh copy of the app database and takes the first cell of the query; `{ live = "first customer", request = "/v1/customers", pick = "items.0.id" }` reads the newest captured response of that path. `live` is the name the Lab shows. Live rules are written by you or your agent after looking at the data with `beholder_db_pull`, `beholder_db_query` and `beholder_requests`; a rule that finds nothing fails that variant with the reason. The run's report keeps the value it used
- On a test's page, Values lists everything the test types, picks and checks; click one to see its steps. Vary turns a fixed text into a value each variant can change: every step that uses that text reads <code v-pre>{{var:NAME}}</code> instead, and the text becomes the test's default
- `environments/*.toml`: environments. An environment is where a run happens and the only place that prepares the app: the app, version, country, role, test account, routes and protection (`[guard]`). It does not list tests; you pick it in Run in, on the header of a test or a suite, and it applies to everything you run except the suites that name their own. A variant's `vars` win over environment `vars`. An old `[run]` table in a variants file is no longer read; the Lab lists such files until you move those settings to an environment
- `profiles/*.toml`: who uses the app. `[vars]` fills the values of the tests, `role` describes the user, `avd` is the emulator it runs on and `sign_in` the test that signs it in. What a profile sets wins over the environment. A profile without `avd` uses the one of the environment
- `plans/*.toml`: saved combinations. `tests`, `environments` and `profiles` list the files that [Lab](../guide/lab.md) runs together
- The sign-in test runs before the first test and again after every data clear. If it fails, the test that was waiting for it is marked **Blocked**, and its report shows the steps, pictures and reason of the sign-in. With `wait_updates = true`, Lab opens the app after clearing its data and reads the CodePush update check from captured traffic. It continues immediately when the app is current. If an update is offered, Lab waits for deployment and restart and stops setup if the update takes over two minutes. It allows 30 seconds for a missing check or an unreadable response. The wait happens once per run and again only after the app is installed or its data is cleared. A permission that cannot be granted is reported as a warning instead of stopping the run
- `suites/*.toml`: suites, tests run in order: `scenarios = ["matrices/cart.toml", ".argent/e2e/orders/create.yaml"]`. An entry under `matrices/` runs all the variants of its test; a test entry runs once. Add `environment = "qa-mx"` to select `environments/qa-mx.toml` by default. Lab refuses conflicting overrides for suites that name an environment with routes, mocks, active request guards or local isolation. The environment's sign-in is skipped when it appears in the suite, because it already runs before each test
- A suite entry can also be an Argent suite folder, one that holds a `suite.config.yaml` (`scenarios = [".argent/e2e/orders"]`). It expands to the tests of its `tests:` list in that order, or to its test files in name order when the list is missing. Its tests share one app session: the data is cleared and the permissions are granted only before the first. Each test runs in order; after a failure the rest of that folder is skipped, and reported as skipped, unless `continueOnFailure: true` is set in the folder's `suite.config.yaml`
- One Lab run can run per device at the same time, so a team can shard a suite across emulators. Starting a run on a device that already has one fails and names the serial. In Lab, open a suite and select one or more devices in **Devices**. Assign the same suite to several devices to split it between them. The split uses how long each entry took the last time, or its number of steps when it never ran, and a suite folder or a matrix always stays whole on one device. An MCP client calls `beholder_lab_run` with a shared `environment` and an `assignments` array. Each assignment has a serial and one of suite, scenarios, matrix or test. MCP distributes repeated suites in round-robin order. Beholder validates every assignment before starting the runs. A run with no device keeps the single default slot and cannot overlap with others. Capture is per device: each run that needs capture gets its own proxy port, device proxy setting, request guard and update-check reading, and its requests are tagged with the device serial (`beholder_requests` takes an optional `serial`). Runs that turn on routes may overlap only when they request the same routes; the routes are restored when the last of them ends, and a different set is rejected with a message naming the routes in use. Runs on a clean emulator and catalog runs stay exclusive. While a Lab run captures a device, starting, stopping or restarting capture from the capture controls is refused. Stop one run from its row or all of them with Stop all. `beholder_lab` lists every active run under `runs` with its serial
- Lab stores the test account in `.argent/secrets.env` as `NAME=value` lines and adds that file to the lab's `.gitignore`. In Setup or the environment, open **Test account** and save the user ID and password separately. **Saved** means a value is available locally. Run the sign-in test to verify it. A key name starts with an uppercase letter or underscore and can also contain digits after the first character. If an older environment used a numeric ID as a key, save both fields and choose **Unlink unsupported names** to finish setup. Unlinking keeps the original stored value on disk. Tests type values with <code v-pre>{{secret:NAME}}</code>. Beholder reports only which keys are set.

```toml
app = "com.example.app"
apk = "/path/to/app-qa.apk"
avd = "Pixel_9"
role = "preseller"
vars = { country = "MX" }
sign_in = ".argent/e2e/app/sign-in.yaml"
clear_data = true
grant = ["android.permission.ACCESS_FINE_LOCATION", "android.permission.CAMERA"]
sync_clock = true
quiet_device = true
checkpoint = true
capture = true
secrets = ["APP_MX_USER", "APP_MX_PASSWORD"]
routes = ["orders"]
mocks = "No stock"

[guard]
allow_writes = false

[[guard.requests]]
method = "POST"
path = "/orders/*"
```

Each run boots `avd` unless the chosen device already runs it or a copy of it made with Duplicate in the Emulators view (`<avd>_2`, `<avd>_3`, ...), installs `apk`, syncs the device clock when it drifts more than a minute, turns off the system animations and the keyboard's stylus tutorial with `quiet_device` (the device gets its own settings back when the run ends), and starts a capture when `capture` is on or a protection rule applies. Then, before each test, each variant and each suite folder, it clears the app data, grants each permission in `grant`, runs the `sign_in` test, looks up live values and finally runs the test. Each step of the report lists the requests the app sent while it ran, with their status. A failing phase stops the run with the raw `adb` or `argent` output.

With `checkpoint`, the first test of a suite folder prepares the rest: when it passes, Beholder saves the emulator's state, and goes back to it (about 2 seconds) before each of the other tests. Those tests need no cleanup steps, and a failed one cannot affect the next. Going back restarts Argent's connection to the screen, so Beholder waits until Argent can read the screen again (30 seconds at most) before the test starts, and a test that fails because Argent lost the screen mid-run runs once more from the starting point, with a warning that names the first failure. If the first test fails, the rest of the folder is skipped. A test you run on its own runs the first test of its folder before it. It works on emulators only, takes about the emulator's RAM size on disk during the run, and is deleted when the run ends. Leave it off for a folder whose tests depend on what the previous one left.

`name` is the title Lab shows for an environment or a profile. Without it, the title comes from the file name. Suites, plans and results refer to the file, so changing `name` does not affect them.

`routes` lists the ids of [local routes](../guide/routes.md) to turn on during a Lab run; Beholder restores their previous state when the run ends. If an id is not in your route files, Beholder reads the files again and, if it is still missing, the run does not start. A request sent to a route goes to your local service and is never refused by protection.

`mocks` names the group of [mocks](../guide/mocks.md) that answers during the run. Requests without a mock in that group go to the routes above, if you set them, or to the real server.

Set `local_only = true` under `[guard]` to allow only selected mocks and local services through the Lab proxy. Local routes also respect active request guards in this mode. See [release verification](../guide/lab-verification.md).

`[[guard.requests]]` lists requests the proxy refuses with `403` during a Lab run while `allow_writes` is `false`. `method` is exact or `*` for any method, `path` is a pattern where `*` matches anything, and an optional `host` takes the same forms as host rules. A refused request never leaves your machine, is still recorded, and shows in the report as "Blocked by Protection". In the Protection card each loaded route can be Off, Local or Block: Local sends its requests to your local service; Block adds a `*` rule for its path. The Let blocked requests through switch lets them through for the next runs without editing the file. From a request's detail, Block in Lab adds its method and path to an environment.

The Lab checks before a run that Argent 0.38 or newer is installed, the device is online, the app or APK is available, every secret the environment and its tests use is set, the sign-in test exists and the device clock is right. Set up Lab in the command palette walks through all of it, from installing Argent to recording the sign-in test. Beholder runs tests but does not record them: an AI agent with Argent records a test while it uses the app.

`beholder_lab` returns each test and variant with a summary of its last run: the counts and the failed steps with their reason and screenshot. Pass `row` (a variant name, and `matrix` when the name repeats) or `test` to get every step of that run with the requests each step sent. A failed run also keeps, under `evidence`, the elements that were on the screen and any crash the device logged since the test started. Every run adds a line to `runs/history.jsonl` in the lab folder with its date, duration, result, test, variant and device, to compare times and find unstable tests.

## Appearance

Settings > Appearance writes these keys for you; editing the file works the same.

- `theme` picks the mode. `system` follows macOS. Old names still load: `paper` reads as `light`, the dark themes as `dark`.
- `accent` colors selection, focus and highlights. `[colors] accent = "#rrggbb"` sets any custom color; text on it switches to black or white for contrast.
- `tint` mixes a hue into backgrounds, surfaces and borders. `none` keeps them neutral gray.
- `[window]` sets the material: the Solid / Frosted / Glass picker writes `sidebar_opacity`, `main_pane_glass` and `blur_radius`. Delete the section to return to Frosted, the default.

Menus, popovers and toasts are frosted glass over what is behind them; dialogs dim and blur the window behind.

## Fonts

`mono-font-family` applies everywhere monospace is used — request rows, headers, payloads. Any font installed on your Mac works by name, for example `"JetBrains Mono"`, `"Fira Code"`, or `"SF Mono"`.

## Color overrides

Values under `[colors]` beat the active mode for that token. Remove a key (or leave it unset) to fall back to the mode.

## Other settings

Some behavioral settings live in Settings and persist locally:

- **Body capture limit** (MB) — bodies larger than this are truncated in the inspector; traffic is never blocked
- **Slow request threshold** (ms) — drives row highlighting, the `slow` filter, and timing bars
