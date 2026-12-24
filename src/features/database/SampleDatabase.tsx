import { useState } from "react";
import { ChevronLeft, ChevronRight, Code2 } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { EmptyState } from "../../components/ui/primitives";
import type { TablePage } from "../../queries/databases";
import { initialBrowse, sortTable, tableRequest } from "./browse";
import { cellFilter, filteredQuery, type TableControls, type TableFilter } from "./conditions";
import { copyText } from "./clipboard";
import { pageLabel } from "./queryResults";
import { TableFilters } from "./TableFilters";
import { TableGrid } from "./TableGrid";

const columns = ["id", "item", "status", "total", "note"];

function matches(cell: unknown, { op, value }: TableFilter) {
  if (op === "is null") return cell == null;
  if (op === "is not null") return cell != null;
  if (cell == null) return op === "not equal";
  const expected = typeof cell === "number" ? Number(value) : String(value);
  if (op === "contains") return String(cell).toLowerCase().includes(String(value).toLowerCase());
  if (op === "equals") return cell === expected;
  if (op === "not equal") return cell !== expected;
  const actual = typeof cell === "number" ? cell : String(cell);
  return op === "greater than" ? actual > expected : actual < expected;
}

const sample = { serial: "sample", package: "com.example.shop", dbName: "shop.db", table: "orders" };

export function sampleRows(args: ReturnType<typeof tableRequest>, filters: TableFilter[] = [], fields = columns): TablePage {
  const offset = args.page * args.pageSize;
  const rows: TablePage["rows"] = Array.from({ length: 236 }, (_, i) => ({
    id: 1001 + i,
    item: ["Studio headphones", "Desk lamp", "Keycap set", "Notebook", "Canvas tote"][i % 5],
    status: ["Paid", "In transit", "Delivered", "Pending"][i % 4],
    total: [125, 48, 82, 16, 24][i % 5],
    note: i % 3 ? null : "Deliver to the front desk and confirm the order number on arrival.",
  })).filter((row) => !args.search || Object.values(row).some((v) => v != null && String(v).toLowerCase().includes(args.search!.toLowerCase())));
  const filtered = rows.filter((row) => filters.every((f) => matches(row[f.column], f)));
  const key = args.orderBy;
  if (key) filtered.sort((a, b) => String(a[key] ?? "").localeCompare(String(b[key] ?? ""), "en", { numeric: true }) * (args.orderDir === "asc" ? 1 : -1));
  return {
    columns: fields.map((name) => ({ name, decl_type: ["id", "total"].includes(name) ? "INTEGER" : "TEXT" })),
    rows: filtered.slice(offset, offset + args.pageSize), total_rows: filtered.length, offset, limit: args.pageSize,
  };
}

export function SampleDatabase() {
  const [open, setOpen] = useState(true);
  const [controls, setControls] = useState<TableControls>({});
  const [filters, setFilters] = useState<TableFilter[]>([]);
  const [page, setPage] = useState(0);
  const state = { ...initialBrowse, page, search: controls.search ?? "", order: controls.order ?? null };
  const data = sampleRows(tableRequest(sample, state), filters, controls.fields);
  const sql = filteredQuery(sample.table, false, filters, controls, columns);
  function change(next: TableControls) {
    setPage(0);
    setControls(next);
  }
  function filter(next: TableFilter[]) {
    setPage(0);
    setFilters(next);
  }
  return (
    <section className="panel flex h-full min-h-0 flex-col">
      <header className="flex items-center gap-3 border-b border-line px-3 py-2 text-xs">
        <strong>shop.db / orders</strong>
        <span className="mr-auto truncate text-muted">Sample data · Open the desktop app to edit and run custom SQL.</span>
        <Button icon={Code2} size="sm" aria-expanded={open} onClick={() => setOpen(!open)}>{open ? "Hide SQL" : "Show SQL"}</Button>
      </header>
      {open && <pre className="max-h-36 select-text overflow-auto border-b border-line p-3 text-xs">{sql}</pre>}
      <TableFilters table={sample.table} columns={columns} controls={controls} filters={filters}
        disabled={false} onControls={change} onChange={filter} />
      {!data.rows.length ? <EmptyState title="No matching rows" hint="Clear a filter or search for a different value." /> : (
        <>
          <div className="min-h-0 flex-1">
            <TableGrid key={JSON.stringify([sql, page])} page={data} offsetBase={data.offset} order={state.order}
              onSort={(col) => change({ ...controls, order: sortTable(state, col).order })}
              onFilter={(column, value, exclude) => filter([...filters, cellFilter(column, value, exclude)])} copyText={copyText} />
          </div>
          <footer className="flex items-center justify-end gap-2 border-t border-line px-3 py-1.5 text-[11px] text-muted">
            <span className="font-mono tabular-nums">{pageLabel(data.offset + 1, data.offset + data.rows.length, data.total_rows)}</span>
            <Button size="icon" icon={ChevronLeft} aria-label="Previous page" disabled={!page} onClick={() => setPage(page - 1)} />
            <Button size="icon" icon={ChevronRight} aria-label="Next page" disabled={data.offset + data.rows.length >= data.total_rows} onClick={() => setPage(page + 1)} />
          </footer>
        </>
      )}
    </section>
  );
}
