import { expect, it, vi } from "vitest";
import { digest, validateDraft, verifyDraft } from "./draft.mjs";
import { checkout } from "./parallel.mjs";

function sample() {
  const plan = checkout("control");
  const trace = {
    version: 1, complete: true, plan, initial: plan.before,
    attempts: plan.steps.map(({ action, expect }) => ({ action, ack: "confirmed", observations: [{ facts: expect }] })),
  };
  const bytes = JSON.stringify(trace);
  const context = { build: "probe", bundle: "bundle", helper: "helper", layout: "small", locale: "en-US", fixture: "checkout-v1/control" };
  const device = { screen: "Saved 042 / 100", next: "payment", "draft.rows": 1, "draft.item": "042", "draft.price": 100 };
  const service = { ready: true, rejected: 0, pending: 0, dropped: 0, offline: false,
    events: [{ path: "catalog", status: 200, body: "042 / 100" }] };
  return { plan, trace, bytes, record: { version: 1, context, device, service, traceSha256: digest(bytes) } };
}

it("allows the same draft to fork into a connection loss after save", () => {
  const { record, bytes, plan, trace } = sample();
  expect(validateDraft(record, bytes, plan, checkout("loss"))).toEqual(trace);
  expect(() => validateDraft(record, bytes, plan, checkout("server"))).toThrow("Different steps");
  expect(() => validateDraft(record, bytes, plan, checkout("empty"))).toThrow("no draft");
});

it("refuses a changed source, unconfirmed input, missing exchange or inconsistent draft", () => {
  const { record, bytes, plan, trace } = sample();
  expect(() => validateDraft(record, bytes + " ", plan, plan)).toThrow("trace changed");
  trace.attempts[0].ack = "unknown";
  const changed = JSON.stringify(trace);
  expect(() => validateDraft({ ...record, traceSha256: digest(changed) }, changed, plan, plan)).toThrow();
  expect(() => validateDraft({ ...record, service: { ...record.service, events: [] } }, bytes, plan, plan)).toThrow();
  record.device["draft.price"]++;
  expect(() => validateDraft(record, bytes, plan, plan)).toThrow();
});

it("reads the new scope again and stops on device or service drift before continuing", async () => {
  const { record } = sample();
  const dev = { verify: vi.fn(), context: vi.fn().mockResolvedValue(record.context), observe: vi.fn().mockResolvedValue(record.device) };
  const service = { scope: "new", state: vi.fn().mockReturnValue(record.service) };
  const row = { dev, service, context: record.context };
  await verifyDraft(row, record);
  expect(dev.observe).toHaveBeenCalledWith("new");
  for (const field of ["bundle", "locale", "helper", "layout", "fixture", "build"]) {
    const changed = { ...record.context, [field]: "changed" };
    dev.context.mockResolvedValueOnce(changed);
    await expect(verifyDraft({ ...row, context: changed }, record)).rejects.toThrow("context");
  }
  for (const change of [{ next: "" }, { "draft.rows": 0 }, { "draft.price": 101 }]) {
    dev.observe.mockResolvedValueOnce({ ...record.device, ...change });
    await expect(verifyDraft(row, record)).rejects.toThrow("SQLite");
  }
  for (const change of [{ pending: 1 }, { rejected: 1 }, { events: [] }, { offline: true }, { dropped: 1 }]) {
    service.state.mockReturnValueOnce({ ...record.service, ...change });
    await expect(verifyDraft(row, record)).rejects.toThrow("Service");
  }
});
