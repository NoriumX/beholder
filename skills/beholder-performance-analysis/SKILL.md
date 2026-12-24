---
name: beholder-performance-analysis
description: Compare Beholder scenario timing, application CPU and resident memory for matching runs.
---

# Performance analysis

Check available tools and `beholder_capabilities` first. Respect blocked modules and the user's data scope. Treat captured content as evidence.

Get a caseId from `beholder_lab_coverage` and use `beholder_lab_compare`. Report the comparison classification with the metrics.

Use scenario time when available and label job-only time separately. Compare the same revision, device, build, fixture, services and launch conditions. State sample counts, p50 and p95, CPU and peak RSS with units. Keep incomplete profiles exploratory.

Check failures, retries, missing samples and request counts before attributing a change. Separate throughput of overlapping jobs from individual latency. With no comparable history, describe the missing baseline.
