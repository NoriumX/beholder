import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { RunAudit, RunBaseline } from "./RunBaseline";
import type { LabRun } from "./types";

const run: LabRun = { ok: false, passed: 1, failed: 1, errored: 0, skipped: 0, startedAt: 1, durationMs: 800 };
const context = {
  testRevision: "a".repeat(64), apk: "b".repeat(64), activeBundle: "c".repeat(64), fixture: "sample",
  layout: { width: 720, height: 1600, densityDpi: 320 }, driver: { name: "argent", version: "0.39.0" },
};

describe("Lab audit", () => {
  it("keeps the observed route and separate SQLite boundaries, including zero and unknown", () => {
    const db = { database: "draft.db", table: "stages" };
    const html = renderToStaticMarkup(<RunAudit run={{ ...run, steps: [
      { index: 0, kind: "launch", status: "pass", screens: ["Start"], requests: ["GET /a 200"] },
      { index: 1, kind: "idle", status: "pass", screens: ["Review"], requests: ["GET /b 200"] },
    ], runContexts: [
      { test: "open.yaml", runContext: { ...context, sqlite: { ...db, before: "missing", after: 0 } } },
      { test: "edit.yaml", runContext: { ...context, sqlite: { ...db, before: 1, after: null } } },
    ] }} />);
    expect(html).toContain("Start → Review");
    expect(html).toContain("2 captured requests");
    expect(html).toMatch(/open.yaml.*No database → 0 rows.*edit.yaml.*1 row → Unknown/);
    expect(renderToStaticMarkup(<RunAudit run={run} />)).toBe("");
  });
});

describe("Lab baseline", () => {
  it("shows a confirmed cold startup once and treats conflicting evidence as incomplete", () => {
    const render = (bundleAfterLaunch: string) => renderToStaticMarkup(<RunBaseline run={{ ...run,
      runContext: { ...context, appStart: "cold", bundleAfterLaunch },
    }} />);
    const html = render(context.activeBundle);
    expect(html).toContain("Startup JS bundle");
    expect(html.split(context.activeBundle)).toHaveLength(2);
    expect(html).not.toMatch(/Incomplete|excludes startup/);
    const conflict = render("d".repeat(64));
    expect(conflict).toContain("Incomplete");
    expect(conflict).toContain("excludes startup");
    expect(conflict).not.toContain(context.activeBundle);
  });

  it("shows a bundle observed after launch without implying full coverage", () => {
    const cold = { ...context, activeBundle: null, bundleAfterLaunch: "d".repeat(64) };
    const html = renderToStaticMarkup(<RunBaseline run={{ ...run, runContext: cold }} />);
    expect(html).toContain("JS bundle from first screen");
    expect(html).toContain(cold.bundleAfterLaunch);
    expect(html).toContain("Incomplete");
  });

  it("separates revision drift from the original failure signal", () => {
    const html = renderToStaticMarkup(<RunBaseline run={{ ...run, runContext: context, revisionMatches: false, failureClass: "product" }} />);
    expect(html).toContain("Possible product mismatch");
    expect(html).toContain("Test changed");
    expect(html).toContain("720 × 1600 · 320 dpi");
    expect(html).toContain("argent 0.39.0");
    expect(html).not.toContain("Incomplete");
  });

  it("keeps missing legacy and merged evidence visible without borrowing an APK hash", () => {
    const legacy = renderToStaticMarkup(<RunBaseline run={run} />);
    expect(legacy).toContain("Incomplete");
    expect(legacy).toContain("comparison unavailable");
    const html = renderToStaticMarkup(<RunBaseline run={{ ...run, runContexts: [
      { test: "open.yaml", runContext: null }, { test: "check.yaml", runContext: { ...context, activeBundle: null } },
    ] }} />);
    expect(html).toMatch(/open.yaml.*Unknown.*check.yaml/);
    expect(html.split(context.apk)).toHaveLength(2);
    expect(html).not.toContain(context.activeBundle);
    expect(html).toContain("Incomplete");
  });
});
