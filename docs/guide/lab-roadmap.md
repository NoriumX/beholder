# Declarative testing in Beholder

The goal is to request a business behavior, inspect the plan that would exercise it, then replay that plan deterministically. Keep the product generic. Private app IDs, account references, fixtures, selectors and actual cases belong in the configured Lab outside the repository. Beholder owns test orchestration, route checks and evidence. Services and data belong to the test environment. Cockpit is an optional external discovery tool. Argent handles device interaction.

## Current milestone

See the [Lab validation record](./lab-validation.md) for screenshots, measurements and the remaining M3 checks.

### Implementation and acceptance plan

Write the code tests for every phase first. Implement the phases in order, then run the combined integration and manual checks. Keep the existing [draft scheduler](./lab-catalog.md#schedule-two-clean-drafts) and its exploratory runs available.

| Phase | Deliverable | Acceptance check |
| --- | --- | --- |
| 1. Isolation | Preserve suite protections across the picker, queue and agent assignments. Use pinned local services for clean installs. | A conflicting selection stops before boot. Missing routes or changed revisions block the run. |
| 2. Verified regression | Run one approved path twice on two disposable Android profiles, from cold launch through test sign-in and sync to preview. | Four unique attempts, matching startup bundle and app build, overlapping drivers in both rounds, six evidence layers and zero writes. |
| 3. Automation | Use the same verdict in Lab and CI. Keep reports free of raw device data. | A missing observation blocks success. A duplicate fails. A passing report identifies both rounds without exporting device or build identifiers. |
| 4. Failure and performance checks | Verify JSON fields and persisted values, inject delayed or lost responses, and enforce optional resource budgets. | Seed one fault at a time and check that the expected layer catches it. |
| 5. Authoring and review | Reuse recordings, link cases to requirements, review edge cases, compare pixels and audit accessible labels. | A changed or untested requirement stays visible. A missing screenshot cannot pass visual verification. |
| 6. Device coverage | Run portable UI cases on Android and iOS using local or explicitly configured hosted devices. | Report platform coverage separately from Android business evidence. |

For the final exercise, first verify a supported test issuer, client and callback, the startup receipt, six local services and disposable data. Use a known-good case and controls for service drift, duplicate writes, missing evidence and cancellation. Repeat from the same baseline without manual fixes. Check the UI, machine reports and independent service counters together. Verify cleanup after both success and interruption. Keep submission disabled. Test simulated delivery separately.

The [action catalog](./lab-catalog.md) supports authoring, compilation, grouped checks on a prepared Android screen and navigation with local service checks.

**The earlier local pilot completed its service setup.** Lab reads connected route files directly or uses external discovery. It verifies the environment, route file, service targets and health. A dedicated local stack publishes three business services and three local adapters for visits, customers and configuration. The proxy restricts fixture runs to local reads and checks protected paths even for routed requests. The pilot uses a prepared device draft to revisit planning, all three guided selling stages, product search, cart and payment. The final control is inspection-only.

**Phase 3 is in progress.** The stack provisions two synthetic stores on an empty SQL database and verifies priced and empty catalog results. Lab starts a disposable Android profile with the Beholder launcher, checks certificate trust and capture, and installs a pinned APK. The pilot requires Google Play services and a synthetic location. The fixture and module must agree on each local POST lookup. Local probes cover visit plans, customer details, delivery dates, product batches and the order entry event stream.

**Clean start checkpoint.** Two earlier pairs of devices passed the saved onboarding checks with all six local services available. The last saved check was still inside the introduction. Each pair ran in parallel. An instrumented macOS package checked setup and the fixture. An isolated Argent driver replayed the existing navigation steps. Lab now [rechecks the services after boot](./lab-catalog.md#run-from-a-clean-installation) before interacting with the app. The attempts remain stopped in Lab. They do not count toward payment coverage.

SQL business counters and Redis stayed empty at the checkpoints. SQLite row counts matched across the first pair. The second pair differed in three Android event transport tables. Keep those differences visible and compare business rows separately. Matching counts alone cannot establish equivalent data.

**M3 · Blocked after onboarding.** Two clean Android 37 installs ran in parallel. On each device the catalog covered seven visibility checks, three text checks and two taps. Three more navigation taps finished onboarding. Both devices then displayed the Lab guard response. The proxy rejected an authentication-like request on each device because it had no allowed local route. A matching path alone cannot establish the identity provider contract.

This isolated check used Beholder's install and proxy code, an ADB driver and a local Android connectivity endpoint. It did not run the six business services or the packaged interface. No credentials were entered. Neither device reached payment. Keep the guard in place when adding a synthetic sign-in provider and check for an authenticated screen before counting synchronization or payment coverage.

**M3 · Separate identity control.** The [synthetic provider](./lab-catalog.md#verify-synthetic-sign-in) and checkout preview passed two parallel batches on two Android 37 emulators using device shell clients. Each batch used new sessions. All four clients completed the callback, exchanged a single-use code, read their profile and reached the catalog and payment preview. The shared fixture confirmed eight reads across the two batches. The queue was empty after each batch. The provider rejected each replayed code and the checkout returned HTTP 401 for every preview without a bearer token.

The unchanged APK still requested authorization from a nonlocal authority on both clean starts. The local-only guard denied both requests. Keep M3 open until a supported test issuer, client and return path are available and the same app process can reach payment preview on both profiles.

**M3 · Packaged synthetic checkout.** The [preview canvas](./lab-catalog.md#prepare-a-private-preview-pair) ran three batches from an unsigned, isolated macOS release. Two disposable Android 37 emulators completed the first batch with 3.805 s of session overlap. Stopping the first device during sign-in left the second free to finish. Lab marked that pair incomplete. Both passed again with 2.964 s of overlap. The shared service matched ten reads across five completed previews. No sessions, tickets or queued reads remained after any batch.

These runs used the bundled provider and Android shell client. The test launcher supplied the dedicated ADB and fleet environment to the packaged Node process. No business APK or payment processor participated. The in-app acceptance criteria above remain open.

**M3 · Desktop configuration and timing.** A second packaged macOS check used `[lab.preview]` in the isolated configuration. The launch environment contained no fleet or ADB endpoint. A mismatched port blocked the pair. Correcting the port and refreshing allowed two complete batches with 2.967 s and 2.925 s of session overlap. Cancelling one sign-in between the two batches left its peer free to finish. The fixture matched ten reads and retained no pending work.

The scheduler now requires overlap of the driver intervals on distinct devices inside each clean install. Rechecking 16 archived synthetic reports confirmed eight overlapping rounds and 320 passing business checks. Only the final four reports verified the startup bundle. These are offline reviews of earlier runs. To practice interpreting missing or contradictory evidence, [replay the sample cart](./lab-catalog.md#practice-with-a-sample-cart).

For the in-app milestone, retain the local guard and verify all six service routes, fixture and startup identity on both profiles. After supported local authentication, follow synchronization, visit, catalog, cart and payment preview in each uninterrupted draft. Confirm the UI, request counts, ordered screen signals, SQLite changes and independent SQL and queue counters. Leave submission disabled.

**Packaged cold-start controls.** On macOS, two dedicated Android 36 profiles ran the existing synthetic APK 1.7 sequentially through **Run clean install**. The first two runs took 46.504 s and 43.853 s. A third run pinned both local service builds and took 49.073 s. All three passed 14 steps each, with three screen signals, six requests and three new SQLite stage rows per run. PostgreSQL and Redis reported zero orders, outbox entries, pending messages and enqueues at every check. The initial screen and final bundle observations matched the embedded bundle. Startup identity remains unknown.

In a fourth run the fixture reported a different revision for one service after boot. Both health probes still passed. Lab recorded a setup error after 40.882 s, before launch, with zero UI steps. The packaged UI also confirmed the compiled YAML revision and distinguished an empty Screen Map from missing IDs. The two routes shared one synthetic provider. These controls do not count as business payment coverage.

**Six-service preflight passed in an isolated macOS package.** Lab identified the missing service with five of six required IDs loaded. It rejected an edited file until **Reload routes** loaded the sixth definition. Three checks verified all six services and the fixture, including one after restarting the app. Removing one definition cleared the earlier success. SQL business counters and Redis key counts remained zero at both readings. This check used the [local route file](./lab-catalog.md#navigation-with-local-routes) without opening Android or changing the shared connection.

The next business run still needs an app-compatible sign-in configuration and a way to confirm the active bundle. Connect and verify the dedicated six-route file for that run. The shared connection belongs to another environment. Require two uninterrupted drafts through payment with submission disabled. The staged runs below used separately prepared steps.

A fresh device passed onboarding, separate sign-in, synthetic synchronization and route start. The first guided run exposed an empty catalog. The configuration service was missing at synchronization time. Enabling the selling tab after synchronization left the product cache empty. The next clean run received the configuration, customers and event stream over local HTTP before opening the route. Both synthetic stores were visible. The visit and all three guided stages passed. Standard search returned one matching product at the expected price. The earlier prepared draft remains separate evidence for cart and payment.

The fresh-device run used a temporary runner and separate steps for authentication, route start and the visit gesture. The Android hierarchy dump returned `Killed` while Argent was active. Screen Map now [waits for the Lab driver](./lab-catalog.md#review-the-last-run) on that device. The next guided run loaded an existing map without recording a change. Business screen coverage still needs independent verification.

The next staged run reached payment on the synthetic fixture. One box below the delivery minimum, the cart showed the exact shortfall. Adding two boxes and removing one restored the expected minimum. Repeated taps proved unreliable when the quantity control collapsed. The replacement used a position-dependent keyboard gesture that still needs coverage on a second device layout.

A separate local submission pilot reached the saved-order screen. The receiver count remained zero after a manual sync and retry. The SQL fixture stayed unchanged. The submission is unverified. The [simulation contract](./lab-catalog.md#simulate-one-submission) now requires both a successful intercepted response and one matching receipt. Retain the image digests with each run when comparing results.

Four independent Beholder proxies passed a synthetic submission test against one loopback receiver. Each matched its own response and verified its per-run queue and fixture. Each local simulation pins its route selection at proxy startup. Lab runs the four synthetic checkout scenarios with separate device captures, cancellation and cleanup against one shared service. Cockpit remains an optional external tool throughout.

The desktop clean-install runner reserves each profile and port pair and verifies the emulator instance ID. On macOS, four read-only emulators ran under separate Beholder supervisors. Interrupting one owner left three sessions intact. A separate interruption during boot also released the instance. All four profiles restarted without temporary files or proxy changes. This check used the supervisor directly. Clean installs now use a private proxy, route snapshot, request guard and certificate authority. The packaged macOS app verified a synthetic item and price with two HTTP reads. The probe uses a fixed loopback port, so the test connected it to the private proxy with ADB reverse.

The packaged macOS app ran two local GET-only clean installs from Lab on separate disposable Android 36 profiles. Both scenarios passed seven steps and verified the fixture. The pair finished in 42.9 seconds, including boot and shutdown. The UI tests overlapped for 6.9 seconds. Each attempt had a distinct instance ID, serial, proxy port and report directory.

In a second pair, stopping the first test after both session reads preserved its HTTP evidence and recorded a stopped outcome. The other profile fetched the catalog 2.7 seconds after the first profile closed, verified the price and passed all seven steps. Earlier reports stayed unchanged and both profiles released their ports and disks.

Lab also drove two simulated submissions from the packaged macOS app on those profiles. The synthetic Android build submitted the same test order to two loopback receivers through separate ADB reverse mappings and private proxies. The receivers delayed delivery by eight seconds to exercise cancellation. The two queues overlapped for 6.9 seconds. Each receiver accepted one POST, returned a distinct receipt and drained its queue.

In a second pair, stopping the first test while both POSTs were pending left its queue empty with zero accepted submissions and no receipt. The second queue still held one pending request. Its receiver issued one matching receipt 6.7 seconds after the first emulator closed. Both earlier reports were unchanged.

The [Android outbox check](./lab-catalog.md#check-the-android-outbox) measures pending rows independently of the receiver. A startup lock initially prevented verification even though the receiver accepted the POST. A direct ADB test reproduced the lock. The reader now waits up to 800 ms for SQLite to release a lock and reports persistent errors.

The corrected macOS package ran three pairs with synthetic APK 1.2 on the two disposable Android 36 profiles. All six attempts recorded 0, 1 and 0 pending rows. The app removed the row after a simulated success or cancellation. Each attempt kept a separate report and earlier reports stayed unchanged.

| Lab action | Receiver outcome | Independent device check |
| --- | --- | --- |
| Let both finish | Two distinct receipts after 6.836 seconds of overlap | ADB found one pending row on each device during the overlap. |
| Stop the second run | No receipt on the second. The first delivered 4.666 seconds after the second emulator closed. | The first device still had one pending row after the stop. |
| Stop the first run | No receipt on the first. The second delivered 6.125 seconds after the first emulator closed. | The second device still had one pending row after the stop. |

The packaged macOS app repeated all three pairs with synthetic APK 1.3 and the [delivery check](./lab-catalog.md#verify-a-stored-order-and-late-retries). Two local receivers shared an isolated PostgreSQL 17 database and Redis 7 instance. Redis held both initial messages concurrently for 7.357 seconds in the first pair. In the other pairs, stopping either run left its peer's message pending. The peer then committed one order.

Across six attempts, four orders matched four distinct receipts. The two cancelled runs had cancellation records and no orders. Redis acknowledged the six original messages and six delayed redeliveries with zero extra writes and zero pending messages. The Android app retried five seconds after its first response. All six retries received HTTP 403. Lab kept a 6.5-second observation window after the first storage check.

Independent reads after a clean restart of both services matched the stored orders, receipt IDs, timestamps, cancellations and queue counters.

The [worker recovery pilot](./lab-catalog.md#recover-after-the-order-commit) then ran two pairs from packaged Lab. The first paired an uninterrupted control with a worker exit after the PostgreSQL commit and before the Redis acknowledgement. Both runs in the second pair exercised the interruption. Lab rejected a separate misconfigured receiver before device launch.

Each of the three interruptions left one stored order, one pending message and zero acknowledgements. A separate process recovered the same item, inserted zero rows and acknowledged it once. Independent reads matched the PostgreSQL row version, creation time and receipt at interruption, after recovery and after late redelivery. All four attempts finished with one order per run, four distinct receipts and empty queues.

The receiver, PostgreSQL and Redis remained available while the consumers exited.

The [receiver restart pilot](./lab-catalog.md#recover-after-the-receiver-exits) ran two clean installs of synthetic APK 1.4 in parallel from packaged Lab on macOS. The attempts overlapped for 53.517 seconds. Independent reads found both messages pending before either order was stored. Each dedicated receiver exited after committing its row and before acknowledging Redis. The supervisor launched a new process on the same port using the previous instance ID, without passing it the order or receipt.

| Check | First run | Second run |
| --- | ---: | ---: |
| Attempt duration | 54.769 s | 54.615 s |
| Logged insert completion to observed acknowledgement | 647 ms | 639 ms |
| PostgreSQL rows before, at exit and after recovery | 0 → 1 → 1 | 0 → 1 → 1 |
| Redis acknowledgements at exit and after recovery | 0 → 1 | 0 → 1 |
| Android outbox before, during and after submission | 0 → 1 → 0 | 0 → 1 → 0 |

Both Android clients received HTTP 502, checked status with GET and cleared their outboxes. Lab observed no repeated POST during either 6.5-second window. Each replacement refused the other run's status request with HTTP 403. The receipts were distinct. Independent reads after a clean restart of both stores matched each original receipt, creation time, PostgreSQL row version and final queue counters.

The two timings include the observation queries. They describe this pair only.

The [second interruption pilot](./lab-catalog.md#recover-after-acknowledgement-and-a-dropped-status-response) used two parallel clean installs of the same synthetic APK in packaged Lab on macOS. Both receivers exited after the PostgreSQL commit. Each replacement acknowledged Redis and then exited during the first status GET, before sending any response headers. Each third process read the original order with an empty queue and returned the matching receipt on the next GET.

| Check | First run | Second run |
| --- | ---: | ---: |
| Attempt duration | 57.705 s | 59.644 s |
| Receiver processes | 3 | 3 |
| Interrupted status GETs | 1 | 1 |
| Pending at first exit, second exit and completion | 1 → 0 → 0 | 1 → 0 → 0 |
| Acknowledged at the same checkpoints | 0 → 1 → 1 | 0 → 1 → 1 |
| New orders during recovery | 0 | 0 |
| Android outbox before, during and after submission | 0 → 1 → 0 | 0 → 1 → 0 |

The attempts overlapped for 56.529 seconds. Both orders were pending before either commit. Independent reads found one unchanged PostgreSQL row per run and two distinct receipts. Each receiver rejected the other run's status query with HTTP 403. Neither app repeated the POST during the 6.5-second observation windows. After a clean restart of both stores, the original timestamps, row versions, receipts, Redis checkpoints and final queue counters still matched.

The [Android restart check](./lab-catalog.md#recover-a-pending-order-after-an-android-app-restart) ran through the packaged Tauri commands on two disposable Android 36 profiles with synthetic APK 1.5. The first run exposed an unresolved launcher intent on both devices. Direct ADB reproduction confirmed that launching the resolved activity worked. Lab kept both failed reports.

After the fix the two clean installs overlapped for 55.635 seconds. Each receiver exited after the PostgreSQL commit and again after the Redis acknowledgement. Lab stopped each Android app, read one pending SQLite row, reopened the resolved activity and verified a new process. Both apps recovered their original receipts by GET. Each run ended with an empty outbox, one stored order and one acknowledgement. Neither app repeated the POST during the 6.5-second observation window. The two receipts were distinct. Independent checks after restarting both stores matched the original rows, versions, timestamps and queue counters.

The next pair, launched from the action catalog in packaged Lab, exposed a startup race in one Android outbox. A direct ADB read confirmed that the database file could exist before its table. Lab now waits for the table only during the initial reading. In the final run, **Run clean install** and **Run in parallel** completed in 57.697 and 56.585 seconds with 56.485 seconds of overlap. Both apps recovered their original orders. The receivers rejected each other's status checks with HTTP 403. PostgreSQL and Redis retained the same receipts, row versions and counters after a clean restart. All six earlier reports stayed unchanged. Coverage marked both histories as mixed despite the latest passes.

[Coverage and performance](./lab-catalog.md#coverage-and-performance) is available for the local pilot. Two suites ran four synthetic read-only checks concurrently in each of four rounds. Two rounds used the Tauri commands and two started from the Lab device list. All 16 checks passed.

| Launch | Elapsed across four jobs | Time with both suites active |
| --- | ---: | ---: |
| Commands, first round | 9.935 s | 9.895 s |
| Commands, second round | 9.984 s | 9.891 s |
| Device list, first round | 8.061 s | 7.955 s |
| Device list, second round | 7.847 s | 7.584 s |

Those intervals run from the first recorded job start to the last job finish. The emulators were already running.

### Screen map coverage

The first replay of two Android hierarchies matched the unique button by visibility and missed a non-clickable status label. New snapshots now preserve read-only IDs separately from tap targets.

Synthetic APK 1.6 passed a 12-step Lab case with three value assertions. In a separate live mapping session, the app emitted screen events through the Beholder proxy on a disposable Android 36 emulator. The packaged macOS app persisted three screenshots, three read-only IDs and the directed loop from order review through delivery and confirmation back to review. Reopening the map with [Lab checks](./screen-map.md#lab-checks) showed three value checks and no unmatched IDs.

Argent gestures advanced the screens without a touch in the emulator input stream. A second traversal using emulator touch events recorded the three corresponding control IDs. Each edge retained two transitions and one attributed tap. This verifies the synthetic stages independently. The map and the Lab results come from separate runs and cannot prove that a specific test followed a recorded edge.

In the packaged editor, selecting the delivery screen and its read-only status generated a seven-step test with one tap and one equality assertion. The device selector in a separately launched window did not show the isolated profile. The pilot stopped before selecting any device there. The generated file then passed twice through the Lab command in an isolated build with the verified device pinned. After each app restart, the service recorded exactly the two expected stage reads and two matching screen events.

### Verified draft transitions

An instrumented macOS package restricted the device selector to two disposable Android 36 profiles. Both started with synthetic APK 1.7 stopped and no draft database. Lab ran identical 12-step cases in parallel against one local service. The APK, layout, driver and case revision matched. The runs took 8.956 s and 9.152 s, with 8.956 s of overlap.

Each report linked its own three screen signals, two taps, three value checks and six successful requests. Independent SQLite reads confirmed one row for each of the three stages on each device. A manual return to the first screen added a third direction to the map. [Lab checks](./screen-map.md#transition-coverage) correctly showed two of three directions checked.

The map editor proposed both verified taps. After the tester supplied the return control, **Run test** in Lab passed all 12 generated steps in 8.104 s with eight requests. The draft stayed at three rows. The map credited the return to that case. A second parallel pair passed the forward path and the complete loop, with six and eight requests respectively. Reopening the saved map with both emulators offline retained all three checked directions.

Replaying an earlier report with delayed screen signals reproduced a missed check. The same report verified one direction before the fix and all three after it. The destination check can finish before the signal arrives during the following idle wait.

This pilot covers synthetic navigation and local draft persistence. The run context lacks a fixture ID and an active bundle digest. Only stage reads and screen events reached the service. Business fixtures, real order submission and the standard device discovery environment remain unverified by this pilot.

### Draft checks against PostgreSQL and Redis

An instrumented macOS package ran the same local catalog plan on two disposable Android 36 profiles with synthetic APK 1.7. The [draft check](./lab-catalog.md#check-for-writes-during-a-draft) used a loopback provider reading an isolated PostgreSQL 17 database and Redis 7 queue. Each pair used matching APK, driver, display, plan and fixture revision. The runs were sequential because both profiles shared the fixture counters.

| Starting state | First profile | Second profile | SQLite stage rows per device |
| --- | ---: | ---: | --- |
| New draft | 6.380 s | 6.422 s | 1 → 3 |
| Saved draft | 6.432 s | 6.354 s | 3 → 3 |

The app opened at review before each timed case. The initial read and screen signal were outside the report. Each case passed 13 steps with three value assertions, two further stage reads and two screen events. Direct SQLite reads found exactly one row per stage. Orders, server outbox rows, pending messages and cumulative enqueues stayed at zero.

After each pair, **Run scenario** repeated the saved draft with a fault at the final stage. The provider enqueued and immediately consumed one synthetic message. All 13 UI steps passed and the queue was empty. Lab failed both cases on the cumulative count and blocked another attempt before device input. The updated report retained the measured change from zero to one.

This checks a prepared synthetic screen and the provider contract. The pilot did not exercise sign-in, recovery of a real business fixture, production order creation or a confirmed active JavaScript bundle.

### Business checks on saved scenarios

The [business checks canvas](./lab-catalog.md#business-checks-on-the-canvas) was exercised with twelve evaluations of ten previously recorded synthetic runs. Each input used the same compiled UI steps as its source. The original reports stayed unchanged. Four draft controls and five delivery controls passed, including a late retry, worker recovery and one or two receiver interruptions. The drained queue failed with one cumulative enqueue and zero pending messages. Two additional evaluations reused a passing draft. A limit of 8,800 ms failed against 9,026 ms, and an absent HTTP observation left the check incomplete.

These results verify the evaluator against recorded evidence. They do not establish a new live Android run, a signed-in business journey or a verified active bundle.

### Live business checks in parallel

The macOS package started each pair from **Run clean install** and **Run in parallel** on two disposable Android 36 profiles. Each attempt used a separate proxy port and report. The overlap below measures the intersection of the two scenario intervals, excluding boot and shutdown.

| Synthetic cases | First profile | Second profile | Overlap |
| --- | --- | --- | ---: |
| Receiver exits after SQL commit and after queue acknowledgement | 26/26 | 26/26 | 13.866 s |
| Draft with an immediate enqueue and drain on the second profile | 20/20 | 19/20, enqueue detected | 13.655 s |
| Same drafts with fresh counters | 19/20, 26.800 s against 25 s | 20/20 | 14.480 s |
| Repeat with the original 25 s budget | 20/20 in 9.512 s | 20/20 in 10.150 s | 8.336 s |
| Separate negative controls | 19/20, exceeded 1 s | 19/20, missing GET | 7.197 s |

The recovery pair used synthetic APK 1.4. Each Android outbox went from zero to one to zero. Independent PostgreSQL and Redis reads confirmed one durable order, one acknowledgement and a distinct receipt per attempt. Looking up a receipt from the other run returned HTTP 403 in both directions. No second POST was observed during the 6.5 s recovery window.

The draft pairs used synthetic APK 1.7 and [scoped counters](./lab-catalog.md#run-drafts-side-by-side) on shared local services. The fault raised only the second cumulative enqueue count. Both pending counts were zero at the end. The next pair used new IDs while the earlier count remained stored. The 25 s limit is a scenario expectation for this trial. The overrun coincided with a local build and is retained as a failed check. Both profiles passed the unchanged limit on the next completed pair.

Each completed draft recorded 14 successful UI steps, three screens in order, six requests and three new SQLite rows. The two negative controls produced distinct canvas outcomes. The first took 9.383 s against a 1 s budget and showed **Failed**. The second expected a different GET path and showed **Incomplete**. Both runs kept the four business counters at zero.

One additional pair stopped while waiting for the Android driver following a package restart. Both reports show zero UI steps and no scenario requests. They are excluded from the table. Restarting the isolated driver allowed the repeat to complete. After refreshing the selected result, the packaged UI showed one **Business checks** button alongside the Screen Map comparison.

### Scenario coverage on the canvas

In packaged Lab, **Assign 2 suites** placed two read-only scenarios on each of two running Android 36 emulators. All 40 executions passed across ten rounds with synthetic APK 1.5. From the first job start to the last finish, the median round took 7.973 s. The driver runs overlapped for 6.656–9.236 s per round, excluding setup and verification.

| Scenario with the app already running | Passes | Median | P95 |
| --- | ---: | ---: | ---: |
| Review order | 8 | 3.656 s | 5.755 s |
| Check submit | 10 | 3.586 s | 3.795 s |
| Open store | 8 | 3.587 s | 5.777 s |
| Check status | 10 | 3.559 s | 3.631 s |

The first scenario on each device also ran twice with the app process absent. Lab kept those four observations separate. Both warm P95 peaks for the first scenarios occurred in round eight after restarting the desktop app and driver. At these sample sizes P95 is the maximum. Capture was off and the fixture and active bundle were unavailable, so Lab displayed a partial match and left request counts unavailable.

Each of the four inspectors matched the run history for start state, sample count, latest scenario and job time, median, P95 and change from the prior median. A separate review of saved synthetic business reports distinguished one failed budget, one blocked check and two mixed histories. These reports were excluded from the timings above.

### Resource use and change impact

The next packaged run used the same four read-only scenarios on two Android 36 emulators. All 28 executions passed across seven parallel rounds with stable inventories. The median round took 8.707 s. The two driver windows overlapped for 6.795–9.293 s per round. The synthetic loopback inventory answered 56 checks, one before and one after each case.

Five rounds used the original service revisions and fixture. The other rounds changed one service revision or the fixture ID independently. Each change started its own group. Restoring the original profile recovered its previous observations. The table shows medians for the five matching warm runs per scenario, including two driver starts.

| Scenario | Driver time | App CPU, one core = 100% | Sampled peak RSS |
| --- | ---: | ---: | ---: |
| Review order | 3.632 s | 40.1% | 211.9 MiB |
| Check submit | 3.611 s | 42.0% | 215.1 MiB |
| Open store | 3.811 s | 41.6% | 212.8 MiB |
| Check status | 3.618 s | 42.6% | 215.0 MiB |

In an extra round, changing a service revision between the two inventory checks caused both active scenarios to fail even though their Android steps passed. Lab stopped the suites and excluded the mismatched runs from the verified comparisons. The synthetic inventory did not establish which services the app used. The active bundle remained unknown and traffic capture was off.

In **Change impact**, two paths selected three distinct cases across both suites. A third path had no mapping and remained visible. The inspector linked one case to both changed paths. This checks the declared mapping and last results. It does not establish test coverage of the changed code.

### Matched cold app starts

Synthetic APK 1.6 ran the original four cases on the same two running Android 36 emulators, with a pinned loopback service. Before each round, the harness stopped the app and confirmed both processes were absent. The timer started at Lab dispatch and ended when both suites finished. Android boot, app installation, stopping the app and a warm-up round were outside the timer.

| Median of four rounds | Sequential | Parallel |
| --- | ---: | ---: |
| Elapsed time (s) | 14.73 | 7.57 |
| Range (s) | 14.69–15.21 | 7.53–7.88 |
| Average CPU (cores) | 1.84 | 2.91 |
| CPU time (s) | 27.31 | 22.07 |
| Mean resident memory (MiB) | 8,694 | 8,788 |
| Peak resident memory (MiB) | 8,717 | 8,819 |

All 32 measured cases passed in the order S P P S P S S P. Each round had four reads and four screen events, for 64 requests. Parallel runs took 48.6% less time with 94 MiB more mean RSS. The 100 ms sampler included the local service and the same process groups as the warm pilot. These pilots used different APKs and services, so their difference cannot isolate the cost of a cold start.

### Matched warm runs

On macOS, an instrumented Tauri build ran the same two read-only suites through Lab on two running Android 36 emulators with synthetic APK 1.5. Each suite kept its device, layout, driver, case order and test revisions. After one excluded warm-up, the order was S P P S P S S P. All 32 measured cases passed. Time includes dispatch and polling for completion, with either one assignment at a time or both together. The parallel jobs overlapped by 7.36–7.72 seconds per round. No fixture service was involved.

| Median of four rounds | Sequential | Parallel |
| --- | ---: | ---: |
| Elapsed time (s) | 15.24 | 7.88 |
| Elapsed range (s) | 14.85–15.37 | 7.63–7.92 |
| Average CPU (cores) | 1.50 | 2.80 |
| CPU time (s) | 22.92 | 22.03 |
| Mean resident memory (MiB) | 8,922 | 9,002 |
| Peak resident memory (MiB) | 8,942 | 9,051 |

Parallel execution took 48.3% less wall time (1.93× throughput) with higher CPU demand and about 80 MiB more average resident memory. Both emulators stayed up throughout. Samples every 100 ms included the isolated Beholder, Argent and ADB processes, both emulators and their observed descendants. CPU time includes user and system work. Short-lived processes may escape sampling. Summed RSS can count shared pages more than once. These figures exclude boot, installation, detached processes and other Mac activity. See the separate [cold app comparison](#matched-cold-app-starts) and [guided stage pilot](#screen-map-coverage).

Retries beyond the observation window and other business schemas remain unverified. POST lookups outside scoped drafts, external discovery and receivers without scoped cancellation remain exclusive.

### Assisted authoring on the canvas

A [connected MCP agent](./lab-catalog.md#plan-a-scenario-with-an-agent) interprets the request and proposes exact action IDs for the current catalog revision. Lab shows the ordered path for review. Manual composition uses a list of reachable actions.

An earlier macOS pilot used a local text interpreter, now retired, to produce separate cart and delivery cases. Both compiled to the same steps as their source cases and retained their expected values and business checks. The offline cart replay passed at $50.00, failed at $15.00 and stayed inconclusive without evidence of the initial goal state. Missing actions and ambiguous starting conditions blocked saving. These checks covered authoring and replay. The packaged runs below cover clean starts separately.

### Local delivery checkpoint

Lab can now [schedule two consecutive clean drafts](./lab-catalog.md#schedule-two-clean-drafts) from one eligible local scenario. Missing tap targets require an explicit choice from the preceding snapshot. Tests cover cancellation, stale revisions, missing checks and independent attempts. The business sign-in and active bundle requirements remain open.

The packaged macOS app completed a pair on each of two disposable Android 36 profiles. The first ran immediately. After a cancelled timer created no attempt, the five-minute timer started the second profile after 300.257 seconds. Each pair used two separate emulator processes and reports. All four clean starts passed 14 driver steps and 20 business checks each. SQLite went from no database to three rows each time. The order, outbox and queue counters stayed at zero. The post-launch bundle matched within each pair. The startup bundle remained unverified.

The first pair stopped on a duplicate initial GET. All 14 driver steps passed, but the service and the HTTP check both recorded two reads instead of one. Repeating the pair on the same profile passed without changing the assertion. That attempt had no Android lifecycle log, so its exact trigger remains unknown.

### Android startup stability

On both disposable Android 36 profiles, changing night mode just after the first read recreated the activity in the same process. Even with Lab out of the request path, the local service received two reads and one first-screen signal. Each unchanged control produced one read.

In packaged Lab, two parallel clean installs used the same synthetic draft, APK and fixture before and after the fix. Four mode changes one second apart during preparation produced the following results.

| Profile | Initial GETs before | Initial GETs after | Checks before | Checks after |
| --- | ---: | ---: | ---: | ---: |
| One | 4 | 1 | 17/20 | 20/20 |
| Two | 2 | 1 | 17/20 | 20/20 |

The corrected runs each created the activity once. Lab waits for 1.5 seconds of stable Android configuration before launch. Continuous changes stopped preparation at the 12-second limit without opening the app. A change after the first read still failed the exact-count check with two reads and 19/20 checks. Both profiles then passed a clean parallel repeat with one initial read each.

### Scheduled parallel drafts

[Run alongside](./lab-catalog.md#schedule-two-clean-drafts) links a second eligible profile to a scheduled attempt. The default still runs two drafts on one profile. With a partner selected, the scheduler checks both reports before it starts a second round.

A local Tauri integration build exercised the production scheduler and catalog commands with a ten-second delay and background timers enabled for the hidden test window. Three schedules completed six parallel rounds on two disposable Android 36 profiles. The second schedule reversed the profile order. The third repeated four display mode changes per profile during preparation, then ran a clean control.

All 12 cold installs recorded a single initial GET, one activity creation and 20 passing business checks. The local service and Lab agreed on all 36 stage reads. Request windows overlapped by 5.0 to 6.3 seconds per round. The APK, fixture and test revision matched across attempts. Startup bundle identity remained unverified.

The first packaged runs timed out before Android could read the profiles on an external drive. They produced no app requests and are excluded from the HTTP results. After the operator allowed removable volume access for the running copy, both pending boots completed.

The packaged app then completed three schedules on the same two profiles. The five-minute timer launched the two attempts 300.309 and 300.529 seconds after the click. The final schedule repeated the four display changes on both profiles in round one and ran a clean second round.

| Schedule | First profile | Installs | Initial GETs | Checks |
| --- | --- | ---: | ---: | ---: |
| Immediate | One | 4 | 4 | 80/80 |
| Five-minute timer | Two | 4 | 4 | 80/80 |
| Display changes and clean repeat | One | 4 | 4 | 80/80 |

All six rounds had overlapping app traffic. The service recorded the same 36 stage reads as Lab. Each install created the activity once and made exactly one initial request. The startup bundle remained unverified. These results cover the synthetic draft on Android 36. An activity restart after launch can still cause a real duplicate, which fails the exact-count check.

### Cold start bundle identity

The packaged app ran two parallel rounds of the synthetic draft on two disposable Android 36 profiles. Each clean install of version 1.8 published a [startup receipt](./lab-catalog.md#identify-a-running-javascript-bundle-on-android) from the JavaScript entry point. Lab showed **4 of 4 drafts passed · Startup bundle matched**.

All four reports and history entries matched the SHA-256 of the JavaScript asset extracted independently from the APK. Each entry event came from the process that created the activity. The installed APK matched its separate file digest. All 80 business checks passed with one initial GET per install. Request windows overlapped for 8.928 seconds and 5.251 seconds.

The 12 earlier packaged runs of version 1.7 had first-screen evidence only. In a separate restart check on each profile, the process changed and the original receipt stayed intact. Lab requires a matching process and digest at both checks. Builds without an entry signal still leave startup unverified.

### Live tap repair

The release package recorded two unidentified taps on the synthetic app with the displays rotated 180 degrees. The taps reached their destinations. Each recording offered just the clickable control from the preceding screen. Lab required a separate confirmation of the visible result. Saving the two actions and rebuilding their plans left both original scenarios intact.

Both new cases passed from clean installs with 11 checks each. The new paths did not inherit the original scenarios’ HTTP counts, SQLite and screen expectations. Separate test copies reused the saved actions and added the original expectations explicitly. Both passed 20 of 20 checks across all six layers, with 7.026 seconds of overlapping driver execution. The scheduler then repeated the repaired second path from two clean starts. Both passed all 20 checks without another manual tap. This covers operator-assisted repair. Automatic rotation compensation and unattended selection of an ambiguous control remain outside this check.

Shared and conditional inputs align through offline replay. Reviews support an advisory pixel threshold and an [expiring local browser session](./lab-catalog.md#open-a-temporary-browser-review). The manual CI pilot reports selected and untested cases. Linux execution and external publishing remain pending. Screen Map marks incomplete external crawls and missing images. Keep apksim external.

The [repository audit](./lab-catalog.md#review-a-repository-retry-model) can replay the shortest modeled duplicate with a disposable fixture. Three independent loopback receivers cover a healthy control and two write strategies. With one, two and three post-commit disconnections, the per-request fixture stored two, three and four rows respectively. The per-ID fixture kept one row in every run. Final receipts matched. This verifies the synthetic strategies only.

## Delivery sequence

1. **Action catalog and scenario model.** Group scenarios by module and feature. Each action declares its entry and exit states, checks and inputs. Compile compatible actions to the existing Argent format, validate before touching a device, and retain results per definition. Let testers compose from the same actions in Lab.
2. **Local environments.** Use connected route files and verify the environment identity. Keep Cockpit discovery optional. Check required local services before interaction. Make the distinction between screen inspection and navigation visible. Never assume a routed stack isolates all outbound traffic.
3. **Repeatable baseline.** Reserve dedicated test slots with synthetic customers. Record the app version, service revisions and fixture ID. Verify the initial state of SQL, queues, caches and the device. Restore only owned fixtures. Treat missing fixtures as a setup problem. Prove the local posting boundary before considering any test that creates an order. The initial pilot stops at payment and never submits.
4. **Assertions.** Bind business expectations to UI state, captured requests, fresh device database snapshots, local SQL and event outcomes. Show expected and actual values with redaction. Fail an unexpected write attempt even when blocked. Add explicit timeout and recovery cases.
5. **Coverage and performance.** Track requirements, cases, layers and last verified revisions. Separate untested, blocked, flaky and failing cases. Run independent cases by feature, module or change impact. Compare matching device, build, fixture and service profiles. Distinguish warm and cold runs, repeat observations and retain distributions, request counts and failure evidence.
6. **Assisted authoring.** Have an external MCP agent convert the request to a reviewable catalog plan. Surface missing actions and ambiguous expectations. Require a live recording for new interactions. Save deterministic cases that can run without a model. Add scheduled regression only after deterministic resets.

## Pilot acceptance

Start with Brazilian order entry and the three guided selling stages. Test an empty catalog, a delayed SKU search and a prepared cart through the payment screen. Derive a second set of fixtures one unit below, at and above the delivery minimum. Check recalculation after reducing the quantity. Declare expected prices independently of the implementation. Keep confirmation outside draft scenarios. Run submission simulations separately on disposable profiles with a dedicated receiver.

Expand into eligibility, promotions, rounding, returnables, credit, connectivity and service contracts. Use isolated synthetic events to test projections. Treat a working fragment as evidence for its stated starting screen. Count a full regression only after two uninterrupted runs from equivalent verified baselines with no manual intervention or accumulating side effects.

## Handoff

Use [release verification](./lab-verification.md) to run the same preview on two disposable profiles and compare the evidence with CI. Keep the final control inspection-only. Treat synthetic checks as separate evidence until the full test build completes both rounds. Run any delivery simulation independently with an isolated receiver.
