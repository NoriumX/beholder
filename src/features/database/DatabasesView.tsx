import { useEffect, useMemo, useRef, useState } from "react";
import { Code2, GripHorizontal, Loader2, Pencil } from "lucide-react";
import { invoke, isTauri } from "../../lib/tauri";
import { qError } from "../../lib/query";
import { loadSqlHistory, loadSqlTabs, saveSqlHistory, saveSqlTabs } from "../../lib/prefs";
import { EmptyState } from "../../components/ui/primitives";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { toast } from "../../components/ui/toast";
import {
  useAppDatabasesQuery,
  useAppPackagesQuery,
  useApplyDbToDevice,
  useDatabaseSchemaQuery,
  useDeleteSnapshot,
  useInvalidateDatabases,
  usePullSnapshot,
  useRunDbMutation,
  useRunDbQuery,
  type MutationResult,
  type QueryResult,
  type SnapshotInfo,
} from "../../queries/databases";
import { initialBrowse, sortTable } from "./browse";
import { SampleDatabase } from "./SampleDatabase";
import { DbSidebar } from "./DbSidebar";
import { OtherDeviceBar } from "./OtherDeviceBar";
import { isConnected, sameDevice } from "../capture/deviceTabs";
import { chooseTab, useDeviceTabs } from "../capture/useDeviceTabs";
import { PendingBar, type WritePanel } from "./PendingBar";
import { ResultFooter } from "./ResultFooter";
import { SqlConsole } from "./SqlConsole";
import { ResultBody } from "./ResultBody";
import { TableFilters } from "./TableFilters";
import { cellFilter, filteredQuery, type TableControls, type TableFilter } from "./conditions";
import { TablesTree } from "./TablesTree";
import { useDbExports } from "./useDbExports";
import { useDbLayout } from "./useDbLayout";
import { DEFAULT_DBS_WIDTH } from "./layout";
import {
  activeTab,
  addTab,
  closeTab,
  setActiveTabSql,
  switchTab,
  tableTab,
  type SqlTabs,
} from "./tabs";
import {
  beginRun,
  clearTabResults,
  retainTabResults,
  setTabTotal,
  settleRun,
  tabResultFor,
  type TabResults,
} from "./tabResults";
import {
  pushHistory,
  snapshotKey,
  sortDatabases,
} from "./dbdisplay";
import {
  deriveTotal,
  isEditableResult,
  isPageableQuery,
  pageLabel,
  QUERY_PAGE_SIZE,
  resultSummary,
  wrapCountQuery,
  wrapPageQuery,
} from "./queryResults";
import {
  appendPending,
  cellUpdateSql,
  clearPending,
  deleteRowSql,
  isWriteStatement,
  repullNeedsConfirm,
  type PendingWrite,
} from "./writes";

const TABLE_PAGE_SIZE = 100;

function pendingWarning() {
  toast("Apply or revert your local edits before changing the database.", "danger");
}

function tablePage(result: QueryResult) {
  if (result.rows.length <= TABLE_PAGE_SIZE) return result;
  return { ...result, rows: result.rows.slice(0, TABLE_PAGE_SIZE), row_count: TABLE_PAGE_SIZE, truncated: true };
}

export function DatabasesView() {
  const { tabs, chosen } = useDeviceTabs();
  const [device, setDevice] = useState(() => (chosen?.serial ? chosen : null));
  const serial = device?.serial ?? "";
  const connected = device != null && isConnected(tabs, device);
  const lastApp = useRef<Record<string, string>>({});
  const [pkg, setPkg] = useState<string | null>(null);
  const [selectedDb, setSelectedDb] = useState<string | null>(null);
  const [snapshots, setSnapshots] = useState<Record<string, SnapshotInfo>>({});
  const [pullError, setPullError] = useState<string | null>(null);
  const [applyError, setApplyError] = useState<string | null>(null);
  const [sqlOpen, setSqlOpen] = useState(true);
  const [sqlTabs, setSqlTabs] = useState<SqlTabs>(loadSqlTabs);
  const [sqlHistory, setSqlHistory] = useState<string[]>(loadSqlHistory);
  const [tabResults, setTabResults] = useState<TabResults>(clearTabResults);
  const [editMode, setEditMode] = useState(false);
  const [pendingWrites, setPendingWrites] = useState<PendingWrite[]>([]);
  const [snapshotDirty, setSnapshotDirty] = useState(false);
  const [lastMutation, setLastMutation] = useState<MutationResult | null>(null);
  const [writePanel, setWritePanel] = useState<WritePanel>("none");
  const runIdRef = useRef(0);

  useEffect(() => {
    saveSqlTabs(sqlTabs);
  }, [sqlTabs]);

  useEffect(() => {
    saveSqlHistory(sqlHistory);
  }, [sqlHistory]);

  useEffect(() => {
    setTabResults((r) => retainTabResults(r, sqlTabs.tabs.map((t) => t.id)));
  }, [sqlTabs.tabs]);

  const activeSql = activeTab(sqlTabs).sql;
  const activeTabId = sqlTabs.activeId;
  const current = tabResultFor(tabResults, activeTabId);
  const { result, error: queryError, lastRunSql, page, total, activeTable } = current;
  const { exporting, exportingResult, onCopyResult, onExportResult, onRevealDb, onExport } =
    useDbExports({ serial, pkg, selectedDb, result });

  const packagesQ = useAppPackagesQuery(serial, isTauri && serial !== "");
  const dbsQ = useAppDatabasesQuery(serial, pkg ?? "", isTauri && serial !== "" && pkg != null);
  const pull = usePullSnapshot();
  const deleteSnap = useDeleteSnapshot();
  const invalidateAll = useInvalidateDatabases(serial, pkg);
  const run = useRunDbQuery();
  const runMutation = useRunDbMutation();
  const applyToDevice = useApplyDbToDevice();

  const apps = packagesQ.data ?? [];
  const dbs = useMemo(() => sortDatabases(dbsQ.data ?? []), [dbsQ.data]);
  const dbsError = qError(dbsQ.error);
  const dbsLoading = dbsQ.isPending && pkg != null;

  const activeKey =
    serial !== "" && pkg != null && selectedDb != null
      ? snapshotKey(serial, pkg, selectedDb)
      : null;
  const activeSnapshot = activeKey != null ? snapshots[activeKey] : undefined;
  const viewerReady = activeKey != null && activeSnapshot != null;

  const tablesQ = useDatabaseSchemaQuery(serial, pkg ?? "", selectedDb ?? "", viewerReady);
  const tables = useMemo(
    () => [...(tablesQ.data ?? [])].sort((a, b) => a.name.localeCompare(b.name)),
    [tablesQ.data],
  );
  const tablesError = qError(tablesQ.error);
  const activeSchema = tables.find((t) => t.name === activeTable);
  const hasRowidColumn = activeSchema?.columns.some((c) => c.name.toLowerCase() === "rowid");

  const { layout, setLayout, columnRef, dbsResize, dockResize, dockHeight } =
    useDbLayout(viewerReady);

  function selectDatabase(name: string | null) {
    if (name === selectedDb) return;
    setSelectedDb(name);
    setPullError(null);
    setApplyError(null);
    setSqlOpen(true);
    setSqlTabs((tabs) => activeTab(tabs).generated ? setActiveTabSql(tabs, "") : tabs);
    setTabResults(clearTabResults());
    setEditMode(false);
    setPendingWrites(clearPending());
    setSnapshotDirty(false);
    setLastMutation(null);
    setWritePanel("none");
  }

  function selectPackage(next: string) {
    if (pkg === next || busy) return;
    if (snapshotDirty) return pendingWarning();
    if (device) lastApp.current[device.id] = next;
    setPkg(next);
    selectDatabase(null);
  }

  function discardEdits() {
    setPendingWrites(clearPending());
    setSnapshotDirty(false);
    setLastMutation(null);
    setWritePanel("none");
  }

  function storeSnapshot(dev: string, app: string, name: string, info: SnapshotInfo) {
    setApplyError(null);
    setLastMutation(null);
    setSnapshots((cur) => ({ ...cur, [snapshotKey(dev, app, name)]: info }));
    setTabResults(clearTabResults());
  }

  async function openDb(name: string) {
    if (!connected || pkg == null || pull.isPending || busy) return;
    if (snapshotDirty && selectedDb !== name) return pendingWarning();
    const viewerOpen = viewerReady && name === selectedDb;
    const confirmNeeded = repullNeedsConfirm({
      viewerOpen,
      snapshotDirty,
      pendingCount: pendingWrites.length,
    });
    if (confirmNeeded) {
      const { confirm } = await import("@tauri-apps/plugin-dialog");
      const yes = await confirm(
        `Discard unapplied changes and re-pull ${name} from the device?`,
        { title: "Re-pull database", kind: "warning" },
      );
      if (!yes) return;
    }
    selectDatabase(name);
    setPullError(null);
    try {
      const info = await pull.mutateAsync({ serial, pkg, dbName: name });
      storeSnapshot(serial, pkg, name, info);
      if (confirmNeeded) discardEdits();
    } catch (e) {
      const message = qError(e) ?? String(e);
      if (viewerOpen) toast(message, "danger");
      else setPullError(message);
    }
  }

  async function runSql(
    sqlArg: string,
    opts: { manual: boolean; activeTable?: string | null; tabId?: string; filters?: TableFilter[]; controls?: TableControls },
  ) {
    const sql = sqlArg.trim();
    if (sql === "" || busy || !viewerReady) return;
    const tabId = opts.tabId ?? activeTabId;
    const runId = ++runIdRef.current;
    const table = opts.activeTable !== undefined ? opts.activeTable : opts.manual && sql !== lastRunSql ? null : undefined;
    const generated = table === undefined ? !!activeTable : !!table;
    setTabResults((r) => beginRun(r, tabId, runId, { sql, activeTable: table, filters: opts.filters, controls: opts.controls }));
    if (editMode && isWriteStatement(sql)) {
      await executeWrite(sql);
      setTabResults((r) => settleRun(r, tabId, runId, { result: null, error: null }));
      return;
    }
    try {
      const raw = await run.mutateAsync({ serial, pkg: pkg ?? "", dbName: selectedDb ?? "",
        sql: generated ? wrapPageQuery(sql, TABLE_PAGE_SIZE + 1, 0) : sql });
      const res = generated ? tablePage(raw) : raw;
      setTabResults((r) =>
        settleRun(r, tabId, runId, {
          result: res,
          error: null,
          total: res.truncated ? null : deriveTotal(false, 0, res.row_count, QUERY_PAGE_SIZE),
        }),
      );
      if (opts.manual) setSqlHistory((h) => pushHistory(h, sql));
      if (res.truncated) void resolveTotal(tabId, sql);
    } catch (e) {
      const message = qError(e) ?? String(e);
      setTabResults((r) => settleRun(r, tabId, runId, { result: null, error: message }));
    }
  }

  async function executeWrite(sql: string): Promise<boolean> {
    if (!viewerReady || selectedDb == null || busy || !activeSnapshot) return false;
    try {
      const res = await runMutation.mutateAsync({
        serial,
        pkg: pkg ?? "",
        dbName: selectedDb,
        revision: lastMutation?.revision ?? activeSnapshot.revision,
        sql,
      });
      if (!res.changes && !res.local_only) {
        toast("No rows changed");
        return false;
      }
      setApplyError(null);
      setTabResults((r) => retainTabResults(r, [activeTabId]));
      setPendingWrites((w) => appendPending(w, { sql, changes: res.changes, at: Date.now() }));
      setSnapshotDirty(true);
      setLastMutation(res);
      return true;
    } catch (e) {
      toast(qError(e) ?? String(e), "danger");
      return false;
    }
  }

  async function onApplyToDevice() {
    if (!viewerReady || selectedDb == null || pkg == null || !lastMutation || !connected || busy || applyError) return;
    try {
      await applyToDevice.mutateAsync({ serial, avd: device.avd, pkg, dbName: selectedDb, revision: lastMutation.revision });
    } catch (e) {
      setApplyError(qError(e) ?? String(e));
      setWritePanel("apply");
      return;
    }
    discardEdits();
    try {
      const info = await pull.mutateAsync({ serial, pkg, dbName: selectedDb });
      storeSnapshot(serial, pkg, selectedDb, info);
      if (activeTable && lastRunSql) {
        await runSql(lastRunSql, { manual: false, activeTable, filters: current.filters, controls: current.controls });
      }
      toast(`Applied changes to ${selectedDb} on ${device?.name ?? serial}`);
    } catch (e) {
      setSnapshots({});
      setPullError(`Changes applied on ${device?.name ?? serial}. Refresh failed. ${qError(e) ?? String(e)}`);
    }
  }

  async function onRevert() {
    if (!viewerReady || selectedDb == null || pkg == null || !connected || pull.isPending) return;
    const { confirm } = await import("@tauri-apps/plugin-dialog");
    const yes = await confirm(
      `Discard local changes and re-pull ${selectedDb} from the device?`,
      { title: "Revert to device state", kind: "warning" },
    );
    if (!yes) return;
    try {
      const info = await pull.mutateAsync({ serial, pkg, dbName: selectedDb });
      storeSnapshot(serial, pkg, selectedDb, info);
      discardEdits();
      toast(`Reverted ${selectedDb} to device state`);
    } catch (e) {
      toast(qError(e) ?? String(e), "danger");
    }
  }

  async function onDeleteSnapshot(name: string) {
    if (serial === "" || pkg == null || deleteSnap.isPending || busy) return;
    if (snapshotDirty && selectedDb === name) return pendingWarning();
    const { confirm } = await import("@tauri-apps/plugin-dialog");
    const yes = await confirm(
      `Delete the local snapshot of ${name}? Opening it again pulls a fresh copy from the device.`,
      { title: "Delete local snapshot", kind: "warning" },
    );
    if (!yes) return;
    try {
      await deleteSnap.mutateAsync({ serial, pkg, dbName: name });
      const key = snapshotKey(serial, pkg, name);
      setSnapshots((cur) => {
        const next = { ...cur };
        delete next[key];
        return next;
      });
      if (selectedDb === name) {
        selectDatabase(null);
      }
      toast(`Deleted local snapshot of ${name}`);
    } catch (e) {
      toast(qError(e) ?? String(e), "danger");
    }
  }

  async function refreshAfterWrite() {
    if (!lastRunSql) return;
    if (page > 0 && result && result.rows.length > 1) {
      await runPage(page);
      await resolveTotal(activeTabId, lastRunSql);
    } else {
      await runSql(lastRunSql, { manual: false });
    }
  }

  async function commitCellEdit(
    col: string,
    value: number | string | null,
    rowid: number,
  ) {
    if (!viewerReady || !gridEditable || !activeTable || !Number.isSafeInteger(rowid) || busy) return false;
    const ok = await executeWrite(cellUpdateSql(activeTable, col, value, rowid));
    if (ok) await refreshAfterWrite();
    return ok;
  }

  async function onDeleteRow(rowid: number) {
    if (!viewerReady || !gridEditable || !activeTable || !Number.isSafeInteger(rowid) || busy) return;
    const { confirm } = await import("@tauri-apps/plugin-dialog");
    const yes = await confirm(
      `Delete row ${rowid} from "${activeTable}" on the local snapshot?`,
      { title: "Delete row", kind: "warning" },
    );
    if (!yes) return;
    const ok = await executeWrite(deleteRowSql(activeTable, rowid));
    if (ok) await refreshAfterWrite();
  }

  async function runPage(nextPage: number) {
    if (lastRunSql == null || busy || !viewerReady || nextPage < 0)
      return;
    const tabId = activeTabId;
    const sourceSql = lastRunSql;
    const knownTotal = total;
    const runId = ++runIdRef.current;
    const offset = nextPage * pageSize;
    setTabResults((r) => beginRun(r, tabId, runId));
    try {
      const raw = await run.mutateAsync({
        serial,
        pkg: pkg ?? "",
        dbName: selectedDb ?? "",
        sql: wrapPageQuery(sourceSql, activeTable ? pageSize + 1 : pageSize, offset),
      });
      const res = activeTable ? tablePage(raw) : raw;
      const derived = deriveTotal(true, offset, res.row_count, pageSize);
      setTabResults((r) => {
        const prevTotal = tabResultFor(r, tabId).total;
        return settleRun(r, tabId, runId, {
          result: res,
          error: null,
          page: nextPage,
          total: derived != null && prevTotal == null ? derived : prevTotal,
        });
      });
      if (knownTotal == null && (res.truncated || res.row_count >= pageSize)) {
        void resolveTotal(tabId, sourceSql);
      }
    } catch (e) {
      const message = qError(e) ?? String(e);
      setTabResults((r) => settleRun(r, tabId, runId, { result: null, error: message }));
    }
  }

  async function resolveTotal(tabId: string, sourceSql: string) {
    try {
      const res = await invoke<QueryResult>("run_db_query", {
        serial,
        package: pkg ?? "",
        dbName: selectedDb ?? "",
        sql: wrapCountQuery(sourceSql),
      });
      const count = res.rows[0]?.[0];
      if (typeof count === "number") {
        setTabResults((r) => setTabTotal(r, tabId, sourceSql, count));
      }
    } catch {
      return;
    }
  }

  function onTableClick(name: string, includeRowid = editMode, filters: TableFilter[] = [], controls: TableControls = {}) {
    const shadowed = tables.find((t) => t.name === name)?.columns.some((c) => c.name.toLowerCase() === "rowid");
    const columns = tables.find((t) => t.name === name)?.columns.map((c) => c.name);
    const sql = filteredQuery(name, includeRowid && !shadowed, filters, controls, columns);
    if (busy) return;
    const next = tableTab(sqlTabs, sql);
    if (!next) {
      toast("Close a SQL tab to open this table without replacing a query.", "danger");
      return;
    }
    setSqlTabs(next);
    void runSql(sql, { manual: false, activeTable: name, tabId: next.activeId, filters, controls });
  }

  function onSqlTextChange(next: string) {
    setSqlTabs((cur) => setActiveTabSql(cur, next));
  }

  function onToggleEditMode() {
    const next = !editMode;
    setEditMode(next);
    if (activeTable) onTableClick(activeTable, next, current.filters, current.controls);
  }

  if (!isTauri) return <SampleDatabase />;

  const refreshing =
    (packagesQ.isFetching && !packagesQ.isPending) || (dbsQ.isFetching && !dbsQ.isPending);
  const busy = run.isPending || runMutation.isPending || applyToDevice.isPending || pull.isPending || deleteSnap.isPending;
  const next = chosen?.serial ? chosen : null;
  const elsewhere = !sameDevice(next, device);
  useEffect(() => {
    if (!elsewhere || busy || snapshotDirty) return;
    setDevice(next);
    setPkg(next ? lastApp.current[next.id] ?? null : null);
    setSnapshots({});
    selectDatabase(null);
  });
  const home = tabs.find((tab) => tab.id === device?.id);
  const pageSize = activeTable ? TABLE_PAGE_SIZE : QUERY_PAGE_SIZE;
  const controls = current.controls ?? {};
  const updateControls = (next: TableControls) => {
    if (activeTable) onTableClick(activeTable, editMode, current.filters, next);
  };
  const tabRunning = current.running;

  const summaryText =
    tabRunning
      ? "running…"
      : result != null && queryError == null
        ? resultSummary(result)
        : "no result";

  const gridEditable = editMode && activeSchema != null && !hasRowidColumn && isEditableResult(result);

  const pagerVisible =
    result != null && queryError == null && lastRunSql != null && isPageableQuery(lastRunSql);
  const pagerFrom = result != null && result.rows.length > 0 ? page * pageSize + 1 : 0;
  const pagerTo = result != null ? page * pageSize + result.rows.length : 0;
  const pagerOnLastPage =
    total != null ? (page + 1) * pageSize >= total : result == null || !result.truncated;

  const tablesTree = viewerReady ? (
    <TablesTree
      key={activeKey}
      tables={tables}
      tablesError={tablesError}
      tablesPending={tablesQ.isPending}
      activeTable={activeTable}
      onTableClick={onTableClick}
    />
  ) : null;

  const leftPanel = (
    <DbSidebar
      layout={layout}
      setLayout={setLayout}
      dbs={dbs}
      serial={serial}
      pkg={pkg}
      onSelectPkg={selectPackage}
      apps={apps}
      packagesPending={packagesQ.isPending}
      refreshing={refreshing}
      pulling={pull.isPending}
      onRepull={() => {
        void invalidateAll();
        if (selectedDb != null && activeSnapshot != null) void openDb(selectedDb);
      }}
      dbsError={dbsError}
      dbsLoading={dbsLoading}
      onRetryDbs={() => void dbsQ.refetch()}
      selectedDb={selectedDb}
      activeSnapshot={activeSnapshot}
      snapshots={snapshots}
      onOpenDb={(name) => void openDb(name)}
      onDeleteSnapshot={(name) => void onDeleteSnapshot(name)}
      onRevealSnapshot={(name) => void onRevealDb(name)}
    >
      {tablesTree}
    </DbSidebar>
  );

  const pendingBar = snapshotDirty ? (
    <PendingBar
      writePanel={writePanel}
      setWritePanel={setWritePanel}
      pendingWrites={pendingWrites}
      error={applyError}
      localOnly={lastMutation?.local_only}
      selectedDb={selectedDb}
      pkg={pkg}
      device={device?.name ?? serial}
      connected={connected}
      applying={busy}
      pulling={pull.isPending}
      onRevert={() => void onRevert()}
      onApplyToDevice={() => void onApplyToDevice()}
    />
  ) : null;

  const viewer = (
    <div ref={columnRef} className="flex min-h-0 flex-1 flex-col">
      {sqlOpen && <SqlConsole
        key={`${activeKey}:${activeTabId}`}
        serial={serial}
        pkg={pkg ?? ""}
        dbName={selectedDb ?? ""}
        text={activeSql}
        onTextChange={onSqlTextChange}
        tabs={sqlTabs.tabs}
        activeId={sqlTabs.activeId}
        onSwitchTab={(id) => setSqlTabs((cur) => switchTab(cur, id))}
        onCloseTab={(id) => setSqlTabs((cur) => closeTab(cur, id))}
        onAddTab={() => setSqlTabs((cur) => addTab(cur))}
        history={sqlHistory}
        running={busy}
        onRun={(sql) => void runSql(sql, { manual: true })}
        editorHeight={dockHeight}
        resizer={
          <div
            {...dockResize}
            onDoubleClick={() => setLayout((l) => ({ ...l, sqlDockHeight: null }))}
            title="Drag to resize, double-click to reset"
            className="flex h-1.5 shrink-0 cursor-row-resize touch-none select-none items-center justify-center hover:bg-surface-2"
          >
            <GripHorizontal size={11} className="text-muted/70" />
          </div>
        }
      />}
      {activeSchema && (
        <TableFilters key={JSON.stringify([activeTabId, activeSchema.name])} table={activeSchema.name}
          columns={activeSchema.columns.map((col) => col.name)} filters={current.filters ?? []}
          disabled={busy} controls={controls} onControls={updateControls}
          onChange={(filters) => onTableClick(activeSchema.name, editMode, filters, controls)} />
      )}
      {editMode && hasRowidColumn && <p className="px-3 py-2 text-xs text-warn">This table declares its own rowid. Use SQL with a unique key to edit it.</p>}
      <div className="relative min-h-0 flex-1">
        <ResultBody
          key={current.runId}
          queryError={queryError}
          tabRunning={tabRunning}
          result={result}
          selectedDb={selectedDb}
          offset={page * pageSize}
          order={controls.order}
          onSort={!activeSchema || busy ? undefined : (col) => updateControls({ ...controls, order: sortTable({ ...initialBrowse, order: controls.order ?? null }, col).order })}
          onFilter={!activeSchema || busy ? undefined : (col, value, exclude) =>
            onTableClick(activeSchema.name, editMode, [...(current.filters ?? []), cellFilter(col, value, exclude)], controls)}
          editing={gridEditable && !busy}
          onCommitCell={commitCellEdit}
          onDeleteRow={(rowid) => void onDeleteRow(rowid)}
        />
      </div>
      {pendingBar}
      <ResultFooter
        pagerVisible={pagerVisible}
        pagerText={pageLabel(pagerFrom, pagerTo, total)}
        page={page}
        busy={busy}
        pagerOnLastPage={pagerOnLastPage}
        onPage={(next) => void runPage(next)}
        summaryText={summaryText}
        lastMutation={lastMutation}
        tabRunning={tabRunning}
        queryError={queryError}
        result={result}
        editMode={editMode}
        gridEditable={gridEditable}
        exporting={exporting}
        exportingResult={exportingResult}
        onCopyResult={() => void onCopyResult()}
        onExportResult={() => void onExportResult()}
        onExport={() => void onExport()}
      />
    </div>
  );

  return (
    <div className="flex h-full min-h-0">
      {leftPanel}
      {layout.dbsCollapsed ? (
        <div className="w-2 shrink-0" />
      ) : (
        <div
          {...dbsResize}
          onDoubleClick={() => setLayout((l) => ({ ...l, dbsWidth: DEFAULT_DBS_WIDTH }))}
          title="Drag to resize, double-click to reset"
          className="w-2 shrink-0 cursor-col-resize touch-none select-none"
        />
      )}
      <section className="panel relative flex min-h-0 min-w-0 flex-1 flex-col">
        {elsewhere && device && (busy || snapshotDirty) && (
          <OtherDeviceBar
            device={device.name}
            chosen={chosen?.name ?? null}
            dirty={snapshotDirty}
            restarted={home?.serial != null}
            onGoBack={home && connected ? () => chooseTab(home) : null}
            onDiscard={discardEdits}
          />
        )}
        {selectedDb == null ? (
          <EmptyState
            title={!device ? "Open a device to see its databases" : pkg == null ? "Select an app to query its databases" : "Select a database"}
            hint={
              !device
                ? "Choose its tab above, or start one with +."
                : pkg == null
                  ? "Pick an installed app, then choose one of its SQLite files."
                  : "Open a local snapshot to run SQL or build a query from a table."
            }
          />
        ) : !viewerReady && pull.isPending ? (
          <div className="flex h-full flex-col items-center justify-center gap-2 text-center">
            <Loader2 size={18} className="animate-spin text-accent" />
            <p className="text-sm text-muted">
              Pulling <span className="font-mono text-txt/90">{selectedDb}</span> from the device…
            </p>
            <p className="text-xs text-muted/70">adb pull of the db, -wal and -shm files</p>
          </div>
        ) : !viewerReady && pullError != null ? (
          <div className="mx-auto flex w-full max-w-xl flex-col gap-2 p-6">
            <ErrorBox message={pullError} />
            <Button
              variant="ghost"
              size="sm"
              onClick={() => void openDb(selectedDb)}
              className="self-start"
            >
              Retry pull
            </Button>
          </div>
        ) : viewerReady ? (
          <>
            <div className="flex items-center gap-3 border-b border-line px-3 py-2">
              <div className="min-w-0 flex-1 truncate text-xs text-muted" title={`${serial} · ${pkg} · ${selectedDb}`}>
                <strong className="font-medium text-txt">{selectedDb}</strong>
                {activeTable && <span className="font-mono text-txt"> / {activeTable}</span>}
                <span className="ml-2">{snapshotDirty ? "Local changes" : "Local snapshot"}</span>
              </div>
              <Button size="sm" icon={Code2} aria-expanded={sqlOpen} onClick={() => setSqlOpen(!sqlOpen)}>
                {sqlOpen ? "Hide SQL" : "Show SQL"}
              </Button>
              <Button size="sm" icon={Pencil} aria-pressed={editMode} disabled={busy}
                variant={editMode ? "subtle" : "ghost"} className={editMode ? "text-warn!" : ""}
                title="Edit the local snapshot. Review changes before applying them to the device." onClick={onToggleEditMode}>
                {editMode ? "Done editing" : "Edit"}
              </Button>
            </div>
            {viewer}
          </>
        ) : null}
      </section>
    </div>
  );
}
