import clsx from "clsx";
import { ArrowUpRight, Smartphone, Square } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Checkbox } from "../../components/ui/Checkbox";
import { Select } from "../../components/ui/Select";
import { titleOf, type Named } from "./environment";
import { seconds, suiteName, testName } from "./summary";
import type { LabRunning, LabSuite } from "./types";

export interface DeviceRow {
  offline?: boolean;
  launch?: string;
  error?: string;
  serial: string;
  name: string;
  emulator: boolean;
  file?: string;
  busy: boolean;
  run?: LabRunning;
  lane?: { environment?: string; parts: { name: string; ms: number }[]; ms: number };
}

interface Props {
  lab: Named;
  devices: DeviceRow[];
  suites: LabSuite[];
  suite: string;
  pending: boolean;
  choose: (serial: string, file: string) => void;
  onOpen: (scenario: string) => void;
  onStop?: (serial: string) => void;
  stopping?: boolean;
}

function runStatus(run: LabRunning) {
  if (run.stopped) return run.done ? "Stopped" : "Stopping";
  if (!run.done) return run.phase || "Running";
  if (run.error || run.results?.some((r) => !r.ok && !r.skipped)) return "Failed";
  if (run.results?.length && run.results.every((r) => r.ok)) return "Passed";
  return "Finished";
}

function Status({ device, onOpen }: { device: DeviceRow; onOpen: Props["onOpen"] }) {
  const { file, lane, busy, run } = device;
  const showRun = run && (!run.done || (!file && !busy));
  const status = showRun ? runStatus(run) : device.launch ?? (device.offline ? "Offline" : busy ? "Busy" : file ? lane ? "Ready" : "Check plan" : "Available");
  const failure = run?.results?.find((result) => !result.ok && !result.skipped);
  const scenario = failure?.scenario ?? run?.matrix ?? run?.test;
  const total = run?.total ?? (run?.queue.length ?? 0) + 1;
  const detail = showRun ? [
    !run.done && total > 1 && `${(run.index ?? 0) + 1} of ${total}`,
    !run.done && run.step > 0 && `Step ${run.step}`,
    failure?.error ?? run.target ?? (scenario ? testName(scenario) : run.row),
  ].filter(Boolean).join(" · ") : device.launch ? undefined : device.offline ? "Refresh to reconnect" : lane ? lane.parts.map((part) => part.name.split("/").pop()).join(", ")
    : busy ? "In use by another run" : device.emulator ? "Emulator" : "Physical device";
  return (
    <div className="min-w-0 flex-1">
      <div className="flex items-center gap-1.5">
        <span className={clsx("h-1.5 w-1.5 shrink-0 rounded-full",
          status === "Failed" ? "bg-danger" : (showRun && !run.done) || device.launch ? "bg-accent" :
          status === "Check plan" || status === "Busy" ? "bg-warn" :
          ["Available", "Ready", "Passed"].includes(status) ? "bg-ok" : "bg-muted")} />
        <span className="min-w-0 truncate font-medium">{status}</span>
        {run && !run.done && <span className="shrink-0 font-mono text-[11px] text-muted">{seconds(Date.now() - run.startedAt)}</span>}
        {file && lane && !busy && <span className="ml-auto shrink-0 font-mono text-[11px] text-muted">~{Math.ceil(lane.ms / 1000)}s</span>}
      </div>
      {showRun && scenario ? (
        <button type="button" title={detail} onClick={() => onOpen(scenario)} className="focus-ring flex max-w-full items-center gap-1 text-[11px] text-muted hover:text-accent">
          <span className="truncate">{detail}</span><ArrowUpRight size={11} className="shrink-0" />
        </button>
      ) : detail && <p className="truncate text-[11px] text-muted" title={detail}>{detail}</p>}
    </div>
  );
}

const columns = "grid grid-cols-[minmax(0,30%)_minmax(0,25%)_minmax(0,1fr)] items-center gap-3 border-t border-line px-3.5";

export function DeviceList({ lab, devices, suites, suite, pending, choose, onOpen, onStop, stopping }: Props) {
  return (
    <>
      <div className={clsx(columns, "bg-surface-2/50 py-1.5 text-[11px] font-medium text-muted")}>
        <span>Device</span><span>Suite</span><span>Status</span>
      </div>
      <ul aria-label="Device status" className="max-h-80 overflow-y-auto">
        {devices.map((device) => {
          const { serial, name, busy, file, run, lane } = device;
          const active = run && !run.done;
          const error = device.error ?? (run?.done && !file && !run.results?.some((r) => r.error === run.error) ? run.error : undefined);
          return (
            <li key={serial || name} className={clsx(columns, "py-2.5 text-[12px]", file && "bg-accent/[0.04]")}>
              <label className="flex min-w-0 items-center gap-2">
                {((busy || device.offline) && !file) ? <Smartphone size={15} className="shrink-0 text-muted" /> : (
                  <Checkbox aria-label={`Use ${serial}`} checked={!!file} disabled={pending} onChange={(e) => choose(serial, e.target.checked ? suite : "")} />
                )}
                <span className="min-w-0">
                  <span className="block truncate font-medium" title={name}>{name}</span>
                  {serial && serial !== name && <span className="block truncate font-mono text-[11px] text-muted">{serial}</span>}
                </span>
              </label>
              <div className="min-w-0">
                {file && !busy && !device.offline ? (
                  <>
                    {suites.length > 1 ? (
                      <Select aria-label={`Suite on ${serial}`} value={file} disabled={pending} onChange={(e) => choose(serial, e.target.value)}>
                        {suites.map((s) => <option key={s.file} value={s.file}>{suiteName(s.file)}</option>)}
                      </Select>
                    ) : <span className="block truncate">{suiteName(file)}</span>}
                    {lane && <div className="mt-1 truncate text-[11px] text-muted">{lane.parts.length} {lane.parts.length === 1 ? "scenario" : "scenarios"}{lane.environment && ` · ${titleOf(lab, lane.environment)}`}</div>}
                  </>
                ) : (
                  <span className="block truncate text-muted">{run?.suite ? suiteName(run.suite) : "—"}{run?.environment && ` · ${titleOf(lab, run.environment)}`}</span>
                )}
              </div>
              <div className="flex min-w-0 items-center gap-1">
                <Status device={device} onOpen={onOpen} />
                {onStop && active && !run.stopped && (
                  <Button size="sm" variant="danger" icon={Square} aria-label={`Stop ${serial || name}`} disabled={stopping} onClick={() => onStop(run.serial || serial)}>
                    Stop
                  </Button>
                )}
              </div>
              {error && <p className="col-span-full whitespace-pre-wrap break-words text-danger">{error}</p>}
            </li>
          );
        })}
      </ul>
    </>
  );
}
