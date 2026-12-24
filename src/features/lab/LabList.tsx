import { useState } from "react";
import clsx from "clsx";
import { Check, ChevronDown, ChevronRight, X } from "lucide-react";
import { titleOf, type Named } from "./environment";
import { columnTitle, happened, isProblem, mainCell, type CellState, type Row } from "./combos";
import { STATE_LABEL, StatePill } from "./LabPieces";
import { seconds } from "./summary";
import type { LabColumn } from "./types";

export interface Group {
  file: string;
  title: string;
  rows: Row[];
  shown: Row[];
}

function CellMark({ state }: { state: CellState }) {
  return (
    <span role="img" aria-label={STATE_LABEL[state]} title={STATE_LABEL[state]} className="inline-flex align-middle">
      {isProblem(state) ? <X size={15} strokeWidth={2.5} className={state === "failed" ? "text-danger" : "text-warn"} />
        : state === "passed" ? <Check size={15} className="text-muted" />
          : state === "running" ? <span className="live-pulse mx-1 h-1.5 w-1.5 rounded-full bg-accent" />
            : <span className="text-muted">–</span>}
    </span>
  );
}

function lasted(row: Row): string {
  const run = row.state === "running" || row.state === "waiting" ? null : mainCell(row)?.run;
  return run?.durationMs ? seconds(run.durationMs) : "–";
}

export function LabList({ lab, groups, columns, open, onOpen }: {
  lab: Named;
  groups: Group[];
  columns: LabColumn[];
  open: string | null;
  onOpen: (id: string, column?: LabColumn) => void;
}) {
  const [closed, setClosed] = useState<string[]>([]);
  const several = columns.length > 1;
  const wide = several && columns.length <= 4;
  const environments = new Set(columns.map((c) => c.environment)).size;
  const profiles = new Set(columns.map((c) => c.profile)).size;
  const keyOf = (c: LabColumn) => `${c.environment}|${c.profile}`;
  return (
    <div className="min-h-0 flex-1 overflow-auto">
      <table className="w-full table-fixed border-collapse">
        <thead className="sticky top-0 z-10 bg-surface text-left text-[11px] text-muted shadow-[inset_0_-1px_0_var(--line)]">
          <tr className="h-9 *:font-normal">
            <th className="w-[92px] pl-4">Status</th>
            <th>Test</th>
            <th className="w-[290px] @max-[1000px]/lab:hidden">What happened</th>
            {wide && columns.map((c) => (
              <th key={keyOf(c)} title={columnTitle(lab, c)} className="w-[104px] pr-2 leading-tight @max-[660px]/lab:hidden">
                {(environments > 1 || !c.profile) && <span className="block truncate">{titleOf(lab, c.environment)}</span>}
                {(profiles > 1 || environments < 2) && c.profile && <span className="block truncate">{titleOf(lab, c.profile)}</span>}
              </th>
            ))}
            {several && <th className={clsx("w-[84px]", wide && "@min-[660px]/lab:hidden")}>Passed in</th>}
            <th className="w-[64px] pr-4 text-right">Time</th>
          </tr>
        </thead>
        {groups.filter((g) => g.shown.length).map((group) => {
          const shut = groups.length > 1 && closed.includes(group.file);
          const bad = group.rows.filter((r) => isProblem(r.state)).length;
          return (
            <tbody key={group.file}>
              {groups.length > 1 && (
                <tr className="h-9 border-b border-line bg-surface-2/60">
                  <td colSpan={2} className="pl-4">
                    <button type="button" aria-expanded={!shut} onClick={() => setClosed(shut ? closed.filter((x) => x !== group.file) : [...closed, group.file])}
                      className="focus-ring flex max-w-full items-center gap-2 rounded-[6px]">
                      {shut ? <ChevronRight size={14} className="shrink-0 text-muted" /> : <ChevronDown size={14} className="shrink-0 text-muted" />}
                      <span className="truncate font-medium text-txt">{group.title}</span>
                      <span className="shrink-0 text-muted">{bad ? `${bad} of ${group.rows.length} failed` : group.rows.length}</span>
                    </button>
                  </td>
                  <td className="@max-[1000px]/lab:hidden" />
                  {wide && columns.map((c) => <td key={keyOf(c)} className="@max-[660px]/lab:hidden" />)}
                  {several && <td className={clsx(wide && "@min-[660px]/lab:hidden")} />}
                  <td />
                </tr>
              )}
              {!shut && group.shown.map((row) => (
                <tr key={row.id} onClick={() => onOpen(row.id)} className={clsx("h-10 cursor-default border-b border-line", open === row.id ? "bg-accent/12" : "hover:bg-surface-2/50")}>
                  <td className="pl-3"><StatePill state={row.state} /></td>
                  <td className="pr-3">
                    <button type="button" title={row.id} aria-pressed={open === row.id} onClick={() => onOpen(row.id)}
                      className="focus-ring block w-full truncate rounded-[6px] text-left text-[13px] font-medium text-txt">
                      {row.title}
                    </button>
                  </td>
                  <td title={happened(row)} className="truncate pr-3 text-muted @max-[1000px]/lab:hidden">{happened(row)}</td>
                  {wide && row.cells.map((cell) => (
                    <td key={keyOf(cell.column)} className="@max-[660px]/lab:hidden">
                      {cell.run ? (
                        <button type="button" aria-label={`${STATE_LABEL[cell.state]} on ${columnTitle(lab, cell.column)}`} className="focus-ring rounded-[6px] p-1 hover:bg-surface-2"
                          onClick={(e) => { e.stopPropagation(); onOpen(row.id, cell.column); }}>
                          <CellMark state={cell.state} />
                        </button>
                      ) : <span className="p-1"><CellMark state={cell.state} /></span>}
                    </td>
                  ))}
                  {several && <td className={clsx("tabular-nums text-muted", wide && "@min-[660px]/lab:hidden")}>{row.cells.filter((c) => c.state === "passed").length} of {row.cells.length}</td>}
                  <td className="pr-4 text-right tabular-nums text-muted">{lasted(row)}</td>
                </tr>
              ))}
            </tbody>
          );
        })}
      </table>
      {!groups.some((g) => g.shown.length) && <p className="p-5 text-muted">No test matches.</p>}
    </div>
  );
}
