import { useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Button } from "../../components/ui/Button";
import { Select } from "../../components/ui/Select";
import { qError } from "../../lib/query";
import { labQueryKey, useLab } from "../../queries/lab";
import type { CatalogModule } from "./catalog";
import { regress } from "./regression";
import type { Lab } from "./types";

export function DraftRegression({ module, scenario, busy }: { module: CatalogModule; scenario: string; busy: boolean }) {
  const client = useQueryClient();
  const controller = useRef<AbortController | null>(null);
  const [delay, setDelay] = useState(0);
  const [pending, setPending] = useState(false);
  const [status, setStatus] = useState("");
  const [selection, setSelection] = useState("");
  const { data: current } = useLab(false, false);
  const profile = module.fresh_install?.avd;
  const partners = current?.catalog?.flatMap((m) => {
    const avd = m.fresh_install?.avd;
    if (!profile || !module.parallelInstall || !avd || !m.parallelInstall || m.file === module.file ||
      avd.toLowerCase() === profile.toLowerCase()) return [];
    return m.scenarios.filter((s) => !s.draft_only && m.regressions?.includes(s.id)).map((s) => ({
      key: JSON.stringify([m.file, m.revision, s.id]),
      label: `${m.name} · ${s.name} · ${avd}`,
      draft: { file: m.file, revision: m.revision, scenario: s.id, profile: avd },
    }));
  }) ?? [];
  const partner = partners.find((p) => p.key === selection)?.draft;
  const stale = !!selection && !partner;
  useEffect(() => () => controller.current?.abort(), []);

  async function start(verified = false) {
    const lab = client.getQueryData<Lab>(labQueryKey);
    if (!lab || controller.current || stale) return;
    const schedule = new AbortController();
    controller.current = schedule;
    setPending(true);
    try {
      await regress({ regressionDir: lab.dir, file: module.file, revision: module.revision, scenario, profile, partner, verified, delayMs: delay },
        schedule.signal, setStatus, () => void client.invalidateQueries({ queryKey: labQueryKey }));
    } catch (e) {
      setStatus(qError(e) ?? "Could not finish the regression.");
    } finally {
      if (schedule.signal.aborted) setStatus("Schedule cancelled. Check active runs separately.");
      controller.current = null;
      setPending(false);
    }
  }

  return <details className="w-full border-t border-line pt-3 text-[12px]" open={pending || !!status || undefined}>
    <summary className="focus-ring cursor-pointer font-medium">Draft regression</summary>
    <p className="my-2 text-muted">{partner ? "Two parallel rounds. Both scenarios must overlap on distinct devices and pass all six layers." : "Two clean installs on this profile. The first must pass all six layers."} Leaving this scenario cancels future starts. Use Stop for an active run.</p>
    <div className="flex flex-wrap items-center gap-2">
      {(partners.length > 0 || stale) && <Select label="Run alongside" disabled={pending} value={selection}
        onChange={(e) => { setSelection(e.target.value); setStatus(""); }}>
        <option value="">This profile only</option>
        {stale && <option disabled value={selection}>Profile changed · Select again</option>}
        {partners.map((p) => <option key={p.key} value={p.key}>{p.label}</option>)}
      </Select>}
      <Select aria-label="Start regression" disabled={pending} value={delay} onChange={(e) => setDelay(Number(e.target.value))}>
        <option value={0}>Now</option>
        <option value={300000}>In 5 minutes</option>
        <option value={3600000}>In 1 hour</option>
      </Select>
      {pending ? <Button size="sm" onClick={() => controller.current?.abort()}>Cancel schedule</Button>
        : <Button size="sm" disabled={busy || stale} onClick={() => void start()}>{partner ? "Schedule two parallel rounds" : "Schedule two runs"}</Button>}
      {partner && !pending && <Button size="sm" disabled={busy || stale} onClick={() => void start(true)}
        title="Require the same APK, startup bundle, fixture and pinned services across all four runs">Verify release</Button>}
      <span role="status">{status}</span>
    </div>
  </details>;
}
