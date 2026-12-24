import { useEffect, useMemo, useRef, useState } from "react";
import type { RefObject } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useTraffic } from "../../store/traffic";
import type { HttpExchange } from "../../store/types";

type HttpExchangeLike = HttpExchange;
import { invoke, isTauri } from "../../lib/tauri";
import { loadRequestDetailLayout, loadSlowMs, saveRequestDetailLayout } from "../../lib/prefs";
import { clampPaneWidth, RAIL_WIDTH } from "../../lib/pane";
import { usePaneResize } from "../../lib/usePaneResize";
import { EmptyState } from "../../components/ui/primitives";
import { Button } from "../../components/ui/Button";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { applyDeviceFilter, applyScreenFilter, clearFilters, devicesIn, filterRequests, type Filters } from "./filters";
import { ScreenFilterChip } from "./ScreenFilterChip";
import { RequestRow, RequestListHeader } from "./RequestRow";
import { RequestsToolbar } from "./RequestsToolbar";
import { TimeStrip } from "./TimeStrip";
import { inWindow, timeWindow } from "./stripGeometry";
import { ContextMenu, type MenuItem } from "../../components/ui/ContextMenu";
import {
  ArrowDown,
  ChevronLeft,
  ChevronRight,
  Copy,
  FileDown,
  FileJson,
  FolderGit2,
  Link2,
  Package,
  Pin,
  Replace,
  Terminal,
} from "lucide-react";
import { DetailPane } from "./DetailPane";
import { togglePinned } from "./pins";
import { useMockEditor } from "../mocks/store";
import { useDeviceNames } from "../../queries/mocks";
import { followTarget, newIdsSince, PROGRAMMATIC_SCROLL_RESET_MS, shouldUnfollow } from "./follow";
import {
  DEFAULT_DETAIL_WIDTH,
  DETAIL_WIDTH_BOUNDS,
  maxDetailWidth,
  type RequestDetailLayout,
} from "./layout";

export function RequestsView({
  filters,
  onFiltersChange,
  follow,
  onFollowChange,
  searchRef,
}: {
  filters: Filters;
  onFiltersChange: (f: Filters) => void;
  follow: boolean;
  onFollowChange: (v: boolean) => void;
  searchRef: RefObject<HTMLInputElement | null>;
}) {
  const exchanges = useTraffic((s) => s.exchanges);
  const order = useTraffic((s) => s.order);
  const pendingSelectId = useTraffic((s) => s.pendingSelectId);
  const screenFilter = useTraffic((s) => s.screenFilter);
  const clearScreenFilter = useTraffic((s) => s.clearScreenFilter);
  const deviceFilter = useTraffic((s) => s.deviceFilter);
  const setDeviceFilter = useTraffic((s) => s.setDeviceFilter);
  const [selected, setSelected] = useState<number | null>(null);
  const [newCount, setNewCount] = useState(0);
  const [flashIds, setFlashIds] = useState<Set<number>>(new Set());
  const [pinned, setPinned] = useState<Set<number>>(new Set());
  const [detailLayout, setDetailLayout] = useState<RequestDetailLayout>(loadRequestDetailLayout);
  const [ctxMenu, setCtxMenu] = useState<{ x: number; y: number; id: number } | null>(null);
  const [exportMenu, setExportMenu] = useState<{ x: number; y: number } | null>(null);
  const [exportNote, setExportNote] = useState<string | null>(null);
  const prevLastId = useRef<number | null>(order.length > 0 ? order[order.length - 1] : null);
  const flashTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const programmaticScrollRef = useRef(false);
  const programmaticScrollTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const splitRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    saveRequestDetailLayout(detailLayout);
  }, [detailLayout]);

  const clampDetailWidth = (w: number) => {
    const containerWidth = splitRef.current?.clientWidth ?? 0;
    const max = maxDetailWidth(containerWidth);
    return clampPaneWidth(w, { ...DETAIL_WIDTH_BOUNDS, max });
  };

  const detailResize = usePaneResize({
    grow: "left",
    getSize: () => detailLayout.width,
    clamp: clampDetailWidth,
    onResized: (w) => setDetailLayout((l) => ({ ...l, width: w })),
  });
  const slowMs = loadSlowMs();
  const hideDomain = filters.includeDomains.length === 1;

  const captured = useMemo(
    () => order.map((id) => exchanges.get(id)).filter((e): e is NonNullable<typeof e> => Boolean(e)),
    [order, exchanges],
  );
  const devices = useMemo(() => devicesIn(captured, deviceFilter), [captured, deviceFilter]);
  const deviceName = useDeviceNames(devices);
  const mixed = devices.length > 1;
  const showDevice = mixed && deviceFilter == null;
  const all = useMemo(
    () => applyDeviceFilter(applyScreenFilter(captured, screenFilter), deviceFilter),
    [captured, screenFilter, deviceFilter],
  );
  const { rows, counts } = useMemo(() => filterRequests(all, filters, slowMs), [all, filters, slowMs]);
  const range = useMemo(() => timeWindow(rows), [rows]);
  const stripRows = useMemo(() => rows.filter((ex) => inWindow(ex, range)), [rows, range]);

  const parentRef = useRef<HTMLDivElement>(null);
  const rowH = useTraffic((s) => s.uiConfig?.row_height) ?? 32;
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => rowH,
    overscan: 20,
  });

  useEffect(() => {
    if (pendingSelectId == null) return;
    setSelected(pendingSelectId);
    const idx = rows.findIndex((r) => r.id === pendingSelectId);
    if (idx >= 0) {
      markProgrammaticScroll();
      requestAnimationFrame(() => {
        virtualizer.scrollToIndex(idx, { align: "auto" });
      });
    }
    useTraffic.getState().setPendingSelectId(null);
  }, [pendingSelectId, rows, virtualizer]);

  useEffect(() => {
    if (order.length > 0) return;
    setSelected(null);
    setCtxMenu(null);
    setPinned(new Set());
    setFlashIds(new Set());
    setNewCount(0);
  }, [order.length]);

  const newIds = newIdsSince(order, prevLastId.current);
  prevLastId.current = order.length > 0 ? order[order.length - 1] : null;

  useEffect(() => {
    if (!follow) return;
    scrollToFilteredBottom();
  }, [order, rows.length]);

  useEffect(() => {
    setNewCount(0);
    if (follow) scrollToFilteredBottom();
  }, [follow]);

  useEffect(() => {
    if (newIds.length === 0) return;
    if (!follow) {
      setNewCount((c) => c + newIds.length);
    }
    setFlashIds((prev) => {
      const next = new Set(prev);
      for (const id of newIds) next.add(id);
      return next;
    });
    if (flashTimer.current) clearTimeout(flashTimer.current);
    flashTimer.current = setTimeout(() => setFlashIds(new Set()), 800);
  }, [order]);

  function markProgrammaticScroll() {
    programmaticScrollRef.current = true;
    if (programmaticScrollTimer.current) clearTimeout(programmaticScrollTimer.current);
    programmaticScrollTimer.current = setTimeout(() => {
      programmaticScrollRef.current = false;
    }, PROGRAMMATIC_SCROLL_RESET_MS);
  }

  function consumeProgrammaticScroll() {
    programmaticScrollRef.current = false;
    if (programmaticScrollTimer.current) clearTimeout(programmaticScrollTimer.current);
  }

  function scrollToFilteredBottom() {
    const target = followTarget(rows);
    if (target == null) return;
    markProgrammaticScroll();
    requestAnimationFrame(() => {
      virtualizer.scrollToIndex(target, { align: "end" });
    });
  }

  function onScroll() {
    if (programmaticScrollRef.current) {
      consumeProgrammaticScroll();
      return;
    }
    const el = parentRef.current;
    if (!el) return;
    if (
      shouldUnfollow({
        distanceFromBottom: el.scrollHeight - el.scrollTop - el.clientHeight,
        follow,
        programmatic: false,
      })
    ) {
      onFollowChange(false);
    }
  }

  function selectAndReveal(id: number) {
    setSelected(id);
    const idx = rows.findIndex((r) => r.id === id);
    if (idx < 0) return;
    markProgrammaticScroll();
    virtualizer.scrollToIndex(idx, { align: "auto" });
  }

  function jumpToLatest() {
    onFollowChange(true);
    setNewCount(0);
    scrollToFilteredBottom();
  }

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (document.querySelector('[aria-modal="true"]')) return;
      const target = e.target as HTMLElement;
      const typing = target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.tagName === "SELECT";
      if (e.key === "Escape") {
        if (typing) (target as HTMLInputElement).blur();
        else setSelected(null);
        return;
      }
      if (typing) return;
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        searchRef.current?.focus();
        searchRef.current?.select();
        return;
      }
      if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
      if (rows.length === 0) return;
      e.preventDefault();
      const currentIdx = selected != null ? rows.findIndex((r) => r.id === selected) : -1;
      let nextIdx: number;
      if (currentIdx === -1) nextIdx = e.key === "ArrowDown" ? 0 : rows.length - 1;
      else nextIdx = e.key === "ArrowDown" ? Math.min(currentIdx + 1, rows.length - 1) : Math.max(currentIdx - 1, 0);
      const next = rows[nextIdx];
      if (next) {
        setSelected(next.id);
        markProgrammaticScroll();
        virtualizer.scrollToIndex(nextIdx, { align: "auto" });
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [rows, selected, virtualizer]);

  const selectedEx = selected != null ? exchanges.get(selected) ?? null : null;

  function buildCtxItems(ex: HttpExchangeLike, close: () => void): MenuItem[] {
    void close;
    return [
      {
        label: "Mock this request",
        icon: Replace,
        onSelect: () => useMockEditor.getState().open({ exchange: ex }),
      },
      {
        label: "Copy URL",
        icon: Link2,
        onSelect: () => navigator.clipboard.writeText(ex.request.url),
      },
      {
        label: pinned.has(ex.id) ? "Unpin for agent" : "Pin for agent",
        icon: Pin,
        onSelect: () => {
          const wasPinned = pinned.has(ex.id);
          setPinned(togglePinned(pinned, ex.id));
          void invoke(wasPinned ? "agent_unpin_request" : "agent_pin_request", { id: ex.id });
        },
      },
      {
        label: "Copy as cURL",
        icon: Terminal,
        onSelect: async () => {
          const cmd = await invoke<string>("format_curl", { exchange: ex });
          await navigator.clipboard.writeText(cmd);
        },
      },
      {
        label: "Copy response body",
        icon: FileJson,
        disabled: !ex.response?.body?.text,
        onSelect: () => navigator.clipboard.writeText(ex.response?.body?.text ?? ""),
      },
      {
        label: "Copy request body",
        icon: Copy,
        disabled: !ex.request.body?.text,
        onSelect: () => navigator.clipboard.writeText(ex.request.body?.text ?? ""),
      },
    ];
  }

  function downloadBlob(content: string, filename: string) {
    const blob = new Blob([content], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    a.click();
    URL.revokeObjectURL(url);
  }

  function filteredRows(): HttpExchange[] {
    return rows;
  }

  async function exportHar() {
    downloadBlob(
      await invoke<string>("export_har", { exchanges: filteredRows() }),
      `beholder-${new Date().toISOString().replace(/[:.]/g, "-")}.har`,
    );
  }

  async function exportPostman() {
    downloadBlob(
      await invoke<string>("export_postman", { exchanges: filteredRows() }),
      `beholder-${new Date().toISOString().replace(/[:.]/g, "-")}.postman_collection.json`,
    );
  }

  async function exportBruno() {
    if (!isTauri) return;
    const { open } = await import("@tauri-apps/plugin-dialog");
    const dir = await open({ directory: true, title: "Export Bruno collection to folder" });
    if (typeof dir !== "string") return;
    const written = await invoke<number>("export_bruno_folder", {
      exchanges: filteredRows(),
      dir,
    });
    setExportNote(`${written} files written to ${dir}`);
    setTimeout(() => setExportNote(null), 3500);
  }

  const listCollapsed = detailLayout.listCollapsed && selectedEx != null;

  return (
    <div ref={splitRef} className="flex h-full min-h-0">
      {listCollapsed ? (
        <aside
          className="panel flex shrink-0 flex-col items-center gap-2 py-2"
          style={{ width: RAIL_WIDTH }}
        >
          <Button
            variant="ghost"
            size="icon"
            onClick={() => setDetailLayout((l) => ({ ...l, listCollapsed: false }))}
            title="Expand the request list"
            aria-label="Expand the request list"
          >
            <ChevronRight size={14} />
          </Button>
          <span className="font-mono text-[10px] tabular-nums text-muted">{rows.length}</span>
        </aside>
      ) : (
        <section className="panel @container/list flex min-w-0 flex-1 flex-col">
          <TimeStrip
            rows={stripRows}
            range={range}
            selectedId={selected}
            onSelect={selectAndReveal}
            trailing={
              selectedEx && (
              <Button
                variant="ghost"
                size="icon"
                onClick={() => setDetailLayout((l) => ({ ...l, listCollapsed: true }))}
                title="Collapse the request list"
                aria-label="Collapse the request list"
              >
                <ChevronLeft size={14} />
              </Button>
              )
            }
          />
          <div className="flex min-w-0 shrink-0 items-center overflow-visible px-3 py-2.5">
            <RequestsToolbar
              filters={filters}
              onChange={onFiltersChange}
              follow={follow}
              onFollowChange={onFollowChange}
              searchRef={searchRef}
              counts={counts}
              actions={
                <>
                  {exportNote && <span className="text-[11px] text-accent">{exportNote}</span>}
                  <Button
                    variant="ghost"
                    size="sm"
                    icon={FileDown}
                    className="ring-1 ring-inset ring-line"
                    onClick={(e) => {
                      const r = e.currentTarget.getBoundingClientRect();
                      setExportMenu({ x: r.left, y: r.bottom + 4 });
                    }}
                  >
                    Export
                  </Button>
                </>
              }
            />
          </div>
          {mixed && (
            <div className="-mt-1 shrink-0 overflow-x-auto px-3 pb-2 pt-1">
              <SegmentedControl
                options={[{ value: "", label: "All devices" }, ...devices.map((id) => ({ value: id, label: deviceName(id) }))]}
                value={deviceFilter ?? ""}
                onChange={(id) => setDeviceFilter(id || null)}
                ariaLabel="Device"
                className="whitespace-nowrap"
              />
            </div>
          )}
          {screenFilter != null && (
            <div className="flex shrink-0 items-center px-3 pb-2">
              <ScreenFilterChip screen={screenFilter.screen} onClear={clearScreenFilter} />
            </div>
          )}
          <div className="shrink-0 px-1.5">
            <RequestListHeader hideDomain={hideDomain} showDevice={showDevice} />
          </div>
          <div className="relative min-h-0 flex-1">
            <div ref={parentRef} onScroll={onScroll} className="h-full overflow-auto px-1.5 pb-1.5">
              {rows.length === 0 && captured.length > 0 ? (
                <div className="flex flex-col items-center gap-2">
                  <EmptyState title="No requests match your filters" hint={`${captured.length} captured requests are hidden`} />
                  <Button variant="subtle" onClick={() => {
                      onFiltersChange(clearFilters());
                      clearScreenFilter();
                      setDeviceFilter(null);
                    }}>
                    Clear filters
                  </Button>
                </div>
              ) : rows.length === 0 ? (
                <EmptyState
                  title="No requests captured"
                  hint="Start capture in Setup, then use your app on the emulator"
                />
              ) : (
                <div style={{ height: virtualizer.getTotalSize(), position: "relative" }}>
                  {virtualizer.getVirtualItems().map((vi) => {
                    const ex = rows[vi.index];
                    return (
                      <RequestRow
                        key={ex.id}
                        ex={ex}
                        selected={ex.id === selected}
                        flash={flashIds.has(ex.id)}
                        pinned={pinned.has(ex.id)}
                        slowMs={slowMs}
                        hideDomain={hideDomain}
                        device={showDevice ? deviceName(ex.device ?? "") : undefined}
                        range={range}
                        onSelect={() => setSelected(ex.id)}
                        onContextMenu={(e) => {
                          e.preventDefault();
                          setSelected(ex.id);
                          setCtxMenu({ x: e.clientX, y: e.clientY, id: ex.id });
                        }}
                        style={{
                          position: "absolute",
                          top: 0,
                          left: 0,
                          width: "100%",
                          height: vi.size,
                          transform: `translateY(${vi.start}px)`,
                        }}
                      />
                    );
                  })}
                </div>
              )}
            </div>
            {!follow && newCount > 0 && (
              <Button
                variant="subtle"
                icon={ArrowDown}
                onClick={jumpToLatest}
                className="absolute bottom-4 left-1/2 -translate-x-1/2 rounded-full! text-accent shadow-[var(--shadow-2)]"
              >
                {newCount} new requests
              </Button>
            )}
          </div>
        </section>
      )}
      {selectedEx &&
        (listCollapsed ? (
          <div className="w-2 shrink-0" />
        ) : (
          <div
            {...detailResize}
            onDoubleClick={() => setDetailLayout((l) => ({ ...l, width: DEFAULT_DETAIL_WIDTH }))}
            title="Drag to resize, double-click to reset"
            className="w-2 shrink-0 cursor-col-resize touch-none select-none"
          />
        ))}
      {selectedEx && (
        <section
          className={
            listCollapsed
              ? "panel anim-slide-in-right flex min-w-0 flex-1 flex-col"
              : "panel anim-slide-in-right flex shrink-0 flex-col"
          }
          style={listCollapsed ? undefined : { width: clampDetailWidth(detailLayout.width) }}
        >
          <DetailPane key={selectedEx.id} ex={selectedEx} device={mixed && selectedEx.device != null ? deviceName(selectedEx.device) : undefined} onClose={() => setSelected(null)} />
        </section>
      )}
      {exportMenu && (
        <ContextMenu
          x={exportMenu.x}
          y={exportMenu.y}
          items={[
            { label: "HAR — session", icon: FileJson, onSelect: exportHar },
            { label: "Postman collection", icon: Package, onSelect: exportPostman },
            { label: "Bruno — git friendly (suggested)", icon: FolderGit2, onSelect: exportBruno },
          ]}
          onClose={() => setExportMenu(null)}
        />
      )}
      {ctxMenu && exchanges.get(ctxMenu.id) && (
        <ContextMenu
          x={ctxMenu.x}
          y={ctxMenu.y}
          items={buildCtxItems(exchanges.get(ctxMenu.id)!, () => setCtxMenu(null))}
          onClose={() => setCtxMenu(null)}
        />
      )}
    </div>
  );
}
