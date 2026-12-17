# Action catalog

A catalog module groups reusable actions and scenarios for one Android app. A scenario defines which actions to run, the values to check and the starting conditions. The Lab compiles the selection into an Argent test and reports the result for that definition.

## Start with a screen check

1. Configure a [Lab folder](/config/#test-lab) outside Beholder. In **Lab**, click **+** beside **Action catalog**. Enter the module name and the Android package.
2. Choose **New action**. Name a start state, such as Cart. Leave the end state blank when the action stays on that screen. Choose a testID recorded by [Screen map](./screen-map) or enter one you verified on the device.
3. Choose **Check a value** and give the expected text a parameter name such as `amount`. End the action with a check. Save it.
4. Open **Scenarios** and choose **Compose scenario**. Describe the feature and the required starting screen and data. Pick actions in order. Each subsequent choice starts where the previous action ends. Enter each named value once.
5. Select the device and open the app on the required screen. Expand **Action path** to review the exact steps. **Run checks** waits for visible elements and compares text. It does not tap, type, reset app data, install anything or sign in.

The foreground package is verified. The starting conditions are instructions for the tester. Declare explicit checks for the screen and data that must be present. A passing check on a prepared screen covers that screen alone.

Choose **Compare with saved Screen Map** in the last result if needed, then expand **Screen Map** to compare the distinct IDs that passed visibility checks with the current map for this package. Unique IDs occur on one named screen. Shared IDs appear on multiple screens and may need a second check to identify the right one. For missing IDs, capture the screen or verify that the ID is still current. Failed checks, text labels and unnamed screens do not add matches. The comparison cannot establish which screens the run visited.

## Run checks together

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
cockpit = { environment = "br-s2", services = ["cart"] }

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

## Navigation and Cockpit

Navigation requires a Cockpit file ID, at least one service ID and a nonempty list of blocked paths. Configure them at the top of the module. **Connect services** attaches the local route file. **Check services** verifies the following conditions again before navigation.

- The local [discovery endpoint](./routes) advertises the requested file and a `services` array containing its expected routes. Older discovery documents still work for ordinary route discovery.
- The local file matches the advertised routes, including order, prefixes, ports and health paths. Its required routes are connected. A shared stack cannot be active.
- Declared health endpoints return HTTP 2xx. A service without a health path is checked for reachability at its root, where a 404 is also accepted.

Lab temporarily enables the required routes and restores the previous selection afterward. Navigation uses the normal capture pipeline. A protected path matching any HTTP method fails the scenario even if every UI step passes. An asterisk in a path matches any string. These rules only apply to requests that pass through Beholder. Other traffic and server-side effects can still reach external services. Use isolated fixtures, exclude submission actions and end at a verified draft.

## Pin a build and local data

Use `version_name` to require an exact Android version name. To use an isolated data set, replace the inline `cockpit` setting in the example with a table. Put it after the module fields and before the first action.

```toml
version_name = "2.0.0"

[cockpit]
environment = "br-s2"
services = ["cart", "catalog"]
fixture = { id = "draft-v1", service = "catalog" }
```

The fixture provider must be one of the selected services. It serves `GET /.well-known/beholder-lab` on its loopback target. The provider queries its own data and returns HTTP 200 when ready.

```json
{ "version": 1, "environment": "br-s2", "fixture": "draft-v1", "ready": true }
```

With a fixture, even read-only scenarios require local capture. Lab checks the service list and fixture before starting. By default the proxy allows only GET requests routed to those local services. Explicitly blocked paths still fail the run, including local requests. Unrelated background traffic through the proxy is denied. After each scenario Lab asks the provider again. A failed check marks the result failed and stops the remaining scenarios. The report records the environment, fixture, required version and final check.

Some batch lookups send filters in a POST body. For an isolated read-only handler, replace the fixture line with a declaration of its exact service and path.

```toml
fixture = { id = "draft-v1", service = "catalog", post_reads = [{ service = "catalog", path = "/catalog/lookup" }] }
```

The provider must include the same pair in its `postReads` array before and after the run. The path must belong to the selected route. Enter the path without a query string, wildcards or encoded segments. Lab verifies the destination and path. The provider must enforce read-only behavior for all request bodies.

The provider owns the data checks. A healthy inventory alone cannot establish which rows a device has cached. Verify the starting screen, existing quantities and prices in the scenario. Confirm the actual network calls before attributing UI results to local data.

## Run from a clean installation

Create a dedicated Android virtual device with a Google APIs image and leave it closed. Put the test APK in the Beholder APK library. In a separate module, add the following fields above `[cockpit]`. Keep a pinned fixture, blocked paths and navigation scenarios in this module.

```toml
version_name = "2.0.0"
fresh_install = { avd = "Example_Lab", apk = "example-qa.apk", version_code = 42 }
```

Choose **Run clean install**. Lab checks the local APK package, version name and build number. It uses Beholder's emulator launcher with a dedicated port, read-only storage and snapshots disabled. Lab waits for Android to finish booting, verifies the profile and starts Beholder capture before installing the APK. Argent drives the UI after setup. A running instance of that profile, an existing installation or an active capture stops preparation. The selected device stays untouched. The APK is installed without replacement. To exercise features that require runtime permissions, list them in the optional `grant` array inside `fresh_install`. Leave it empty to test the permission dialogs.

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

### Simulate Android connectivity

If a clean emulator reports partial connectivity during a local run, add a probe service to the fixture. Keep the existing fixture options and select the probe service in `services`.

```toml
[cockpit]
environment = "br-s5"
services = ["catalog", "config"]
fixture = { id = "draft-v1", service = "catalog", connectivity_service = "config" }
```

The selected loopback service must return HTTP 204 for `GET /.well-known/beholder-lab/generate_204`. Lab checks the route and response before boot. Only the temporary emulator uses the local HTTP endpoint for both Android network checks. Lab restarts mobile data, waits for Android to validate the active network and verifies both 204 responses and the capture proxy before launching the app.

The catalog and run report mark this connectivity as simulated. This covers the Android connectivity signal. It does not verify public internet access, certificate trust or an app's own health endpoints. Leave the option out when testing those behaviors.

## Simulate one submission

Keep draft checks in their original module. For a separate clean-install module with synthetic data and a dedicated local receiver, replace the fixture line under `[cockpit]` with the following declaration.

```toml
fixture = { id = "draft-v1", service = "catalog", simulate_post = { service = "cart", path = "/cart/submit" } }
```

Select both services and keep other write paths blocked. Use an exact path belonging to the receiver's route. A matching block rule takes precedence. A simulated submission cannot also be a POST lookup. Use a disposable emulator with an app that honors the proxy. Direct connections outside Beholder are beyond the scope of these checks.

The receiver must serve `GET /.well-known/beholder-lab/simulate` on the selected loopback target. A sample reply follows.

```json
{ "version": 1, "environment": "br-s2", "fixture": "draft-v1", "ready": true, "service": "cart", "path": "/cart/submit", "accepted": 0 }
```

Beholder sends the first matching POST body only to `/.well-known/beholder-lab/simulate` on that target. It drops the original headers and query, sets JSON content type and omits the request body, headers and query from capture. The receiver must validate the synthetic payload, keep only a count and never forward the request. Give each run exclusive use of the receiver. A second attempt is blocked and fails the scenario.

Lab waits up to five seconds after the UI steps for a response. Verification requires an intercepted HTTP 2xx, exactly one additional receipt and a passing fixture check. A saved or queued order in the app alone cannot pass. Check the last result in Lab and the `baseline.simulation` field in the report. The temporary device keeps its proxy setting until shutdown to contain pending retries.

## Results and limits

Each compiled scenario keeps its plan and last result under `runs/_catalog/<module>/<scenario>/<revision>/`. A change to the compiled steps, package, request rules or Cockpit requirements creates a separate result. Refresh and review a changed file before saving or running again. The browser preview uses example data and cannot run device tests.

See the [delivery plan](./lab-roadmap) for fixture isolation, wider coverage, performance and assisted authoring.

## Several devices at once

Open a suite and select devices in **Devices**. Select one for tests that depend on each other. Select several to split independent scenarios. **Add emulators** lets you launch up to four stopped AVDs or [create several](./emulators#creating-a-beholder-ready-emulator) without leaving the suite. New devices are selected after boot. Check the assignments before starting.

Each device starts with the open suite. Assign the same suite to several devices to split its scenarios, or select a different suite on each row. Matrices and folders stay together. Each device keeps the suite order. The device list shows availability, suite, estimated work, current step and result. Time estimates use past run times or step counts. They exclude setup and Android boot time. If a device has no work, deselect it or choose another suite.

Lab reads run progress while the view is visible and work is active. The device list never captures or streams emulator screens. Screen map recording requires a separate explicit action.

Select **Run on 2 devices** for a two-device plan. The button reflects your selection. Each row shows the current phase, step and elapsed time. Choose **Stop** on a row or **Stop all** for the group. To run one test, use **Run** beside it with one device selected, or **Run on…** to choose a device. If the environment specifies a stopped emulator, **Start & run** boots it and runs the suite. The same progress is available in `beholder_lab`.

Each device gets its own capture: its own proxy port and device proxy setting, its own request protection and update-check reading, and requests tagged with the device serial. Runs that turn on local routes can overlap when they ask for the same routes; a different set is rejected with a message naming the routes in use, and the routes return to their previous state when the last run ends. Runs on a clean emulator and catalog runs need the whole app and cannot overlap with others. Beholder rejects a start that conflicts and names the device or routes in the way. Each test writes its report to its own folder, so a test cannot be assigned to two devices at once. A suite folder from Argent (with a `suite.config.yaml`) can be listed in a suite and runs its tests in order.
