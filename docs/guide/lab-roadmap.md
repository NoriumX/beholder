# Declarative testing in Beholder

The goal is to request a business behavior, inspect the plan that would exercise it, then replay that plan deterministically. Keep the product generic. Private app IDs, account references, fixtures, selectors and actual cases belong in the configured Lab outside the repository. Keep Cockpit responsible for managing services and data. Keep Argent responsible for device interaction.

## Current milestone

The [action catalog](./lab-catalog) supports authoring, compilation, grouped checks on a prepared Android screen and navigation with local service checks.

**Phase 2 is complete for the local pilot.** Cockpit publishes route contracts and the Lab verifies the environment, route file, service targets and health. A dedicated local stack publishes three services and two synthetic synchronization routes. The proxy restricts fixture runs to local reads and checks protected paths even for routed requests. The pilot uses a prepared device draft to revisit planning, all three guided selling stages, product search, cart and payment. The final control is inspection-only.

**Phase 3 is in progress.** The stack provisions two synthetic stores on an empty SQL database and verifies priced and empty catalog results. Lab can install a pinned APK on a disposable Android profile. The fixture and module must agree on any local POST lookups. Local probes cover visit plans, customer details, delivery dates and product batches. The prepared device uses a previously synchronized visit. Its cached product data and the local API fixture are separate evidence. A clean-device regression still needs verified sign-in, completed device synchronization, and checks on queue and cache state. Keep service image digests with each run when comparing results.

## Delivery sequence

1. **Action catalog and scenario model.** Group scenarios by module and feature. Each action declares its entry and exit states, checks and inputs. Compile compatible actions to the existing Argent format, validate before touching a device, and retain results per definition. Let testers compose from the same actions in Lab.
2. **Local environments.** Use Cockpit discovery and exact route files, including slot identity. Check required local services before interaction. Make the distinction between screen inspection and navigation visible. Never assume a routed stack isolates all outbound traffic.
3. **Repeatable baseline.** Reserve dedicated test slots with synthetic customers. Record the app version, service revisions and fixture ID. Verify the initial state of SQL, queues, caches and the device. Restore only owned fixtures. Treat missing fixtures as a setup problem. Prove the local posting boundary before considering any test that creates an order. The initial pilot stops at payment and never submits.
4. **Assertions.** Bind business expectations to UI state, captured requests, fresh device database snapshots, local SQL and event outcomes. Show expected and actual values with redaction. Fail an unexpected write attempt even when blocked. Add explicit timeout and recovery cases.
5. **Coverage and performance.** Track requirements, cases, layers and last verified revisions. Separate untested, blocked, flaky and failing cases. Run independent cases by feature, module or change impact. Compare matching device, build, fixture and service profiles. Distinguish warm and cold runs, repeat observations and retain distributions, request counts and failure evidence.
6. **Assisted authoring.** Convert natural language to a reviewable plan using the catalog. Surface missing actions and ambiguous expectations. Require a live recording for new interactions. Save deterministic cases that can run without a model. Add scheduled regression only after deterministic resets.

## Pilot acceptance

Start with Brazilian order entry and the three guided selling stages. Test an empty catalog, a delayed SKU search and a prepared cart through the payment screen. Derive a second set of fixtures one unit below, at and above the delivery minimum. Check recalculation after reducing the quantity. Declare expected prices independently of the implementation. Keep confirmation outside the permitted action set.

Expand into eligibility, promotions, rounding, returnables, credit, connectivity and service contracts. Use isolated synthetic events to test projections. Treat a working fragment as evidence for its stated starting screen. Count a full regression only after two uninterrupted runs from equivalent verified baselines with no manual intervention or accumulating side effects.

## Handoff

Start with the Lab guide, the catalog in the configured private Lab and the latest run reports. Check the current branch and workspace before editing. Verify local services separately from test results. The next acceptance test should start on a fresh isolated device profile, match a synthetic catalog row to a captured local read and end at payment twice with unchanged posting and outbox counts. A session transcript is optional.
