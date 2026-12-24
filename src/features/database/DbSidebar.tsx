import { ChevronLeft, ChevronRight, RefreshCw } from "lucide-react";
import type { ReactNode } from "react";
import { EmptyState } from "../../components/ui/primitives";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { DevicePicker } from "../apks/DevicePicker";
import type { AppProcess } from "../../store/console-types";
import type { DbFile, SnapshotInfo } from "../../queries/databases";
import { resolvePaneWidth } from "../../lib/pane";
import { DBS_WIDTH_BOUNDS, type DbLayout } from "./layout";
import { DbList } from "./DbList";
import { PackagePicker } from "./PackagePicker";
import { formatPulledAt } from "./dbdisplay";

export function DbSidebar({
  layout,
  setLayout,
  dbs,
  serial,
  onSelectSerial,
  pkg,
  onSelectPkg,
  apps,
  packagesPending,
  refreshing,
  pulling,
  onRepull,
  dbsError,
  dbsLoading,
  onRetryDbs,
  selectedDb,
  activeSnapshot,
  snapshots,
  onOpenDb,
  onDeleteSnapshot,
  onRevealSnapshot,
  children,
}: {
  layout: DbLayout;
  setLayout: (update: (l: DbLayout) => DbLayout) => void;
  dbs: DbFile[];
  serial: string;
  onSelectSerial: (serial: string) => void;
  pkg: string | null;
  onSelectPkg: (pkg: string) => void;
  apps: AppProcess[];
  packagesPending: boolean;
  refreshing: boolean;
  pulling: boolean;
  onRepull: () => void;
  dbsError: string | null;
  dbsLoading: boolean;
  onRetryDbs: () => void;
  selectedDb: string | null;
  activeSnapshot: SnapshotInfo | undefined;
  snapshots: Record<string, SnapshotInfo>;
  onOpenDb: (name: string) => void;
  onDeleteSnapshot: (name: string) => void;
  onRevealSnapshot: (name: string) => void;
  children: ReactNode;
}) {
  return layout.dbsCollapsed ? (
    <aside
      className="panel flex shrink-0 flex-col items-center gap-2 py-2"
      style={{
        width: resolvePaneWidth({
          collapsed: true,
          width: layout.dbsWidth,
          bounds: DBS_WIDTH_BOUNDS,
        }),
      }}
    >
      <Button
        variant="ghost"
        size="icon"
        onClick={() => setLayout((l) => ({ ...l, dbsCollapsed: false }))}
        title="Expand the databases sidebar"
        aria-label="Expand databases sidebar"
      >
        <ChevronRight size={14} />
      </Button>
      <span className="font-mono text-[10px] tabular-nums text-muted">{dbs.length}</span>
    </aside>
  ) : (
    <aside
      className="panel flex shrink-0 flex-col"
      style={{
        width: resolvePaneWidth({
          collapsed: false,
          width: layout.dbsWidth,
          bounds: DBS_WIDTH_BOUNDS,
        }),
      }}
    >
      <div className="flex shrink-0 flex-col gap-1.5 px-2.5 pb-1.5 pt-2.5">
        <div className="flex min-w-0 items-center gap-1">
          <div className="min-w-0 flex-1">
            <DevicePicker serial={serial} onSelect={onSelectSerial} />
          </div>
          <Button
            variant="ghost"
            size="icon"
            onClick={() => setLayout((l) => ({ ...l, dbsCollapsed: true }))}
            title="Collapse the databases sidebar"
            aria-label="Collapse databases sidebar"
          >
            <ChevronLeft size={14} />
          </Button>
        </div>
        <div className="flex min-w-0 items-center gap-1">
          <div className="min-w-0 flex-1" title={pkg ?? undefined}>
            <PackagePicker
              pkg={pkg}
              apps={apps}
              loading={packagesPending}
              disabled={serial === ""}
              onSelect={onSelectPkg}
            />
          </div>
          <Button
            variant="ghost"
            size="icon"
            onClick={onRepull}
            disabled={pkg == null || refreshing || pulling}
            title="Refetch the lists and re-pull the selected database snapshot"
            aria-label="Refetch the lists and re-pull the selected database snapshot"
          >
            <RefreshCw size={13} className={refreshing || pulling ? "animate-spin" : ""} />
          </Button>
        </div>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-1.5 pb-1.5">
        {pkg != null && dbsError != null && (
          <div className="flex flex-col gap-2 p-1">
            <ErrorBox message={dbsError} compact />
            <Button
              variant="ghost"
              size="sm"
              onClick={onRetryDbs}
              className="self-start"
            >
              Retry
            </Button>
          </div>
        )}
        {pkg != null && dbsError == null && dbsLoading && (
          <div className="flex flex-col gap-1 p-1">
            {[0, 1, 2].map((i) => (
              <div key={i} className="h-[30px] animate-pulse rounded-[var(--radius-md)] bg-surface-2/60" />
            ))}
          </div>
        )}
        {pkg != null && dbsError == null && !dbsLoading && dbs.length === 0 && (
          <EmptyState
            title="No database files found"
            hint={`Nothing readable under /data/data/${pkg}/databases`}
          />
        )}
        {pkg != null && dbs.length > 0 && (
          <DbList
            dbs={dbs}
            serial={serial}
            pkg={pkg}
            selected={selectedDb}
            pulling={pulling}
            snapshots={snapshots}
            onSelect={(name) => onOpenDb(name)}
            onDeleteSnapshot={(name) => onDeleteSnapshot(name)}
            onRevealSnapshot={(name) => onRevealSnapshot(name)}
          >
            {children}
          </DbList>
        )}
      </div>
      {pkg != null && (
        <p
          className="shrink-0 border-t border-line/60 px-3.5 py-2.5 text-[11px] leading-relaxed text-muted"
          title={activeSnapshot?.local_path}
        >
          {activeSnapshot != null
            ? `Local snapshot · ${formatPulledAt(activeSnapshot.pulled_at_epoch_ms)}`
            : "Select a file to pull a local snapshot."}
        </p>
      )}
    </aside>
  );
}
