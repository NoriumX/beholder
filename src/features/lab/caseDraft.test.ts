import { expect, it } from "vitest";
import { draft, repair, sentence, tapCounts, type Recording } from "./caseDraft";

const recording: Recording = {
  app: "dev.example.cart", serial: "emulator-5554", epoch: 3, since: 2, taps: ["add", "pay"], candidates: [],
};

it("requires resolved inputs and a goal distinct from the starting text", () => {
  expect(() => draft({ ...recording, taps: [null] }, "total", "1", "2")).toThrow("unidentified");
  expect(() => draft(recording, "total", "2", "2")).toThrow("distinct");
  const plan = draft(recording, "total", "1", "2");
  expect(plan.before).toEqual({ "text.total": "1" });
  expect(plan.expect).toEqual({ "text.total": "2" });
  expect(plan.steps.map(sentence)).toEqual(["Tap add", "Tap pay"]);
});

it("repairs a shared ID without changing the original business checks or evidence", () => {
  const plan = draft(recording, "total", "1", "2");
  plan.steps[1].order = { id: "add", path: "/orders" };
  plan.flows = { again: [{ action: { tap: "pay" }, when: { modal: true } }] };
  expect([...tapCounts(plan)]).toEqual([["add", 1], ["pay", 2]]);
  const fixed = repair(plan, "pay", "submit");
  expect(plan.steps.map(sentence)).toEqual(["Tap add", "Tap pay"]);
  expect(fixed.steps.map(sentence)).toEqual(["Tap add", "Tap submit"]);
  expect(fixed.flows?.again[0]).toEqual({ action: { tap: "submit" }, when: { modal: true } });
  expect(fixed.steps[1].order).toEqual(plan.steps[1].order);
  expect(fixed.expect).toEqual(plan.expect);
});

it("finds flow-only taps and refuses a missing or unchanged target", () => {
  const plan = draft(recording, "total", "1", "2");
  plan.steps = [{ action: { run: "checkout" } }];
  plan.flows = { checkout: [{ action: { tap: "pay" }, note: "Confirm", expect: { accepted: true } }] };
  expect([...tapCounts(plan)]).toEqual([["pay", 1]]);
  expect(() => repair(plan, "pay", " pay ")).toThrow("different");
  expect(() => repair(plan, "missing", "pay")).toThrow("not found");
  expect(repair(plan, "pay", "submit").flows?.checkout[0]).toEqual({
    action: { tap: "submit" }, note: "Confirm", expect: { accepted: true },
  });
});
