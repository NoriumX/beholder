import { useCallback, useState } from "react";
import clsx from "clsx";
import { Play, Plus, RefreshCw, Square, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Checkbox } from "../../components/ui/Checkbox";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Modal } from "../../components/ui/Modal";
import { useAvdsQuery } from "../../queries/emulators";
import { CreateEmulators, useProvision } from "../emulators/CreateEmulators";
import { clearBatch } from "../emulators/provision";
import { DeviceList } from "./DeviceList";
import type { Lab, LabSuite } from "./types";
import type { useSuiteDevices } from "./useSuiteDevices";

function AddEmulators({ onClose, onReady }: { onClose: () => void; onReady: (serials: string[]) => void }) {
  const stopped = (useAvdsQuery().data ?? []).filter((a) => a.beholder_ready && !a.running);
  const [selected, setSelected] = useState<string[]>(() => stopped.slice(0, 1).map((a) => a.name));
  const names = selected.filter((name) => stopped.some((a) => a.name === name));
  const start = useProvision();
  return (
    <Modal open onClose={onClose} ariaLabel="Add emulators">
      <div className="px-5">
        {stopped.length > 0 && (
          <section className="border-b border-line py-4">
            <div className="mb-2 flex items-center justify-between gap-2">
              <h2 className="text-[13px] font-semibold">Reuse stopped emulators</h2>
              <Button icon={Play} disabled={!names.length} onClick={() => {
                onClose();
                void start({ names }).then(onReady);
              }}>{names.length > 1 ? `Launch ${names.length}` : "Launch"}</Button>
            </div>
            <div className="max-h-32 overflow-auto">
              {stopped.map((a) => (
                <div key={a.name} className="py-1">
                  <Checkbox label={`${a.name} · API ${a.api_level ?? "?"}`} checked={names.includes(a.name)}
                    disabled={names.length >= 4 && !names.includes(a.name)}
                    onChange={(e) => setSelected(e.target.checked ? [...names, a.name] : names.filter((n) => n !== a.name))} />
                </div>
              ))}
            </div>
          </section>
        )}
        <CreateEmulators lab onClose={onClose} onReady={onReady} />
      </div>
    </Modal>
  );
}

type Plan = ReturnType<typeof useSuiteDevices>;

function estimate(plan: Plan) {
  if (plan.problem) return plan.problem;
  if (plan.bootName) return `Start ${plan.bootName} for this environment.`;
  if (!plan.selected) return plan.active || plan.provisioning || !plan.online ? null : "Select one device to run in order or several to split the suite.";
  const lanes = plan.rows.flatMap((row) => row.lane ? [row.lane] : []);
  const count = lanes.reduce((sum, lane) => sum + lane.parts.length, 0);
  const seconds = Math.ceil(Math.max(...lanes.map((lane) => lane.ms)) / 1000);
  const split = new Set(plan.rows.filter((row) => row.file).map((row) => row.file)).size < plan.selected;
  return `${count} ${count === 1 ? "scenario" : "scenarios"}${split ? " split across devices" : ""} · ~${seconds}s excluding setup`;
}

export function SuiteDevices({ lab, suite, plan, runnable, onOpen }: {
  lab: Lab;
  suite: LabSuite;
  plan: Plan;
  runnable: string[];
  onOpen: (scenario: string) => void;
}) {
  const [adding, setAdding] = useState(false);
  const close = useCallback(() => setAdding(false), []);
  const { rows, active, selected, pending, provisioning, bootName } = plan;
  const message = estimate(plan);
  const disabled = pending || provisioning || !!plan.problem || !!plan.deviceError;
  const launchFailed = plan.launchError || rows.some((r) => r.error);
  return (
    <section aria-label="Run devices" className="mb-4 overflow-hidden rounded-[10px] bg-surface ring-1 ring-line">
      <header className="flex flex-wrap items-center gap-2 px-3.5 py-2.5">
        <h2 className="text-[13px] font-semibold">Devices</h2>
        <span className="mr-auto text-[12px] text-muted">{plan.loading ? "Checking…" : `${plan.online} online`}</span>
        {active > 1 && <Button variant="danger" size="sm" icon={Square} disabled={plan.stopping} onClick={() => plan.stopRuns()}>Stop all</Button>}
        {!selected && plan.suggestedCount > 1 && (
          <Button size="sm" disabled={pending || provisioning} onClick={plan.assignSuites}
            title="Preview one independent suite per available emulator. Review the assignments before running.">
            Assign {plan.suggestedCount} suites
          </Button>
        )}
        <Button size="icon" icon={RefreshCw} aria-label="Refresh devices" title="Refresh devices" disabled={plan.refreshing} onClick={() => void plan.refresh()} />
        <Button size="sm" icon={Plus} disabled={provisioning || pending} onClick={() => setAdding(true)}>Add emulators</Button>
      </header>
      {plan.deviceError && <ErrorBox message={plan.deviceError} className="mx-3.5 mb-3" />}
      {plan.launchError && <ErrorBox message={plan.launchError} className="mx-3.5 mb-3" />}
      {rows.length === 0 && !plan.deviceError && !plan.loading && !bootName && (
        <p className="border-t border-line px-3.5 py-5 text-center text-[12px] text-muted">No devices online. Add an emulator or connect a device and refresh.</p>
      )}
      {rows.length > 0 && (
        <DeviceList lab={lab} devices={rows} suites={lab.suites ?? []} suite={suite.file} pending={pending}
          choose={plan.choose} onOpen={onOpen} onStop={plan.stopRuns} stopping={plan.stopping} />
      )}
      {(launchFailed || message) && (
        <footer className="flex flex-wrap items-center gap-x-2 gap-y-1.5 border-t border-line px-3.5 py-2.5 text-[12px]">
          <span className={clsx("min-w-32 flex-1", plan.problem ? "text-warn" : "text-muted")} role="status">{message}</span>
          {launchFailed && !provisioning && <Button size="sm" icon={X} onClick={clearBatch}>Dismiss</Button>}
          {selected > 0 && (
            <>
              <Button size="sm" disabled={pending} onClick={plan.clear}>Clear selection</Button>
              <Button variant="primary" icon={Play} disabled={disabled} onClick={() => void plan.start()}>
                Run on {selected} {selected === 1 ? "device" : "devices"}
              </Button>
            </>
          )}
          {bootName && <Button variant="primary" icon={Play} disabled={disabled || !runnable.length} onClick={() => plan.startConfigured(runnable)}>Start &amp; run</Button>}
        </footer>
      )}
      {adding && <AddEmulators onClose={close} onReady={plan.add} />}
    </section>
  );
}
