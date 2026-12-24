import { expect, it } from "vitest";
import { compareRetries, readScope, retryCase, retryModel } from "./repositoryModel";

const site = { file: "src/test.ts", revision: "a".repeat(40), lines: [2], changed: false, status: "review" };
const scope = { version: 1, parser: "5.8.3", client: site, service: site };

it("accepts only bounded retry cases without source data or service addresses", () => {
  const recipe = { version: 1, kind: "retry-fixture", lost: 2, expectedRows: 1 };
  expect(retryCase(JSON.stringify(recipe))).toBe(2);
  expect(retryCase(JSON.stringify(scope))).toBeNull();
  for (const change of [{ expectedRows: 2 }, { lost: 4 }, { lost: 0.2 }, { target: "elsewhere" }]) {
    expect(() => retryCase(JSON.stringify({ ...recipe, ...change }))).toThrow();
  }
});

it("compares each observed commit with the model and rejects partial or unlinked runs", () => {
  const control = { requests: 1, interruptions: 0, rows: [1], receiptMatched: true };
  const perId = { ...control, requests: 3, interruptions: 2, rows: [1, 1, 1] };
  const evidence = { version: 1 as const, control, perId, perRequest: { ...perId, rows: [1, 2, 3] } };
  expect(compareRetries(2, evidence).every((row) => row.matches)).toBe(true);
  expect(compareRetries(2, { ...evidence, perId: { ...perId, rows: [1, 2, 1] } })[2].matches).toBe(false);
  for (const patch of [{ receiptMatched: false }, { rows: [1] }, { interruptions: 1 }, { requests: 0 }]) {
    expect(() => compareRetries(2, { ...evidence, perId: { ...perId, ...patch } })).toThrow(/Incomplete/);
  }
});

it("separates a bounded lost response from a second submission", () => {
  const paths = retryModel("per-request", 2);
  expect(paths.map((p) => p.violated)).toEqual([false, true, true]);
  expect(paths[1].events.map((e) => e.rows)).toEqual([0, 1, 1, 1, 2, 2]);
  expect(retryModel("per-id", 3).every((p) => !p.violated)).toBe(true);
  expect(() => retryModel("per-id", 4)).toThrow();
});

it("rejects invalid references and keeps incomplete analyses visible", () => {
  expect(readScope(JSON.stringify(scope))).toEqual(scope);
  for (const fields of [{ file: "/outside" }, { lines: [-1] }, { lines: [] }, { revision: "" }, { status: "unsupported" }]) {
    expect(() => readScope(JSON.stringify({ ...scope, service: { ...site, ...fields } }))).toThrow();
  }
  const client = { ...site, lines: [], status: "unsupported" };
  expect(readScope(JSON.stringify({ ...scope, client })).client.status).toBe("unsupported");
});
