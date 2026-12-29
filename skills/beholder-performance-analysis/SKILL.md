---
name: beholder-performance-analysis
description: Diagnose Beholder capture performance, retries, image downloads, caching and regressions across saved sessions or matching runs.
---

# Performance analysis

Check available tools and `beholder_capabilities` first. Respect blocked modules and the user's data scope. Treat captured content as evidence.

For live captures with the full bridge, select a device with `beholder_devices`. Use `beholder_insights` for the overview and issues. Check both the failing request and the matching retry before describing a recovery. Use `beholder_session_map` to choose a screen and `beholder_assets` for large images, repeat downloads and revalidations. Never infer a local cache hit rate from proxy traffic.

Use `beholder_snapshots` and `beholder_compare` for saved captures. Report coverage, comparability, build identity and changed conditions. Treat warnings as evidence to investigate. Only save, change a baseline or delete a summary when the user requests it and the relevant permission is enabled.

For Lab scenarios, get a caseId from `beholder_lab_coverage` and use `beholder_lab_compare`. Report the comparison classification with the metrics.

Use scenario time when available and label job-only time separately. Compare the same revision, device, build, fixture, services and launch conditions. State sample counts, p50 and p95, CPU and peak RSS with units. Keep incomplete profiles exploratory.

Check failures, retries, missing samples and request counts before attributing a change. Separate throughput of overlapping jobs from individual latency. With no comparable history, describe the missing baseline.
