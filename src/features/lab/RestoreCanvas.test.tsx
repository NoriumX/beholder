import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { RestoreMap } from "./RestoreMap";
import { checkResult, paths, type RestoreResult, type RestoreTarget, type SavedDraft } from "./restoreState";

const target: RestoreTarget = { variant: "loss", serial: "emulator-5636", avd: "PrivateD", transport: "4", pin: "a".repeat(64) };
const lookup = { action: "lookup", screen: "Item", status: 200, rows: 0, interrupted: false };
const save = { ...lookup, action: "save", screen: "Saved", rows: 1, status: 0 };
const payment = { ...save, action: "payment", screen: "Payment", status: 200 };
const draft: SavedDraft = {
  source: "control", traceSha256: "b".repeat(64), build: "c".repeat(64), locale: "en-US", layout: "720x1600",
  item: "042", price: 100, catalog: [200], choices: [target], steps: [lookup, save, payment],
};
const report: RestoreResult = {
  parent: draft.traceSha256, elapsedMs: 5000, out: "new",
  result: { ...draft, source: "loss", traceSha256: "d".repeat(64), steps: [
    lookup, save, { ...payment, screen: "Offline", status: 0, interrupted: true }, { ...payment, action: "recover" },
  ] },
};

it("keeps the source inspectable without a device and marks planned input separately", () => {
  const offline = renderToStaticMarkup(<RestoreMap draft={draft} running={false} />);
  expect(offline).toContain("Inspect Step 2 · Saved draft");
  expect(offline).toContain("Inspect Original · Payment preview");
  expect(offline).not.toContain("Planned run");
  const preview = renderToStaticMarkup(<RestoreMap draft={draft} target={target} running={false} />);
  expect(preview).toContain("Planned run");
  expect(preview).toContain("stroke-dasharray");
  expect(preview).not.toContain("Inspect Restored");
});

it("branches from the verified save and keeps offline and recovery in order", () => {
  expect(paths(draft, report.result).links).toEqual([
    { from: "draft", to: "original0" },
    { from: "draft", to: "restored0" },
    { from: "restored0", to: "restored1" },
  ]);
  const html = renderToStaticMarkup(<RestoreMap draft={draft} target={target} running={false} result={report.result} />);
  expect(html).toMatch(/Connection lost.*Draft recovered/);
  expect(html).not.toContain("Planned run");
  expect(paths({ ...draft, steps: [lookup, lookup, save, payment] }).save).toBe(2);
});

it("never attaches a stale or incomplete branch to the selected draft", () => {
  expect(checkResult(draft, target, report)).toBe(report);
  expect(() => checkResult(draft, target, { ...report, parent: "another" })).toThrow();
  for (const mismatch of [
    { build: "other" }, { source: draft.source }, { catalog: [500, 200] }, { price: 0 }, { item: "other" },
    { locale: "changed" }, { layout: "changed" }, { steps: draft.steps }, { steps: report.result.steps.slice(0, -1) },
  ]) {
    expect(() => checkResult(draft, target, { ...report, result: { ...report.result, ...mismatch } })).toThrow();
  }
});
