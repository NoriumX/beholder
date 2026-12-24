import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { cellFilter, filteredQuery, toggleField } from "./conditions";
import { cellMenuItems } from "./queryResults";
import { beginRun } from "./tabResults";
import { TableFilters } from "./TableFilters";
import { PendingBar } from "./PendingBar";

describe("visual SQL", () => {
  it("keeps search, projection, filters and order together and pages after filtering", () => {
    const controls = { fields: ["id", 'it"em'], search: "O'Neil_%", order: { col: "total", dir: "desc" as const } };
    const sql = filteredQuery("orders", false, [cellFilter("status", "Paid", false)], controls, ["id", "status", "total"]);
    expect(sql).toContain('SELECT "id", "it""em" FROM "orders"');
    expect(sql).toContain(`"status" = 'Paid'`);
    expect(sql).toContain('CAST("total" AS TEXT)');
    expect(sql).toContain("lower('O''Neil_%')");
    expect(sql).toMatch(/ORDER BY "total" DESC$/);
    expect(sql).not.toContain("LIMIT");
    const result = beginRun({}, "a", 1, { sql, activeTable: "orders", controls });
    expect(beginRun(result, "a", 2).a.controls).toEqual(controls);
    expect(beginRun(result, "a", 3, { sql: "SELECT 1", activeTable: null }).a.controls).toBeUndefined();
  });

  it("keeps at least one visible column and resolves cell NULLs without strings", () => {
    expect(toggleField(["a", "b"], undefined, "b")).toEqual(["a"]);
    expect(toggleField(["a", "b"], ["a"], "a")).toEqual(["a"]);
    expect(toggleField(["a", "b"], ["b"], "a")).toBeUndefined();
    expect(cellFilter("note", null, false).op).toBe("is null");
    expect(cellFilter("note", null, true).op).toBe("is not null");
    expect(filteredQuery("orders", true, [cellFilter("id", 42, true)])).toContain('"id" IS NOT 42');
    expect(filteredQuery("orders", false, [])).toBe('SELECT * FROM "orders"');
    const items = cellMenuItems({ editable: false, isRowid: false, filterable: true });
    expect(items.map(i => i.id)).toEqual(["filter", "exclude", "copy-value", "copy-row"]);
  });

  it("makes search and column controls available alongside filters", () => {
    const html = renderToStaticMarkup(<TableFilters table="orders" columns={["id","item"]} filters={[]} controls={{}}
      disabled={false} onChange={vi.fn()} onControls={vi.fn()} />);
    for (const label of ["Search all rows", "Columns", "Show item", "Filters", 'aria-expanded="false"']) expect(html).toContain(label);
  });
});

describe("apply changes", () => {
  it("shows the exact target, conflict recovery and preserves the running app", () => {
    const html = renderToStaticMarkup(<PendingBar writePanel="apply" setWritePanel={vi.fn()}
      pendingWrites={[{ sql: "UPDATE orders", changes: 2, at: 1 }]} serial="emulator-5554" selectedDb="shop.db" pkg="com.shop"
      applying={false} pulling={false} onRevert={vi.fn()} onApplyToDevice={vi.fn()} error="Conflict on orders" />);
    for (const text of ["Apply changes", "2 row changes", "emulator-5554", "shop.db", "com.shop", "Conflict on orders", "stays open"]) expect(html).toContain(text);
    expect(html).not.toMatch(/force-stop|restart|Push to device|Clear this list/);
  });
});
