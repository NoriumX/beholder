import { useState } from "react";
import { Gauge } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { EmptyState } from "../../components/ui/primitives";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { qError } from "../../lib/query";
import { useDeviceFilter } from "../capture/useDeviceTabs";
import {
  Answers, AppStart, Cpu, Downloaded, EveryRequest, Fixes, Frames, Hosts, InFlight, Kinds, MemoryCard, NoApp, ResponseTime, Screens, Slowest,
  Spread, Stability, TimeSpent,
} from "./cards";
import { Ribbon, TimelineProvider } from "./charts";
import { clock, narrow, pickedVisit, useReport, type Choice, type Report } from "./report";
import { SnapshotCompare } from "./SnapshotCompare";

const VIEWS = [
  { value: "all", label: "Everything" },
  { value: "speed", label: "Speed" },
  { value: "app", label: "App" },
  { value: "network", label: "Network" },
  { value: "screens", label: "Screens" },
] as const;
type Show = (typeof VIEWS)[number]["value"];

export function MetricsView() {
  const { device, deviceName } = useDeviceFilter();
  const { data: session, error } = useReport(device);
  const name = device ? deviceName(device) : null;
  const empty = !session || (session.session.count === 0 && !session.app);

  return (
    <section aria-label="Metrics" className="panel h-full overflow-y-auto">
      {empty ? (
        <div className="flex min-h-full flex-col px-5 pb-5">
          <div className="grid flex-1 place-items-center">
            {(session || error) && (
              <EmptyState
                icon={<Gauge size={18} />}
                title={error ? "Metrics could not be read" : name ? `No traffic from ${name} yet` : "No traffic captured yet"}
                hint={qError(error) ?? "Capture a device to measure its app, network and screens."}
              />
            )}
          </div>
          <SnapshotCompare report={null} device={name} />
        </div>
      ) : (
        <Overview key={device ?? ""} session={session} device={device} name={name} />
      )}
    </section>
  );
}

function Overview({ session, device, name }: { session: Report; device: string | null; name: string | null }) {
  const [show, setShow] = useState<Show>("all");
  const [pick, setPick] = useState<Choice | null>(null);
  const { data: report = session } = useReport(device, narrow(session.visits, pick));
  const visit = pickedVisit(session.visits, pick);
  const on = (...views: Show[]) => show === "all" || views.includes(show);
  const { app } = report;
  const partial = session.kept < session.session.count;

  return (
    <TimelineProvider report={report}>
      <div className="sticky top-0 z-10 flex flex-col gap-2.5 bg-surface px-5 pb-3 pt-3">
        <div className="flex items-center gap-3">
          <SegmentedControl ariaLabel="Show" options={VIEWS} value={show} onChange={setShow} />
          <span className="min-w-0 truncate text-[12px] text-muted">
            {pick
              ? visit
                ? `${visit.screen}, ${clock(visit.from)} to ${clock(visit.to)}`
                : `Every visit to ${pick.screen}`
              : `Whole session, ${clock(session.length_ms)}.${session.visits.length > 0 ? " Pick a screen to read only that visit." : ""}`}
          </span>
          {pick && <Button variant="subtle" size="sm" onClick={() => setPick(null)}>Show the whole session</Button>}
        </div>
        <Ribbon pick={pick} onPick={setPick} />
      </div>

      <div className="flex flex-wrap gap-3 px-5">
        {on("speed", "network") && <ResponseTime report={report} />}
        {app && on("app", "speed") && <MemoryCard app={app} report={report} />}
        {app && on("app", "speed") && <Frames app={app} report={report} />}
        {on("network", "speed") && <EveryRequest report={report} />}
        {on("speed", "network") && <Spread report={report} />}
        {app && on("app") && <Cpu app={app} report={report} />}
        {app && on("app", "speed") && <AppStart app={app} />}
        {app && on("app") && <Stability app={app} />}
        {!app && on("app") && <NoApp note={report.app_note} />}
        {on("screens", "speed") && <Screens report={report} pick={pick} onPick={setPick} />}
        {on("network") && <Downloaded report={report} />}
        {on("network") && <InFlight report={report} />}
        {on("network") && <Answers report={report} />}
        {on("network", "speed") && <Slowest report={report} />}
        {on("network") && <Fixes report={report} />}
        {on("network") && <Hosts report={report} />}
        {on("network") && <Kinds report={report} />}
        {on("speed", "network") && <TimeSpent report={report} />}
      </div>

      <div className="flex flex-col gap-4 px-5 pb-5 pt-5">
        {partial && (
          <p className="text-[11px] text-muted">
            Beholder measures the latest {session.kept.toLocaleString("en")} of {session.session.count.toLocaleString("en")} requests in this session.
          </p>
        )}
        <SnapshotCompare report={session} device={name} />
      </div>
    </TimelineProvider>
  );
}
