import assert from "node:assert/strict";
import { test } from "vitest";
import { review } from "./review.mjs";

const marker = "<script>private()</script>";
const reference = { durationMs: 1200, verdict: "pass", id: marker, fixture: marker };
const candidate = { ...reference, wrongTarget: false, duplicateInput: false, verdict: "inconclusive" };
const pair = { layout: marker, case: marker, candidate, reference };
const study = { version: 1, pairs: [pair], expected: { [marker]: "inconclusive" } };

test("keeps case, device, fixture and blocker labels out of offline reviews", () => {
  const html = review(study, [marker]);
  assert.ok(!html.includes(marker));
  assert.ok(!html.includes("<script"));
  assert.match(html, /default-src 'none'/);
  assert.match(html, /Adoption blocked/);
  assert.match(html, /unverified/);
  assert.match(html, /inconclusive/);
  assert.match(html, /input concerns \(1\)/);
});

test("refuses mismatched fixtures, arbitrary text and unsafe durations", () => {
  for (const fields of [{ fixture: "other" }, { verdict: marker }, { durationMs: marker }]) {
    assert.throws(() => review({ ...study, pairs: [{ ...pair, candidate: { ...candidate, ...fields } }] }, []));
  }
});
