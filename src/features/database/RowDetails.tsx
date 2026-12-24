import { useState } from "react";
import { EditField } from "./EditField";
import { ChevronLeft, ChevronRight, Copy, Pencil, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import type { TablePage } from "../../queries/databases";
import { classifyCell, columnKey } from "./dbdisplay";

export function RowDetails({ page, index, offset, select, copy, commit }: {
  page: TablePage;
  index: number;
  offset: number;
  select: (index: number | null) => void;
  commit?: (column: string, value: number | string | null, rowid: number) => Promise<boolean>;
  copy?: (text: string, message: string) => Promise<void>;
}) {
  const row = page.rows[index];
  const [field, setField] = useState<string | null>(null);
  const rowid = row[columnKey(page.columns[0])];
  const edit = commit && typeof rowid === "number" && Number.isSafeInteger(rowid) ? commit : undefined;
  const fields = page.columns.map((col) => ({ col, cell: classifyCell(row[columnKey(col)]) }));
  const selected = page.columns.find((c) => columnKey(c) === field);
  return (
    <aside aria-label="Row details" className="flex w-[40%] min-w-[220px] max-w-[440px] shrink-0 flex-col border-l border-line bg-surface">
      <header className="flex items-center gap-1 border-b border-line px-2 py-1.5">
        <h3 className="mr-auto pl-1 text-[12px] font-semibold">Row {offset + index + 1}</h3>
        <Button size="icon" icon={ChevronLeft} aria-label="Previous row" disabled={index === 0} onClick={() => select(index - 1)} />
        <Button size="icon" icon={ChevronRight} aria-label="Next row" disabled={index + 1 === page.rows.length} onClick={() => select(index + 1)} />
        <Button size="icon" icon={X} aria-label="Close row details" onClick={() => select(null)} />
      </header>
      <dl key={index} className="min-h-0 flex-1 select-text divide-y divide-line overflow-auto px-3">
        {fields.map(({ col, cell }) => (
          <div key={columnKey(col)} className="py-2">
            <dt className="flex items-center gap-2 text-[11px] text-muted">
              <span className="min-w-0 break-all font-medium text-txt">{col.name}</span>
              <span className="mr-auto truncate">{cell.kind}</span>
              {edit && col.name !== "rowid" && cell.kind !== "blob" && (
                <Button size="icon" icon={Pencil} aria-label={`Edit ${col.name}`} title="Edit field" onClick={() => setField(columnKey(col))} />
              )}
              {copy && cell.kind !== "null" && <Button size="icon" icon={Copy} aria-label={`Copy ${col.name}`} onClick={() => void copy(cell.text, "Copied value")} />}
            </dt>
            <dd className="whitespace-pre-wrap [overflow-wrap:anywhere] font-mono text-[12px] leading-5 text-txt/85">{cell.kind === "null" ? "NULL" : cell.text === "" ? '""' : cell.text}</dd>
          </div>
        ))}
      </dl>
      {selected && edit && typeof rowid === "number" && (
        <EditField column={selected.name} value={row[columnKey(selected)]} rowid={rowid} commit={edit} onClose={() => setField(null)} />
      )}
    </aside>
  );
}
