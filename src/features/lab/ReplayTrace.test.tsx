import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import split from "../../../crates/bh-engine/tests/traces/split.json";
import { ReplayEvidence, ReplayHistory } from "./ReplayEvidence";
import { atInput, type Recording } from "./traceHistory";
import { ReplayResult } from "./ReplayTrace";

it("keeps an uncertain replay distinct from a failed step and a live verdict", () => {
  const html = renderToStaticMarkup(<ReplayResult decision={{
    verdict: "inconclusive", step: 2, confirmed: 1, skipped: 0, elapsedMs: 910, reason: "Unconfirmed input",
  }} />);
  for (const text of ["inconclusive", "Step 2", "Unconfirmed input", "1 confirmed", "0 skipped", "910 ms in trace"]) {
    expect(html).toContain(text);
  }
  expect(html).not.toContain("Passed");
});

it("shows the two incompatible observations on separate rows with the final goal", () => {
  const html = renderToStaticMarkup(<ReplayEvidence document={JSON.stringify(split)} />);
  expect(html).toMatch(/120 ms.*>2<.*>50<.*160 ms.*>1<.*>100<.*Goal.*>2<.*>100</);
  expect(html.match(/text-danger/g)).toHaveLength(2);
});

it("distinguishes an expected HTTP error from an incorrect empty screen", () => {
  const trace = {
    ...split,
    plan: { ...split.plan, steps: [
      { action: { tap: "lookup" }, expect: { status: 500, screen: "Retry", rows: 0 } },
      { action: { tap: "retry" } },
    ] },
    attempts: [{ ...split.attempts[0], action: { tap: "lookup" },
      observations: [{ atMs: 240, facts: { status: 500, screen: "Empty" } }] }],
  };
  const html = renderToStaticMarkup(<ReplayHistory document={JSON.stringify(trace)} />);
  expect(html).toMatch(/Tap lookup.*500.*500.*text-danger.*Empty.*Retry.*text-warn.*Missing/);
  expect(html).not.toContain("Tap retry");
});

it("keeps missing states missing and avoids aligning conditional steps by position", () => {
  const trace = JSON.parse(JSON.stringify(split)) as Recording;
  trace.plan.steps.unshift({ action: { tap: "optional" }, when: { ready: true }, expect: { status: 500 } });
  trace.attempts.unshift({ action: { tap: "optional" }, ack: "unknown", atMs: 0, observations: [] });
  expect(atInput(trace, 1).before).toBeUndefined();
  expect(atInput(trace, 0).expected).toEqual({});
  expect(renderToStaticMarkup(<ReplayHistory document={JSON.stringify(trace)} />)).toContain("No observation");
});

it("opens the forbidden sample even if a later observation recovered", () => {
  const trace = JSON.parse(JSON.stringify(split)) as Recording;
  trace.plan.steps[0].reject = { quantity: 2, total: 50 };
  const html = renderToStaticMarkup(<ReplayHistory document={JSON.stringify(trace)} step={1} />);
  expect(html).toContain("Forbidden state at observation 1");
  expect(html).toMatch(/selected="">1 of 2 · 120 ms/);
});

it("separates observed events, receipts and duplicate SQLite rows", () => {
  const html = renderToStaticMarkup(<ReplayResult decision={{
    verdict: "fail", step: 1, confirmed: 1, skipped: 0, elapsedMs: 1420, reason: "Duplicate orders",
    timeline: [{ step: 1, atMs: 100, id: "cart-42", observed: 1, attempts: 1, accepted: 1, committed: 2, linked: false }],
  }} />);
  expect(html).toMatch(/cart-42.*Observed.*100 ms.*POST attempts.*Receipts.*SQLite rows.*>2<.*Other requests/);
  expect(html).not.toContain("Linked");
});
