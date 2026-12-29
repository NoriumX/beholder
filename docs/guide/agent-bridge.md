# Agent bridge

Beholder ships a local MCP server named `beholder-mcp`. Use a client that can start a process over stdio on the same machine and under the same OS account as Beholder. Use the server that shipped with your desktop build. A newer server can list tools that an older desktop cannot execute.

## Connect a client

1. Open Beholder and go to **Settings → Agent Bridge**. Check that the bridge is active.
2. In **Client setup**, choose **Full bridge**, **Lab proposals** or **Lab read only**. Copy the generated client snippet. The tool scope applies when the client starts that command. The executable reads the current port and token from `~/.beholder/agent.json` on each request. Keep that file private.
3. Reload the client and call `beholder_capabilities`. Check `desktop_connected`, `permissions`, `blocked`, `lab_configured`, `capture` and `mapping`. Compare `sidecar_version` with `bridge_version`. If they differ or a new tool is missing, use the executable shown in Client setup and restart the MCP connection. Listing tools alone only proves the executable is working.
4. For device work with **Full bridge**, call `beholder_devices` to get an online serial and see which devices Lab is using. Pass the exact serial to `beholder_apps` to find a package. Use `beholder_focus` to check the capture target.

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
| `capture` | `beholder_capture_start` may install the capture CA and configure a proxy. Each serial is captured on its own. `beholder_capture_stop` ends the capture of the serial you pass and leaves the others running. |
| `metrics_write` | Save a whole capture with `beholder_save_snapshot` and select or clear a baseline with `beholder_set_baseline`. |
| `metrics_delete` | Permanently remove one saved capture with `beholder_delete_snapshot`. Requires its ID and `confirm=true`. Ask the user before removing it. |
| `console` | `beholder_console_start` and `beholder_console_stop` control logcat on one device. |
| `routes` | `beholder_route_set` toggles an existing key. Disable a conflicting route before enabling another for the same host and prefix. `beholder_routes_reload` reads the configured route files again. |
| `mocks` | `beholder_mock_set` adds or replaces a mock, `beholder_mock_enable` turns one on or off and `beholder_mock_remove` removes one or all. Mocks are saved and survive a restart. A mock makes Beholder answer matching requests itself, so the app sees data that the real service did not send. See [Mocks](./mocks.md). |
| `hosts` | `beholder_host_set` toggles an existing host rule in the local configuration. |
| `apks` | `beholder_apk_install` installs a regular APK file listed in the downloads folder. It can update an installed app. |
| `doctor` | `beholder_doctor` runs host or device diagnostics. Repairs stay manual. |
| `lab_act` | `beholder_act` sends one real tap through Argent on a selected Android emulator. Also requires `lab_runs = true`. See [action evidence](./lab-catalog.md#inspect-one-action). |
| `lab_impact` | Map supplied paths and evaluate explicit retry assumptions against review metadata. |
| `lab_reports` | Read coverage, comparison and audit summaries with temporary case identifiers. |
| `lab_plan` | Share catalog structure, discover missing paths and validate a draft against the installed compiler. |
| `lab_propose` | Queue a validated proposal in memory. The user reviews it before any file changes. |
| `lab_edit` | `beholder_lab_create_test`, `beholder_lab_create_matrix`, `beholder_lab_set_rows`, `beholder_lab_create_suite`, `beholder_lab_save_suite`. Supply the complete list when replacing rows or suite scenarios. |
| `database` | `beholder_db_preview` and `beholder_db_apply` can change live rows on the selected device. An authorized agent can perform both steps. |

## Discover missing scenarios

Start with `beholder_capabilities` and `beholder_lab_context`. Pick a catalog file and its current revision. Use `beholder_lab_discover` for a read-only preview. Pass the same arguments to `beholder_lab_suggest` to queue up to five ready paths in **Lab → Library → Catalog overview → Agent review**. This second operation requires both Lab planning and Lab proposals. Neither operation saves a case or touches a device.

```json
{"file":"catalog/shop.toml","revision":"current-revision","action":"open"}
```

Omit `action` to scan the module. To narrow a search, choose the exact ID of an action. On a prepared screen this also allows the action’s entry state as a starting point. Clean installs keep their declared starting states.

The search follows matching exit and entry states, identifies unused actions and new transitions, and skips repeated actions. It expands each action once, with limits of 64 actions per path, 4,096 inspected edges and 12 suggestions. Check `limited` and `unreached` for gaps. A structural match says nothing about the outcome of a run. Use `beholder_lab_coverage` with the separate reports grant for execution evidence.

Use synthetic values supplied by the tester to complete `needsInput` drafts. Validate and propose them individually. Resolve `needsServices` and `needsReview` locally. Newly discovered paths include the recorded UI checks only. Review the entry state, inputs, possible writes and business expectations before saving. Repeating a suggestion returns the same pending IDs until a review or catalog change.

## Connect a Lab client

Pass `--lab-read-only` as the single argument to the bundled command for planning or reporting. Use `--lab-only` to also allow proposals. Each profile filters discovery and rejects calls outside its scope. The app checks module grants separately on each call. Run without arguments for the original bridge.

The profile limits that stdio process. All local clients share the desktop grants. An agent with independent shell or filesystem access under the same account can start another client. Restrict those permissions separately. Action names, states, relative catalog filenames and parameter names are shared by planning. Use synthetic labels and inputs.

1. Check `beholder_capabilities` and the tools listed by this client. Enable **Lab planning** and, if needed, **Lab proposals** in Agent Bridge.
2. Call `beholder_lab_context`. Pick a file and its revision. Use the returned action IDs in order. Use a matching template ID to retain business checks. Supply all parameter values explicitly.
3. Send the same object to `beholder_lab_validate` and then `beholder_lab_propose`. Replace the revision below with the one returned for the [sample catalog](./lab-catalog.md#example-definition).

```json
{
  "file": "catalog/shop.toml",
  "revision": "CURRENT_REVISION",
  "name": "Review the discount",
  "actions": ["open", "total"],
  "template": "open-draft",
  "values": { "amount": "$49.00" }
}
```

For a new path, supply `feature` and `requires`. Missing interactions require recording in Lab. Identical pending drafts share a receipt. The session holds up to 32 drafts. The client cannot accept them through these tools.

### Review a proposal

Open **Lab → Library → Catalog overview → Agent review**. Select a draft and choose **Review proposal** to inspect the ordered actions, interactions, parameters and inherited checks on the canvas. Edit individual fields as needed. If the order or actions are wrong, dismiss the draft under **Library → Agent proposals** and ask the MCP agent for a corrected proposal. **Accept & save** creates a separate scenario and removes the pending draft. Run it from the catalog after reviewing the environment. The dismiss button drops only the pending draft. Closing Beholder clears this in-memory inbox.

After an edit to the catalog, choose **Revalidate changes** and review the updated plan. An invalid template or disconnected step requires a fresh proposal. A rejected save leaves the draft available.

### Check the Codex connection

Use two synthetic catalog modules with separate clean install profiles. Enable **Lab planning**, **Lab proposals** and **Lab reports**. Leave **Lab runs** off. Start a fresh Codex session with the **Lab proposals** snippet. If Codex can list older Lab tools but cannot see `beholder_lab_propose`, check the configured executable and restart the MCP connection.

Ask Codex to prepare two drafts with this prompt.

> Check Beholder capabilities and read the Lab catalog. Pick one navigation template with business checks in each of the two synthetic modules. Keep its action order and starting condition. Give each draft a distinct name. Validate both drafts and propose each valid one. Stop for review.

1. Confirm that `desktop_connected` and `lab_configured` are true. The scoped tool list should include `beholder_lab_propose` and omit `beholder_lab_run`.
2. Resend the first proposal unchanged. Expect the same pending receipt and exactly two cards in **Agent proposals**. Neither catalog should change or launch a device.
3. Expand **Business checks** on each canvas. Verify the actions, state transitions and expectations against its template. Accept one draft and confirm the other remains pending.
4. Accept the second draft. Ask Codex to refresh `beholder_lab_context`. Each module should retain its original scenario and list one new scenario with `businessChecks` enabled. Keep the new file and scenario ID pairs for the report query.

## Summarized Lab evidence

With **Lab reports** enabled, call `beholder_lab_coverage` for up to 100 cases per page. Follow `nextOffset` with `offset`. Limit scope with a Lab-relative `file` and optional `row` (scenario ID or variant). Shared suite cases count once. An empty match or a nonzero problem count needs investigation. Handles expire when the main window reloads or the case disappears.

- Send a returned `caseId` to `beholder_lab_compare`. The latest timing is compared with the median of earlier matching passes. Inspect the basis, sample count, p50, p95, CPU percentage and peak RSS in bytes. Treat exploratory comparisons as provisional. A missing metric remains null.
- Send the same handle to `beholder_lab_audit` for counts by layer. A layer with zero checks has no assertion evidence. Missing observations differ from failed checks.

Reports use the running desktop window and the same coverage calculations as the canvas. Responses omit filenames, rows, screenshots, request data, assertion values and selectors. These limits apply to these summary tools. The original unrestricted client can access more detailed tools.

### Verify two accepted scenarios in parallel

Keep the Codex connection scoped to proposals and reports. Use separate [clean install profiles](./lab-catalog.md#run-from-a-clean-installation) with [run-scoped draft counters](./lab-catalog.md#run-drafts-side-by-side). Confirm the disposable profiles, APK and loopback routes before starting either case.

1. Ask Codex to call `beholder_lab_coverage` once per accepted case with its `file` and `row`. Use the saved scenario ID for `row`. Expect one untested case per query and two distinct handles.
2. In **Coverage & performance**, select the first new card and choose **Open scenario → Run clean install**. Return to the canvas, open the second new card and choose **Run in parallel**. Check both selected names against the proposals. Opening a module directly can select its original template.
3. Query both cases during the run. Both should be running. After cleanup, refresh coverage and ask Codex to audit, diagnose and compare each returned handle. Check the layer counts against the canvas and confirm there are no missing observations. Untouched templates still count toward the unfiltered catalog total.
4. Verify the two local reports independently. Match each attempt to its profile, serial, report folder and both draft snapshots. Check the provider log for the same run ID on every stage and event. Confirm zero orders, outbox rows, pending messages and cumulative enqueues.
5. Measure overlap from the two matching records in `runs/history.jsonl`. For each record, the scenario ends at `scenarioAt + scenarioMs`. Subtract the later start from the earlier end. A positive result proves the scenario windows overlapped. Emulator startup alone cannot establish this.

For a repeat, keep the catalog and fixture revisions unchanged. During execution, check that the previous pass no longer counts as current coverage. Expect fresh attempt IDs and separate reports. Use `passingSamples` and `comparison` to check whether the timing has a matching baseline.

### Pair a draft with a simulated order

Use two independent modules on different disposable profiles. The first needs a [scoped draft](./lab-catalog.md#run-drafts-side-by-side). The second needs a [dedicated receiver](./lab-catalog.md#recover-after-acknowledgement-and-a-dropped-status-response) with scoped cancellation and an Android outbox. Keep the receipt lookup and both interruptions confined to the local simulation.

Ask Codex to read both modules before selecting the templates.

> Propose one pickup draft that stops at confirmation and one simulated order that recovers its receipt. Show the ordered actions for each module. Keep each file, revision, template and starting condition together. Validate both proposals and stop for review. If either path is missing, identify the missing action.

Check the two paths on the canvas. The draft should choose delivery and verify the saved state. The order should submit once and wait for the recovered receipt. As a negative check, validate the draft template with the submission action substituted for its last step. Expect rejection and an unchanged inbox. Save only the original validated proposals.

Start the order first, then run the draft in parallel. Query both cases by file and saved scenario ID. Keep each `caseId` for the next audit. A completed draft can have evidence while the order is still running. Check both receiver exits against the draft's scenario window.

| Evidence | Pickup draft | Simulated order |
| --- | --- | --- |
| Android | Three stages saved locally | Outbox goes from zero to one and back to zero |
| HTTP | Three stage reads and three screen events | One interrupted submission, interrupted status lookup and a successful status lookup |
| PostgreSQL | Zero orders | One original row and receipt across both exits |
| Redis | Zero cumulative enqueues | One enqueue, one acknowledgement and no pending messages |
| Recovery | No recovery checks apply | Both exits observed and zero additional writes |

Use `beholder_lab_audit` for layer totals. Verify the sequence in the two local reports and the receiver log. Match the draft counters to their draft run ID and the receipt to `baseline.simulation.runId`. A lookup using the draft ID must return HTTP 403. Check the final row version and queue counters again after the observation period.

### Diagnose and repair

Call `beholder_lab_diagnose` with a coverage `caseId` to locate the first failed step or business layer. The diagnosis is a direction for investigation. Verify the underlying rule before proposing an edit.

A draft can finish every Android step and still fail a business check. If the initial counters were zero and the matching final snapshot shows an enqueue or database write, inspect the **Queue** or **SQL** layer. A worker can drain a message before the last reading. Check the cumulative enqueue count even when the queue is empty. A missing reading or a change of revision or run ID calls for a fixture check before drawing conclusions.

For a confirmed authoring mistake, include `repairOf` with the original catalog scenario ID in the validation and proposal payload. Keep the original ordered actions and checks. Supply the corrected starting condition or explicit parameter values. Review the changed fields in Lab. Acceptance saves a separate scenario. For a structural change, record any missing interaction and review a new path independently.

The `requires` field describes the starting condition. Saving a proposal leaves the service configuration untouched. For example, if the fixture routes draft events to an order queue, select draft-only routing in the isolated service before running the new case. Keep the same checks and compare both cases with `beholder_lab_audit`. Verify that cumulative enqueues and pending messages both stayed at zero, then confirm that the original failure is still visible.

### Run-scoped service repair

With **Lab reports** and **Lab proposals** enabled, use the failed case handle from coverage for diagnosis and audit. When the only problem is a drained order event in a draft and the service advertised isolation, the diagnosis includes a `repair` recommendation. Call `beholder_lab_propose_repair` with just `{"caseId":"<current handle>"}`. The agent cannot choose a server, supply a command or override the original checks. Inputs stay local. Missing or contradictory evidence requires investigation.

Review the observed enqueue count, provider and clean install profile on the canvas. **Approve repair & run** authorizes one isolated attempt. Lab checks the source report again, applies and verifies routing, saves a separate case and starts the clean install. Dismissing the proposal does neither. A changed catalog or attempt requires a fresh diagnosis. Refresh coverage and check that the original failure remains visible. The new case should pass with the same checks and `verifiedRouting` set to `draft-only` in `beholder_lab_audit`.

After approval the coverage canvas shows the original and the repaired case together. The original is expected to stay red. Select the repaired case and open **Business checks** to inspect the final queue counters.

For a local clean install with `scoped_draft` and all service revisions pinned, a scenario can declare `draft_only = true`. Review **Approve isolation & run** for each attempt. The provider owns the routing change. Shared configuration, previous runs and their counters must stay intact.

The version 2 inventory advertises `draft.routing = "order-events"` and `draft.canIsolate = true`. After approval Lab sends an empty `POST /.well-known/beholder-lab/draft-only` to that same loopback fixture provider with the new `X-Beholder-Lab-Run`. The provider must isolate only that run, reject unknown or active scopes, leave counters intact and reply with HTTP 200 and `{"version":2,"runId":"<same run>","routing":"draft-only"}`. If the run is already isolated, Lab skips the POST.

Lab reads the inventory again and requires `draft.routing = "draft-only"`, matching revisions and zero counters. It verifies routing before Android interactions and at the end. A rejected or ambiguous receipt stops the attempt. Never reset a fixture to hide prior activity.

### Map repository changes

Enable **Lab change impact** for this optional workflow. Send up to 256 repository-relative filenames to `beholder_lab_impact` as `paths`. Lab applies the [existing mappings](./lab-catalog.md#change-impact). The response includes affected case handles, zero-based input indexes and unmapped indexes. Use `offset` for additional pages. An unmapped file remains a coverage gap.

For a [local retry review](./lab-catalog.md#review-a-repository-retry-model), supply the generated v1 metadata object as `review` to `beholder_lab_repository`. Choose a listed `clientLine` and `serviceLine`, a `strategy` of `per-request` or `per-id`, and a `retryLimit` from one to three. Inspect outcomes under lost replies. The model describes an assumption. Reproduce any suspected defect in an isolated fixture before classifying it as an observed failure. Neither tool opens source files or runs repository commands.

For a counterexample, the response includes a `reproduction` object for the shortest failing path. Save only that object to a new local JSON file. Choose **Repository audit → Open review or regression** and inspect the interruption count before selecting **Run in Lab**. The bridge never executes a fixture on its own. A null recipe means no duplicate was found within the modeled bound.

## Portable agent skills

The repository and packaged resources include eight standalone `skills/beholder-*/SKILL.md` workflows. Point a compatible client at the relevant folder, or supply its instructions as context. The package does not install or launch any agent. Check `tools/list` before using a workflow with a scoped client.

| Workflow | Purpose |
| --- | --- |
| `beholder-explore-app` | Map reachable paths and distinguish observed screens. |
| `beholder-create-scenarios` | Validate and propose cases for review. |
| `beholder-find-edge-cases` | Check boundaries and recovery paths against supplied rules. |
| `beholder-audit-business-flow` | Correlate evidence across layers. |
| `beholder-diagnose-failure` | Investigate failures and preserve original expectations. |
| `beholder-performance-analysis` | Compare matching runs. |
| `beholder-regression-testing` | Plan a suite or use separately granted execution tools. |
| `beholder-repository-impact` | Map authorized changes and inspect retry assumptions. |

## Run a suite on several devices

Use `beholder_emulators` with `provisioning=true` to discover installed image packages, profiles and available launch slots. Pass an image's `pkg` as `image` when creating an emulator. Wait for the serial to appear online in `beholder_devices` after launch.

Set [the Lab folder](../config/index.md#test-lab), inspect it with `beholder_lab`, then check `beholder_lab_ready` for each device and environment. With `lab_runs = true`, call `beholder_lab_run` with a shared environment and one assignment per serial.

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

## Measure the app

Use **Full bridge** for Metrics. These reads work without a Lab folder or additional controls. The scoped Lab profiles exclude traffic and Metrics.

| Tool | Result |
|---|---|
| `beholder_insights` | Read the desktop's `overview`, `issues`, `performance` or `network` view. In Issues, open the original `failure.id` and any `failure.retry_id` with `beholder_request`. Recovery is inferred from a matching successful GET within five seconds. |
| `beholder_assets` | Filter by `images`, `large`, `repeated`, `missing` or `revalidated`. Search by host, displayed path or MIME type. Results include dimensions when available and exclude image bodies. The resource totals cover the chosen time scope before filtering. Local cache hits are invisible. |
| `beholder_session_map` | View visits, transitions and per-screen measurements from the current session. Choose one serial if several devices are present. The separate `beholder_screenmap` tool reads the persistent map. |
| `beholder_snapshots` and `beholder_snapshot` | List saved IDs, builds, baseline and coverage, then read one saved summary by ID. |
| `beholder_compare` | Choose a saved `before` ID and an optional saved `after` ID. Omit `after` for the current capture. Omit `before` to select the compatible baseline or latest compatible session. `serial` applies only to a live capture. |

The first three tools return up to 40 rows per list by default. Pass `next` as `offset` to continue, with `limit` between 1 and 100. Compare paginates changed domains with `domains.next`. Deltas subtract the earlier reading from the later one. CPU and late-frame deltas are percentage points. Check `comparable` and `partial` before interpreting an empty list of regressions.

With `metrics_write`, save a capture with an optional `label` and `serial`. Set its ID as the baseline with `enabled=true` or clear that baseline with `enabled=false`. Compare stores up to 20 summaries. Saving never evicts an earlier summary. Deletion requires a separate grant.

`beholder_metrics` returns the full report behind the [Metrics](./metrics.md) view. The time filters below also apply to Insights and Assets.

| Argument | Effect |
|---|---|
| `serial` | One device, by serial or emulator name. Required to read the app and screens when several devices are captured |
| `screen` | Only the visits to that screen |
| `last_ms` | Only the most recent part of the session |
| `from_ms`, `to_ms` | Only that part of the session, counted from its start |
| `series` | Adds 120 points over time for each chart in `beholder_metrics` |

Use one way to narrow at a time. `findings`, `screens` and `visits` always cover the whole session. Each finding lists `request_ids` that `beholder_request` can open.

To check a change, call it with `screen` before and after, and compare `network.latency`, `app.memory` and `app.frames`.

## Inspect without starting a recording

Use `beholder_capture_health`, `beholder_requests`, `beholder_request`, `beholder_console`, `beholder_metrics`, `beholder_snapshots` and `beholder_snapshot` for current and saved data. `beholder_locate` searches the client's working directory with ripgrep. `beholder_to_curl` generates a command. `beholder_routes`, `beholder_mocks`, `beholder_hosts` and `beholder_apks` list existing resources.

`beholder_screenmaps`, `beholder_screenmap` and `beholder_screen_requests` read available map data. Only the user can start Screen map recording in the app. `beholder_uitree` requests a single tree and optionally a screenshot on demand.
