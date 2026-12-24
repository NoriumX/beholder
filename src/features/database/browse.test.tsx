import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { initialBrowse, sortTable, tableRequest } from "./browse";
import { RowDetails } from "./RowDetails";
import { SampleDatabase, sampleRows } from "./SampleDatabase";
import { TableGrid } from "./TableGrid";

const source = { serial: "emulator-5554", package: "example", dbName: "shop.db", table: "orders" };

describe("snapshot browser", () => {
  it("opens with the query visible above the results", () => {
    const html = renderToStaticMarkup(<SampleDatabase />);
    expect(html).toContain("Hide SQL");
    expect(html).toContain("SELECT * FROM &quot;orders&quot;");
    expect(html.indexOf("SELECT * FROM")).toBeLessThan(html.indexOf("Inspect row 1"));
  });

  it("sends literal searches separately from identifiers and resets paging on each sort", () => {
    const state = { ...initialBrowse, page: 3, search: "  5%_off  " };
    const asc = sortTable(state, "item");
    expect(tableRequest(source, asc)).toEqual({
      ...source, page: 0, pageSize: 100, search: "5%_off", orderBy: "item", orderDir: "asc",
    });
    const desc = sortTable(asc, "item");
    expect(desc.order?.dir).toBe("desc");
    expect(sortTable(desc, "item").order).toBeNull();
    expect(sortTable(desc, "id").order).toEqual({ col: "id", dir: "asc" });
    expect(tableRequest(source, initialBrowse).search).toBeNull();
  });

  it("shows row positions on subsequent pages and keeps the complete value in the inspector", async () => {
    const page = await sampleRows(tableRequest(source, { ...initialBrowse, page: 2 }));
    expect(page.rows).toHaveLength(36);
    const html = renderToStaticMarkup(<TableGrid page={page} offsetBase={page.offset} />);
    expect(html).toContain("Inspect row 201");
    expect(html).toContain("Inspect row 236");
    const detail = renderToStaticMarkup(<RowDetails page={page} offset={page.offset} index={1} select={() => {}} />);
    expect(detail).toContain("Row 202");
    expect(detail).toContain("confirm the order number on arrival.");
    expect(detail).toContain("1202");
  });

  it("matches rows beyond the first page before applying the page limit", async () => {
    const result = await sampleRows(tableRequest(source, { ...initialBrowse, search: "1236" }));
    expect(result.total_rows).toBe(1);
    expect(result.rows[0].id).toBe(1236);
  });
});
