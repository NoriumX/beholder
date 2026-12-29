import { useTraffic } from "../../store/traffic";
import { useDeviceFilter } from "../capture/useDeviceTabs";
import { useReport } from "../metrics/report";
import { SessionMap } from "./SessionMap";
import { CrawlImport } from "./CrawlImport";
import { CrawlMap } from "./CrawlMap";
import type { Crawl } from "./crawl";
import { useCallback, useEffect, useMemo, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { ChevronDown, ChevronLeft, ChevronUp, FlaskConical, Save, Search, Trash2, Waypoints } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Modal } from "../../components/ui/Modal";
import { EmptyState } from "../../components/ui/primitives";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { toast } from "../../components/ui/toast";
import { invoke, pickScreenMapDestination } from "../../lib/tauri";
import { qError } from "../../lib/query";
import { useLab } from "../../queries/lab";
import { screenmapAppsQueryKey, screenmapQueryKey, useRecording, useScreenMap } from "../../queries/screenmap";
import { AppsDashboard, LiveDot } from "./AppsDashboard";
import { launchGaps, routeDraft } from "./navigation";
import { labChecks } from "./labChecks";
import { MappingControl } from "./MappingControl";
import { MapTestDialog } from "./MapTestDialog";
import { ScreenDetails } from "./ScreenDetails";
import { ScreenGraph } from "./ScreenGraph";
import { saveScreenMap } from "./save";
import { appLabel, countsLabel, mapCounts, matchesFilter, plural } from "./summary";
import { extendPath, matchesSearch, testPath, type Draft } from "./testPath";
import type { MapFilter } from "./types";

const FILTERS = [
  { value: "all", label: "All" },
  { value: "unvisited", label: "Not visited" },
  { value: "new", label: "New this session" },
] as const satisfies readonly { value: MapFilter; label: string }[];

function ResetDialog({ app, busy, onCancel, onConfirm }: { app: string; busy: boolean; onCancel: () => void; onConfirm: () => void }) {
  return (
    <Modal open onClose={onCancel} width={400} ariaLabel="Reset map">
      <div className="flex flex-col gap-3 p-4">
        <h2 className="text-[13px] font-semibold text-txt">Reset the map of {appLabel(app)}?</h2>
        <p className="text-[12px] text-muted">
          This deletes the stored map and the screenshots of this app. The next mapping session starts a new map. It cannot be undone.
        </p>
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onCancel}>
            Cancel
          </Button>
          <Button variant="primary" icon={Trash2} disabled={busy} onClick={onConfirm}>
            Reset map
          </Button>
        </div>
      </div>
    </Modal>
  );
}

export function AppMap({ app, onBack }: { app: string; onBack: () => void }) {
  const recording = useRecording().data;
  const query = useScreenMap(app, recording);
  const client = useQueryClient();
  const [selected, setSelected] = useState<string | null>(null);
  const [filter, setFilter] = useState<MapFilter>("all");
  const [search, setSearch] = useState("");
  const [showLab, setShowLab] = useState(false);
  const [gaps, setGaps] = useState<"screens" | "routes" | "paths" | null>(null);
  const lab = useLab(true, showLab);
  const [draft, setDraft] = useState<Draft | null>(null);
  const closeBuilder = useCallback(() => setDraft(null), []);
  const [saving, setSaving] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [resetting, setResetting] = useState(false);
  const status = query.data;
  const map = status?.map;
  const checks = useMemo(() => showLab && !lab.error && lab.data && map?.app === app ? labChecks(map, lab.data) : undefined,
    [showLab, lab.error, lab.data, map, app]);
  const screens = map?.screens ?? [];
  const current = screens.find((s) => s.name === selected);
  const live = status?.live ?? false;
  const sessionStartedAt = live ? (status?.sessionStartedAt ?? null) : null;
  const path = useMemo(() => (status && selected ? testPath(status, selected) : []), [status, selected]);
  const missingPaths = useMemo(() => status && checks ? launchGaps(status, checks.pathCases) : new Set<string>(), [status, checks]);
  const gapsOnly = gaps != null && checks != null;
  const matches = screens.filter((s) => {
    if (!matchesFilter(s, filter, sessionStartedAt) || !matchesSearch(s, search)) return false;
    if (!gapsOnly) return true;
    if (gaps === "paths") return missingPaths.has(s.name);
    if (gaps === "routes") return checks.gaps.some((edge) => edge.from === s.name);
    return checks.screens.get(s.name)?.label === "No checks";
  });
  function focusGap(kind: "paths" | "routes", first?: string) {
    if (gaps === kind || !first) return setGaps(null);
    setSearch("");
    setFilter("all");
    setGaps(kind);
    setSelected(first);
  }
  const filtering = search.trim() !== "" || filter !== "all" || gapsOnly;
  const position = matches.findIndex((s) => s.name === selected);
  function jump(delta: number) {
    if (!matches.length) return;
    const start = position < 0 && delta < 0 ? 0 : position;
    setSelected(matches[(start + delta + matches.length) % matches.length].name);
  }

  useEffect(() => {
    if (selected == null || confirming || draft) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !e.defaultPrevented) setSelected(null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [selected, confirming, draft]);

  async function onSave() {
    setSaving(true);
    await saveScreenMap(app, {
      pick: pickScreenMapDestination,
      write: (path, target) => invoke<string>("screenmap_save", { path, app: target }),
      notify: toast,
    });
    setSaving(false);
  }

  async function onReset() {
    setResetting(true);
    try {
      await invoke<void>("screenmap_reset", { app });
      toast(`Reset the map of ${appLabel(app)}`);
      setConfirming(false);
      await client.invalidateQueries({ queryKey: screenmapAppsQueryKey });
      client.removeQueries({ queryKey: screenmapQueryKey(app) });
      onBack();
    } catch (e) {
      toast(`Could not reset the map: ${qError(e) ?? String(e)}`, "danger");
      setConfirming(false);
    } finally {
      setResetting(false);
    }
  }

  return (
    <div className="panel flex h-full min-h-0 flex-col overflow-hidden">
      <div className="flex h-12 shrink-0 items-center gap-3 border-b border-line pl-2 pr-2">
        <Button variant="ghost" size="sm" icon={ChevronLeft} aria-label="Back to apps" onClick={onBack}>
          Apps
        </Button>
        <h1 className="shrink-0 text-[13px] font-semibold text-txt">Screen map</h1>
        <span
          className="min-w-0 max-w-[240px] truncate rounded-full bg-surface-2 px-2 py-0.5 font-mono text-[11px] text-txt shadow-[inset_0_0_0_1px_var(--line)]"
          title={appLabel(app)}
        >
          {appLabel(app)}
        </span>
        {map != null && <span className="hidden min-w-0 truncate text-[12px] text-muted min-[1024px]:inline">{countsLabel(mapCounts(map))}</span>}
        {live && (
          <span className="flex shrink-0 items-center gap-1.5 text-[11px] font-medium text-accent">
            <LiveDot />
            Recording taps
          </span>
        )}
        <div className="ml-auto flex shrink-0 items-center gap-2">
          <Button variant="ghost" icon={Trash2} onClick={() => setConfirming(true)}>
            Reset map
          </Button>
          <Button
            variant="subtle"
            icon={Save}
            disabled={saving || screens.length === 0}
            title="Saving over an existing map merges both"
            onClick={() => void onSave()}
          >
            Export for agent
          </Button>
        </div>
      </div>
      {query.error != null && <ErrorBox message={qError(query.error) ?? ""} className="m-2" />}
      {status?.projectError != null && <ErrorBox message={status.projectError} className="m-2" />}
      {status?.tapError != null && <ErrorBox message={status.tapError} className="m-2" />}
      {status?.signalWarning != null && <ErrorBox message={status.signalWarning} className="m-2" />}
      {map == null || screens.length === 0 ? (
        <EmptyState
          icon={<Waypoints size={18} />}
          title="No screens yet"
          hint="Start capture, choose Start mapping and move through the app. Screen views are read as set in [screenmap] in config.toml."
        />
      ) : (
        <>
          <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line px-3 py-2">
            <div className="w-[230px]">
              <Input
                type="search"
                trailingIcon={Search}
                aria-label="Find screen or element"
                placeholder="Find screen or element"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") jump(e.shiftKey ? -1 : 1);
                  if (e.key === "Escape" && search) {
                    e.preventDefault();
                    setSearch("");
                  }
                }}
              />
            </div>
            {filtering ? (
              <div className="flex items-center gap-1">
                <span role="status" className="text-[11px] tabular-nums text-muted">
                  {position >= 0 ? `${position + 1} / ${matches.length}` : matches.length ? plural(matches.length, "result") : "No results"}
                </span>
                <Button size="icon" icon={ChevronUp} aria-label="Previous match" disabled={!matches.length} onClick={() => jump(-1)} />
                <Button size="icon" icon={ChevronDown} aria-label="Next match" disabled={!matches.length} onClick={() => jump(1)} />
              </div>
            ) : (
              <span className="min-w-0 flex-1 truncate text-[12px] text-muted">Select a screen to build a test.</span>
            )}
            <SegmentedControl className="ml-auto" ariaLabel="Filter screens" options={FILTERS} value={filter} onChange={setFilter} />
            <Button icon={FlaskConical} variant={showLab ? "primary" : "ghost"} aria-pressed={showLab}
              onClick={() => { setShowLab(!showLab); setGaps(null); }}>Lab checks</Button>
          </div>
          {showLab && (
            <div role="status" className="flex max-h-32 shrink-0 flex-wrap items-center gap-x-4 gap-y-1 overflow-auto border-b border-line bg-surface px-3 py-2 text-[12px] tabular-nums">
              {checks ? <>
                <span className="font-medium text-ok">{checks.counts["Value checked"]} value checked</span>
                <span className="font-medium text-accent">{checks.counts["Visibility only"]} visibility only</span>
                <Button size="sm" aria-pressed={gaps === "screens"} variant={gaps === "screens" ? "primary" : "ghost"}
                  disabled={gaps !== "screens" && !checks.counts["No checks"]} onClick={() => setGaps(gaps === "screens" ? null : "screens")}>
                  {checks.counts["No checks"]} without checks
                </Button>
                {checks.shared.length > 0 && <span className="break-all text-warn">Shared IDs · {checks.shared.join(", ")}</span>}
                {checks.missing.length > 0 && <span className="break-all text-muted">Unmapped · {checks.missing.join(", ")}</span>}
                <span className="ml-auto font-medium text-txt">
                  {checks.routes.size ? `${checks.routes.size - checks.gaps.length} of ${checks.routes.size} transitions checked` : "No recorded transitions"}
                </span>
                <Button size="sm" icon={Waypoints} aria-pressed={gaps === "routes"} variant={gaps === "routes" ? "primary" : "ghost"}
                  disabled={gaps !== "routes" && !checks.gaps.length} onClick={() => focusGap("routes", checks.gaps[0]?.from)}>
                  {plural(checks.gaps.length, "route gap")}
                </Button>
                {(missingPaths.size > 0 || gaps === "paths") && (
                  <Button size="sm" aria-pressed={gaps === "paths"} variant={gaps === "paths" ? "primary" : "ghost"}
                    onClick={() => focusGap("paths", missingPaths.values().next().value)}>
                    {plural(missingPaths.size, "incomplete path")}
                  </Button>
                )}
              </> : lab.error ? "Could not read Lab results." : lab.isPending ? "Reading Lab…" : "Choose a Lab folder to see checks."}
            </div>
          )}
          <div className="flex min-h-0 flex-1">
            <ScreenGraph
              map={map}
              checks={checks?.screens}
              routes={checks?.routes}
              selected={selected}
              matches={new Set(matches.map((s) => s.name))}
              path={path.map((stop) => stop.screen.name)}
              sessionStartedAt={sessionStartedAt}
              onSelect={setSelected}
            />
            {current != null && (
              <aside aria-label="Screen details" className="anim-slide-in-right flex w-[320px] shrink-0 flex-col border-l border-line">
                <ScreenDetails
                  key={current.name}
                  map={map}
                  screen={current}
                  evidence={checks?.screens.get(current.name)}
                  routes={checks?.routes}
                  pathCases={path.length > 1 ? checks?.pathCases(path.map((stop) => stop.screen.name)) : undefined}
                  onExtend={checks && path.length ? (next) => setDraft({ map, path: routeDraft(extendPath(map, path, next), checks.routes) }) : undefined}
                  steps={status?.steps[current.name]}
                  live={live}
                  onCreate={path.length ? () => setDraft({ map, path: checks ? routeDraft(path, checks.routes) : path }) : undefined}
                  onClose={() => setSelected(null)}
                />
              </aside>
            )}
          </div>
          {draft && <MapTestDialog draft={draft} onClose={closeBuilder} />}
        </>
      )}
      {confirming && <ResetDialog app={app} busy={resetting} onCancel={() => setConfirming(false)} onConfirm={() => void onReset()} />}
    </div>
  );
}

export function ScreenMapView() {
  const [app, setApp] = useState<string | null>(null);
  const [crawl, setCrawl] = useState<Crawl | null>(null);
  const [open, setOpen] = useState(false);
  const initial = useTraffic(s => s.activeView === "screenmap" ? s.metricScreen : null);
  const navigate = useTraffic(s => s.openScreenMetrics);
  const { device } = useDeviceFilter();
  const { data } = useReport(device, {}, !!initial || !app);
  if (initial && data?.screens.length) return <SessionMap key={initial} report={data} initial={initial}
    onBack={() => navigate("screenmap", null)} />;
  if (open && crawl) return <CrawlMap crawl={crawl} onBack={() => setOpen(false)} />;
  const imports = <>
    {!!data?.screens.length && <Button onClick={() => navigate("screenmap", data.screens[0].screen)}>Current session</Button>}
    {crawl && <Button icon={Waypoints} className="max-w-40" onClick={() => setOpen(true)}><span className="truncate">{crawl.map.app}</span></Button>}
    <CrawlImport onImport={(value) => { setCrawl(value); setOpen(true); }} />
  </>;
  return (
    <div className="flex h-full min-h-0 flex-col gap-2">
      <MappingControl />
      <div className="min-h-0 flex-1">
        {app == null ? <AppsDashboard onOpen={setApp} imports={imports} /> : <AppMap app={app} onBack={() => setApp(null)} />}
      </div>
    </div>
  );
}
