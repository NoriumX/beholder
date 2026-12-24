import { expect, it, vi } from "vitest";
import { explore } from "./explore";
import order from "../../../crates/bh-engine/tests/traces/order.json";

function trace(count = 1) {
  const attempt = structuredClone(order.attempts[0]);
  attempt.effects.after.rows = 1;
  return JSON.stringify({ attempts: Array(count).fill(attempt) });
}

const pass = async () => ({ verdict: "pass" as const });

it("isolates each fault and never copies private input into the summary", async () => {
  const copies: string[] = [];
  const document = trace();
  const report = await explore(document, 42, async (candidate) => {
    copies.push(candidate);
    return pass();
  });
  expect(copies[0]).toEqual(document);
  expect(new Set(copies).size).toBe(14);
  expect(report.remaining).toBe(0);
  expect(report.cases).toHaveLength(13);
  expect(report.cases.every((c) => c.actual !== c.expected)).toBe(true);
  expect(JSON.stringify(report)).not.toContain("cart-42");
  for (const [i, c] of report.cases.entries()) {
    const changed = JSON.parse(copies[i + 1]).attempts[0];
    if (c.name === "Duplicate row") expect(changed.effects.after.rows).toBe(2);
    else if (c.name === "Missing row") expect(changed.effects.after.rows).toBe(0);
    else expect(changed.effects.after.rows).toBe(1);
  }
});

it("limits coverage and reproduces the same sample for the same seed", async () => {
  const a = await explore(trace(5), 3, pass);
  expect(a.cases).toHaveLength(24);
  expect(a.remaining).toBe(41);
  expect(await explore(trace(5), 3, pass)).toEqual(a);
  expect((await explore(trace(5), 7, pass)).cases).not.toEqual(a.cases);
  const b = await explore(trace(5), 3, pass, 24);
  const c = await explore(trace(5), 3, pass, 48);
  expect(c.remaining).toBe(0);
  expect(new Set([...a.cases, ...b.cases, ...c.cases].map((item) => item.input + item.name)).size).toBe(65);
  await expect(explore(trace(5), 3, pass, 65)).rejects.toThrow("offset");
});

it("requires a passing control, a safe seed and at least one input", async () => {
  const check = vi.fn(async () => ({ verdict: "inconclusive" as const }));
  await expect(explore(trace(), -1, check)).rejects.toThrow("seed");
  await expect(explore(trace(), 2, check)).rejects.toThrow("passing");
  expect(check).toHaveBeenCalledOnce();
  await expect(explore(trace(0), 2, pass)).rejects.toThrow("input");
  await expect(explore('{"unsafe":9007199254740993}', 2, pass)).rejects.toThrow("safely");
});
