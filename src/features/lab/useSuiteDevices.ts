import { useState } from "react";
import { toast } from "../../components/ui/toast";
import { qError } from "../../lib/query";
import { useAdbDevicesQuery, useInvalidateDevices } from "../../queries/devices";
import { useAvdsQuery } from "../../queries/emulators";
import { useRunLab, useRunLabParallel, useStopLab } from "../../queries/lab";
import { useTraffic } from "../../store/traffic";
import { useEmulatorBatch } from "../emulators/provision";
import type { DeviceRow } from "./DeviceList";
import { planDevices, suggestSuites } from "./parallel";
import { useLabSession } from "./setupStore";
import { isBusyOn, scenarioMs, testName } from "./summary";
import type { Lab, LabEnvironment, LabSuite } from "./types";

type Choices = Record<string, string>;

export function useSuiteDevices(lab: Lab, suite: LabSuite, env: LabEnvironment | undefined) {
  const adb = useAdbDevicesQuery();
  const avds = useAvdsQuery();
  const refresh = useInvalidateDevices();
  const target = useTraffic((s) => s.targetSerial);
  const allowWrites = useLabSession((s) => s.allowWrites);
  const batch = useEmulatorBatch();
  const run = useRunLabParallel();
  const boot = useRunLab();
  const stop = useStopLab();
  const [checking, setChecking] = useState(false);
  const [selection, setSelection] = useState<Choices>();
  const devices = (adb.data ?? []).filter((d) => d.state === "Online");
  const runs = lab.runs ?? (lab.running ? [lab.running] : []);
  const active = runs.filter((r) => !r.done && !r.stopped).length;
  const configured = avds.data?.find((a) => a.running && a.name === env?.avd);
  const fallback = env?.avd ? configured?.serial : target ?? (devices.length === 1 && devices[0].is_emulator ? devices[0].serial : null);
  const choices: Choices = selection ?? (fallback && !runs.length && devices.some((d) => d.serial === fallback) ? { [fallback]: suite.file } : {});
  const suggested = suggestSuites(lab, devices, suite);
  const selected = Object.values(choices).filter(Boolean).length;
  const pending = run.isPending || checking || boot.isPending;
  const environment = env?.file ?? "";
  const { assignments, problem } = planDevices(lab, devices, choices, environment, allowWrites);
  const rows: DeviceRow[] = devices.map(({ serial, model, is_emulator }) => {
    const lane = assignments.find((a) => a.serial === serial);
    const parts = (lane?.matrices ?? []).map((scenario) => ({
      name: testName(lab.matrices.find((m) => m.file === scenario)?.test ?? scenario),
      ms: scenarioMs(lab, scenario),
    }));
    return {
      serial,
      name: avds.data?.find((a) => a.running && a.serial === serial)?.name ?? model ?? serial,
      emulator: is_emulator,
      file: choices[serial],
      lane: lane && { environment: lane.environment, parts, ms: parts.reduce((sum, part) => sum + part.ms, 0) },
      busy: isBusyOn(lab, serial),
    };
  });
  for (const r of runs) {
    if (r.done && !r.suite) continue;
    const serial = r.device || r.serial || "";
    let row = rows.find((d) => d.serial === serial);
    if (!row) {
      row = { serial, name: serial || env?.avd || "Default device", emulator: true, busy: false, offline: true };
      rows.push(row);
    }
    if (!row.run || !r.done) row.run = r;
    if (!r.done) row.busy = true;
  }
  for (const [serial, file] of Object.entries(choices)) {
    if (file && !rows.some((r) => r.serial === serial)) {
      rows.push({ serial, name: serial, emulator: true, busy: false, offline: true, file });
    }
  }
  for (const job of batch.jobs) {
    if (job.phase === "Ready") continue;
    rows.push({
      name: job.name, serial: "", emulator: true, busy: true,
      launch: batch.installing ? "Installing image" : job.phase, error: job.error,
    });
  }
  const bootName = !selected && !runs.some((r) => !r.done) && !batch.busy && !configured && !avds.isPending ? env?.avd : undefined;
  const choose = (serial: string, file: string) => setSelection({ ...choices, [serial]: file });
  function add(serials: string[]) {
    if (serials.length) setSelection((previous) => ({
      ...(previous ?? choices),
      ...Object.fromEntries(serials.map((serial) => [serial, suite.file])),
    }));
  }

  async function start(test?: { serial: string; scenario: string }) {
    setChecking(true);
    try {
      const fresh = await adb.refetch({ throwOnError: true });
      const pick = test ? { [test.serial]: suite.file } : choices;
      const plan = planDevices(lab, fresh.data ?? [], pick, environment, allowWrites);
      if (plan.problem) throw new Error(plan.problem);
      if (test) plan.assignments[0].matrices = [test.scenario];
      await run.mutateAsync({ assignments: plan.assignments });
      if (!test) setSelection({});
      else setSelection(Object.fromEntries(Object.entries(choices).filter(([serial]) => serial !== test.serial)));
    } catch (e) {
      toast(qError(e) ?? "Could not start the runs", "danger");
    } finally {
      setChecking(false);
    }
  }

  function startConfigured(matrices: string[]) {
    if (!bootName) return;
    boot.mutate({ matrices, suite: suite.file, rows: [], serial: null, environment, options: {}, allowWrites: allowWrites || undefined }, {
      onError: (error) => toast(qError(error) ?? "Could not start the run", "danger"),
    });
  }

  function stopRuns(serial?: string) {
    stop.mutate(serial ? { serial } : {}, {
      onError: (error) => toast(qError(error) ?? "Could not stop the run", "danger"),
    });
  }

  return {
    rows, active, selected, pending, problem, online: devices.length, loading: adb.isPending,
    deviceError: qError(adb.error), refreshing: adb.isFetching || avds.isFetching, refresh,
    provisioning: batch.busy, launchError: batch.error, stopping: stop.isPending, bootName,
    choose, clear: () => setSelection({}), add, start, startConfigured, stopRuns,
    suggestedCount: Object.keys(suggested).length, assignSuites: () => setSelection(suggested),
  };
}
