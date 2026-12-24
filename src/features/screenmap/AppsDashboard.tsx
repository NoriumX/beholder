import clsx from "clsx";
import { ArrowUpRight, FlaskConical, Waypoints } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { EmptyState } from "../../components/ui/primitives";
import { qError } from "../../lib/query";
import { useRecording, useScreenMapApps, useScreenshot } from "../../queries/screenmap";
import { useTraffic } from "../../store/traffic";
import { appLabel, appsLabel, formatSpan, formatWhen, relativeTime } from "./summary";
import type { AppSummary, SessionRow } from "./types";

const MAX_SHOTS = 5;

export function LiveDot() {
  return <span className="live-pulse inline-block h-2 w-2 shrink-0 rounded-full bg-accent" aria-hidden="true" />;
}

function Thumb({ app, name, version }: { app: string; name: string; version: number }) {
  const shot = useScreenshot(app, name, version).data;
  return (
    <span
      title={name}
      className="map-thumb relative block aspect-[9/19.5] h-full shrink-0 overflow-hidden rounded-[6px] bg-surface shadow-[inset_0_0_0_1px_var(--line)]"
    >
      {shot != null ? (
        <img src={shot} alt="" className="h-full w-full object-cover object-top" />
      ) : (
        <span className="flex h-full flex-col items-center justify-center gap-2 px-1">
          <span className="text-[18px] font-medium text-accent">{name.slice(0, 1)}</span>
          <span className="max-w-full truncate text-[9px] text-muted">{name}</span>
        </span>
      )}
    </span>
  );
}

function Stat({ label, value }: { label: string; value: number }) {
  return (
    <span className="block min-w-0">
      <span className="block text-[13px] font-semibold tabular-nums text-txt">{value}</span>
      <span className="block truncate text-[11px] text-muted">{label}</span>
    </span>
  );
}

function AppCard({ app, now, onOpen }: { app: AppSummary; now: number; onOpen: (app: string) => void }) {
  const name = appLabel(app.app);
  const shots = app.shots.slice(0, MAX_SHOTS);
  const version = Math.max(app.lastSeen, 1);
  return (
    <button
      type="button"
      aria-label={`Open map of ${name}`}
      onClick={() => onOpen(app.app)}
      className={clsx(
        "map-app press focus-ring flex min-w-0 flex-col gap-3 rounded-[12px] bg-surface-2 p-3 text-left hover:brightness-110",
        app.live ? "ring-2 ring-accent" : "ring-1 ring-line",
      )}
    >
      <span className="map-canvas flex h-[132px] w-full items-center justify-center gap-1.5 overflow-hidden rounded-lg py-3">
        {shots.length === 0 ? (
          <span className="flex h-full w-full items-center justify-center rounded-[6px] bg-surface text-muted shadow-[inset_0_0_0_1px_var(--line)]">
            <Waypoints size={18} aria-hidden="true" />
          </span>
        ) : (
          shots.map((shot) => <Thumb key={shot} app={app.app} name={shot} version={version} />)
        )}
      </span>
      <span className="flex min-w-0 items-center gap-2">
        <span
          className={clsx("min-w-0 flex-1 truncate text-[13px] font-semibold", app.app === "" ? "text-muted" : "font-mono text-txt")}
          title={name}
        >
          {name}
        </span>
        {app.live && (
          <span className="flex shrink-0 items-center gap-1.5 text-[11px] font-medium text-accent">
            <LiveDot />
            Recording now
          </span>
        )}
      </span>
      <span className="grid grid-cols-4 gap-2">
        <Stat label="Screens" value={app.screens} />
        <Stat label="Transitions" value={app.transitions} />
        <Stat label="Elements" value={app.elements} />
        <Stat label="Sessions" value={app.sessions} />
      </span>
      <span className="flex w-full items-center justify-between text-[11px] text-muted">
        {app.lastSeen > 0 ? `Last mapped ${relativeTime(app.lastSeen, now)}` : "Not mapped yet"}
        <span className="flex items-center gap-1 font-medium text-accent">Open map <ArrowUpRight size={13} /></span>
      </span>
    </button>
  );
}

function Count({ value }: { value: number }) {
  return (
    <span className={clsx("tabular-nums", value > 0 ? "font-medium text-accent" : "text-muted")}>
      {value > 0 ? `+${value}` : "0"}
    </span>
  );
}

function SessionsTable({ sessions, now }: { sessions: SessionRow[]; now: number }) {
  return (
    <section aria-label="Recent sessions" className="mt-6">
      <h2 className="mb-2 text-[13px] font-semibold text-txt">Recent sessions</h2>
      <div className="overflow-x-auto rounded-[12px] ring-1 ring-line">
        <table className="w-full min-w-[620px] border-collapse text-left text-[12px]">
          <thead>
            <tr className="border-b border-line text-[11px] text-muted">
              <th className="px-3 py-2 font-medium">When</th>
              <th className="px-3 py-2 font-medium">App</th>
              <th className="px-3 py-2 font-medium">Device</th>
              <th className="px-3 py-2 text-right font-medium">New screens</th>
              <th className="px-3 py-2 text-right font-medium">New taps</th>
              <th className="px-3 py-2 text-right font-medium">Duration</th>
            </tr>
          </thead>
          <tbody>
            {sessions.map((s) => (
              <tr key={`${s.app}-${s.id}`} className="border-b border-line last:border-b-0">
                <td className="whitespace-nowrap px-3 py-2 text-txt">{formatWhen(s.startedAt, now)}</td>
                <td className="max-w-[220px] truncate px-3 py-2 font-mono text-txt" title={appLabel(s.app)}>
                  {appLabel(s.app)}
                </td>
                <td className="max-w-[160px] truncate px-3 py-2 text-muted" title={s.device}>
                  {s.device}
                </td>
                <td className="px-3 py-2 text-right">
                  <Count value={s.newScreens} />
                </td>
                <td className="px-3 py-2 text-right">
                  <Count value={s.newTaps} />
                </td>
                <td className="whitespace-nowrap px-3 py-2 text-right tabular-nums text-muted">
                  {formatSpan(s.endedAt - s.startedAt)}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}

export function AppsDashboard({ onOpen, now = Date.now(), imports }: { onOpen: (app: string) => void; now?: number; imports?: React.ReactNode }) {
  const recording = useRecording().data;
  const query = useScreenMapApps(recording);
  const setView = useTraffic((s) => s.setActiveView);
  const apps = query.data?.apps ?? [];
  const sessions = query.data?.sessions ?? [];
  return (
    <div className="panel flex h-full min-h-0 flex-col overflow-hidden">
      <div className="flex h-12 shrink-0 items-center gap-3 border-b border-line pl-4 pr-2">
        <h1 className="text-[13px] font-semibold text-txt">Screen map</h1>
        {apps.length > 0 && <span className="min-w-0 truncate text-[12px] text-muted">{appsLabel(apps)}</span>}
        <span className="ml-auto flex shrink-0 items-center gap-2">{imports}</span>
        <Button icon={FlaskConical} onClick={() => setView("lab")}>Open Lab</Button>
      </div>
      {query.error != null && <ErrorBox message={qError(query.error) ?? ""} className="m-2" />}
      {apps.length === 0 ? (
        <EmptyState
          icon={<Waypoints size={18} />}
          title="No apps mapped yet"
          hint="Start capture, choose Start mapping and move through the app. Screen views are read as set in [screenmap] in config.toml."
        />
      ) : (
        <div className="min-h-0 flex-1 overflow-auto p-4">
          <p className="mb-3 text-[12px] text-muted">Open a map and select a destination to build a test from a recorded path.</p>
          <div className="grid gap-3" style={{ gridTemplateColumns: "repeat(auto-fill, minmax(300px, 1fr))" }}>
            {apps.map((app) => (
              <AppCard key={app.app} app={app} now={now} onOpen={onOpen} />
            ))}
          </div>
          {sessions.length > 0 && <SessionsTable sessions={sessions} now={now} />}
        </div>
      )}
    </div>
  );
}
