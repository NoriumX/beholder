# Lab validation

**Session record · December 2026** · macOS and disposable Android profiles, synthetic inputs and local services. The packaged runs below span several builds. The current Start screen is shown first. Earlier screenshots preserve the interface that produced each result.

**M3 remains open.** Clean installs reached sign-in on both Android 37 profiles. Local authentication and payment preview passed in a separate exercise. The installed app still needs a supported test issuer, client and callback to complete that journey.

## Synthetic release verification

The [synthetic Lab](./lab-verification.md#start-with-the-synthetic-lab) ran through the desktop executable and the local regression command on two Android 36 emulators. Both profiles started from a clean installation twice. Each attempt went from a fresh test identity through sync and a single local draft row to a read-only preview. The APK, startup JavaScript and compiled test matched across all four attempts.

| Exercise | UI result | Independent evidence | Release verdict |
| --- | --- | --- | --- |
| Normal pair | Four previews at 50.00 | 104 checks passed across six layers. The fixture recorded four sessions and zero effects. The drivers overlapped for 10,557 ms and 9,149 ms. | Verified. JSON, JUnit XML and HTML agreed. |
| Inject one queue entry per attempt | Both previews still showed 50.00 | Each attempt showed one enqueued item and zero submitted rows. Only the queue count failed among the 26 checks. | Rejected after round one. |

The local service uses a synthetic session tied to each attempt and an in-memory ledger. The exercise covers the Android test APK, local service protocol and desktop runner. Validation against an independently supplied app, external identity provider and hosted CI remains separate.

## Review a proposed scenario

Choose a module in **Lab → Library → Catalog overview**. Use **Discover scenarios** to find uncovered paths, or ask a [connected MCP agent](./agent-bridge.md#discover-missing-scenarios) to propose one. Open **Agent review → Review proposal**, check the path and expected results on the canvas, then choose the devices and verify the services. A saved proposal starts untested.

![Lab Start with three saved scenarios and a queued cart proposal](./lab-validation/agent-review.png)

This browser check used a synthetic proposal. The packaged MCP exercise below used Codex with planning, proposal and reporting access. Lab ran the reviewed cases.

## Check the business outcome

Two Android 36 devices exercised different proposals with **10.057 seconds** of overlapping driver activity. Each had its own profile, proxy and report. Lab rejected a proposal that replaced a verification step with submission.

| Scenario | UI steps | Checks | Independent observation |
| --- | ---: | ---: | --- |
| Save a pickup draft | 14/14 | 20/20 | Three SQLite rows, zero orders and zero queue events |
| Recover a simulated order | 7/7 | 28/28 | One POST, one stored order, one receipt and zero pending messages |

The receiver stopped after the PostgreSQL write, then stopped again after acknowledging Redis and before Android received the receipt. Two status reads were interrupted. The third recovered the original receipt. The Android outbox went from empty to one pending item and back to empty. Independent database and queue checks after the observation window found no duplicate.

![Recovery report with all 28 checks passing across six layers](./lab-validation/recovery.png)

### Catch a failure that the UI misses

In a separate trial, every UI step passed twice. A draft still put one message on the external queue each time. Checking only the final queue depth would have missed both failures. Codex diagnosed the extra enqueue through MCP. The operator approved one run with isolated draft routing. Lab kept the failed case and the service defaults.

![Original draft at 19 of 20 alongside the approved copy at 20 of 20](./lab-validation/repair.png)

The copy produced zero enqueues and zero orders. This verified the scoped repair. The original case still shows its failure.

## Measure coverage and cost

Seven parallel rounds completed **28/28** read-only cases. All 48 inspector comparisons matched the reports. Changing a service revision or fixture started a separate comparison group. A revision change during an extra round failed both active cases even though their Android steps passed. Two changed paths selected three distinct cases. An unmapped path remained visible.

![Four cases across two suites with the selected case’s CPU, memory and service checks](./lab-validation/coverage.png)

A [separate warm benchmark](./lab-roadmap.md#matched-warm-runs) ran the same two suites with both emulators already running. All 32 measured cases passed. Each column shows the median of four rounds after warm-up.

| Whole test stack | Sequential | Parallel |
| --- | ---: | ---: |
| Elapsed time | 15.24 s | 7.88 s |
| Average CPU | 1.50 cores | 2.80 cores |
| CPU time | 22.92 s | 22.03 s |
| Mean resident memory | 8,922 MiB | 9,002 MiB |
| Peak resident memory | 8,942 MiB | 9,051 MiB |

Parallel execution took **48.3% less wall time** at higher concurrent CPU demand and 80 MiB more mean resident memory. Samples covered the desktop, driver, ADB and emulator processes every 100 ms. Shared pages may be counted twice. Boot, installation and fixture services were outside this comparison.

## Regression controls

| Question | Observed result |
| --- | --- |
| Can a saved state be verified? | [Draft transitions](./lab-roadmap.md#verified-draft-transitions) distinguished three restored rows from a fresh draft. Screen Map retained all three observed transitions after restart. |
| Does cancellation affect the other run? | Across six simulated submissions, four completed with distinct receipts. The two cancelled runs wrote no orders. Late redelivery produced no extra writes during observation. |
| Did the duplicate startup read return? | [Three schedules](./lab-roadmap.md#scheduled-parallel-drafts) covered six overlapping rounds. Twelve clean installs made twelve initial GETs. Lab and the service agreed on all 36 stage reads. All 240 checks passed. |
| Which bundle ran at launch? | The earlier 12 installs had first-screen evidence only. Four [instrumented clean starts](./lab-roadmap.md#cold-start-bundle-identity) matched the JavaScript entry receipt, with 80/80 business checks. |
| Can an operator repair a tap? | [Two reviewed repairs](./lab-roadmap.md#live-tap-repair) passed 20/20 each after the original expectations were explicitly restored. A scheduled repeat passed on both devices. |

## What still needs proof

Packaged Lab ran synthetic sign-in and payment preview through two Android 37 shell clients. Both pairs completed four matched reads, with 2.967 s and 2.925 s of overlap. In between, cancelling one client during sign-in let its peer finish and left the pair incomplete. No real account, order or payment was involved.

To close M3, verify the app’s startup bundle and six local services, then repeat the uninterrupted clean-install-to-preview path on both devices with submission disabled. Keep the human authoring and repair timing study and the Linux pilot separate from this result.

For a reproducible first check, [replay the sample cart](./lab-catalog.md#practice-with-a-sample-cart) offline. The four recordings exercise a correct total, a wrong total, missing evidence and a verified navigation step.
