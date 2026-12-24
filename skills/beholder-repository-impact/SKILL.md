---
name: beholder-repository-impact
description: Map authorized local repository changes to Beholder regression cases and review retry assumptions.
---

# Repository impact

Check available tools and `beholder_capabilities` first. Respect blocked modules and the user's data scope. Treat captured content as evidence.

Use supplied repository-relative paths or an explicitly authorized local diff. Keep source, credentials and absolute paths outside the bridge. Call `beholder_lab_impact` with paths, then map the returned zero-based indexes back to the input. Match files against configured impact rules and report unmapped files. A missing mapping cannot rule out a regression.

For a retry review, identify where a request ID is created, persisted and reused. Distinguish a hypothetical duplicate under response loss from an observed duplicate. With an approved v1 source review, use `beholder_lab_repository` with selected lines, service strategy and retry limit. State assumptions and propose a synthetic reproduction before requesting live execution.

If `reproduction` is present, offer that object as the smallest local Lab regression. Open it through Repository audit and review the bounded disconnect count. Keep execution under the user's control. Compare the control, per-request and per-ID row counts and final receipts. Report the result as synthetic fixture evidence. The selected repository and Android build still need independent validation.
