import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { filteredQuery, type TableFilter } from "./conditions";
import { filterTables, queryResultToPage } from "./dbdisplay";
import { beginRun } from "./tabResults";
import { TableGrid } from "./TableGrid";
import { fieldDraft } from "./writes";

describe("table and field controls", () => {
  it("searches columns and ranks populated tables without hiding unknown counts", () => {
    const columns = [{ name: "price", decl_type: "INTEGER" }];
    const tables = [
      { name: "items", row_count: 2, columns },
      { name: "unknown", row_count: null, columns },
      { name: "empty", row_count: 0, columns },
      { name: "stock", row_count: 15, columns },
    ];
    expect(filterTables(tables, " Price ", true, true).map((t) => t.name)).toEqual(["stock", "items", "unknown"]);
    expect(tables[0].name).toBe("items");
  });

  it("escapes identifiers and literal values and applies predicates before pagination", () => {
    const filters: TableFilter[] = [
      { column: 'odd"key', op: "contains", value: "O'Brien_%" },
      { column: "total", op: "greater than", value: "8" },
      { column: "note", op: "is null", value: "" },
    ];
    const sql = filteredQuery('my"table', true, filters);
    expect(sql).toContain('SELECT rowid AS rowid, * FROM "my""table"');
    expect(sql).toContain('CAST("odd""key" AS TEXT)');
    expect(sql).toContain("lower('O''Brien_%')");
    expect(sql).toContain(`AND "total" > '8'`);
    expect(sql).toContain('AND "note" IS NULL');
    expect(sql).not.toContain("LIMIT");
    const result = beginRun({}, "a", 1, { sql, activeTable: "orders", filters });
    expect(beginRun(result, "a", 2).a.filters).toEqual(filters);
    expect(beginRun(result, "a", 3, { sql: "SELECT 1", activeTable: null }).a.filters).toBeUndefined();
  });

  it("distinguishes NULL, empty strings, text and numeric edits", () => {
    expect(fieldDraft("null", "abc")).toBeNull();
    expect(fieldDraft("text", "")).toBe("");
    expect(fieldDraft("text", "007")).toBe("007");
    expect(fieldDraft("number", "10.5")).toBe(10.5);
    expect(fieldDraft("number", "")).toBeUndefined();
    expect(fieldDraft("number", "9007199254740993")).toBeUndefined();
    expect(fieldDraft("text", "x\0y")).toBeUndefined();
  });

  it("only enables row controls for a safely representable identity", () => {
    const page = queryResultToPage({
      columns: ["rowid", "item"], rows: [[8, "A"], [Number.MAX_SAFE_INTEGER + 1, "B"]], row_count: 2, truncated: false, elapsed_ms: 1,
    });
    const html = renderToStaticMarkup(<TableGrid page={page} offsetBase={0} editing onCommitCell={vi.fn()} />);
    expect(html).toContain("Edit fields in row 1");
    expect(html).not.toContain("Edit fields in row 2");
    expect(html.match(/aria-label="Delete row"/g)).toHaveLength(1);
  });
});
