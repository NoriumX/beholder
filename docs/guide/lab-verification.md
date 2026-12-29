# Verify a release in Lab

Use **Verify release** for a guarded Android draft. It runs the same scenario on two disposable profiles in two consecutive rounds. Use the ordinary [draft scheduler](./lab-catalog.md#schedule-two-clean-drafts) to explore different paths.

## Start with the synthetic Lab

The repository includes a disposable macOS setup. It needs Node 24, the local Android SDK with platform 36, build tools 36.0.0, the Android 36 default image for the host architecture, command-line tools, a JDK and the Lab driver on the shell path. Run these commands from the repository root.

```sh
npm run build
cargo build --locked --offline -p beholder --features tauri/custom-protocol
npm run lab:synthetic -- setup
npm run lab:synthetic -- run
```

Setup creates a separate home at `~/.beholder-synthetic` with two AVDs, two locally signed APKs, a requirements inventory, two preview catalogs, a recovery catalog, a local config, routes and a pair plan. Setup reuses existing profiles and APKs and preserves reviewed catalogs. Use a fresh synthetic home for a new sample APK or template. Rebuild the desktop binary after frontend or desktop changes. Run the commands with no other synthetic instance open.

The runner starts one loopback server for six routes and a local ADB server on a separate port. Each attempt has a new session and its own draft evidence. The sample loads a JavaScript asset in Android WebView, renders native controls, signs in locally, reads the catalog, stores one draft row and shows a total of 50.00. The final button is disabled. This exercises a synthetic identity and a sample build. It does not validate a third-party sign-in provider.

Use `npm run lab:synthetic -- open` to inspect the Lab interactively. Use `npm run lab:synthetic -- queue` for a negative control. The same preview should generate a queue failure in the first round. Inspect the reason in Lab before accepting a nonzero exit as evidence. Reports stay in separate `reports-*` folders under the synthetic home. The fixture database is in memory and closes when the runner exits.

### Run an Android regression plan

Open **Lab → Requirements**. A new synthetic home includes an inventory. Existing homes keep their reviewed catalogs and data. Choose **Add requirement**, enter a title and a unique ID, set the priority and check the cases you want to link. You can save an empty selection to track a coverage gap. Choose **Edit** to revise a requirement or its links. The editor keeps the original ID and generation rules. Lab stores the inventory in `requirements.json` in this format.

```json
{
  "version": 1,
  "requirements": [
    {"id":"preview","title":"Keep the queue empty","priority":"high","cases":["catalog/preview-A.toml#preview"]},
    {"id":"return","title":"Preserve the draft on return","priority":"normal","cases":[],"generate":{"from":"catalog/preview-A.toml#preview","exercise":"resume"}},
    {"id":"gap","title":"Review the empty catalog","priority":"low","cases":[]}
  ]
}
```

1. Use **Generate scenarios** and select a **Source case** to suggest missing exercises for a guarded clean draft. Review the entries and save the inventory. Review and approve variants to create separate catalog files. Edits to a seed produce new proposals. Approval never starts an emulator or overwrites an edited file.
2. Open **Test runs**. Select **Full regression**, **High priority**, **Affected**, **Failed only** or **Unstable**. Use **Change impact** for affected runs. A changed source also selects its variants. Search narrows the execution list. Shared cases run once per round. Empty requirements remain visible. Only current passes with startup, guard, service, draft and business evidence qualify. An unapproved variant is a gap.
3. Choose 1–20 rounds. The plan uses individual clean installs. A missing or changed attempt, unsafe guard, changed build or failed inventory check stops the batch. You can switch Lab sections and choose **View progress** to return. **Cancel remaining** stops scheduling new installations. **Stop** ends the active run on the selected emulator. Leaving Lab cancels pending work. Select the check count to inspect the failing layer in **Business checks**. Expand the duration for CPU, memory and timings. Expand the batch for median and nearest-rank P95 for passes per case, failure and blocked counts. Repeat a run before drawing performance conclusions. The anonymous clipboard report uses case numbers and excludes names, paths and device identifiers. Individual reports and timing history remain in the Lab.
4. Select **Fault probes** separately. Approve and run **queue**. Expect a visible total of 50.00 and one unexpected enqueue. **Expected fault detected** confirms the probe worked. Select **26/27 checks** to see **External queue** with 0 expected and 1 observed. **duplicate** writes twice. Run the ordinary preview again to verify clean counters. **candidate** uses a second APK that displays 51.00 for a response of 50. Run the control on profile A first. The comparison requires distinct APKs, matching compiled steps, profile, display, driver, fixture, service pins and checks. Failed checks stay failed even when a probe found the intended fault.

Each entry has a unique ID, a title, a priority (`high`, `normal` or `low`) and a list of catalog references. A `generate` entry adds a variant of a guarded `from` case. Use `exercise` with `resume`, `rotate`, `restart`, `denied` or `granted`. The first three repeat final UI assertions after the transition. Permission cases require a build that declares notification access. Exercises also inspect the app's Android crash and ANR events. Use `apk` and optional `versionCode` and `versionName` for another installed build. Set `probe` to true for intentional faults.

For data variants, use `fixture` and optionally `retryPath` for a single declared GET expected to recover from HTTP 503. A scoped loopback inventory receives `x-beholder-lab-fixture` alongside its existing run ID. Providers must independently verify the requested dataset and report its actual identity and revisions. The synthetic provider binds each run to an allowlisted dataset. A fresh attempt has its own session and counters. The sample simulates a broken connection by closing a response. It leaves device radios unchanged.

For a manual fault, append one mode to `npm run lab:synthetic -- open`. In **Lab → Library**, choose **Run clean install**. Close the synthetic instance before changing the mode.

| Mode | Catalog | Expected observation |
| --- | --- | --- |
| No argument | Synthetic preview A or B | Four screens, one draft, no writes to the queue |
| `assets` | Synthetic preview or Synthetic recovery | Two PNG resources, a repeated download and a 304. Use an APK built with the asset fixture. In Metrics, check Assets & Cache and compare against a saved session without images. |
| `error` | Synthetic preview A or B | HTTP 500 stops navigation before the screen wait expires |
| `offline` | Synthetic preview A or B | The local service closes the connection before sending a response |
| `timeout` | Synthetic preview A or B | The preview remains unanswered for the 10 second request deadline |
| `label` | Synthetic preview A or B | The item button has an ID but lacks an accessible name |
| `total` | Synthetic preview A or B | Both the exact amount and response JSON fail |
| `queue` | Synthetic preview A or B | The amount matches but one item was enqueued |
| `recovery` | Synthetic recovery | One HTTP 503, then one HTTP 200 on the same preview GET and session. The recovery requirement links this profile B case and its generated profile A counterpart. |

### Review quality and explore the APK

**Lab → Overview** separates business requirements from deliberate faults. Select a progress bar to inspect the requirements, clean coverage or fault probes. A fault on the wrong layer needs review. A missing observation is inconclusive. A detected queue fault can invalidate the clean baseline for comparisons. Expand **Coverage gaps** to review suggested links for unassigned scenarios, actions outside the known starting states, unused actions and untested adjacent transitions. Save suggested requirements only after checking their business meaning. Reachability covers the declared navigation graph.

Use **Reports** to compare two completed clean campaigns. Only unique matches for the same scenario, revision, round and conditions qualify. **Export CSV** writes a new `lab-report-*.csv` in the Lab folder. The file contains numbered campaigns, cases and builds, round, scope, outcome, duration, layer and slot. A triggered probe records the observed failure. Check **Test runs** for the expected layer and verdict.

Open **Scenarios** and select **Explore APK** on a linked clean draft. The explorer installs the library APK on a temporary emulator and follows unique approved controls, revisiting known screens to try remaining branches. It types only declared numeric test values, checks focus and verifies the resulting text. Unknown returns, ambiguous forms, moving controls, protected requests or changes to the draft stop navigation. Exploration is limited to 32 observations or three minutes after installation. Review taps, back actions, remaining controls at each step, HTTP errors, SQLite row counts and queue entries. A dash indicates missing table evidence. Exploration alone does not grant coverage.

Choose **Capture reference** after reviewing a clean journey. Lab saves a reduced color grid in a private local file for the contract, input set, profile, API, locale and display. It never overwrites a reference. **Explore APK** compares matching sequences and flags frames with more than 0.5% changed grid cells. Compare the profile default or choose 720 × 1280 or 1080 × 1920. Small details may be lost. Inspect contrast, unnamed controls, missing focus and targets smaller than 48 dp on the device. These signals cannot certify accessibility.

**Run matrix** uses linked profiles with matching scenarios, app, inputs, fixtures and safeguards. **In-process stress** cycles between Home and the final screen for 1, 30, 60 or 120 minutes. Lab checks the process identity and draft throughout. It flags sustained growth of at least 20% in the minimum resident memory across four periods. Confirm suspected leaks with a profiler.

In **Generate scenarios**, choose **Transaction rehearsal** in a fresh synthetic Lab. Use `quantity between 1 and 3 and units between 1 and 2` or `quantity entre 1 y 3 y units entre 1 y 2` with output `decision`, valid `Accepted` and invalid `Rejected`. Review combinations at and around each boundary before saving and approving. The generator accepts one or two declared numeric ranges and skips existing combinations. The synthetic scenario runs the same inputs twice. Each pass checks the transaction inside SQLite and confirms rollback before continuing. The evidence suggestions use declared fixture variations and observed HTTP and SQLite checks.

**Changed or unverified** includes affected cases and missing or replaced APKs, even with an unchanged filename. Quarantine records a reason against a specific case revision and excludes it from ordinary plans. Run held cases separately or release them after investigation. Allow up to two retries for a failed clean check only when isolation, traffic and the empty draft are verified. Each retry has its own attempt. **Defect register** reconstructs recurrence, fixes, reopenings and intermittent outcomes from local history. It compares deliberate faults with the expected layer and separates misses, incorrect diagnoses and inconclusive results. Confirm unexpected failures independently before counting them as false alarms.

The optional `variations` list in `requirements.json` declares entries with `from`, `title`, `fixture` and a boolean `probe`. Review them with **Generate scenarios**. The current synthetic APK supports expired sessions, nonnumeric, negative, zero and upper-limit totals, inconsistent SQLite state and two immediate selection clicks. The local provider checks for two dispatches and the scenario still expects one draft. Use a new synthetic workspace for the updated APK. Existing installations keep their reviewed files.

**Stability** runs 2–100 rounds of clean installs. The optional per-scenario budget stops subsequent work after an overrun. **Campaign history** reads up to 2,000 recent records within the last 2 MiB of local history. Incomplete batches stay visible. Only comparable checks can indicate a regression, a repeated failure or a fix. Review the first failed step and the failing contract together. Confidence describes the evidence for that layer, not proof of a code defect. At least four comparable passes with complete measurements are needed for early and late median changes. These tests measure repeatability across installations and do not measure memory retention in a continuously running process.

## Prepare the pair

1. Start with [the synthetic preview template](../public/lab/preview.toml). Copy it to `catalog/left.toml` and `catalog/right.toml` in a private Lab folder. Keep both copies equivalent except for their names and distinct, stopped AVDs. Configure the same test APK, version, sign-in, synchronization, preview and independent expected values. The final control stays inspection-only.
2. Supply a debuggable Android build with a supported test identity and return flow. Publish the [startup and active bundle markers](./lab-catalog.md#identify-a-running-javascript-bundle-on-android). Keep real credentials out of cases. The template supplies neither an APK nor an identity provider.
3. Connect the local routes and verify the six services, fixture revision, per-run draft counters and service revisions independently. Use disposable data. The template expects read-only requests. Configure approved POST reads explicitly when needed. Verify that screen signals are observable through the permitted routes.
4. Configure the Screen Map signal and the matching SQLite table in `config.toml`. The device needs `run-as` and `sqlite3`.

```toml
[lab.sqlite]
app = "dev.example.preview"
database = "sample.db"
table = "items"
```

In **Draft regression**, select the other profile under **Run alongside**, then choose **Verify release**. Lab checks each pair before starting. Both driver intervals must overlap on distinct devices in each round. All four attempts must have unique IDs, matching APK, startup code, compiled steps and fixture evidence. Each must pass UI, HTTP, SQLite, Events, SQL and Queue checks. A blocked write, a nonempty draft counter, a missing receipt or a truncated capture prevents verification. Cancelling the schedule prevents future starts. Use **Stop** for runs already in progress.

## Add checks and faults

- In a catalog request, use `request_json` or `response_json` with JSON pointers and string, boolean or numeric values. Every expected exchange must match. A missing, binary, unreadable or truncated body cannot prove a match. The JSON verdict records a boolean without copying body fields.
- Add `column`, `equals` and `matches` together to the SQLite expectation. Lab checks the total and the number of matching rows in one read-only query. Comparison uses the text representation of the selected column.
- Set optional `within_ms`, `max_cpu_percent`, `max_rss_bytes` and `max_late_percent` under `[scenarios.expect]`. CPU is sampled across intervals within the same process. RSS is the sampled peak. Late frames use the Android process summary after a cold start with bundle evidence and at least 30 frames. Missing measurements cannot pass. Calibrate limits on comparable profiles.
- For ordinary suites, enable **Local only** in the environment to restrict proxy traffic to selected mocks and local services. This controls requests through Beholder. Isolate other device traffic separately. Use [mock sequences](./mocks.md) to test delay, lost replies and recovery. Keep simulated submission separate from a draft.
- Review recorded cases and try values below, at and above a numeric input. Review each expected result before saving. Coverage groups catalog features within each module. It cannot count requirements absent from the catalog.
- Add `timeout_ms` to an expected request for a response deadline. A pending request stays pending until its deadline. An unexpected response or known transport failure can stop the driver while it waits for a screen. The report retains completed steps and a network failure reason.
- Set `retry_status` to 502, 503 or 504 on a single expected successful GET to require exactly one transient response followed by one successful read. The app owns the retry. Lab observes the sequence and checks the final JSON. The sample retries only a preview GET after HTTP 503.
- List distinct visible control IDs in `label_checks` under `[scenarios.expect]`. Lab inspects the app's Android hierarchy at those checkpoints. An enabled clickable control needs text, a content description or a named non-interactive child. A missing checkpoint blocks a pass. Use a screen reader to review actual usability.
- Compare aligned screenshots using the pixel threshold and masks. Expected fields must match exactly and the candidate replay must pass, even when changed pixels fall below the threshold. Missing fields or images can leave the verdict inconclusive.

## Use the same check from CI

Use a dedicated macOS desktop runner with Node 24, a graphical session and the configured Beholder executable. Close other instances. Set `BEHOLDER_APP` to the native executable and `BEHOLDER_PLAN` to a private, reviewed JSON file on the runner.

```json
[
  {
    "pair": ["catalog/left.toml#preview", "catalog/right.toml#preview"],
    "paths": ["src/items/"]
  }
]
```

```sh
node scripts/lab-pilot/regression.mjs "$BEHOLDER_PLAN" "$RUNNER_TEMP/lab-results"
```

Pass changed repository paths after the empty output directory to select pairs. An omitted or unmapped path list runs all pairs. Paths ending in a slash match folders. The first incomplete pair stops the job. Exit 0 requires four verified attempts per selected pair. Exit 1 indicates incomplete verification and exit 2 indicates setup or output failure. JSON, JUnit XML and HTML reports contain only pair numbers, round and profile positions, verdicts and timing. Review failures in the local Lab.

For automated reports, use a dedicated runner isolated from untrusted changes and publish only the generated reports.

## Portable mobile UI checks

Build `bh-engine` with `cargo build -p bh-engine`. Set `BEHOLDER_ENGINE` to its executable, `BEHOLDER_WEBDRIVER_URL` to an approved driver endpoint and `BEHOLDER_CAPABILITIES` to the provider's JSON capabilities with `platformName` set to `Android` or `iOS`. Use HTTPS outside loopback. If required, supply the Authorization header through `BEHOLDER_WEBDRIVER_AUTH` in the runner environment. Never put credentials in the URL. Use only synthetic inputs approved for the device provider.

```sh
node scripts/lab-pilot/mobile.mjs recording.yaml
```

The command expands shared flows in a Beholder engine plan. It supports unconditional regression steps with unique accessibility IDs, taps, text input and text or visibility assertions. The initial state must disprove the goal. Conditional steps, forbidden-state assertions and business effects are rejected. The command attempts to close the session on every verdict. Exit codes are 0 for pass, 1 for fail, 2 for inconclusive and 3 for setup or cleanup errors. This measures UI behavior only.

## Final manual acceptance

Run the known-good pair in Lab and then through CI. Compare the reports against independent counters. Repeat with a changed revision, a duplicate, missing evidence and cancellation, one at a time. Confirm the expected failure or incomplete result and verify cleanup after each run. Check recovery on a disposable fixture. Exercise the portable case separately on each supported device type. Record actual outcomes in the private Lab and keep shared evidence anonymous.
