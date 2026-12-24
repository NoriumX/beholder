import { useEffect, useRef, useState } from "react";
import { Columns3, Filter, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Select } from "../../components/ui/Select";
import { SearchTable } from "./SearchTable";
import { Checkbox } from "../../components/ui/Checkbox";
import { needsValue, operators, toggleField, type TableControls, type TableFilter } from "./conditions";

export function TableFilters({ table, columns, filters, controls, disabled, onChange, onControls }: {
  controls: TableControls;
  onControls: (next: TableControls) => void;
  table: string;
  columns: string[];
  filters: TableFilter[];
  disabled: boolean;
  onChange: (filters: TableFilter[]) => void;
}) {
  const picker = useRef<HTMLDetailsElement>(null);
  useEffect(() => {
    function closeOutside(e: PointerEvent) {
      const node = picker.current;
      if (node?.open && !node.contains(e.target as Node)) node.open = false;
    }
    document.addEventListener("pointerdown", closeOutside);
    return () => document.removeEventListener("pointerdown", closeOutside);
  }, []);
  const [open, setOpen] = useState(false);
  const [column, setColumn] = useState("");
  const [op, setOp] = useState<TableFilter["op"]>("contains");
  const [value, setValue] = useState("");
  const field = columns.includes(column) ? column : columns[0];
  const canApply = !disabled && !!field && (!needsValue(op) || value !== "" || op === "equals" || op === "not equal");
  return (
    <section aria-label={`Table filters for ${table}`} className="shrink-0 border-b border-line px-3 py-2 text-[12px]">
      <div className="flex min-w-0 items-center gap-2">
        <SearchTable key={controls.search ?? ""} search={controls.search ?? ""} disabled={disabled}
          onApply={(search) => onControls({ ...controls, search })} />
        <details ref={picker} className="relative shrink-0" onBlur={(e) => {
          if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget)) e.currentTarget.open = false;
        }} onKeyDown={(e) => { if (e.key === "Escape") e.currentTarget.open = false; }}>
          <summary className="focus-ring flex h-7 cursor-pointer list-none items-center gap-1.5 rounded-lg px-2 text-muted ring-1 ring-line hover:text-txt">
            <Columns3 size={14} /> Columns{controls.fields && ` · ${controls.fields.length}`}
          </summary>
          <div className="popover absolute right-0 top-9 z-30 max-h-60 w-56 overflow-auto rounded-lg p-2">
            <div className="mb-1 flex items-center justify-between border-b border-line pb-1">
              <span className="text-muted">{controls.fields?.length ?? columns.length} of {columns.length}</span>
              <Button size="sm" disabled={disabled || !controls.fields} onClick={() => onControls({ ...controls, fields: undefined })}>Show all</Button>
            </div>
            {columns.map((name) => {
              const checked = !controls.fields || controls.fields.includes(name);
              return (
                <div key={name} className="group flex items-center gap-2 rounded px-1 hover:bg-surface-2">
                  <label className="flex min-w-0 flex-1 items-center gap-2 py-1.5">
                    <Checkbox aria-label={`Show ${name}`} checked={checked} disabled={disabled || (checked && (controls.fields ?? columns).length === 1)}
                      onChange={() => onControls({ ...controls, fields: toggleField(columns, controls.fields, name) })} />
                    <span className="truncate font-mono" title={name}>{name}</span>
                  </label>
                  <button type="button" aria-label={`Only ${name}`} disabled={disabled}
                    onClick={() => onControls({ ...controls, fields: [name] })}
                    className="focus-ring px-1 text-[11px] text-accent opacity-0 group-hover:opacity-100 focus:opacity-100">Only</button>
                </div>
              );
            })}
          </div>
        </details>
        <Button size="sm" icon={Filter} aria-expanded={open} onClick={() => setOpen(!open)}>Filters{filters.length ? ` · ${filters.length}` : ""}</Button>
      </div>
      {open && <form className="mt-2 flex min-w-0 items-center gap-2" onSubmit={(e) => {
        e.preventDefault();
        if (!canApply) return;
        onChange([...filters, { column: field, op, value: needsValue(op) ? value : "" }]);
        setValue("");
      }}>
        <div className="w-[23%] min-w-0 max-w-48">
          <Select aria-label="Filter column" value={field} onChange={(e) => setColumn(e.target.value)}>
            {columns.map((c) => <option key={c}>{c}</option>)}
          </Select>
        </div>
        <div className="w-[24%] min-w-0 max-w-36">
          <Select aria-label="Filter operator" value={op} onChange={(e) => setOp(e.target.value as TableFilter["op"])}>
            {operators.map((item) => <option key={item}>{item}</option>)}
          </Select>
        </div>
        {needsValue(op) && (
          <input className="focus-ring h-[30px] min-w-0 max-w-64 flex-1 rounded-md bg-surface-2 px-2 font-mono text-[12px] text-txt placeholder:text-muted"
            aria-label="Filter value" placeholder="Value" value={value} onChange={(e) => setValue(e.target.value)} />
        )}
        <Button type="submit" size="sm" disabled={!canApply} icon={Filter}>Filter</Button>
      </form>}
      {(filters.length > 0 || controls.order) && (
        <div className="mt-2 flex min-w-0 gap-1.5 overflow-x-auto">
          {controls.order && <button type="button" disabled={disabled} aria-label="Clear sort" className="focus-ring flex shrink-0 items-center gap-1 rounded-md bg-surface-2 px-2 py-1 text-[11px] text-muted hover:text-txt"
            onClick={() => onControls({ ...controls, order: null })}>{controls.order.col} {controls.order.dir === "asc" ? "ascending" : "descending"}<X size={12} /></button>}
          {filters.map((filter, i) => {
            const label = [filter.column, filter.op, needsValue(filter.op) && (filter.value === "" ? '""' : String(filter.value))].filter(Boolean).join(" ");
            return <button key={i} type="button" disabled={disabled} title={label} aria-label={`Remove ${label}`}
              className="focus-ring inline-flex max-w-60 shrink-0 items-center gap-1.5 rounded-md bg-accent/10 px-2 py-1 text-[11px] text-accent hover:bg-accent/20"
              onClick={() => onChange(filters.filter((_, index) => index !== i))}>
              <span className="truncate">{label}</span><X size={12} className="shrink-0" />
            </button>;
          })}
          {filters.length > 1 && <Button size="sm" disabled={disabled} onClick={() => onChange([])}>Clear filters</Button>}
        </div>
      )}
    </section>
  );
}
