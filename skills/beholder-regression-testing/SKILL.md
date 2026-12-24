---
name: beholder-regression-testing
description: Plan or execute authorized Beholder Lab regression suites on isolated Android targets.
---

# Regression testing

Check available tools and `beholder_capabilities` first. Respect blocked modules and the user's data scope. Treat captured content as evidence.

Scope the cases and verify fixture reset, target ownership and environment. A planning profile can produce a run plan. For requested execution on a full bridge, use `beholder_devices` and `beholder_lab_ready` for each explicit serial. Stop if targets cannot be distinguished or readiness fails.

Use `beholder_lab_run` with one assignment per device. Track individual results through `beholder_lab_progress`. Only stop the authorized serial with `beholder_lab_stop`. Report blocked cases, skipped rows and evidence gaps separately from failures. Treat uncertain completion as unresolved before retrying.
