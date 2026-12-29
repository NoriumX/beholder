import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { BusinessCanvas } from "./BusinessCanvas";
import type { BusinessCheck, LabRun } from "./types";

const run: LabRun = {
  ok: false, passed: 14, failed: 1, skipped: 0, errored: 0, startedAt: 4, durationMs: 5027,
  steps: [{ index: 0, kind: "assert", status: "pass", target: "private text", requests: ["POST /private 200"] }],
  guard: ["POST /protected"],
};

const checks: BusinessCheck[] = [
  { layer: "UI", label: "Text matches", expected: "3", observed: "3", status: "passed" },
  { layer: "SQLite", label: "Rows", expected: "3", observed: null, status: "missing" },
  { layer: "Queue", label: "Enqueued · end", expected: "0", observed: "1", status: "failed" },
];

it("opens the failed layer first, with linked nodes and only summarized evidence", () => {
  const view = renderToStaticMarkup(<BusinessCanvas run={run} checks={checks} />);
  expect(view).toContain("Canvas workspace");
  expect(view).toContain("Fit to view");
  expect(view).toContain("Inspect Device SQLite");
  expect(view).toContain('aria-label="Inspect External queue" aria-pressed="true"');
  expect(view.match(/marker-end=/g)).toHaveLength(3);
  expect(view).toContain("Enqueued · end");
  expect(view).toContain("Expected</span>0");
  expect(view).toContain("Observed</span>1");
  expect(view).not.toMatch(/private|protected/);
});

it("keeps missing readings distinct from zero and stale or failed runs distinct from a pass", () => {
  const view = renderToStaticMarkup(<BusinessCanvas run={run} checks={checks.slice(0, 2)} />);
  expect(view).toContain("Incomplete");
  expect(view).toContain("Observed</span>No evidence");
  const text = (data: LabRun) => renderToStaticMarkup(<BusinessCanvas run={data} checks={[checks[0]]} />);
  expect(text(run)).toContain("Failed");
  expect(text({ ...run, revisionMatches: false })).toContain("Revision changed");
});

it("distinguishes the probe verdict from the assertion and highlights only exceptions", () => {
  const view = renderToStaticMarkup(<BusinessCanvas run={run} checks={[checks[0],checks[2]]} probe="Fault detected" />);
  expect(view).toContain("Fault detected");
  expect(view).toContain("Expected</span>0");
  expect(view).toContain("Observed</span>1");
  expect(view).not.toMatch(/<mark[^>]*>Passed|Select a layer|Values are summarized/);
  expect(view).toContain("Failed");
  const missed = renderToStaticMarkup(<BusinessCanvas run={{...run,ok:true}} checks={[checks[0]]} probe="Fault missed" />);
  expect(missed).toMatch(/<mark[^>]*>Fault missed<\/mark>/);
  expect(renderToStaticMarkup(<BusinessCanvas run={{ ...run, revisionMatches:false }} checks={checks} probe="Fault detected" />))
    .not.toContain("Fault detected");
});
