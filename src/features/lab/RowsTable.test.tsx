import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { RowsTable } from "./RowsTable";
import type { LabRow, LabTest, LabTestValue } from "./types";

const noop = () => {};
const value = (name: string, kind: LabTestValue["kind"], fallback: string, role: "picked" | "checked"): LabTestValue => ({ name, kind, default: fallback, moving: false, uses: [{ step: 1, role }] });
const test: LabTest = { path: "t.yaml", last: null, values: [value("country", "var", "Brasil", "picked"), value("title", "var", "Selecione", "checked"), value("password", "secret", "", "picked")] };
const render = (rows: LabRow[], selected?: string, of = test) =>
  renderToStaticMarkup(<RowsTable rows={rows} test={of} states={rows.map(() => "never")} running={null} selected={selected} busy={false} onSelect={noop} onRun={noop} onSave={noop} />);

describe("RowsTable", () => {
  it("points to Vary when the test has nothing to change", () => {
    const html = render([{ name: "default", vars: {}, last: null }], undefined, { path: "t.yaml", last: null });
    expect(html).toContain("Choose Vary");
    expect(html).not.toContain("Add variant");
  });

  it("opens the selected variant as a form over the test's values, without its secrets", () => {
    const rows: LabRow[] = [
      { name: "brasil", vars: {}, last: null },
      { name: "mexico", vars: { country: "México" }, last: null },
    ];
    const html = render(rows, "mexico");
    expect(html).toContain("uses the defaults");
    expect(html).toContain('aria-label="Variant mexico"');
    expect(html).toContain('value="México"');
    expect(html).toContain('aria-pressed="false" aria-label="Use the default for country: Brasil"');
    expect(html).toContain('aria-pressed="true" aria-label="Use the default for title: Selecione"');
    expect(html).not.toContain("password");
  });

  it("shows a live value by its name and the value it found last time", () => {
    const live = { live: "with debt", db: "app.db", sql: "select id from clients where debt > 0" };
    const html = render([{ name: "debt", vars: { country: live }, last: { ok: true, passed: 1, failed: 0, errored: 0, skipped: 0, startedAt: 0, durationMs: 1, vars: { country: "C-2" } } }]);
    expect(html).toContain("live: with debt");
    expect(html).toContain("last: C-2");
    expect(html).not.toContain('id="variant-value-country"');
  });
});
