import { useEffect, useRef, useState } from "react";
import { Gauge, Save, Waypoints } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { EmptyState } from "../../components/ui/primitives";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { toast } from "../../components/ui/toast";
import { loadMetricSnapshots, loadSlowMs } from "../../lib/prefs";
import { qError } from "../../lib/query";
import { useDeviceFilter } from "../capture/useDeviceTabs";
import { useTraffic } from "../../store/traffic";
import { Assets } from "./Assets";
import { groups, Inspector, Readings } from "./cards";
import { SessionTimeline } from "./charts";
import { selectReading, type Page } from "./insights";
import { narrow, useReport, type Choice, type Report } from "./report";
import { SnapshotCompare } from "./SnapshotCompare";
import { baselineFor, regressions, buildSnapshot, editSnapshots, MAX_SNAPSHOTS, type SnapshotArgs, type SnapshotEdit } from "./snapshots";
import { Summary } from "./Stat";
import { persistSnapshots } from "./syncSnapshots";
import "./metrics.css";

const VIEWS = [
  { value: "overview", label: "Overview" },
  { value: "performance", label: "Performance" },
  { value: "network", label: "Network" },
  { value: "assets", label: "Assets & Cache" },
  { value: "issues", label: "Issues" },
  { value: "compare", label: "Compare" },
] as const;

export function MetricsView() {
  const { device, deviceName } = useDeviceFilter();
  return <Workspace key={device} device={device} name={device ? deviceName(device) : null} />;
}

function Workspace({ device, name }: { device: string | null; name: string | null }) {
  const initial = useTraffic(s => s.metricScreen);
  const [page, setPage] = useState<Page | "compare">(initial ? "network" : "overview");
  const [choice, setChoice] = useState<Choice | null>(initial ? { screen: initial, from: null } : null);
  const [snapshots, setSnapshots] = useState(loadMetricSnapshots);
  const content = useRef<HTMLDivElement>(null);
  const { data: session, error } = useReport(device);
  const pick = session?.visits.some(visit => visit.screen === choice?.screen) ? choice : null;
  const scoped = useReport(device, narrow(session?.visits ?? [], pick), !!pick);
  const available = session && (session.session.count > 0 || session.app) ? session : null;
  const report = pick ? scoped.data : available;
  const full = snapshots.length >= MAX_SNAPSHOTS;

  function navigate(view: typeof page, next = pick) {
    if (view === "compare") next = null;
    if (page !== view || pick !== next) content.current?.scrollTo(0, 0);
    setPage(view);
    setChoice(next);
  }

  useEffect(() => {
    const update = () => setSnapshots(loadMetricSnapshots());
    window.addEventListener("metrics-snapshots-changed", update);
    return () => window.removeEventListener("metrics-snapshots-changed", update);
  }, []);

  async function change(kind: SnapshotEdit, args: SnapshotArgs) {
    try {
      const list = editSnapshots(kind, loadMetricSnapshots(true), args, available ?? undefined);
      if (!await persistSnapshots(list)) toast("Saved locally. The agent bridge could not refresh.");
      else if (kind === "save_snapshot") toast("Session saved");
    } catch (error) {
      toast(qError(error) || "Could not update saved sessions.");
    }
  }

  const current = available && !pick && page === "overview" && snapshots.length ?
    buildSnapshot(available, { id: "__current", label: "Current session", createdAt: 0 }) : null;
  const baseline = current && baselineFor(snapshots, current);
  const warnings = baseline && current ? regressions(baseline, current) : [];
  const failure = qError(error ?? (pick ? scoped.error : null));
  return (
    <section aria-label="Metrics" className="panel metric-panel @container/metrics flex h-full min-h-0 flex-col text-[13px] text-txt">
      <header className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line px-4 py-2.5">
        <h1 className="mr-3 hidden items-center gap-2 text-[13px] font-semibold @4xl/metrics:flex"><Gauge size={16} />Metrics</h1>
        <SegmentedControl ariaLabel="Metrics views" className="flex-wrap" options={VIEWS} value={page} onChange={view => navigate(view)} />
        {available && !pick && <Button size="sm" variant="subtle" icon={Save} className="ml-auto" disabled={full}
          onClick={() => void change("save_snapshot", { label: name ?? undefined })} title={full ? "Delete a session in Compare to save another" : "Save this session"}>Save session</Button>}
      </header>
      <div ref={content} tabIndex={0} className="min-h-0 flex-1 overflow-y-auto px-4 py-4 focus-visible:outline-offset-[-2px]">
        {failure && <p role="alert" className="mb-3 text-danger">{failure}</p>}
        {baseline && !!warnings.length && <button className="focus-ring mb-4 flex w-full flex-wrap items-center gap-2 rounded-md border border-line px-3 py-2 text-left hover:bg-surface-2"
          onClick={() => navigate("compare")}>
          <span className="metric-warning">Possible regressions</span>
          {warnings.join(" · ")}
          <span className="ml-auto text-accent">Compare with {baseline.label}</span>
        </button>}
        {page === "compare" ? (
          <SnapshotCompare report={available} snapshots={snapshots}
            onBaseline={id => void change("set_baseline", { id, enabled: !snapshots.find(s => s.id === id)?.baseline })}
            onDelete={id => void change("delete_snapshot", { id, confirm: true })} />
        ) : report ? (
          <ReportView key={JSON.stringify([page, pick, session?.started_at])} page={page} report={report} pick={pick}
            onPage={view => navigate(view)} onPick={(next, target) => navigate(target ?? page, next)} />
        ) : pick ? (
          <Button size="sm" onClick={() => navigate(page, null)}>Whole session</Button>
        ) : (
          <div className="grid h-full place-items-center">
            {(session || error) && <EmptyState icon={<Gauge size={18} />} title={error ? "Metrics could not be read" : name ? `No traffic from ${name} yet` : "No traffic captured yet"}
              hint={error ? undefined : "Start a capture and use the app on your device."} />}
          </div>
        )}
      </div>
    </section>
  );
}

export function ReportView({ page, report, pick, onPick, onPage }: {
  page: Page;
  report: Report;
  pick: Choice | null;
  onPick: (pick: Choice | null, page?: Page) => void;
  onPage: (page: Page) => void;
}) {
  const [selectedId, setSelectedId] = useState<string | null>();
  const work = useRef<HTMLDivElement>(null);
  const sections = groups(page, report, loadSlowMs());
  const selected = selectReading(sections.flatMap(s => s.rows), selectedId);
  const openMap = useTraffic(s => s.openScreenMetrics);
  const { app, kept, session, screens } = report;
  const showTimeline = page !== "issues" && page !== "assets" && (page !== "performance" || app != null);
  const noResults = {
    overview: "No finished requests in this selection.",
    performance: report.app_note ?? "Capture a single device outside a Lab run to measure the app.",
    network: "No requests in this selection.",
    assets: "",
    issues: pick ? "No issues detected for this selection." : "No issues detected in this capture.",
  };

  function select(id: string) {
    if (selected?.id === id) return setSelectedId(null);
    setSelectedId(id);
    requestAnimationFrame(() => {
      const inspector = work.current?.querySelector("aside");
      const top = work.current?.parentElement?.getBoundingClientRect().top;
      if (inspector && top != null && inspector.getBoundingClientRect().top < top) inspector.scrollIntoView({ block: "start" });
    });
  }

  return (
    <>
      {kept < session.count && <p className="mb-3 text-warn">Showing the latest {kept.toLocaleString("en")} of {session.count.toLocaleString("en")} requests.</p>}
      {(page === "overview" || page === "network") && <Summary report={report} overview={page === "overview"} />}
      {showTimeline && <SessionTimeline report={report} performance={page === "performance"} pick={pick}
        onPick={onPick} mapButton={screens.length ? <Button size="sm" variant="ghost" icon={Waypoints}
          onClick={() => openMap("screenmap", pick?.screen ?? selected?.screen?.screen ?? screens[0].screen)}>Screen map</Button> : null} />}
      {!showTimeline && pick && <div className="mb-3 flex items-center gap-3">
        <span className="truncate">{pick.screen}</span>
        <Button size="sm" onClick={() => onPick(null)}>Whole session</Button>
      </div>}
      {page === "assets" ? <Assets network={report.network} /> : sections.length === 0 ? <p className="py-5 text-center text-[13px] text-muted">{noResults[page]}</p> :
        <div ref={work} className={page === "issues" && sections[0].rows.length === 1 ? "metric-work metric-single" : "metric-work"} onKeyDown={e => { if (e.key === "Escape") setSelectedId(null); }}>
          <div className="flex min-w-0 flex-col gap-6">
            {sections.map(group =>
              <Readings key={group.title} group={group} selected={selected} onPage={onPage} onSelect={select} />)}
          </div>
          {selected && <Inspector row={selected} report={report} onClose={() => setSelectedId(null)}
            onScreen={screen => onPick({ screen, from: null }, "network")} />}
        </div>}
    </>
  );
}
