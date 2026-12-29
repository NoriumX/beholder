import { describe, expect, it, vi } from "vitest";
import cart from "../../../crates/bh-engine/tests/traces/cart.json";
import split from "../../../crates/bh-engine/tests/traces/split.json";
import { compareRuns, pixelDifference, renderReview } from "./runComparison";
import type { Decision } from "./ReplayTrace";

const base = { version: 1, fixture: "sku", layout: "small", locale: "en", build: "base", trace: cart, frames: [] };
const reference = JSON.stringify(base);
const pass: Decision = { verdict: "pass", reason: "Matched", step: null, confirmed: 1, skipped: 0, elapsedMs: 200 };
const replay = async () => pass;

describe("offline comparison", () => {
  it("uses replay positions across shared steps, repeated targets and different branches", async () => {
    const action = { tap: "add" };
    const plan = { ...cart.plan, steps: [{ action: { run: "shared" } }],
      flows: { shared: [{ action, when: { prompt: true } }, { action }] } };
    const branch = (prompt: boolean) => JSON.stringify({ ...base, trace: { ...cart, plan, initial: { ...cart.initial, prompt },
      attempts: prompt ? [{ ...cart.attempts[0], observations: [{ atMs: 100, facts: { quantity: 1 } }] }, ...cart.attempts] : cart.attempts } });
    const evaluate = async (doc: string) => JSON.parse(doc).initial.prompt
      ? { ...pass, confirmed: 2, alignment: [1, 2] } : { ...pass, skipped: 1, alignment: [null, 1] };
    const pair = await compareRuns(branch(false), branch(true), evaluate);
    expect(pair.steps[0]).toMatchObject({ visual: "Reference skipped", changed: true });
    expect(pair.steps[1]).toMatchObject({ visual: "Missing frame", changed: false });
    expect(pair.steps[1].fields).toContainEqual({ key: "quantity", base: 2, next: 2, expected: 2 });
    expect(renderReview(await compareRuns(branch(true), branch(false), evaluate))).toContain("Candidate skipped");
    expect(renderReview(await compareRuns(branch(false), branch(false), evaluate))).toContain("No aligned step differences");
    for (const alignment of [undefined, [1, null], [null, 2], [null, 1, 1]]) {
      await expect(compareRuns(branch(false), branch(false), async () => ({ ...pass, skipped: 1, alignment }))).rejects.toThrow(/align/);
    }
  });

  it("applies the pixel threshold only to advisory changes", async () => {
    const report = await compareRuns(reference, reference, replay);
    const a = new Uint32Array(100);
    const b = a.slice();
    b[99] = 1;
    report.steps[0].difference = pixelDifference(a, b);
    expect(renderReview(report, 1)).toContain("Within threshold");
    expect(renderReview(report, 0.1)).toContain("First difference · Step 1");
    report.steps[0].changed = true;
    expect(renderReview(report, 5)).toContain("First difference · Step 1");
    expect(report.decisions[1].verdict).toBe("pass");
    expect(() => renderReview(report, NaN)).toThrow(/threshold/);
  });

  it("rejects incomparable runs before replay", async () => {
    const evaluate = vi.fn(replay);
    for (const change of [{ version: 2 }, { fixture: "other" }, { locale: "" }, { locale: "fr" }, { layout: "wide" },
      { masks: [{ x: 1, y: 0, width: 1, height: 10 }] }, { frames: [{ state: "after", step: 2, png: "wrong" }] }]) {
      await expect(compareRuns(reference, JSON.stringify({ ...base, ...change }), evaluate)).rejects.toThrow();
    }
    expect(evaluate).not.toHaveBeenCalled();
  });

  it("requires a complete passing reference, the same checks and aligned inputs", async () => {
    await expect(compareRuns(reference, reference, async () => ({ ...pass, verdict: "fail" }))).rejects.toThrow(/reference/);
    const trace = structuredClone(cart);
    trace.plan.expect.quantity = 42;
    await expect(compareRuns(reference, JSON.stringify({ ...base, trace }), replay)).rejects.toThrow(/plan/);
    trace.plan.expect.quantity = 2;
    trace.attempts[0].action.tap = "replace";
    await expect(compareRuns(reference, JSON.stringify({ ...base, trace }), replay)).rejects.toThrow(/align/);
    trace.attempts = [];
    await expect(compareRuns(JSON.stringify({ ...base, trace }), reference, replay)).rejects.toThrow(/plan/);
  });

  it("compares final samples, preserves missing evidence and never includes unselected metadata", async () => {
    const trace = { ...split, plan: cart.plan };
    const next = JSON.stringify({ ...base, trace, build: "candidate", extra: "private" });
    const review = await compareRuns(reference, next, async (doc) => JSON.parse(doc).attempts[0].observations[1].facts.quantity === 2
      ? pass : { ...pass, verdict: "fail", step: 1, reason: "Wrong quantity" });
    expect(review.steps[0].fields).toContainEqual({ key: "quantity", base: 2, next: 1, expected: 2 });
    const page = renderReview(review);
    expect(page).toContain("First difference · Step 1");
    expect(page).toContain("Missing frame");
    expect(page).toContain("Wrong quantity");
    expect(page).not.toContain("private");
    const incomplete = await compareRuns(reference, JSON.stringify({ ...base, trace: { ...cart, attempts: [] } }), replay);
    expect(renderReview(incomplete)).toContain("Candidate input missing");
  });

  it("escapes file-controlled content and leaves the source unchanged", async () => {
    const data = JSON.stringify(base).replace("Increment the cart", "<script>prompt(1)</script>");
    const pair = await compareRuns(data, data, replay);
    const snapshot = structuredClone(pair);
    const html = renderReview(pair);
    expect(html).not.toContain("<script>");
    expect(html).toContain("&lt;script&gt;");
    expect(html).toContain("default-src 'none'");
    expect(html).toContain("No aligned step differences");
    expect(pair).toEqual(snapshot);
  });
});

it("requires aligned images for a visual verdict and preserves the functional verdict", async () => {
  const { visualVerdict } = await import("./runComparison");
  const comparison = await compareRuns(reference, reference, replay);
  expect(visualVerdict(comparison, 1)).toBe("inconclusive");
  comparison.steps[0].difference = 1;
  expect(visualVerdict(comparison, 1)).toBe("pass");
  expect(visualVerdict(comparison, 0.9)).toBe("fail");
  expect(comparison.decisions[1].verdict).toBe("pass");
});

it("never lets pixel tolerance override exact expected fields or a failed replay", async () => {
  const { visualVerdict } = await import("./runComparison");
  const report = await compareRuns(reference, reference, replay);
  report.steps[0].difference = 0.0983;
  const amount = report.steps[0].fields.find(f => f.key === "total")!;
  expect(visualVerdict(report, 0.1)).toBe("pass");
  amount.next = "100";
  expect(visualVerdict(report, 100)).toBe("fail");
  expect(renderReview(report, 0.1)).toContain("Expected field mismatch");
  amount.next = undefined;
  expect(visualVerdict(report, 100)).toBe("inconclusive");
  amount.next = amount.expected;
  report.decisions[1] = { ...pass, verdict: "fail" };
  expect(visualVerdict(report, 0.1)).toBe("fail");
  report.decisions[1] = { ...pass, verdict: "inconclusive" };
  expect(visualVerdict(report, 0.1)).toBe("inconclusive");
});
