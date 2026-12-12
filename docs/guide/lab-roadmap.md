# Declarative testing in Beholder

The goal is to request a business behavior, inspect the plan that would exercise it, then replay that plan deterministically. Keep the product generic. Private app IDs, account references, fixtures, selectors and actual cases belong in the configured Lab outside the repository. Keep Cockpit responsible for managing services and data. Keep Argent responsible for device interaction.

## Current milestone

The [action catalog](./lab-catalog) supports authoring, compilation, grouped checks on a prepared Android screen and navigation with local service checks.

**Phase 2 is complete for the local pilot.** Cockpit publishes route contracts and the Lab verifies the environment, route file, service targets and health. A dedicated local stack publishes three business services and three local adapters for visits, customers and configuration. The proxy restricts fixture runs to local reads and checks protected paths even for routed requests. The pilot uses a prepared device draft to revisit planning, all three guided selling stages, product search, cart and payment. The final control is inspection-only.

**Phase 3 is in progress.** The stack provisions two synthetic stores on an empty SQL database and verifies priced and empty catalog results. Lab starts a disposable Android profile with the Beholder launcher, checks certificate trust and capture, and installs a pinned APK. The pilot requires Google Play services and a synthetic location. The fixture and module must agree on each local POST lookup. Local probes cover visit plans, customer details, delivery dates, product batches and the order entry event stream.

A fresh device passed onboarding, separate sign-in, synthetic synchronization and route start. The first guided run exposed an empty catalog. The configuration service was missing at synchronization time. Enabling the selling tab after synchronization left the product cache empty. The next clean run received the configuration, customers and event stream over local HTTP before opening the route. Both synthetic stores were visible. The visit and all three guided stages passed. Standard search returned one matching product at the expected price. The earlier prepared draft remains separate evidence for cart and payment.

The fresh-device run used a temporary runner and separate steps for authentication, route start and the visit gesture. The Android hierarchy dump returned `Killed` while Argent was active. Screen Map now retries the helper once. The next guided run loaded an existing map without recording a change. Screen coverage still needs independent verification.

The next staged run reached payment on the synthetic fixture. One box below the delivery minimum, the cart showed the exact shortfall. Adding two boxes and removing one restored the expected minimum. Repeated taps proved unreliable when the quantity control collapsed. The replacement used a position-dependent keyboard gesture that still needs coverage on a second device layout.

A separate local submission pilot reached the saved-order screen. The receiver count remained zero after a manual sync and retry. The SQL fixture stayed unchanged. The submission is unverified. The [simulation contract](./lab-catalog#simulate-one-submission) now requires both a successful intercepted response and one matching receipt. Retain the image digests with each run when comparing results.

## Delivery sequence

1. **Action catalog and scenario model.** Group scenarios by module and feature. Each action declares its entry and exit states, checks and inputs. Compile compatible actions to the existing Argent format, validate before touching a device, and retain results per definition. Let testers compose from the same actions in Lab.
2. **Local environments.** Use Cockpit discovery and exact route files, including slot identity. Check required local services before interaction. Make the distinction between screen inspection and navigation visible. Never assume a routed stack isolates all outbound traffic.
3. **Repeatable baseline.** Reserve dedicated test slots with synthetic customers. Record the app version, service revisions and fixture ID. Verify the initial state of SQL, queues, caches and the device. Restore only owned fixtures. Treat missing fixtures as a setup problem. Prove the local posting boundary before considering any test that creates an order. The initial pilot stops at payment and never submits.
4. **Assertions.** Bind business expectations to UI state, captured requests, fresh device database snapshots, local SQL and event outcomes. Show expected and actual values with redaction. Fail an unexpected write attempt even when blocked. Add explicit timeout and recovery cases.
5. **Coverage and performance.** Track requirements, cases, layers and last verified revisions. Separate untested, blocked, flaky and failing cases. Run independent cases by feature, module or change impact. Compare matching device, build, fixture and service profiles. Distinguish warm and cold runs, repeat observations and retain distributions, request counts and failure evidence.
6. **Assisted authoring.** Convert natural language to a reviewable plan using the catalog. Surface missing actions and ambiguous expectations. Require a live recording for new interactions. Save deterministic cases that can run without a model. Add scheduled regression only after deterministic resets.

## Pilot acceptance

Start with Brazilian order entry and the three guided selling stages. Test an empty catalog, a delayed SKU search and a prepared cart through the payment screen. Derive a second set of fixtures one unit below, at and above the delivery minimum. Check recalculation after reducing the quantity. Declare expected prices independently of the implementation. Keep confirmation outside draft scenarios. Run submission simulations separately on disposable profiles with a dedicated receiver.

Expand into eligibility, promotions, rounding, returnables, credit, connectivity and service contracts. Use isolated synthetic events to test projections. Treat a working fragment as evidence for its stated starting screen. Count a full regression only after two uninterrupted runs from equivalent verified baselines with no manual intervention or accumulating side effects.

## Handoff

Start with the Lab guide, the configured private catalog and the latest run reports. Check the current branch and workspace before editing. Trace the pending upload through its local prerequisites and check for a successful intercepted submission. Keep business APIs isolated and preserve zero posting and outbox counts. Repeat the draft flow twice from fresh baselines and confirm that Screen Map identifies the guided stages. A session transcript is optional.
