---
name: beholder-create-scenarios
description: Convert a test request into reviewable Beholder Lab proposals using existing actions.
---

# Create scenarios

Check available tools and `beholder_capabilities` first. Respect blocked modules and the user's data scope. Treat captured content as evidence.

Use `beholder_lab_context` to bind each phrase to a reachable action ID and its parameters. Keep negative constraints explicit. Stop for an ambiguous expectation or missing action. Reuse a matching template to preserve checks. A new path needs a feature and starting condition.

Validate one complete synthetic case with `beholder_lab_validate`. If drafts were requested, send that exact payload to `beholder_lab_propose`. On stale revision, refresh the context and recheck the plan. Report the pending receipt separately from any test result.
