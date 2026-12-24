# Action catalog

A catalog module groups reusable actions and scenarios for one Android app. A scenario defines which actions to run, the values to check and the starting conditions. The Lab compiles the selection into an Argent test and reports the result for that definition.

## Lab overview

Open **Set up Lab** to check your device, Argent, folder, app build and service routes. A route listed in a file still needs a service check. Choose a module and select **Connect & check services** to verify its targets and fixture before navigation.

**Start** is for creating or resuming a test. Choose a module and describe the steps using its actions, pick an action or choose **Use example**. **Build plan** opens the draft on the canvas for review. Check the values, starting state and expectations before selecting **Save scenario**. Saving does not run the test. **Customize** controls which panels appear on Start. Expand **Testing tools** for Screen Map, Network, SQLite, routes and APKs.

**Results** shows the latest verdict per case. **Needs review** groups failed, blocked, mixed and outdated results. Filter by name or group and open a case to inspect its evidence. **Coverage & performance** compares runs under matching conditions.

**Library** contains suites, environments, tests and the action catalog. Use [Live devices](./emulators#compare-screens-in-canvas) to compare screens, then choose **Open Lab** to resume your draft or selected step in the same session.

Choose **View steps** on a saved scenario or select a module and scenario in **Scenario canvas**. Drag the background to pan, zoom to inspect a path and select a node to see its transition. **Review run settings** opens the scenario in the catalog. Check the target and services there before running. **Use as template** copies the path, inputs and matching expectations for review. Saving creates a separate scenario. Draft-only repairs stay in their original approval flow.

### Discover scenarios

On **Start**, select a module and choose **Discover scenarios** in **Agent review**. Lab compares action entry and exit states with the paths in saved scenarios. Choose an action to focus the search. The preview distinguishes unused actions, new transitions and missing inputs or services. A path can exist without ever passing a test.

Choose **Review on canvas** to inspect the UI steps, enter synthetic test values and confirm the starting state. Saving creates a separate case. Inspect the target and protected paths before running navigation. New paths do not inherit business expectations from different paths.

[Connected agents](./agent-bridge#discover-missing-scenarios) can also queue proposals. Select a pending item under **Agent review** and choose **Review proposal**. **Library** lists every pending proposal, including dismiss and revalidation controls.

## Start with a screen check

1. Configure a [Lab folder](/config/#test-lab) outside Beholder. Open **Lab → Library** and click **+** beside **Action catalog**. Enter the module name and the Android package.
2. Choose **New action**. Name a start state, such as Cart. Leave the end state blank when the action stays on that screen. Choose a testID recorded by [Screen map](./screen-map) or enter one you verified on the device.
3. Choose **Check a value** and give the expected text a parameter name such as `amount`. End the action with a check. Save it.
4. Open **Scenarios** and choose **Compose scenario**. Describe the feature and the required starting screen and data. Pick actions in order. Each subsequent choice starts where the previous action ends. Enter each named value once.
5. Select the device and open the app on the required screen. Expand **Action path** to review the exact steps. **Run checks** waits for visible elements and compares text. It does not tap, type, reset app data, install anything or sign in.

The foreground package is verified. The starting conditions are instructions for the tester. Declare explicit checks for the screen and data that must be present. A passing check on a prepared screen covers that screen alone.

Choose **Compare with saved Screen Map** in the last result if needed, then expand **Screen Map** to compare the distinct IDs that passed visibility checks with the current map for this package. An empty map or one without named visits cannot establish missing IDs. Record a visit in Screen Map first. Unique IDs occur on one named screen. Shared IDs appear on multiple screens and may need a second check to identify the right one. For missing IDs, capture the screen or verify that the ID is still current. Failed checks, text labels and unnamed screens do not add matches. The comparison cannot establish which screens the run visited.

## Practice with a sample cart

Save <a href="../lab/cart.toml" download>cart.toml</a> as a new file in the `catalog` folder of a disposable Lab. Keep the JSON files outside `catalog`. Refresh the catalog and open **Cart review**. Select a scenario, choose **Replay scenario → Open trace** and load the matching recording. This exercise works offline without an APK, a running emulator or services.

| Scenario | Recording | Expected result |
| --- | --- | --- |
| Verify a prepared cart | <a href="../lab/total-pass.json" download>total-pass.json</a> | Pass. The visible total is $50.00. |
| Verify a prepared cart | <a href="../lab/total-fail.json" download>total-fail.json</a> | Fail. The observed total is $49.00. |
| Verify a prepared cart | <a href="../lab/total-missing.json" download>total-missing.json</a> | Inconclusive. The control is visible but the recording lacks its text. |
| Open and verify the cart | <a href="../lab/open-cart.json" download>open-cart.json</a> | Pass. A confirmed tap leads to the expected cart. |

To reproduce the last case, choose **Describe scenario**, enter `Open cart, then check total equals "$50.00".` and select **Build plan**. Open **Business checks** to review the inherited request count and time limit. Replay checks the recorded UI steps only. The HTTP rule and scenario time budget need a live run against a matching test app and fixture.

## Replay a recorded test offline

In the desktop Lab sidebar choose **Replay trace**. Try **Healthy cart**, **Already at goal** and **Split observations**. The last example reaches quantity 2 and total 100 at different times. Only a single final observation containing both values can pass. The table shows the start and up to four updates from the last attempted action, with up to eight goal fields. The engine checks every required field.

**Open trace** accepts a local version 1 YAML or JSON document up to 4 MiB. Use synthetic values or a reviewed recording. The replay command compares recorded facts and acknowledgments without opening a device, invoking a driver, fetching services or writing Lab history. An offline pass describes the recording. It cannot establish the current state of the app.

```json
{
  "version": 1,
  "plan": {
    "name": "Increment the cart",
    "mode": "regression",
    "before": { "quantity": 1, "total": 50 },
    "steps": [{ "action": { "tap": "add" } }],
    "expect": { "quantity": 2, "total": 100 }
  },
  "initial": { "quantity": 1, "total": 50 },
  "attempts": [{
    "atMs": 100,
    "action": { "tap": "add" },
    "ack": "confirmed",
    "observations": [
      { "atMs": 160, "facts": { "quantity": 2, "total": 100 } }
    ]
  }],
  "complete": true
}
```

- **Regression** requires an explicit start, a goal that was initially false and a confirmed input. **Ensure** can accept an already satisfied goal when the starting conditions hold. **Inspect** checks the initial observation with no inputs.
- Use booleans, integers and strings for facts. Each snapshot stands alone. A missing value cannot satisfy a check. A missing acknowledgment uses `"ack": "unknown"` and stops the decision before further input. Use `"complete": false` for a partial recording.
- A step can require `before` facts, a `when` condition and its own `expect` facts. A false condition skips that input. Missing condition evidence yields an inconclusive result. A shared sequence in the plan's `flows` map can be invoked with `{"action":{"run":"open"}}`. Place conditions on the individual actions in that sequence. Use `{"action":{"type":{"into":"quantity","text":"2"}}}` for text input.
- Use nondecreasing timestamps in milliseconds. Each action has a default observation budget of 25,000 ms. A plan can set `deadlineMs` from 1 to 120,000. A late observation cannot convert a timed-out action into a pass.

For a single existing catalog scenario, **Replay scenario** checks the local catalog revision and compiles its UI actions. Omit the embedded `plan` from the recording. Use keys such as `visible.next` and `text.total` for visibility and text. Record explicit false values for absent controls. Catalog replay covers UI evidence only. Fresh installs and service checks require a live run.

YAML 1.2 recordings use the same fields. Inside a plan you can use short action names. Quote text inputs such as `"2"` to preserve their type. Repeated keys, tags, anchors, aliases and multiple documents are rejected. The following standalone plan matches the separate quantity recording in the engine tests.

```yaml
name: Update quantity
mode: regression
before: {quantity: 1}
flows:
  update:
    - type: "2"
      into: quantity
      expect: {draft: "2"}
    - tap: apply
steps:
  - tap: dismiss
    when: {prompt: true}
  - run: update
expect: {quantity: 2, total: 100}
```

The command line uses the same Rust decision engine. Run the example from the repository root or use `-` to read JSON from standard input.

```sh
cargo run -p bh-engine -- replay crates/bh-engine/tests/traces/cart.yaml
cargo run -p bh-engine -- replay crates/bh-engine/tests/traces/quantity-recording.json --plan crates/bh-engine/tests/traces/quantity-plan.yaml
```

Each invocation prints one JSON line. Exit codes are 0 for pass, 1 for fail, 2 for inconclusive and 3 for invalid input. Existing Argent reports lack the full state snapshots required by this format.

## Run a pilot on an Android emulator

The experimental live CLI borrows Argent for Android taps. Use a dedicated emulator with a synthetic test app in the foreground. The CLI sends real input. Install ADB and Argent on the path and select the serial and package explicitly. Lab keeps running its existing whole-test driver.

```yaml
name: Change quantity
mode: regression
before: {text.total: "Cart 1 / 50"}
steps:
  - tap: two
    expect: {text.total: "Cart 2 / 100"}
  - tap: one
    expect: {text.total: "Cart 1 / 50"}
  - tap: two
expect: {text.total: "Cart 2 / 100"}
```

```sh
cargo run -p bh-engine -- live cart.yaml --serial emulator-5554 --app dev.example.cart
```

The pilot accepts taps by unique clickable ID and string checks on `text.<id>`. It checks the whole plan before reading the device. It verifies foreground focus on the primary display, derives tap coordinates from the latest Argent description and polls for explicit expectations. Use stable screens. The UI can still move between reading and tapping. An uncertain input stops the run after one inspection. Check the device before restarting.

Live mode prints a JSON line containing `trace` and `diagnostic`, then the decision with the same exit codes as replay. A setup error emits only an error and exits with 3. Save the nested `trace` object to replay it in Lab. Keep traces local as they can include field values.

## Inspect one action

Use **Replay trace → Duplicate order** to see a screen that reached payment while SQLite recorded two orders. The timeline separates matching POST attempts, distinct accepted receipts, committed rows and unrelated activity. An order is linked only if its app, ID, request, receipt and scoped row counts agree within the step. Missing receipts and incomplete captures are inconclusive. A forbidden retry, two receipts or two rows fail.

Use `crates/bh-engine/tests/traces/order.json` as the JSON format for an external observer. In each step, `order` declares the expected app, POST path and unique order ID. Its optional `noise` list excludes exact paths from that app's background count. `idempotent: true` permits retries sharing a single accepted receipt and commit. Each attempt records `effects` with a capture completeness flag, timestamped requests, receipts and scoped counts. All timestamps are relative to the trace start. The final observation closes the evidence window. Later activity requires a new check.

Use a fresh order ID for each submission in an app. Reusing an ID in two executed checks fails. A request for the checked order outside its step, a receipt attached to the wrong request or a receipt shared across orders leaves the verdict inconclusive. A POST to the checked endpoint without an identifiable order also prevents a pass. Unrelated orders with independent receipts remain visible as background activity.

With the local agent enabled, both `lab_act` in `[agent].controls` and `[agent].lab_runs = true` are required for `beholder_act`. Keep these off unless you want to grant input. This is a real Android tap. Select a synthetic test app, use an idle emulator and check the starting state. The tool reserves the device and inspects uncertain input once. Never automatically repeat a tap.

```json
{
  "serial": "emulator-5554", "pkg": "dev.example.cart",
  "tap": "submit", "field": "status", "before": "Cart", "expect": "Paid",
  "order": {"id": "cart-42", "host": "shop.example.invalid", "path": "/orders", "db": "shop.db"}
}
```

Omit `order` for a UI check. With `order`, select the app in Beholder and start capture first. This adapter expects a JSON request with `orderId`, a JSON response with `orderId`, `receiptId` and boolean `accepted`, and a database with `orders.order_id`. The adapter pulls local snapshots before and after input and binds the ID in a fixed count query. Use a fresh ID on every run. Full payloads stay outside the trace. A single post-action snapshot cannot exclude a later duplicate.

## Review the last run

Expand **Run context** in Lab to inspect the entry YAML, installed base APK, active JavaScript bundle, fixture, display and driver. The three digests use SHA-256. The entry digest covers one file. For catalog scenarios Lab compares the recorded digest with the YAML compiled from the current scenario. Check nested flows, data and service versions separately. A changed entry keeps the old verdict visible with a rerun notice. Missing fields remain unknown. A merged report lists each test separately.

During a Lab run, the Screen Map recorder reads the UI tree through Argent on the busy device. If the helper is starting, the recorder retries up to three times at 700 ms intervals while Lab owns the device. A new snapshot supersedes those retries. Screen signals and network capture continue even if the tree stays unavailable. Other devices keep their normal capture behavior.

With capture active, each step lists requests from the selected device and any **Screen signals** received during that step. Lab uses the Screen Map signal rule and ignore list. A configured Screen Map app must match the test app. Expand a run to inspect the sequence. The report uses proxy arrival times, so a delayed batch may describe earlier navigation. Background requests can appear alongside app traffic. Only the most recent 2,000 retained requests per device are considered.

Lab also marks steps with a single eligible screen view using a run-local `screenSegment` number. The selected serial must match the report. Screen events need a positive session ID and increasing device timestamps. A session change, a gap over a minute, a timestamp reversal or a batch with ambiguous ordering breaks continuity. The report keeps the screen names without copying the analytics session ID. Segment numbers have meaning only within one test run.

To observe a local SQLite table during regular Lab tests or catalog scenarios with capture, add this optional section to `config.toml` and use a debuggable Android build with `run-as` and `sqlite3` available. Catalog scenarios use the module's app even when the test starts on an open screen.

```toml
[lab.sqlite]
app = "dev.sample"
database = "draft.db"
table = "stages"
```

Lab counts rows on the selected device immediately before and after each matching test, after preparation. It opens the database read-only. The report stores the database and table names and counts under `runContext.sqlite`. **No database** means the file was absent. **Unknown** means a count was unavailable. An empty table shows **0 rows**. Merged reports keep each test separate. Counts affect the verdict only when a scenario declares an expectation. An unchanged count cannot rule out edits or a delete followed by an insert. Catalog delivery checks keep their own outbox rules.

Lab suggests a cause when a preparation step fails, the driver reports an unreadable screen or an assertion finds an unexpected value. Review the step and fixture before treating a mismatch as a product defect. A blocked request, failed fixture verification or ambiguous error needs review. These hints leave verdicts unchanged. A skipped step provides no evidence of a pass.

### Business checks on the canvas

Open a completed scenario in **Lab → Library → Action catalog → Business checks**. Each layer links to the run verdict. Select a node to compare **Expected** and **Observed**. Lab opens the first failing layer, then prioritizes missing evidence. Drag nodes, pan or use **Fit to view** to reset the camera. The canvas summarizes text assertions, request counts, timing and data checks without showing selectors, captured text, paths or receipt IDs. The underlying report still contains the original evidence. Keep it private.

Lab derives visibility and text checks from the actions, and checks protected attempts when capture is enabled. A blocked write still fails the run. A draft fixture requires zero orders, outbox rows, pending messages and cumulative enqueues at both boundaries. A simulated delivery uses its own receipt, device outbox, SQL, acknowledgement and recovery rules. A retry authorized by the simulation must leave the original order intact.

Use **Open definition** to add any of these expectations under the appropriate `[[scenarios]]` entry. Navigation and inspections with a fixture support these rules. Changing an expectation starts a separate result history. The rules never authorize additional requests.

```toml
[scenarios.expect]
within_ms = 15000
sqlite = { database = "draft.db", table = "stages", before = "missing", after = 3 }
requests = [
  { method = "GET", path = "/stage/2", status = 200, count = 1 },
  { method = "POST", path = "/events", status = 200, count = 3 }
]
screens = ["Order review", "Delivery", "Confirmation"]
```

- `within_ms` compares the completed driver duration with an inclusive limit. It excludes device preparation and subsequent service verification. The driver keeps its own step timeouts.
- `sqlite` must match the configured app, database and table before dispatch. Use a nonnegative count or `"missing"` for the starting file and a count for the final reading.
- `requests` uses exact method and path pairs across captured steps. The number next to a method is its position in the list. All matching requests must have the declared status and their total must equal the positive count. The same path on another host can contribute. Use isolated services.
- `screens` requires the exact sequence of individual signals in one continuous segment. A split session fails. Ambiguous signals, a missing request, a truncated capture or an unavailable reading leave the corresponding check incomplete.

Lab records the checks under `businessChecks` in captured runs and recalculates them when reopening the catalog. Missing required evidence prevents a pass and appears as **Incomplete** in the catalog and **Blocked** in coverage. A known mismatch takes precedence. Offline UI replay cannot satisfy these cross-layer checks.

### Identify a running JavaScript bundle on Android

A debuggable test build can publish a small ASCII file at `files/beholder-bundle-v1` in its private app directory. After loading the actual JavaScript or Hermes bytecode, atomically write one line with three space-separated fields. Use the main process ID, its start time in clock ticks from field 22 of `/proc/self/stat`, and the 64 hexadecimal characters of the loaded bundle's SHA-256 digest. Clear the marker before switching bundles and publish again after loading.

For a selected package and serial, Lab checks the marker with Android's `run-as` before and after execution. It accepts matching digests only when the process identity matches on both reads. A restart, missing file, unsupported build or changed digest leaves the field unknown. This is app-reported evidence at two points in time. The app may change between those points.

On a clean install, Lab reads the marker at the first successful idle check after the initial visibility check and again at the end. Matching process and bundle evidence gives **JS bundle from first screen** in `runContext.bundleAfterLaunch`. With only this marker, startup stays unverified and timing comparisons remain partial.

To identify a cold start, publish the same line once at `files/beholder-startup-v1` from the JavaScript entry point before registering the UI or making requests. Create the file atomically, exclude it from backup and keep it unchanged across reloads and restarts. Publish the active marker separately on each load.

Lab must confirm the process is absent and the startup file is missing before launch. Both samples must then match the startup file and the live process. **Startup JS bundle** shows the resulting digest in `runContext.activeBundle`. A stale or missing startup file leaves only first-screen evidence. Scheduled regressions compare the two rounds per profile and show **Startup bundle matched** only when all profiles report the same verified digest. The base APK hash is checked separately.

## Describe a scenario

Open a module in **Lab → Library → Action catalog** and choose **Describe scenario**. With the [example catalog](#example-definition), enter `Open the cart, then check the draft equals "$50.00".` Select **Build plan**. This works locally with catalog names, IDs and common English and Spanish phrases. No model or device connection is required to draft a plan.

1. Describe one step at a time. Separate steps with “then”, an arrow or a new line. Click an available action to insert its exact ID. Use a number or double-quoted text for a single test value. Keep credentials out of descriptions and values.
2. Select each node on the canvas to inspect its entry and exit screens, visible controls, taps, typed values and checks. Choose among ambiguous actions. Rewrite negative instructions as positive catalog checks. Lab blocks disconnected steps and conflicting values.
3. Review the feature, required starting state and parameters. If the same ordered actions already exist in a scenario, Lab offers its starting state and business checks. When several scenarios match, choose one explicitly. Check the expected results against the new inputs.
4. Select **Save scenario** to add a separate case. The catalog stores the reviewed definition without the description or previous run evidence. Run the case separately from the catalog. Changing the description or catalog requires rebuilding the plan.

On an emulator, set `app` under `[screenmap]` in `config.toml` to the test package and keep `taps = true`. Restart Beholder after changing the mapping settings. Lab keeps that app for the entire recording session. An app inferred from foreground activity alone cannot authorize a recording. On a phone, choose a single app for capture.

For a missing tap, start **Screen map** with tap capture for the matching app and device. Choose **Record interaction**, perform the taps yourself and wait for the destination screen. Select **Finish recording** and choose a visible ID from the last observed screen. Read-only IDs can serve as final checks. If a tap is unidentified, explicitly select the control you tapped from the immediately preceding snapshot. Only clickable IDs outside the protected list are eligible. A missing snapshot, unlocated contact or protected tap requires a new recording. **Save reusable action** adds the reviewed action to the catalog immediately. Rebuild the scenario to review the new sequence before saving it.

A new action changes the path. Lab only offers inherited checks for an exact path match. Before scheduling a repaired case, review its `[scenarios.expect]` in the catalog and add the matching request counts, screen sequence, database checks and time budget explicitly.

## Run checks together

In **Compose scenario**, use **Draft from action names** to append a sequence such as `Open cart, then check total`. Use existing names or IDs separated by “then” or an arrow. Each action must be reachable from the previous screen. Ambiguous or incomplete requests leave the draft unchanged. Review the selectors, expected values, inputs and fixture before saving. Drafting only uses the current catalog and sends no device input.

When another read-only scenario stays on the same screen, **Run scope** offers the compatible scenarios for that feature or across features in the module. The selected scenario runs first. Expand the other scenarios to inspect their steps and review all data prerequisites before starting. Lab uses the same open screen and records each result separately. The scenario chooser shows each last result, including cases that have never run.

Only group cases that can share the same draft. A total below a threshold and a total above it need different fixtures. Navigation, screen transitions and repeated scenario IDs are rejected in a batch.

## Example definition

Use **Open definition** to edit `catalog/shop.toml` inside your Lab. Use **Refresh catalog** after external edits. Keep credentials, private customer data and tokens out of catalog definitions. Values appear in the plan and the report.

```toml
version = 1
name = "Checkout"
app = "com.example.shop"
inspect_only = ["submit_order"]
block = ["/orders*"]
local = { environment = "br-s2", services = ["cart"] }

[[actions]]
id = "open"
name = "Open the cart"
from = "Catalog"
to = "Cart"
steps = [
  { visible = "open_cart", equals = "Cart", tap = true },
  { visible = "cart_title" },
]

[[actions]]
id = "total"
name = "Check the draft"
from = "Cart"
to = "Cart"
steps = [
  { visible = "cart_total", equals_var = "amount" },
  { visible = "submit_order" },
]

[[scenarios]]
id = "draft"
name = "Review an open cart"
feature = "Cart"
requires = "Open a cart containing two sample items."
mode = "inspect"
actions = ["total"]
values = { amount = "$50.00" }

[[scenarios]]
id = "open-draft"
name = "Open and verify the cart"
feature = "Cart"
requires = "Start in the catalog with two sample items already selected."
mode = "navigate"
actions = ["open", "total"]
values = { amount = "$50.00" }
```

Use letters, digits, underscores and dashes for file stems, IDs and parameter names. Each step checks a visible ID. Add `equals` for exact text or `equals_var` for a named expectation. A step can then tap its ID or type a named value with `type_var` and no keyboard submission. All parameters must be used and supplied. Invalid transitions, unknown fields, templates, conflicting options and interactions with an `inspect_only` ID are rejected before running.

## Navigation with local routes

Set `local.environment` to the exact `name` inside a route file and list the required route IDs under `services`. Navigation requires at least one service and a nonempty list of blocked paths. Use **Choose route file** in Lab or attach the file in **Routes**. Both update the same list in `config.toml`.

Lab counts required IDs in that one file and lists missing IDs. Disabled routes count as connected. A complete count means the IDs are present. Use **Check services** to verify the loaded definitions, loopback health and any required fixture. Lab checks that the selected routes belong to the connected file before contacting their targets. A route with the same ID in another file cannot fill a gap. After editing the file use **Reload routes** and check again. If two files have the same name, use **Review routes** to resolve the ambiguity. Lab repeats verification before navigation.

Local navigation restricts captured traffic to the selected routes and allows only reads by default. Cockpit is an optional external discovery tool. Beholder does not start it or query it for a local module.

### Optional Cockpit discovery

For a module that already uses Cockpit, keep `[cockpit]` and use its advertised file ID as `environment`. Choose exactly one route source for navigation. In Lab, **Connect services** selects only that environment and preserves other connected files. If the file is missing or invalid, check the address and the external provider. Use **Routes** for general environment switching. **Check services** verifies the following conditions again before navigation.

- The local [discovery endpoint](./routes) advertises the requested file and a `services` array containing its expected routes. Older discovery documents still work for ordinary route discovery.
- The local file matches the advertised routes, including order, prefixes, ports and health paths. Its required routes are connected. A shared stack cannot be active.
- Declared health endpoints return HTTP 2xx. A service without a health path is checked for reachability at its root, where a 404 is also accepted.

Lab temporarily enables the required routes and restores the previous selection afterward. Navigation uses the normal capture pipeline. A protected path matching any HTTP method fails the scenario even if every UI step passes. An asterisk in a path matches any string. These rules only apply to requests that pass through Beholder. Other traffic and server-side effects can still reach external services. Use isolated fixtures, exclude submission actions and end at a verified draft.

## Pin a build and local data

Use `version_name` to require an exact Android version name. To use an isolated data set, replace the inline `local` setting in the example with a table. Put it after the module fields and before the first action.

```toml
version_name = "2.0.0"

[local]
environment = "br-s2"
services = ["cart", "catalog"]
fixture = { id = "draft-v1", service = "catalog" }
```

The fixture provider must be one of the selected services. It serves `GET /.well-known/beholder-lab` on its loopback target. The provider queries its own data and returns HTTP 200 when ready.

```json
{ "version": 1, "environment": "br-s2", "fixture": "draft-v1", "ready": true }
```

With a fixture, even read-only scenarios require local capture. Lab checks the service list and fixture before starting. By default the proxy allows only GET requests routed to those local services. Explicitly blocked paths still fail the run, including local requests. Unrelated background traffic through the proxy is denied. After each scenario Lab asks the provider again. A failed check marks the result failed and stops the remaining scenarios. The report records the environment, fixture, required version and final check.

To pin builds, add `service_revisions` to the fixture. Include exactly one build ID per required service. Use 1–100 letters, digits, underscores or dashes per ID.

```toml
fixture = { id = "draft-v1", service = "catalog", service_revisions = { cart = "r17", catalog = "r42" } }
```

The provider must include the matching `"serviceRevisions": {"cart":"r17","catalog":"r42"}` in its inventory. Lab compares the complete set during selection, before the first step of each scenario and after the run. A mismatch blocks navigation or fails the final check. Lab saves the initial match in `baseline.serviceRevisions`. Check `verifiedAfter` for the final verdict. This relies on the provider reporting the running builds accurately. Existing fixtures without pins continue to run without build verification.

Some batch lookups send filters in a POST body. For an isolated read-only handler, replace the fixture line with a declaration of its exact service and path.

```toml
fixture = { id = "draft-v1", service = "catalog", post_reads = [{ service = "catalog", path = "/catalog/lookup" }] }
```

The provider must include the same pair in its `postReads` array before and after the run. The path must belong to the selected route. Enter the path without a query string, wildcards or encoded segments. Lab verifies the destination and path. The provider must enforce read-only behavior for all request bodies.

The provider owns the data checks. A healthy inventory alone cannot establish which rows a device has cached. Verify the starting screen, existing quantities and prices in the scenario. Confirm the actual network calls before attributing UI results to local data.

### Check for writes during a draft

For a local catalog case that must stop before submission, pin the expected data and service revision in the fixture. Keep the blocked submission paths in the module.

```toml
[local]
environment = "shop"
services = ["cart"]
fixture = { id = "demo", service = "cart", draft_revision = "shop-v2" }
```

Have the loopback provider read the fixture's business database and external queue on every inventory request. Include the counters in its existing response.

```json
{
  "version": 1, "environment": "shop", "fixture": "demo", "ready": true,
  "draft": { "revision": "shop-v2", "orders": 0, "outbox": 0, "pending": 0, "enqueued": 0 }
}
```

Count committed orders, server outbox rows, pending external messages and cumulative enqueues since the fixture was prepared. Keep the cumulative count even after a worker drains the queue. Return unavailable evidence when a source fails. Never substitute a zero.

Lab checks the revision and four integer zeros during service selection, before driving each case and after the UI steps. A missing or dirty initial reading blocks input. A failed final check fails the case and stops the group. Lab saves the readings under `baseline.draft`. **Unexpected draft activity** highlights any nonzero final count, even if the queue has already drained. A dash means a reading was missing, malformed or from a different revision.

By default the counters cover the whole fixture. Lab reserves exclusive access for these version 1 drafts. A draft check cannot share a module with a simulated submission. Review Android SQLite separately. The provider's readings cannot rule out writes that were reversed between samples without changing the enqueue total.

#### Run drafts side by side

For clean installs with separate profiles, enable `scoped_draft` only if the local provider isolates all four counters by run ID. Set the option inside the local fixture and keep `draft_revision` pinned.

```toml
[local]
environment = "demo"
services = ["cart"]
fixture = { id = "demo", service = "cart", draft_revision = "shop-v2", scoped_draft = true }
```

Lab assigns a new ID to each attempt. The inventory request, routed GETs and explicitly allowed POST lookups carry `X-Beholder-Lab-Run`. The proxy replaces any value supplied by the app. The provider must scope its SQL rows, queue and cumulative enqueue count to that ID. Keep health checks independent of the run.

The inventory response must include `version = 2`, the matching `runId` and top-level `pending = 0` alongside the fixture fields and `draft` object above. Lab checks the same identity before boot, before the steps and after them. It rejects shared or mismatched evidence and checks both saved snapshots against the attempt and report folder. A drained queue still fails when the cumulative enqueue count increases.

When reopening a catalog with a required fixture, Lab checks that the saved result includes a matching final verification. A driver pass saved before verification finished cannot earn coverage. The review leaves the original report on disk unchanged.

## Schedule two clean drafts

In a catalog scenario, open **Draft regression**. Start now or in five minutes or one hour. Keep the scenario open and the window visible. The system can suspend timers in a hidden window. Lab skips a scheduled start that is more than one minute late. Leaving the scenario or choosing **Cancel schedule** cancels future starts. Use **Stop** on the run bar to stop an active install. No schedule survives an app restart.

**This profile only** is the default. To test two profiles together, choose another eligible draft under **Run alongside**, then select **Schedule two parallel rounds**. The second draft must use a separate catalog file and Android profile. Lab checks both selections again when the timer fires.

Each round starts two clean installs. Lab links the second start to the first attempt and checks for distinct devices. Each scenario must fit inside its own install attempt. The two driver intervals must share at least one millisecond. Overlapping boot or cleanup alone stops the schedule. The final status lists the scenario overlap for each round in order. This measures driver execution. Use HTTP evidence to check simultaneous requests.

Both profiles must finish cleanup and pass all six layers before the next round. A duplicate response count, a changed revision or a stopped run prevents the next round. A partner already running can finish independently. Open each scenario to inspect its own report.

Lab offers this for guarded clean navigation with a scoped local draft, pinned service revisions, SQLite, request and screen checks. Simulated submissions and repairs requiring individual approval are excluded. Each attempt has its own profile instance, counters and report. Lab checks the original folder and catalog revision, waits for cleanup and requires all six business layers to pass before starting again. A missing startup bundle stays unverified, even when both drafts pass. The schedule stops waiting after 30 minutes per attempt.

## Run from a clean installation

Create a dedicated Android virtual device with a Google APIs image and leave it closed. Put the test APK in the Beholder APK library. In a separate module, add the following fields above the service table. Keep a pinned fixture, blocked paths and navigation scenarios in this module.

```toml
version_name = "2.0.0"
fresh_install = { avd = "Example_Lab", apk = "example-qa.apk", version_code = 42 }
```

Choose **Run clean install**. Lab checks the local APK package, version name and build number. It uses Beholder's emulator launcher with a dedicated port, read-only storage and snapshots disabled. Lab waits for Android to finish booting, verifies the profile and starts Beholder capture before installing the APK. A running instance of that profile, an existing installation or a capture on the same device stops preparation. The selected device stays untouched.

If a profile lives on an external drive and **Booting a temporary emulator** stalls before the device appears in ADB, check for a macOS removable volume prompt for the running copy of Beholder. Allow access to the intended volume if prompted. The current attempt can continue until the four-minute boot timeout. After a timeout, wait for cleanup and start a new schedule. A preparation failure with no app requests leaves the HTTP check unverified.

Lab installs without replacement and compares the installed base APK's SHA-256 with the library file read during preparation. A missing or different digest stops the run before permission grants, location changes or UI steps. This check covers the current installation. Compare the recorded APK digests across runs and verify the active JavaScript bundle separately.

Before the first launch, Lab waits for Android's configuration to stay unchanged for 1.5 seconds. A change or missing sample restarts the interval. If the configuration does not settle within 12 seconds, Lab stops preparation. Lab rechecks the emulator identity before continuing. **Stop** cancels the wait.

Android can recreate an activity when the display mode changes. If that happens during startup, an app that loads data on mount can request it twice. Lab still counts every request. A duplicate after launch fails an exact-count check even if the final screen looks correct.

To exercise features that require runtime permissions, list them in the optional `grant` array inside `fresh_install`. Leave it empty to test the permission dialogs. Argent drives the UI after setup.

Each clean install gets its own loopback proxy, temporary certificate authority, copy of the verified routes, host rules and request guard. The selected device and its capture stay unchanged. Traffic is tagged with the temporary serial. Only the private guard supplies blocked requests and simulation receipts for this run. Lab checks the proxy address before installation and leaves it in place on the disposable instance until shutdown so retries cannot bypass capture.

Open **Run folder** to see the latest attempt for this scenario and revision. Each launch has its own directory under `runs/_catalog/<module>/<scenario>/<revision>/<attempt>` with the compiled plan and `run.json`. The report records the profile, assigned serial, start and finish times, and outcome. A stop during boot also produces a report. Lab shows **Stopped** separately from a failed check. Rerunning preserves previous attempts.

To run two clean installs together, start one module, select a second module with a different profile and choose **Run in parallel**. Use local fixtures with GET requests, scoped drafts or a single simulated submission. For parallel submissions both receivers must support cancellation by run ID. Lab checks this before launching Android. Lab lists each profile with its assigned serial and a separate **Stop** button. Stopping one leaves the other running. Wait for shutdown before reusing a profile. **Stop all** interrupts both.

Lab checks required services before boot and again just before launching the app. For read-only fixtures, it confirms that the same environment, fixture and declared lookups are still ready. Draft checks also require empty counters. A failed recheck stops the attempt during setup. Lab keeps the report and skips app interaction.

Lab reserves the profile and both emulator ports until shutdown completes. The Android Emulator must support `-id` and `adb emu avd id`. Lab checks the profile name and the unique instance ID before capture, installation and simulated connectivity. If verification fails, check the reported ADB output before retrying.

Use **Stop** on a run to cancel it during startup or after Android connects. The button targets the same run even when the serial first appears or the step timer resets. A late click cannot stop a later run on that profile. **Stop all** is a separate action.

Each temporary instance has a separate supervisor. If Lab stops, exits or loses the connection to its supervisor during boot or execution, the supervisor closes only the emulator process it started. Wait for shutdown to finish before retrying. A new run starts from the original profile and discards any changes from the interrupted session. It does not resume an unfinished submission.

For a map or route scenario, use a table in place of the inline `fresh_install` field. List the packages that must already be enabled in the emulator image. Lab checks each exact package before APK installation. Use a synthetic point for the emulator's location. The emulator must acknowledge the location command. Verify the app's response to the fix in your scenario.

```toml
[fresh_install]
avd = "Example_Lab"
apk = "example-qa.apk"
version_code = 42
required_packages = ["com.google.android.gms"]
grant = ["android.permission.ACCESS_FINE_LOCATION"]
location = { latitude = -23.55, longitude = -46.63 }
```

The plan launches the app under local capture and checks the first screen. After the run, Lab stops its own capture and closes the temporary instance. The profile needs its own test data on every run. A local fixture does not sign the user in. Keep onboarding and authentication in separate cases so a blocked identity service cannot be mistaken for a successful sign-in.

Check the screen **after** the final onboarding action. A visible welcome screen or a successful Android connectivity probe does not establish that the app can sign in. If the Lab guard rejects a request, compare its timing with the last action and check for a matching local route. Leave the guard enabled. Record the run as blocked until a synthetic provider returns a usable session and the app reaches a signed-in screen.

### Simulate Android connectivity

If a clean emulator reports partial connectivity during a local run, add a probe service to the fixture. Keep the existing fixture options and select the probe service in `services`.

```toml
[local]
environment = "br-s5"
services = ["catalog", "config"]
fixture = { id = "draft-v1", service = "catalog", connectivity_service = "config" }
```

The selected loopback service must return HTTP 204 for `GET /.well-known/beholder-lab/generate_204`. Lab checks the route and response before boot. Only the temporary emulator uses the local HTTP endpoint for both Android network checks.

Lab reconnects the emulator's default `AndroidWifi` network when Wi-Fi is active. A custom Wi-Fi network stops setup before Lab changes the probe URLs. On mobile data, Lab restarts the data connection. Before launching the app, Lab requires a newly validated network, both 204 responses for that network and the original capture proxy. Responses from the previous connection cannot satisfy the check.

The catalog shows the previous network number (when available), the new network and both probe results. Lab saves these readings in `attempt.connectivity` after rechecking the proxy. If you stop the run after setup, the readings remain visible and the scenario stays stopped. Coverage treats missing or mismatched probe evidence as a setup blocker. Older reports with only a simulation label need a new clean install to count as passing. Lab leaves the original files unchanged.

Both Android probes use the same local HTTP endpoint, including the probe labeled HTTPS. This verifies the simulated Android connectivity signal only. Leave the option out when testing public internet access, certificate trust or the app's own health endpoints.

## Simulate one submission

Use a separate [clean installation](#run-from-a-clean-installation) with synthetic data. Keep other write paths blocked. The exact submission path must belong to the selected route and cannot also be a POST lookup. A matching block rule takes precedence. Use an app that honors the proxy. Direct connections outside Beholder are beyond the scope of these checks.

Beholder routes the first matching POST to `/.well-known/beholder-lab/simulate` on the selected loopback target. It drops the app's headers and query, sets JSON content type and omits the request body, headers and query from capture. A second attempt is blocked and fails the scenario. Lab waits up to five seconds after the UI steps for a completed response. The disposable device keeps its proxy setting until shutdown to contain retries.

### Local receiver with per-run evidence

From the repository root, start the synthetic receiver with Node 24 and leave it running. The command creates a route file without overwriting an existing file.

```sh
(set -C; node scripts/lab-pilot/receiver.mjs > checkout-preview.json)
```

Attach the generated file in **Routes**. Use this service table after the clean-install settings in the module.

```toml
[local]
environment = "checkout-preview"
services = ["cart"]
fixture = { id = "draft-v1", service = "cart", simulate_post = { service = "cart", path = "/cart/submit" } }
```

The sample receiver accepts a single JSON field such as `{"orderId":"demo-42"}` with one to eight digits after `demo-`. It never forwards the body. Its queue and receipt state live in memory. Restart it after 1,024 reservations, including service checks. Use a new file and reconnect it after a restart because the port changes.

The sample receiver advertises `canCancel: true` on its simulation endpoint. A scoped `POST /.well-known/beholder-lab/simulate/cancel` stops only the reserved run identified by `x-beholder-lab-run`. It waits for the pending delivery to exit and rejects subsequent submissions for that run. A follow-up GET must show `cancelled: true`, zero pending and accepted counts, and a null receipt. An already accepted submission keeps its receipt and returns HTTP 409 on cancellation.

For a local simulation, the proxy uses a private copy of the selected routes. A change to a selected route before capture stops setup. Editing Routes during capture does not redirect the active simulation. Lab leaves the global route selection untouched.

Lab creates a fresh run ID and sends `x-beholder-lab-run` on the inventory and simulation checks and on the intercepted POST. Both GET endpoints must return version 2 with the expected environment, fixture, `ready: true`, matching `runId` and `pending: 0` before and after the run. The simulation endpoint also identifies the service and path. It starts with `accepted: 0` and `receiptId: null`.

A successful POST must return HTTP 2xx, echo the run header and include a UUID in `x-beholder-lab-receipt`. Beholder removes both headers before sending the response to the app. Lab verifies that the final receiver count is one and its receipt ID matches the completed response. Check **Receipt matched · Receiver queue empty** in Lab and `baseline.simulation.runId` in the report. This proves simulated delivery only. It does not prove a database commit or an empty Android outbox.

### Verify two submissions together

For two independent receiver processes, run these commands in separate terminals and connect both files in **Routes**. Set the first module's local environment to `east` and the second to `west`. Keep the same service, fixture and simulated path in both modules.

```sh
(set -C; node scripts/lab-pilot/receiver.mjs east > east.json)
(set -C; node scripts/lab-pilot/receiver.mjs west > west.json)
```

Start a clean install in one module, switch to another eligible module with a distinct profile and choose **Run in parallel**. The receiver keeps a separate queue for every run ID, even when both modules use the same route. Open **Run folder** in each module. Under `baseline.simulation`, compare the run IDs and receipt IDs. Each verified delivery has one accepted submission and zero pending submissions.

Use **Stop** on one profile while its POST is pending. Lab requests cancellation from that run's local receiver and checks the queue again. A confirmed cancellation has zero accepted, zero pending and no receipt. A stop after acceptance preserves the receipt. If Lab cannot confirm the outcome, it shows an unverified submission. Inspect the receiver before retrying.

### Check the Android outbox

For a clean install with a local `simulate_post`, add an `outbox` entry to the existing `fresh_install` table. Use a debuggable APK, an emulator with `run-as` and `sqlite3`, and a dedicated table containing only pending submissions.

```toml
fresh_install = { avd = "Lab_1", apk = "demo.apk", version_code = 12, outbox = { database = "app.db", table = "pending" } }
```

Create the empty table at launch and delay the simulated response long enough for a device query. Lab checks the emulator instance and runs a read-only `COUNT(*)` before the POST, while the proxy awaits the response and after it receives the result. It allows up to two seconds for the app to remove the row. Lab never clears the table.

On first launch the database file can appear before its outbox table. Lab retries the initial missing-table read for up to two seconds while the run remains active and the POST has not started. It still requires a measured zero before submission. Errors during delivery and permission failures remain visible.

**Android outbox verified** requires **Before 0 · Sending 1 · After 0**. Open `androidOutbox` in the report for the three counts. A missed observation stays null and fails verification. A stopped run stays stopped even when the app clears the row. Check the receiver separately for acceptance or cancellation. These samples cannot establish row identity, later retries or persistence in another service.

### Verify a stored order and late retries

Add `delivery` to the local fixture of a clean-install submission. The receiver must support scoped cancellation. Use a disposable database and a separate queue. The ordinary in-memory receiver alone cannot verify persistence.

```toml
[local.fixture]
id = "draft-v1"
service = "cart"
simulate_post = { service = "cart", path = "/cart/submit" }
delivery = { order_id = "demo-42", retry_after_ms = 1200, observe_ms = 6500 }
```

If the module uses inline TOML, add the `delivery` field inside the existing fixture. Set a positive minimum retry delay below the observation window of 1–15 seconds. Use a synthetic app that repeats its POST once after a success or a simulated cancellation. Keep the device running until Lab finishes checking the retry.

Lab reads `GET /.well-known/beholder-lab/simulate/delivery` with the same run header as the receiver checks. The response identifies the version, run, environment, fixture, service and path. It must be ready and include a `delivery` object with these fields.

| Evidence | Before | First result | After redelivery |
| --- | --- | --- | --- |
| `database.rows` | 0 | 1 on acceptance, 0 on cancellation | Unchanged |
| `database.orderId` and `database.receiptId` | Both null | Expected order and intercepted receipt, or both null on cancellation | Unchanged |
| `database.cancelled` | false | Matches receiver outcome | Unchanged |
| `externalQueue.pending` | 0 | 0 | 0 |
| `externalQueue.enqueued` and `externalQueue.acknowledged` | 0 each | 1 each | 2 each |
| `externalQueue.retryWrites` and `externalQueue.retryAfterMs` | Both null | Both null | Zero new rows and a delay within the configured bounds |

The pilot uses the helpers in `scripts/lab-pilot`. Supply local adapters for an isolated PostgreSQL database and Redis instance. The SQL adapter runs the statement on a fresh connection with named psql variables and returns its single JSON value. The Redis adapter returns the decoded command response. Keep credentials and container control outside Lab.

```js
import { orders } from "./orders.mjs";
import { delivery, redisQueue } from "./delivery.mjs";
import { receiver } from "./receiver.mjs";

const store = orders(query);
await store.create();
const worker = delivery(store, redisQueue(command));
const server = await receiver(worker.deliver, "checkout-preview", worker.read);
console.log(JSON.stringify(server.routes));
```

Create the tables once in an empty test database. The pilot holds the first message for eight seconds and queues the same message again after 3.5 seconds. A stored cancellation prevents the late message from creating an order. A unique run ID prevents duplicate inserts. Stopping after the commit begins cannot guarantee cancellation.

Lab starts the Android observation window after the first database and queue check. The proxy blocks a second POST to the same simulated route. A missing, early or extra attempt fails the check. The report records elapsed time from the start of this window. The worker measures its own delay from the first acknowledgement. The Android check observes the endpoint, without comparing request bodies. A stopped run stays stopped. Review the delivery result separately.

### Recover after the order commit

Use a dedicated local receiver to interrupt a consumer between the PostgreSQL commit and the Redis acknowledgement. In the existing fixture, set the delivery expectation below. Lab rejects a receiver in the wrong mode before booting a device. The catalog never supplies an executable or a process ID.

```toml
delivery = { order_id = "demo-42", retry_after_ms = 1200, observe_ms = 6500, recover_after_commit = true }
```

In the receiver from the previous example, import `interruptAfterCommit` from `./recovery.mjs` and replace the worker declaration with the following. Use a local module owned by the test operator.

```js
const interrupt = interruptAfterCommit(new URL("./worker.mjs", import.meta.url));
const worker = delivery(store, redisQueue(command), 4500, 3500, interrupt);
```

The dedicated `worker.mjs` entry point uses the same PostgreSQL and Redis adapters as the receiver. Each child opens its own connections to the existing test stores.

```js
import { query, command } from "./adapter.mjs";
import { orders } from "./orders.mjs";
import { redisQueue } from "./delivery.mjs";
import { recoveryWorker } from "./recovery.mjs";

await recoveryWorker(orders(query), redisQueue(command));
```

The first child exits with code 86 after inserting one order. The receiver reads the committed row and the unacknowledged queue head before starting a replacement. The replacement checks the original message and receipt, repeats the idempotent insert, verifies zero new rows and acknowledges the same item. A missing, changed or cancelled order fails recovery. The receiver returns the original receipt only after the replacement succeeds.

The delivery probe exposes `recovery.stage` as `armed` before the submission. After recovery, `stage` is `recovered`. The probe retains the run ID, exit code, database and queue snapshots from the interruption and the replacement write count through the later redelivery. Lab checks these against the original receipt and the current queue. The run report keeps the counts in `delivery.recovery`.

| Checkpoint | Order rows | Pending | Acknowledged |
| --- | --- | --- | --- |
| Interrupted consumer | 1 | 1 | 0 |
| Replacement finished | 1 | 0 | 1 |
| Separate late redelivery finished | 1 | 0 | 2 |

The receiver stays alive throughout this test. The replacement recovers the original queue item. The later redelivery is a separate message and cannot substitute for recovery evidence.

### Recover after the receiver exits

Use a dedicated local receiver per clean install. Keep PostgreSQL and Redis running. Configure the Android outbox and simulated POST as above. Replace the delivery expectation with the following.

```toml
delivery = { order_id = "demo-42", restart_receiver = true, observe_ms = 6500 }
```

Omit `retry_after_ms` and `recover_after_commit`. This scenario checks that the app resolves an interrupted submission through a read. It fails on any second POST during capture.

Create a local child entry point such as `host.mjs` alongside the adapter.

```js
import { query, command } from "./adapter.mjs";
import { orders } from "./orders.mjs";
import { restartReceiver } from "./restart.mjs";

await restartReceiver(orders(query), command);
```

Start the supervisor outside Beholder. Save the printed routes as the local route file. Keep the supervisor alive until the report is complete, then call `server.close()`. Start a fresh supervisor for each attempt.

```js
import { superviseRestart } from "./restart.mjs";

const server = await superviseRestart(new URL("./host.mjs", import.meta.url), "checkout-preview");
console.log(JSON.stringify(server.routes));
await server.restarted;
```

1. Lab records the original receiver instance and checks that this run has no orders or messages.
2. The receiver queues the submission, records a checkpoint in Redis, commits one PostgreSQL row and exits with code 87 before acknowledging the message. The proxy returns HTTP 502 to Android.
3. The supervisor passes the environment, port and previous instance ID to a fresh process. That process loads the checkpoint from Redis, checks the queue head and stored receipt, repeats the idempotent insert and acknowledges the original item after verifying zero new rows.
4. The app requests `GET /cart/submit/status` after the interruption. Append `/status` to the configured POST path. Allow time for the receiver to listen again. Check the returned `orderId` and `committed` flag before clearing the Android outbox. The proxy binds this lookup to the original run and keeps the receipt headers private. An HTTP 502 sent by a live receiver cannot enable this lookup.
5. Lab compares the status receipt with the restored receiver and stored order. It checks for one acknowledgement, zero pending messages and stable evidence across the observation window. The report identifies the GET with `baseline.simulation.viaStatus` and records the final row count in `delivery.afterRecovery`.

The checkpoint is specific to this synthetic pilot. The supervisor restarts a receiver once by default. Both stores stay available.

### Recover after acknowledgement and a dropped status response

Use the same dedicated receiver and outbox. Enable the second interruption in both the scenario and the local supervisor. Lab checks the selected mode before boot.

```toml
delivery = { order_id = "demo-42", restart_receiver = true, restart_after_ack = true, observe_ms = 6500 }
```

```js
const server = await superviseRestart(new URL("./host.mjs", import.meta.url), "checkout-preview", {
  restartAfterAck: true,
});
console.log(JSON.stringify(server.routes));
await server.restarted;
```

The app must retry the status GET after a dropped response. Keep the order in its outbox until the app verifies the returned order ID and committed flag. The second interruption occurs on the first scoped status GET handled by the replacement. The supervisor resolves `server.restarted` when the third process is listening.

| Process | Last operation | PostgreSQL rows | Redis pending | Redis acknowledged |
| --- | --- | ---: | ---: | ---: |
| Original | Exit 87 after the commit | 1 | 1 | 0 |
| First replacement | Exit 88 before sending status headers | 1 | 0 | 1 |
| Second replacement | Return the original receipt on GET | 1 | 0 | 1 |

The first replacement saves its recovery evidence in the same Redis script that removes the message and records the acknowledgement. The second replacement reads that checkpoint, the original run marker and PostgreSQL. It checks both instance IDs, the stored order and receipt, the empty queue and the single acknowledgement. It performs no insert, enqueue or acknowledgement.

Lab requires a transport interruption on the status lookup and a later successful GET for the same run. A regular HTTP error alone does not count. `delivery.recovery.afterAck` records the second exit, order and queue counts, and the number of interrupted lookups retried by the app. This number may include attempts while the receiver is starting. A second POST fails the scenario. A missing checkpoint, mismatched receipt, changed counters or missing exit evidence also fails it.

### Recover a pending order after an Android app restart

Set `restart_client = true` inside `fresh_install.outbox` for the double interruption scenario. This option requires `restart_after_ack = true`. Use an app that can read its pending order at startup and check its status without sending another POST.

```toml
fresh_install = { avd = "Lab_1", apk = "demo.apk", version_code = 12, outbox = { database = "app.db", table = "pending", restart_client = true } }
```

Lab waits for the interrupted status request, force-stops the selected app on its disposable emulator and reads SQLite while the app is stopped. It requires exactly one pending row. Lab launches the app through its launcher activity and verifies a different process ID. It leaves app data intact.

Look for **App reopened with one pending order** and `androidOutbox.relaunched` in the report. Also check the final empty outbox, original receipt, single acknowledgement and unchanged order. The app process restarts while Android and the device proxy stay up.

### Existing external discovery modules

Modules using `[cockpit]` retain their version 1 contract. Select both services and use a dedicated receiver for each run.

```toml
fixture = { id = "draft-v1", service = "catalog", simulate_post = { service = "cart", path = "/cart/submit" } }
```

A sample reply from `GET /.well-known/beholder-lab/simulate` follows.

```json
{ "version": 1, "environment": "br-s2", "fixture": "draft-v1", "ready": true, "service": "cart", "path": "/cart/submit", "accepted": 0 }
```

The receiver must validate synthetic payloads and never forward them. Verification requires an intercepted HTTP 2xx, exactly one additional receipt and a passing fixture check. A fixture-wide count cannot distinguish concurrent runs.

## Results and limits

Each compiled scenario keeps its plan and last result under `runs/_catalog/<module>/<scenario>/<revision>/`. A change to the compiled steps, package, request rules or service source and requirements creates a separate result. Refresh and review a changed file before saving or running again. The browser preview uses example data and cannot run device tests.

See the [delivery plan](./lab-roadmap) for fixture isolation, wider coverage, performance and assisted authoring.

## Coverage and performance

Open **Lab → Results → Coverage & performance**. The canvas connects suites and features to individual tests, matrix variants and catalog scenarios. Select a scenario to inspect its last result, then use **Open scenario** to go to the definition. Drag nodes, pan or zoom to rearrange the view. Each page shows up to four cases. Switch to **Table** to scan all matching cases.

Filter by suite or action catalog, search by name or select a status. The totals count loaded cases within the search and scope. Shared tests count once even when several suites point to the same node. Unreadable definitions are excluded.

**Not run** identifies cases without a result. **Needs rerun** flags a changed test or a pass without a verified test revision. **Blocked** includes setup and driver failures, stopped attempts and incomplete business evidence. **Mixed results** means a recent failure and a current pass share a comparison profile. Investigate the earlier failure before treating the case as stable. The canvas hides previous evidence while the case runs.

### Read a scenario

For a regular test the inspector shows passed steps. For a catalog scenario with business checks, it shows the checks that passed in each layer. Open **Business checks** to see the expected and observed values. Request totals count captured requests attached to steps. Disabled capture and truncated data can leave the count unavailable. A missing count is distinct from an observed zero.

**Scenario** measures the driver run. **With setup** measures the job, including preparation and verification inside the job. It excludes emulator boot and shutdown. Older reports with only job times remain in their own comparison group.

Lab records whether the Android process was present just before the driver started. **Warm app** means it was running. **Cold app** means the process was absent. **Start unknown** indicates insufficient evidence. The process check does not prove that the same process survived a launch. Clean installs are grouped separately.

History comparisons require the same test revision, device serial, layout, APK, driver, start state and capture mode. Lab also distinguishes environments, fixture IDs, pinned draft revisions, active bundles and verified service revisions. **Partial match** indicates missing service, fixture or active bundle evidence. Missing device, layout, APK, driver version or test revision prevents a timing comparison.

Lab reads up to 2,000 samples from the latest 2 MiB of history. Per case, it keeps up to 20 matching observations and plots the latest 12. Median and P95 use successful runs. The change compares a passing run with the prior median. Check the sample count before interpreting a percentile. With fewer than 20 passes the nearest-rank P95 is the slowest passing observation.

### App CPU and memory

Select a case or sort by **Highest CPU** or **Highest peak RSS**. Lab samples the Android app's main process on the assigned device during the driver run. It uses the device's clock ticks and page size, waiting 250 ms between reads. **App CPU** is mean user and system CPU over observed intervals. One fully busy core is 100%. **Peak RSS** is the largest sampled resident set in MiB, including shared pages. **Prior** is the median of available samples from earlier matching passes, one aggregate per run.

Check the sample count and observation duration. Short spikes and launches can fall between samples. CPU requires consecutive readings of the same PID and process start time. A dash means the reading was unavailable. Android can restrict process access. The monitor requires no root or additional package. These values exclude the host emulator and other app processes.

### Verify a comparison

Catalog runs use their own fixture declarations. For regular tests and suites, add an optional local inventory to Beholder's `config.toml`. Use a different fixture ID whenever the starting data changes.

```toml
[lab.comparison]
app = "dev.sample"
target = "http://127.0.0.1:9090"
environment = "local"
fixture = "basket-v1"
service_revisions = { cart = "v1", stock = "v1" }
```

For the specified app, Lab checks the loopback provider's `GET /.well-known/beholder-lab` before and after each scenario. The provider must declare version 1, the configured environment and fixture, `ready = true` and the exact `serviceRevisions` map. A mismatch blocks the run or fails its final check. Make sure the app uses the intended services. The inventory verifies the provider's declarations and does not configure traffic routing.

Expand **Services and fixture verified** to inspect the revisions. Changing a pin or fixture starts a separate comparison group. Restoring a verified profile brings its prior samples back. Older unverified runs stay separate. The active bundle can still be unavailable.

### Change impact

Open **Change impact** and paste repository-relative paths, one per line, such as the output of `git diff --name-only`. Lab matches tests, suites, matrix and catalog files directly. Map source paths to Lab definitions in `config.toml`. A trailing slash matches a directory. Append `#` and a row name or scenario ID to select one variant or catalog scenario.

```toml
[lab.impact]
"src/cart/" = ["suites/cart.toml"]
"src/prices.ts" = ["matrices/cart.toml#large", "catalog/shop.toml#review"]
```

Each affected case appears once. Expand the changed files in its inspector to see why it matched. Review **unmapped** paths separately. The counts show the last known results. Open the affected scenarios and run them against the changed build before treating it as verified. The file list stays in the current view.

## Several devices at once

Open a suite and select devices in **Devices**. Select one for tests that depend on each other. Select several to split independent scenarios. **Add emulators** lets you launch up to four stopped AVDs or [create several](./emulators#creating-a-beholder-ready-emulator) without leaving the suite. New devices are selected after boot. Check the assignments before starting.

With no devices selected, **Assign 2 suites** previews one runnable suite per available emulator, starting with the open suite. The count changes with availability. The preview skips busy devices and conflicting assignments. Review the suite and environment on each row before starting.

Each device starts with the open suite. Assign the same suite to several devices to split its scenarios, or select a different suite on each row. Matrices and folders stay together. Each device keeps the suite order. The device list shows availability, suite, estimated work, current step and result. Time estimates use past run times or step counts. They exclude setup and Android boot time. If a device has no work, deselect it or choose another suite.

Lab reads run progress while the view is visible and work is active. The device list never captures or streams emulator screens. Screen map recording requires a separate explicit action.

Select **Run on 2 devices** for a two-device plan. The button reflects your selection. Each row shows the current phase, step and elapsed time. Choose **Stop** on a row or **Stop all** for the group. To run one test, use **Run** beside it with one device selected, or **Run on…** to choose a device. If the environment specifies a stopped emulator, **Start & run** boots it and runs the suite. The same progress is available in `beholder_lab`.

Each device gets its own capture: its own proxy port and device proxy setting, its own request protection and update-check reading, and requests tagged with the device serial. Runs that turn on local routes can overlap when they ask for the same routes; a different set is rejected with a message naming the routes in use, and the routes return to their previous state when the last run ends. Two clean installs can overlap for local GET requests, scoped drafts or cancellable simulated submissions. POST lookups outside scoped drafts, external discovery and receivers without scoped cancellation still require exclusive access. Beholder rejects a start that conflicts and names the device or routes in the way. Each test writes its report to its own folder, so a test cannot be assigned to two devices at once. A suite folder from Argent (with a `suite.config.yaml`) can be listed in a suite and runs its tests in order.

## Stop on a forbidden state

Use `reject` when even a brief state would be a defect. For example, a fixture that returns HTTP 500 once must offer a retry. An empty catalog is a valid result in the separate empty-data test.

```yaml
name: Recover from a catalog error
mode: regression
before: {text.status: Ready}
steps:
  - tap: lookup
    expect: {text.status: "Service unavailable"}
    reject: {text.status: "Empty catalog"}
  - tap: retry
expect: {text.status: "Item 042 / 100"}
```

A confirmed action fails as soon as one timely observation matches every rejected field. A later update cannot erase the failure. An observation that cannot rule out the forbidden state due to missing fields makes the check inconclusive. The live driver checks text fields. A recording can also use facts from HTTP and SQLite. The rule only covers captured observations.

## Inspect a recorded input

Open **Lab → Library → Replay trace** and select a local trace with an embedded plan. In **Input history**, select an input and an observation to compare the preceding state, that exact sample and the expected values. Intermediate states can differ while the final verdict still passes. An absent field reads **Missing**. A dash means there is no aligned expectation. Plans with conditional steps or shared flows show observations without guessing which step matched by position. Replaying leaves the device and the source trace untouched.

## Compare two recorded runs

Open **Lab → Library → Replay trace → Compare runs**. Select a passing reference and a candidate. Both files are replayed locally. The comparison opens the first differing input. Each row compares the final observation after that input. A missing observation or frame stays missing. Expand a step to inspect it. See **Single trace** for earlier observations, including transient forbidden states.

Prepare each file from an embedded-plan JSON trace and a context file. Use only screenshots you have reviewed. For example, a 720 × 1600 recording can mask the two system bars with these pixel rectangles.

```json
{
  "build": "build-17",
  "fixture": "catalog-retry-v1",
  "layout": "720x1600@320",
  "locale": "en-US",
  "masks": [
    { "x": 0, "y": 0, "width": 720, "height": 76 },
    { "x": 0, "y": 1500, "width": 720, "height": 100 }
  ]
}
```

```sh
node scripts/lab-pilot/pack.mjs trace.json context.json run.review.json 1=lookup.png 2=retry.png
```

The number before each PNG is the one-based recorded input index. Use frames captured after the corresponding input. Omit missing images. The raw review file contains the original PNGs and all trace data. Keep it private. The inspector accepts up to 64 expanded inputs, 12 MiB per file and 48 million pixels across both sides. It requires identical plans, fixtures, layouts, locales and masks. These labels are supplied by the recorder. The reviewer is responsible for checking their provenance.

Replay assigns each recorded input to its position in the expanded plan. Repeated uses of a shared flow keep their own positions. A conditional skip appears separately from an absent input. Unmatched actions stop the comparison. Choose a pixel threshold to flag frames whose changed RGBA pixels exceed that fraction of the full frame after masking. This affects visual review only. A failed assertion still fails, and changing the threshold requires reviewing the export again.

The viewer paints masks into the decoded screenshots before displaying them or generating HTML. Visual changes prompt review. The engine decides the verdict from the trace. Inspect every step, including collapsed steps, before confirming **Save HTML**. Choose a new filename. The offline report contains the visible evidence, including field values and masked images. It requires no server or network. Anyone with the file can read it and a local copy cannot be revoked.

### Open a temporary browser review

After reviewing and exporting the comparison, run `node scripts/lab-pilot/session.mjs comparison.html 10` in a private interactive terminal. Open the displayed address on this computer. Use the username `review` and the temporary password shown in the terminal. Decline password storage. The password and report stay out of the URL.

This opt-in session serves one snapshot from memory on IPv4 loopback. It has no device access or directory listing. A session lasts 1 to 60 minutes, with a default of 10. Press Ctrl+C to revoke it early. Expiry and revocation stop future access. They cannot retract an open page or a saved copy. Keep the original export private. Do not forward the port.

## Compare a pilot

`cargo run -p bh-engine -- pilot study.json` compares paired runs against a table of independently chosen verdicts. Keep input in collection order. Give every run a unique ID and identify the equivalent fixture revision used by both runners. Measure the same interval on both paths. The following abbreviated study intentionally blocks adoption.

```json
{
  "version": 1,
  "expected": {"healthy": "pass", "duplicate": "fail"},
  "pairs": [{
    "layout": "compact", "case": "healthy", "candidateFirst": true,
    "candidate": {"id": "a", "fixture": "cart-v1", "durationMs": 1950, "verdict": "pass"},
    "reference": {"id": "b", "fixture": "cart-v1", "durationMs": 2100, "verdict": "pass"}
  }]
}
```

Record `wrongTarget` and `duplicateInput` as booleans on each run only when independently checked. Omit unverified values. Add measured `authoringMs` and `repairMs` at the study level. The report shows mismatches, accidental passes, false failures, unverified inputs, median duration and nearest-rank p95 by layout. A candidate that passes an expected inconclusive case counts as a false pass.

Collect at least 30 pairs per layout on two layouts, alternate runner order, and include known-good and faulty cases on each layout. Exit 2 lists blockers. Exit 3 indicates invalid data. Exit 0 clears the measured criteria for review. The command never changes the Lab driver.

## Record, review and repair a case

Open **Lab → Library → Case editor** on desktop. The experimental editor uses the running Screen Map session for recording and the per-action engine for device runs.

1. Start capture for one test app, enable mapping with taps, and choose **Record taps**. Use the emulator, check that the last tap has appeared, then choose **Finish recording** before stopping mapping. The editor uses only events from this recording. A changed session invalidates the draft.
2. Resolve unidentified taps using stable app IDs. Enter a text field ID, the starting text and expected text. Choose **Review checks**. Both values must be explicit and distinct.
3. Edit YAML and select **Validate edits** to refresh the preview. **Fix ID** updates matching tap targets throughout this plan and its shared flows. It preserves notes, conditions and order checks. **Save YAML** writes a validated plan to a location you choose.
4. Open a standalone plan or a trace with **Open plan**. **Check trace** compares the current plan with recorded inputs and observations without changing the original evidence. A repaired selector requires a new recording to demonstrate the updated input.
5. Stop mapping, restore your fixture, and check the serial and package. **Run on device** asks before sending real input. **Stop run** takes effect between driver calls. The live UI adapter supports the tap and text subset. Use **Check trace** for order evidence or a granted agent with the order adapter. Unsupported live checks stop before input.

Check the number of affected tap definitions before applying a fix. Shared flows count once per definition. **Undo fix** restores the last validated plan and clears the repaired result. The editor keeps the draft in memory. Save before opening a different file or starting a different recording. It does not modify existing Argent suites or a global selector dictionary.

For a human pilot, time one uninterrupted case. **Record to review** measures from recording readiness through successful validation. **ID repair** measures from choosing the ID through successful repair validation. Both include time spent idle in the editor. Enter the two millisecond readings into the pilot study only after verifying the result. The editor never submits them or enables migration.

## Run the synthetic pilot in CI

The manual **Android Lab pilot** workflow targets a dedicated disposable Linux runner labeled `beholder-android`. Keep it isolated from production apps and data. It uses a provisioned Rust and npm cache, Node 24.2 or later, ADB, Argent and a running Android emulator. Only dispatch trusted revisions. No workflow runs on pull requests or pushes.

Prepare the synthetic `dev.beholder.probe` APK independently and bring it to the foreground. The screen must expose clickable IDs `one` and `two` and the text ID `total`. The first button restores `Cart 1 / 50`, the second sets `Cart 2 / 100`. Supply the expected SHA-256 from the trusted build and the emulator serial as repository variables `BEHOLDER_PILOT_APK_SHA256` and `BEHOLDER_PILOT_SERIAL`. The runner verifies the installed APK before each plan and stops on a mismatch. It never provisions a device or installs an APK.

For a local run, set `BEHOLDER_SERIAL` and `BEHOLDER_APK_SHA256` in the process environment. Run these commands from the workspace root.

```sh
cargo build -p bh-engine --offline --locked
npm test -- scripts/lab-pilot/pilot.test.mjs
node scripts/lab-pilot/pilot.mjs
```

Choose `cart` for reset and quantity change or `reset` for just the prerequisite. Locally use `BEHOLDER_PILOT_SCOPE` and optionally `BEHOLDER_REVISION` for the commit. Both plans require matching live and offline decisions. The pilot checks the installed build again after each run, requires a complete trace and verifies the confirmed tap target and count. An already satisfied reset may send no input. The quantity change must send exactly one tap.

The JSON summary includes the workflow commit, expected build, selection, expected outcomes and statuses. A setup error fails the current job. Later or unselected cases stay untested. No trace or device serial enters the summary. Keep existing suites on their current runner pending review of the paired pilot.

## Explore faults offline

Choose **Lab → Library → Replay trace → Healthy order → Explore faults**. Start from a passing trace and inspect the expected and observed verdict for each change. A mismatch identifies an engine or evidence contract problem. Simulated faults never count as device coverage.

With Node 24 and a local engine build, run `node scripts/lab-pilot/explore.mjs trace.json 42`. Use the same version 1 trace and unsigned 32-bit seed to reproduce the same sample. The check changes one input, observation, request, receipt or row count per copy. It evaluates up to 24 variants and reports the untested count. Choose **Check remaining** in Lab or append `--all` on the command line to exhaust the defined single faults. Lab can pause and resume from the last completed batch. Orders include a preexisting row, a rejected or late receipt and a second acceptance. Exit 0 means all generated cases matched, 1 indicates a mismatch, 2 indicates partial coverage and 3 indicates invalid input or an execution error. The report omits app data.

## Review paired results in a browser

Run `node scripts/lab-pilot/review.mjs study.json review.html` with the local engine built. Choose a new output path. Open the HTML offline and filter pairs with verdict mismatches or input concerns. An expected failure counts as a match. The input column distinguishes verified input, missing checks and confirmed problems.

The command validates the study with the pilot engine and refuses mismatched fixture revisions. Layout and case numbers follow first appearance. The report includes verdicts, timings, input status and the count of open criteria. It excludes raw labels, identifiers, screenshots, payloads and traces. Review timings and outcomes before sharing a file. Nothing is published automatically.

## Review a repository retry model

This optional experiment checks one question. Can a retry after a lost response commit a second row for the same operation? Choose one client file and one service file in local Git checkouts. Inspect the files first and keep sensitive paths and code out of the review.

```sh
node scripts/lab-pilot/audit.mjs client/send.ts service/save.ts review.json
```

The scanner uses Beholder's TypeScript parser and local Git metadata. It reads only the two selected JS or TS files, capped at 256 KiB each. It skips symbolic links, hidden paths, common build and dependency directories and common secret filenames. It never installs or executes the selected projects. The new JSON file carries relative paths, revisions, file change flags, candidate line numbers and parser status. A changed file is compared against HEAD. Exit 2 indicates an unsupported file, parse error or more than 50 candidate lines. Exit 3 indicates a rejected scope or output error.

1. In **Lab → Library → Repository audit**, open the source review. Check the revision and any uncommitted changes. A literal fetch POST, a post method or a possible write call is only a candidate.
2. Select both call sites after confirming they describe the same operation. Choose whether the service commits once per request or once per operation ID. The parser cannot infer transaction semantics or delivery guarantees.
3. Inspect the control and paths with one to three lost responses on the freeform canvas. The model assumes one user, a stable ID and a final successful response. A counterexample describes those assumptions. An unsupported source stays inconclusive.
4. Select a path with lost responses and choose **Run in Lab**. Node 24 starts three independent loopback receivers. Each uses a new in-memory SQLite database. One is a healthy control. Two deliberately drop the connection after committing each of the first one to three requests. One inserts on every request, the other enforces a unique operation ID. Compare the observed row count after every POST with the model and check the final receipt. The chosen repositories and Android devices remain untouched.
5. When all three paths match, **Save regression** writes a new JSON case. Reopen it with **Open review or regression** and choose **Run in Lab**. It retains the retry count and one-row invariant. It contains no source, URLs, device identifiers or prior results.
6. To examine an actual app, choose **Replay order trace** to inspect independent HTTP receipts and SQLite counts from a JSON trace. Compare the build, target and operation manually. A fixture result cannot establish a bug in a checkout.

## Isolate checkout services

The synthetic checkout pilot gives each run a loopback listener on an OS-assigned port and a fresh session. The test app requests `GET /session` once, then uses the returned scope for catalog and payment preview reads. Each action opens only its expected route. Wrong scopes, extra requests and writes invalidate the run. A simulated disconnect closes the payment connection while reserving that listener for recovery. No order receiver is attached.

Run `npm test -- scripts/lab-pilot/service.test.mjs` to exercise cross-session rejection and concurrent service faults without devices. Shared Cockpit environments keep their existing reservation rules.

### Verify synthetic sign-in

Start one `syntheticIdentity(callback)` from `scripts/lab-pilot/identity.mjs` per run. Register an exact `http://127.0.0.1:<port>/callback` listener on a dedicated unprivileged port. Use the returned `clientId` and the provider's loopback `port`. The fixture creates an ephemeral test subject without collecting credentials.

1. Send `GET /authorize` with that client ID and callback, `response_type=code`, `scope=lab.preview`, a fresh state value and an S256 PKCE challenge. Verify the returned state in the client.
2. Exchange the code within 60 seconds using a form-encoded `POST /token` with the same registration, `grant_type=authorization_code` and the verifier. Only one exchange can succeed.
3. Use the returned bearer token for `GET /userinfo`. It expires after five minutes. Close the provider when the run ends to invalidate the session immediately.

Run `npm test -- scripts/lab-pilot/identity.test.mjs` to check concurrent redemption, session isolation, expiry and rejection of unexpected callbacks. Keep codes, tokens and verifier values in memory.

This fixture only serves the local pilot. It does not issue signed ID tokens or establish compatibility with an installed app. Use a supported test configuration for the app's issuer, client registration and return path. Leave the Lab guard enabled.

### Require sign-in for a checkout preview

Give each checkout its own provider and callback. In the pilot driver, pass the provider as the fourth argument to `checkoutService("control", false, backend, identity)` from `scripts/lab-pilot/service.mjs`. Use the same `sharedCheckout()` backend for both runs if you need shared receipts.

Send the bearer token with every request, starting with `GET /session`. Arm `lookup` before the catalog read and `payment` before the preview. A missing, expired or unrelated token returns HTTP 401 without consuming the armed action. With a shared backend, require two receipts from `checkout.verifyReceipts()` per run. Close each checkout and provider in a `finally` block. Existing pilots that omit the provider retain their original session flow.

Run `npm test -- scripts/lab-pilot/identity.test.mjs scripts/lab-pilot/shared.test.mjs` to check the access rules and shared service locally.

The Android control used two device shell clients, each with its own loopback connections. Keep these results separate from app navigation. A successful preview confirms a read of the synthetic fixture. It does not place an order or prove that the installed app can sign in.

### Prepare a private preview pair

Start Beholder with Node 24, Android platform tools and two dedicated Android emulators. The Android shell needs `nc`, `xxd`, `base64` and `sha256sum`. Use an isolated ADB server. For a packaged desktop launch, set the private pair in `config.toml`. Replace both example values with your own.

```toml
[lab.preview]
fleet = "/absolute/path/to/pair.json"
adb_port = 41234
```

Lab reads these settings on refresh and again on run. Only the synthetic checkout child process uses them. The port must match the manifest, use loopback and be between 1024 and 65535, excluding 5037. A mismatch blocks discovery before ADB is called. Refresh after changing the pair.

For command-line launches without this section, set `ADB_SERVER_SOCKET` to `tcp:127.0.0.1:<port>`, `ANDROID_ADB_SERVER_PORT` to that port and `BEHOLDER_LAB_FLEET` to the absolute path of the file. Both launch methods use the same private JSON format.

| Field | Value |
| --- | --- |
| `port` | Private ADB port as a number |
| `devices` | Two emulator serials mapped to their distinct AVD names |
| `transports` | The same serials mapped to current transport IDs as strings |
| `instances` | The same serials mapped to distinct boot UUIDs supplied with the emulator's `-id` flag |

Keep this file outside the repository. Use the dedicated server's `adb devices -l` output and verify each AVD with `adb -s SERIAL emu avd name` and `adb -s SERIAL emu avd id`. Update the file after every restart. The four-device checkout uses a separate manifest.

Open **Lab → Start → Practice → Synthetic checkout** or choose **Synthetic checkout** in **Live devices**. Select **Refresh devices** after updating the fleet. Confirm the two serials before choosing **Run both devices**. Each row follows the emulator connection, sign-in, catalog and payment preview. Select any node to inspect its checks. Use the stop control on a device to cancel just its run.

**Both previews verified** requires overlapping sessions, four matched receipts and no outstanding work. A stopped device leaves the pair incomplete even when its peer passes. Expand **Run folder** to locate the independent results and shared counters in `summary.json`. This control exercises the service through Android shell clients. It never installs an APK or submits an order.

The pilot checks the exact device inventory and rechecks the selection when the run starts. Each device gets temporary reverse tunnels to its own provider, callback and checkout. The Android shell uses only loopback requests. Lab keeps codes and bearer tokens out of progress messages and reports. It closes the provider and removes its own mappings when each device finishes. The paired result requires two receipts per device, overlapping sessions and no outstanding work.

### Compare two warm suites

Use `node scripts/lab-pilot/benchmark.mjs <folder>` with Node 24 to analyze an isolated Lab run. Keep the raw recordings local. The command reads three JSON Lines files under that folder.

- `events.jsonl` contains `{mode, start, end}` per round in epoch milliseconds. Use `serial`, `parallel` or `warmup` (excluded).
- `lab/runs/history.jsonl` is the Lab job history. Keep a fixed suite on each device. Run the suites one after another or dispatch both together.
- `samples.jsonl` contains `[epochMs, {processKey: [group, cumulativeCpuSeconds, residentMiB]}]` per sample. Key each process by PID and start time. Sample both devices and the same process trees every 100 ms, starting before dispatch and ending after completion.

Add `startup` to each measured event to distinguish `warm` from `cold-app`. For the latter, stop the app on both devices and confirm neither process exists before dispatch. Android stays running. For service-backed rounds, also supply a fixed `serviceRevision` and the positive integer `requests` observed during that window. The analyzer rejects mixed or incomplete profiles, counts requests and omits the revision identifier. Older logs without these fields can be analyzed together.

The report checks job success, profile equality, suite overlap, equal round counts and sampling gaps over 250 ms. It returns per-round measurements and medians without device or test identifiers. CPU at 100% means one core. Compare only runs with the same starting conditions and external services. See [matched warm runs](./lab-roadmap#matched-warm-runs).

### Run four draft scenarios in parallel

This opt-in pilot needs four disposable emulators on a private loopback ADB server. Use a separate Argent home with updates disabled and the same server port. Preinstall the approved synthetic checkout probe and the matching Android DevTools helper shipped with Argent. Argent may provision its helper on first use. The runner checks both installed APK digests before invoking the driver. It needs Node 24, Python with SQLite `deserialize` and a local `bh-engine` binary.

Keep a trusted manifest outside Git. Read the transport IDs from the dedicated server after verifying its four AVDs. The order of the devices assigns control, empty catalog, HTTP 500 with retry, and connection loss after save. Use the SHA-256 of each local APK and of the embedded `assets/index.android.bundle`.

```json
{
  "port": 64512,
  "devices": {"emulator-5640":"LabA","emulator-5642":"LabB","emulator-5644":"LabC","emulator-5646":"LabD"},
  "transports": {"emulator-5640":"1","emulator-5642":"2","emulator-5644":"3","emulator-5646":"4"},
  "build": "<checkout apk digest>",
  "bundle": "<javascript digest>",
  "helper": "<argent helper digest>"
}
```

```sh
export ADB_SERVER_SOCKET=tcp:127.0.0.1:64512 ANDROID_ADB_SERVER_PORT=64512
export ARGENT_HOME_DIR="$LAB_HOME/argent" BEHOLDER_ENGINE="$PWD/target/debug/bh-engine"
node scripts/lab-pilot/parallel.mjs fleet.json reference
node scripts/lab-pilot/parallel.mjs fleet.json candidate --seed-defect
```

The runner reserves guest port 18792 without replacing a reverse mapping. All four apps must be ready with zero drafts in their new scopes before any tap. Only payment preview is reachable. The overlap in `summary.json` measures the common interval of the four first live driver commands, including observations. Each `.json` trace combines confirmed inputs with UI, request and scoped SQLite evidence. Open the matching `.review.json` pair in **Lab → Library → Replay trace → Compare runs**.

The seeded server case must fail on its first input when a 500 appears as an empty catalog. The other three must pass. A successful command means all expected outcomes matched. A failed setup, ambiguous observation, missing interruption, unexpected request, mismatched outcome or absent overlap prevents a successful batch. Use a fresh output directory each time.

### Run the four scenarios from Lab

Start Beholder with the [private restore session](#connect-a-private-restore-session) configured. Choose **Lab → Library → Parallel checkout** and review the four assignments before selecting **Run on 4 devices**. Lab checks the fleet manifest again, verifies the private transports, AVDs and both installed APKs, then restarts the synthetic probe on each device.

Each device gets a separate Beholder HTTP proxy, request history and reverse mapping to its own loopback entry point. This capture is limited to the probe. It leaves Android's system proxy, certificates, the Routes selection and unrelated captures alone. The four entry points use one shared checkout service. A verified row requires matching HTTP paths and statuses, service receipts, UI observations and the expected SQLite draft. The HTTP count includes session setup and interrupted requests. Only completed business reads get receipts.

**Stop** targets the selected job and device. Lab lets the current device command settle, skips further actions and releases that device's reverse mapping, service and proxy. When the pilot opens an Argent screen channel in a fresh private session, Lab stops that driver on the selected serial and checks the channel closed. The other scenarios continue. Preexisting screen channels stay open. If ownership changes, Lab refuses to remove a replacement mapping. Cleanup errors appear on the affected row. A failure to identify the fleet before input stops preparation for all four.

Open **Run folder** for the new output path. Each run has a separate folder under `lab-checkouts` in Beholder's app data. Check `summary.json` for each device's result and the shared queue. A partial run cannot establish four-way overlap. The action catalog supports two concurrent local clean installs with GET requests, scoped drafts or cancellable simulated submissions.

### Verify isolation on a shared checkout service

Use the same private fleet and installed probe. Each device keeps its own loopback entry point for the initial session. Add `--shared` to send catalog and payment preview reads to one local HTTP service with one in-memory queue and receiver.

```sh
node scripts/lab-pilot/parallel.mjs fleet.json shared-reference --shared
node scripts/lab-pilot/parallel.mjs fleet.json shared-candidate --shared --seed-defect
```

The service holds the first reads until all four sessions have a request in the queue. Each entry point issues a single-use request ID for the exact route and session. The receiver checks that identity again before applying the scenario response. Closing a session cancels its pending work. Responses must match the receipt, including the request ID, session, path, status and body.

Check `summary.json` for a peak queue depth of four, positive driver overlap and zero unmatched deliveries, refused requests, open sessions, tickets and queued messages. Each case must have one receipt per completed exchange. The reference expects 2, 1, 3 and 2 receipts respectively. With the seeded defect, the retry case stops at its first response. A dropped connection has no receipt.

Run `npm test -- scripts/lab-pilot/shared.test.mjs` to challenge the receiver with crossed, repeated and late deliveries without emulators. These receipts cover synthetic reads only.

Run `cargo test -p beholder --lib four_local_runs` with Node 24 to exercise four separate proxy instances against the same [local submission receiver](#local-receiver-with-per-run-evidence). All four use the same route table and send identical data. Each must match its own receipt and reject evidence from another run. The desktop catalog still reserves one run at a time while capture and device lifecycle are shared.

### Resume a verified draft

A passing control, retry or loss run saves a `.draft.json` record alongside its trace. Keep both files together in a trusted directory. The record links to the original trace by SHA-256 and captures the pre-payment screen, next action, scoped SQLite result and service history. The digest detects changes to the trace. It does not authenticate the author.

```sh
node scripts/lab-pilot/parallel.mjs fleet.json resumed --restore reference server server
node scripts/lab-pilot/parallel.mjs fleet.json interrupted --restore reference control loss
```

The first command reproduces the retry and resumes at the saved draft. The second uses the same steps through save and changes connectivity at payment preview. A source with an empty catalog has no saved draft. A server retry cannot be substituted for a different prefix.

Restoration here means rebuilding the state through verified inputs. The runner validates the source against the built-in plan, replays it offline, then launches a fresh session with its own service and SQLite scope. Before continuing it rereads the device, active bundle, display and locale and checks the service history, pending work, rejected requests and connection state. Any difference stops execution. The new trace includes the repeated inputs. Its summary records the source digest. The original remains untouched.

This pilot does not rewind a VM, reset shared services, inspect external queues or restore a submission receiver. It only supports the synthetic read-only service and scoped draft. Keep production and shared environment runs separate.

### Connect a private restore session

The desktop checkout pilot uses the bundled Lab scripts and Node 24 from the app's PATH. Start Beholder with the local `bh-engine` executable beside it or pass its absolute path as `BEHOLDER_ENGINE`. Opening a saved draft replays the source offline. It sends no device commands. Keep the original trace and draft in the same trusted folder. A matching review packet supplies optional screenshots.

For Android input, launch Beholder from the same isolated environment as the four-device pilot. Pass the absolute path of the trusted, current fleet manifest in `BEHOLDER_LAB_FLEET`. Keep the private ADB socket, server port and Argent home from that session. Leave the manifest unset for offline inspection. Never select a manifest from an imported run as a device grant.

Lab checks the source and target again before starting. A different trace, manifest or transport requires a new review. One restoration holds an exclusive Lab reservation, stops before a subsequent action when requested, and writes to a new folder under the app's local data directory in `lab-restores`. The original folder stays untouched.

### Restore a state on the canvas

1. Open **Lab → Library → Restore state** or **Live devices → Restore state**. Choose **Open run folder** and select the original checkout folder. Use the folder containing the trace and the matching `.draft.json` file.
2. Choose **Source run**. The canvas shows the saved draft and the original path to payment. Open any recorded node to see the full frame, SQLite count and request status. Without a private fleet, the inspector stays in review mode.
3. Under **Continue with**, keep the same case or choose a compatible branch. For example, choose **Standard checkout** as the source and **Connection loss** as the continuation. A dashed line marks the plan. No input has been sent yet.
4. Review the named emulator and transport. **Confirm restore** restarts the test app and sends live taps. **Stop restore** requests cancellation before the next action. Wait for the active driver call to finish.
5. Follow the restored path and check the draft count and HTTP result. **New run folder** gives the path to the new trace, draft, review and summary. The summary links to the original by digest. The detached result remains available even after leaving the canvas.

### Verify a packaged macOS build

Point `BEHOLDER_TEST_APP` at the local Tauri release bundle. The test compares its restore scripts with the source files and runs the inspector from an isolated copy of the declared resources. This catches stale scripts and missing imports without contacting a device.

```sh
BEHOLDER_TEST_APP="$APP" npm test -- scripts/lab-pilot/bundle.test.mjs
```

Run the packaged app with a separate bundle identifier, app data directory and the private session above. Use a disposable copy of the verified fleet manifest for `BEHOLDER_LAB_FLEET`. Record the original run's file hashes before opening the native folder picker.

1. Select **Standard checkout → Connection loss**. Cancel at confirmation. Verify that no run was created.
2. Open the confirmation again. In the disposable manifest only, change the selected transport to an unused positive ID. Leave the devices connected. Confirm and check that Lab requests a fresh review before creating a run. Restore the verified manifest and reopen the source folder.
3. Confirm each case below. Check **Restoration verified** and **Payment preview reached**. Each result must have one scoped draft, zero unexpected requests and its own folder.

| Source | Continue with | Confirmed inputs | Expected evidence |
| --- | --- | ---: | --- |
| Standard checkout | Standard checkout | 3 | Catalog and payment preview return HTTP 200 |
| Standard checkout | Connection loss | 4 | One dropped request, one draft while offline, then HTTP 200 |
| Server retry | Server retry | 4 | Catalog returns HTTP 500 then 200, payment preview returns 200 |

Open the new run folder from Lab. Inspect the final frame and verify that the SQLite count and HTTP status match the trace. Compare `parentSha256` in each summary with the SHA-256 of the original source trace. Check that all original file hashes still match and that the checkout reverse mapping on port 18792 is gone. The empty catalog has no saved draft to restore.
