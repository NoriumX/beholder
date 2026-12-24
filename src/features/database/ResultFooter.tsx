import { ChevronDown, Copy, FileDown, HardDriveDownload, Loader2 } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Menu } from "../../components/ui/Menu";
import type { MutationResult, QueryResult } from "../../queries/databases";
import { formatRowCount } from "./dbdisplay";

function noop() {}

export function ResultFooter({
  pagerVisible,
  pagerText,
  page,
  busy,
  pagerOnLastPage,
  onPage,
  summaryText,
  lastMutation,
  tabRunning,
  queryError,
  result,
  editMode,
  gridEditable,
  exporting,
  exportingResult,
  onCopyResult,
  onExportResult,
  onExport,
}: {
  pagerVisible: boolean;
  pagerText: string;
  page: number;
  busy: boolean;
  pagerOnLastPage: boolean;
  onPage: (page: number) => void;
  summaryText: string;
  lastMutation: MutationResult | null;
  tabRunning: boolean;
  queryError: string | null;
  result: QueryResult | null;
  editMode: boolean;
  gridEditable: boolean;
  exporting: boolean;
  exportingResult: boolean;
  onCopyResult: () => void;
  onExportResult: () => void;
  onExport: () => void;
}) {
  const exportItems = [
    {
      key: "copy",
      label: "Copy as Markdown",
      icon: Copy,
      disabled: tabRunning || result == null || result.rows.length === 0,
      onSelect: () => onCopyResult(),
    },
    {
      key: "results",
      label: "Export results…",
      icon: FileDown,
      disabled: tabRunning || exportingResult || result == null,
      onSelect: () => onExportResult(),
    },
    {
      key: "snapshot",
      label: "Export snapshot file…",
      icon: HardDriveDownload,
      disabled: exporting,
      onSelect: () => onExport(),
    },
  ];

  return (
    <footer className="flex min-w-0 shrink-0 items-center gap-2 border-t border-line/60 px-3 py-1.5 text-[11px] text-muted">
      {pagerVisible && (
        <span className="flex shrink-0 items-center gap-1.5">
          <span className="font-mono tabular-nums text-txt/80">
            {pagerText}
          </span>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => onPage(page - 1)}
            disabled={page === 0 || busy}
            title="Previous page"
            aria-label="Previous page"
          >
            Previous
          </Button>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => onPage(page + 1)}
            disabled={pagerOnLastPage || busy}
            title="Next page"
            aria-label="Next page"
          >
            Next
          </Button>
        </span>
      )}
      <span className="hidden shrink-0 whitespace-nowrap font-mono min-[1060px]:inline">{summaryText}</span>
      {lastMutation != null && !busy && (
        <span
          title={`Applied to the local snapshot; the grid keeps the previous query result:\n${lastMutation.changes} change${lastMutation.changes === 1 ? "" : "s"} · ${lastMutation.elapsed_ms} ms`}
          className="min-w-0 truncate font-mono"
        >
          {formatRowCount(lastMutation.changes)} row{lastMutation.changes === 1 ? "" : "s"}{" "}
          changed · {lastMutation.elapsed_ms} ms
        </span>
      )}
      {!tabRunning && queryError == null && !pagerVisible && result?.truncated && (
        <span
          title="The result was capped at 500 rows — narrow it with WHERE or LIMIT"
          className="shrink-0 rounded-[var(--radius-sm)] bg-warn/12 px-1.5 py-px text-[10px] font-medium text-warn"
        >
          truncated
        </span>
      )}
      <span className="ml-auto flex min-w-0 items-center justify-end gap-1.5">
        {!tabRunning && editMode && gridEditable && (
          <span className="min-w-0 truncate">Use the row pencil or double-click a cell</span>
        )}
        {!tabRunning && editMode && !gridEditable && result != null && (
          <span
            className="min-w-0 truncate"
            title="Results of custom queries are read-only — click a table in the sidebar to edit its rows"
          >
            Results of custom queries are read-only — click a table in the sidebar to edit its
            rows
          </span>
        )}
        <Menu
          items={exportItems}
          onClose={noop}
          width={220}
          trigger={(props) => (
            <Button
              {...props}
              variant="ghost"
              size="sm"
              title="Copy or export the result, or export the snapshot file"
            >
              {exportingResult || exporting ? (
                <Loader2 size={13} className="animate-spin" />
              ) : null}
              Export
              <ChevronDown size={12} />
            </Button>
          )}
        />
      </span>
    </footer>
  );
}
