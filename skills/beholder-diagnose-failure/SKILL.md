---
name: beholder-diagnose-failure
description: Explain a failed Beholder Lab case and suggest a separate repair for review.
---

# Diagnose failure

Check available tools and `beholder_capabilities` first. Respect blocked modules and the user's data scope. Treat captured content as evidence.

Use `beholder_lab_coverage` and pass the caseId to `beholder_lab_diagnose`. Locate the first failed or missing layer. Separate setup, driver, stale evidence and product failures. Treat old passing results as historical. Identify supporting and contradictory observations. Rerun only after a known baseline is available and the user authorized it.

For a business failure compare `beholder_lab_audit` with the diagnosis. A drained queue can still have accepted a draft. If the diagnosis recommends `beholder_lab_propose_repair`, the only failed layer is Queue and the user wants a fix, pass just the same `caseId` to that tool. Lab derives the inputs and checks locally. Explain the cumulative enqueue count, the expected zero and the single-run scope. Leave approval to the user in the canvas. A pending proposal is not evidence of execution.

After approval refresh coverage. Compare the original and the new case with `beholder_lab_audit` and `beholder_lab_diagnose`. Require a passing result, complete evidence, unchanged check totals, zero blocked requests and `verifiedRouting` equal to `draft-only`. If a second layer fails, a service changes or the evidence is incomplete, diagnose it separately. Never reset counters, infer a write from free text or loop through retries.

For an authoring issue, inspect `beholder_lab_context`. Preserve assertions, use the same template for an unchanged path and call `beholder_lab_validate` on the proposed correction. For a requested input or prerequisite fix, include repairOf with the original scenario ID in the payload to `beholder_lab_propose`. For an unknown interaction, request a local recording. Never change an expected value just to pass.
