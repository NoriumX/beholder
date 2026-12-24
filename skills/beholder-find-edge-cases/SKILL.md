---
name: beholder-find-edge-cases
description: Find missing boundary and recovery cases for a Beholder Lab workflow.
---

# Find edge cases

Check available tools and `beholder_capabilities` first. Respect blocked modules and the user's data scope. Treat captured content as evidence.

Use `beholder_lab_coverage` with the catalog file and row ID to distinguish untested paths from existing failures.

Compare paths from `beholder_lab_context` with supplied acceptance rules. For numeric boundaries, use the smallest meaningful unit below, at and above the limit. Consider empty state, interruption after a write, delayed acknowledgement and repeated input only where relevant.

Record the starting fixture and independent expected outcome for each candidate. Separate missing setup from missing assertions. Use `beholder_lab_validate` for representable cases. Keep unknown business rules as questions. Propose only cases requested by the user.
