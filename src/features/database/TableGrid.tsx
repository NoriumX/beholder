import { useEffect, useRef, useState } from "react";
import type { MouseEvent as ReactMouseEvent } from "react";
import clsx from "clsx";
import { Filter, FilterX, Ban, ChevronDown, ChevronUp, ChevronsUpDown, Copy, Pencil, Table, Trash2, type LucideIcon } from "lucide-react";
import type { TableOrder, TablePage } from "../../queries/databases";
import { toast } from "../../components/ui/toast";
import { Button } from "../../components/ui/Button";
import { ContextMenu, type MenuItem } from "../../components/ui/ContextMenu";
import { classifyCell, columnKey, columnTitle } from "./dbdisplay";
import {
  cellMenuItems,
  cellText,
  formatMarkdownTable,
  type CellMenuAction,
  type CellMenuItem,
} from "./queryResults";
import { RowDetails } from "./RowDetails";
import { resolveCellEdit } from "./writes";

const MENU_ICONS: Record<CellMenuAction, LucideIcon> = {
  filter: Filter,
  exclude: FilterX,
  edit: Pencil,
  "set-null": Ban,
  "delete-row": Trash2,
  "copy-value": Copy,
  "copy-row": Table,
};

function cellContextMenuItems(items: CellMenuItem[], onPick: (id: CellMenuAction) => void): MenuItem[] {
  return items.map((item) => ({
    label: item.label,
    icon: MENU_ICONS[item.id],
    danger: item.danger,
    onSelect: () => onPick(item.id),
  }));
}

function Cell({ value, onEdit }: { value: unknown; onEdit?: () => void }) {
  const cell = classifyCell(value);
  if (cell.kind === "null") {
    return (
      <span
        onDoubleClick={onEdit}
        className="block max-w-[320px] truncate italic text-muted/45"
        title="NULL"
      >
        null
      </span>
    );
  }
  if (cell.kind === "number") {
    return (
      <span
        onDoubleClick={onEdit}
        className="block max-w-[320px] truncate font-mono tabular-nums text-txt/90"
        title={cell.text}
      >
        {cell.text}
      </span>
    );
  }
  if (cell.kind === "blob") {
    return (
      <span
        onDoubleClick={onEdit}
        className="block max-w-[320px] truncate font-mono text-muted/60"
        title={cell.text}
      >
        {cell.text}
      </span>
    );
  }
  return (
    <span
      onDoubleClick={onEdit}
      className="block max-w-[320px] truncate text-txt/90"
      title={cell.text}
    >
      {cell.text}
    </span>
  );
}

function EditableCell({
  value,
  onCommit,
  editSignal = 0,
}: {
  value: unknown;
  onCommit: (next: number | string | null) => void;
  editSignal?: number;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  const settled = useRef(false);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (draft != null) inputRef.current?.focus();
  }, [draft]);

  useEffect(() => {
    if (editSignal === 0) return;
    settled.current = false;
    const display = classifyCell(value);
    setDraft(display.kind === "null" ? "" : display.text);
  }, [editSignal]);

  if (draft == null) {
    return (
      <Cell
        value={value}
        onEdit={() => {
          const display = classifyCell(value);
          settled.current = false;
          setDraft(display.kind === "null" ? "" : display.text);
        }}
      />
    );
  }
  return (
    <input
      ref={inputRef}
      value={draft}
      spellCheck={false}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={() => {
        if (!settled.current) setDraft(null);
        settled.current = false;
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          settled.current = true;
          const text = draft;
          setDraft(null);
          const edit = resolveCellEdit(text, value);
          if (edit.commit) onCommit(edit.value);
        } else if (e.key === "Escape") {
          e.preventDefault();
          settled.current = true;
          setDraft(null);
        }
      }}
      title="Enter commits, Escape cancels"
      className="w-full max-w-[320px] rounded-sm border border-accent/60 bg-surface-2 px-1 py-px font-mono text-[12px] text-txt outline-none"
    />
  );
}

interface CellMenuTarget {
  x: number;
  y: number;
  col: string | null;
  value: unknown;
  row: Record<string, unknown>;
  rowKey: number;
  rowid: number | null;
}

export function TableGrid({
  page,
  offsetBase,
  order = null,
  onSort,
  onFilter,
  editing = false,
  onCommitCell,
  onDeleteRow,
  copyText,
}: {
  page: TablePage;
  offsetBase: number;
  order?: TableOrder | null;
  onSort?: (col: string) => void;
  onFilter?: (col: string, value: unknown, exclude: boolean) => void;
  editing?: boolean;
  onCommitCell?: (col: string, value: number | string | null, rowid: number) => Promise<boolean>;
  onDeleteRow?: (rowid: number) => void;
  copyText?: (text: string) => Promise<boolean>;
}) {
  const canEdit = editing && onCommitCell != null && page.columns[0]?.name === "rowid";
  const [selected, setSelected] = useState<number | null>(null);
  const [menu, setMenu] = useState<CellMenuTarget | null>(null);
  const [editReq, setEditReq] = useState<{ row: number; col: string; seq: number } | null>(null);

  const closeMenu = () => setMenu(null);

  const openCellMenu = (
    e: ReactMouseEvent,
    target: Omit<CellMenuTarget, "x" | "y">,
  ) => {
    e.preventDefault();
    setMenu({ x: e.clientX, y: e.clientY, ...target });
  };

  async function runCopy(text: string, okMessage: string) {
    if (copyText == null) return;
    const ok = await copyText(text);
    if (ok) toast(okMessage);
    else toast("Copy failed: clipboard unavailable", "danger");
  }

  function onMenuPick(id: CellMenuAction) {
    const target = menu;
    closeMenu();
    if (target == null) return;
    const col = target.col;
    if ((id === "filter" || id === "exclude") && col != null) {
      onFilter?.(col, target.value, id === "exclude");
    } else if (id === "edit") {
      if (col != null && classifyCell(target.value).kind !== "blob") {
        setEditReq((cur) => ({ row: target.rowKey, col, seq: (cur?.seq ?? 0) + 1 }));
      }
    } else if (id === "set-null") {
      if (col != null && target.rowid != null) onCommitCell?.(col, null, target.rowid);
    } else if (id === "delete-row") {
      if (target.rowid != null) onDeleteRow?.(target.rowid);
    } else if (id === "copy-value") {
      void runCopy(cellText(target.value), "Copied value");
    } else if (id === "copy-row") {
      const cols = page.columns.map((c) => c.name);
      void runCopy(
        formatMarkdownTable(cols, [page.columns.map((c) => target.row[columnKey(c)])]),
        "Copied row as Markdown",
      );
    }
  }

  return (
    <div className="flex h-full min-w-0" onKeyDown={(e) => { if (e.key === "Escape" && !menu && !editing) setSelected(null); }}>
      <div className="min-w-0 flex-1 overflow-auto px-1.5">
        <table className="w-full min-w-max border-separate border-spacing-0 text-left">
          <thead className="sticky top-0 z-10">
            <tr className="bg-surface">
              <th className="w-10 border-b border-line/60 px-3 py-2 text-right text-[11px] font-normal text-muted/60">
                #
              </th>
              {page.columns.map((col, ci) => {
                const active = order?.col === col.name;
                return (
                  <th
                    key={ci}
                    title={columnTitle(col)}
                    aria-sort={active ? (order.dir === "asc" ? "ascending" : "descending") : undefined}
                    className="whitespace-nowrap border-b border-line/60 px-3 py-2 text-[11px] font-normal text-muted"
                  >
                    {onSort != null && !(canEdit && col.name === "rowid") ? (
                      <button
                        type="button"
                        onClick={() => onSort(col.name)}
                        className="focus-ring flex items-center gap-1 rounded-sm text-left transition-colors hover:text-txt"
                      >
                        <span>{col.name}</span>
                        {col.decl_type && (
                          <span className="text-muted/50">{col.decl_type.toLowerCase()}</span>
                        )}
                        {active && order.dir === "asc" && (
                          <ChevronUp size={11} className="shrink-0 text-accent" />
                        )}
                        {active && order.dir === "desc" && (
                          <ChevronDown size={11} className="shrink-0 text-accent" />
                        )}
                        {!active && <ChevronsUpDown size={11} className="shrink-0 text-muted/30" />}
                      </button>
                    ) : (
                      <span className="flex items-center gap-1 text-left">
                        <span>{col.name}</span>
                        {col.decl_type && (
                          <span className="text-muted/50">{col.decl_type.toLowerCase()}</span>
                        )}
                      </span>
                    )}
                  </th>
                );
              })}
              {canEdit && <th className="w-8 border-b border-line/60" />}
            </tr>
          </thead>
          <tbody>
            {page.rows.map((row, i) => {
              const rowidKey = page.columns[0]?.name === "rowid" ? columnKey(page.columns[0]) : "rowid";
              const rowid = typeof row[rowidKey] === "number" && Number.isSafeInteger(row[rowidKey]) ? row[rowidKey] : null;
              const rowEditable = canEdit && rowid != null;
              return (
                <tr
                  key={offsetBase + i}
                  onClick={editing ? undefined : () => setSelected(i)}
                  className={clsx(!editing && "cursor-pointer", selected === i && "bg-accent/10", "group [&>td:first-child]:rounded-l-[var(--radius-md)] [&>td:last-child]:rounded-r-[var(--radius-md)] [&>td]:transition-colors [&>td]:group-hover:bg-surface-2/70")}
                >
                  <td
                    onContextMenu={(e) =>
                      openCellMenu(e, {
                        col: null,
                        value: offsetBase + i + 1,
                        row,
                        rowKey: offsetBase + i,
                        rowid,
                      })
                    }
                    className="h-[var(--row-h,32px)] px-3 py-0 text-right font-mono text-[11px] tabular-nums text-muted/50"
                  >
                    {rowEditable ? (
                      <Button size="sm" icon={Pencil} aria-label={`Edit fields in row ${offsetBase + i + 1}`} title="Edit fields" onClick={() => setSelected(i)}>{offsetBase + i + 1}</Button>
                    ) : (
                      <button type="button" aria-label={`Inspect row ${offsetBase + i + 1}`} aria-pressed={selected === i}
                        onClick={() => setSelected(i)} className="focus-ring rounded-sm text-muted hover:text-accent">
                        {offsetBase + i + 1}
                      </button>
                    )}
                  </td>
                  {page.columns.map((col, ci) => {
                    const ck = columnKey(col);
                    const editable =
                      rowEditable && col.name !== "rowid" && classifyCell(row[ck]).kind !== "blob";
                    return (
                      <td
                        key={ci}
                        onContextMenu={(e) =>
                          openCellMenu(e, {
                            col: col.name,
                            value: row[ck],
                            row,
                            rowKey: offsetBase + i,
                            rowid,
                          })
                        }
                        className={clsx(
                          "h-[var(--row-h,32px)] max-w-[320px] px-3 py-0 align-middle text-[12px]",
                          editable && "cursor-text hover:bg-surface-2",
                        )}
                      >
                        {editable ? (
                          <EditableCell
                            value={row[ck]}
                            onCommit={(v) => rowid != null && onCommitCell?.(col.name, v, rowid)}
                            editSignal={
                              editReq != null && editReq.row === offsetBase + i && editReq.col === col.name
                                ? editReq.seq
                                : 0
                            }
                          />
                        ) : (
                          <Cell value={row[ck]} />
                        )}
                      </td>
                    );
                  })}
                  {canEdit && (
                    <td className="h-[var(--row-h,32px)] px-1 py-0 text-center align-middle">
                      {rowEditable && (
                        <Button
                          variant="ghost"
                          size="icon"
                          onClick={() => rowid != null && onDeleteRow?.(rowid)}
                          title={`DELETE FROM this table WHERE rowid = ${rowid}`}
                          aria-label="Delete row"
                          className="hover:bg-danger/10! hover:text-danger!"
                        >
                          <Trash2 size={14} />
                        </Button>
                      )}
                    </td>
                  )}
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      {selected != null && page.rows[selected] && (
        <RowDetails commit={canEdit ? onCommitCell : undefined} page={page} index={selected} offset={offsetBase} select={setSelected} copy={copyText ? runCopy : undefined} />
      )}
      {menu != null && (
        <ContextMenu
          x={menu.x}
          y={menu.y}
          items={cellContextMenuItems(
            cellMenuItems({
              editable:
                canEdit && menu.col != null && menu.col !== "rowid" && menu.rowid != null && classifyCell(menu.value).kind !== "blob",
              filterable: !!onFilter && menu.col != null && classifyCell(menu.value).kind !== "blob" &&
                !(canEdit && menu.col === "rowid") && !(typeof menu.value === "number" && Number.isInteger(menu.value) && !Number.isSafeInteger(menu.value)),
              isRowid: menu.col === "rowid" || menu.col == null,
            }),
            onMenuPick,
          )}
          onClose={closeMenu}
        />
      )}
    </div>
  );
}
