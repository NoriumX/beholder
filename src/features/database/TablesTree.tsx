import { useMemo, useState } from "react";
import clsx from "clsx";
import { ArrowDownWideNarrow, ChevronRight, ListFilter, Loader2, Search, Table2, X } from "lucide-react";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Button } from "../../components/ui/Button";
import type { TableSchema } from "../../queries/databases";
import { filterTables, formatRowCount } from "./dbdisplay";

export function TablesTree({ tables, tablesError, tablesPending, activeTable, onTableClick }: {
  tables: TableSchema[];
  tablesError: string | null;
  tablesPending: boolean;
  activeTable: string | null;
  onTableClick: (name: string) => void;
}) {
  const [filter, setFilter] = useState("");
  const [nonempty, setNonempty] = useState(false);
  const [largest, setLargest] = useState(false);
  const [open, setOpen] = useState<Set<string>>(new Set());
  const visible = useMemo(() => filterTables(tables, filter, nonempty, largest), [tables, filter, nonempty, largest]);
  const query = filter.trim().toLowerCase();

  return (
    <section aria-label="Tables" className="mb-2 mt-1 min-w-0 border-l border-line pl-1">
      <div className="sticky top-0 z-10 bg-surface px-1 pb-2 pt-1">
        <div className="mb-1 flex items-center gap-1 text-[11px] text-muted">
          <span className="mr-auto truncate pl-1 font-medium">Tables · {visible.length}{visible.length !== tables.length && ` / ${tables.length}`}</span>
          <Button size="icon" icon={ListFilter} aria-label="Hide empty tables" title="Hide empty tables" aria-pressed={nonempty}
            className={nonempty ? "bg-accent/15 text-accent!" : ""} onClick={() => setNonempty(!nonempty)} />
          <Button size="icon" icon={ArrowDownWideNarrow} title="Largest tables first" aria-label="Largest tables first" aria-pressed={largest}
            className={largest ? "bg-accent/15 text-accent!" : ""} onClick={() => setLargest(!largest)} />
        </div>
        <div className="flex h-7 items-center gap-1.5 rounded-md bg-surface-2 px-2 text-muted ring-1 ring-line focus-within:ring-accent">
          <Search size={13} className="shrink-0" />
          <input value={filter} onChange={(e) => setFilter(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && visible.length && !e.nativeEvent.isComposing) {
                e.preventDefault();
                onTableClick(visible[0].name);
              }
              if (e.key === "Escape") setFilter("");
            }}
            aria-label="Find tables or columns" placeholder="Find tables or columns"
            className="min-w-0 flex-1 bg-transparent text-[12px] text-txt outline-none placeholder:text-muted" />
          {filter && <button type="button" aria-label="Clear table search" className="focus-ring hover:text-txt" onClick={() => setFilter("")}><X size={13} /></button>}
        </div>
      </div>
      {tablesError ? <ErrorBox message={tablesError} compact /> : tablesPending ? (
        <p className="flex items-center gap-2 p-2 text-[11px] text-muted"><Loader2 size={12} className="animate-spin" /> Loading tables…</p>
      ) : !visible.length && (
        <div className="p-2 text-[12px] text-muted">
          {tables.length ? "No matching tables" : "No tables in this database"}
          {tables.length > 0 && <Button size="sm" className="mt-2" onClick={() => { setFilter(""); setNonempty(false); }}>Clear filters</Button>}
        </div>
      )}
      {visible.map((table) => {
        const name = table.name;
        const active = name === activeTable;
        const matched = query && !name.toLowerCase().includes(query);
        const expanded = open.has(name) || Boolean(matched);
        const fields = matched && !open.has(name) ? table.columns.filter((c) => c.name.toLowerCase().includes(query)) : table.columns;
        return (
          <div key={name} className="min-w-0">
            <div className={clsx("flex h-8 items-center rounded-md", active ? "bg-accent/15 text-accent" : "text-muted hover:bg-surface-2 hover:text-txt")}>
              <button type="button" aria-label={`Columns of ${name}`} aria-expanded={expanded} title={`Show columns of ${name}`}
                className="focus-ring grid h-7 w-5 shrink-0 place-items-center rounded" onClick={() => {
                  const next = new Set(open);
                  if (next.has(name)) next.delete(name);
                  else next.add(name);
                  setOpen(next);
                }}>
                <ChevronRight size={12} className={clsx(expanded && "rotate-90")} />
              </button>
              <button type="button" aria-current={active || undefined} onClick={() => onTableClick(name)} title={name}
                className="focus-ring flex h-full min-w-0 flex-1 items-center gap-2 rounded-md pr-2 text-left">
                <Table2 size={13} className="shrink-0" />
                <span className={clsx("min-w-0 flex-1 truncate text-[12px]", active && "font-medium")}>{name}</span>
                <span className="font-mono text-[10px] tabular-nums">{formatRowCount(table.row_count)}</span>
              </button>
            </div>
            {expanded && (
              <ul className="my-1 ml-[25px] border-l border-line pl-2">
                {fields.map((column) => (
                  <li key={column.name} title={column.name} className="flex h-6 items-center gap-2 pr-2 font-mono text-[11px]">
                    <span className={clsx("min-w-0 flex-1 truncate", query && column.name.toLowerCase().includes(query) ? "text-accent" : "text-txt/80")}>{column.name}</span>
                    <span className="max-w-[42%] truncate text-[10px] lowercase text-muted">{column.decl_type}</span>
                  </li>
                ))}
              </ul>
            )}
          </div>
        );
      })}
    </section>
  );
}
